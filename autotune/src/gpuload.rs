//! GPU-stresstest met foutcontrole, via OpenCL (zit al in de NVIDIA-driver, geen CUDA nodig).
//!
//! Dezelfde som geeft op een gezonde GPU altijd exact dezelfde bits. De eerste uitkomst wordt
//! vergeleken met de controlewaarde die op fabrieksinstellingen is gemaakt; daarna controleert
//! de GPU zelf elke ronde. Dit draait als los proces: crasht de driver, dan blijft de tuner leven.

use crate::lang::t;
use crate::tf;
use libloading::Library;
use std::ffi::{c_char, c_void, CString};
use std::io::Write;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

type P = *mut c_void;

const SRC: &str = r#"
#define R(a,b,c) a = fma(a, b, c); a = a - floor(a);
__kernel void calc(__global uint *out, uint loops) {
    uint id = (uint)get_global_id(0);
    uint4 n = (uint4)(id, id ^ 0x9e3779b9u, id * 2654435761u, ~id);
    float4 a = convert_float4(n & 0xffffu) * 1.52587890625e-5f;
    float4 b = a.yzwx * 0.5f + 1.25f, c = a.wxyz + 0.125f, d = a.zwxy * 0.25f + 1.5f;
    for (uint j = 0; j < loops; j++) {
        R(a, b, c) R(c, d, a) R(a, d, c) R(c, b, a)
        n = n * 1664525u + as_uint4(a);
        R(a, b, c) R(c, d, a) R(a, d, c) R(c, b, a)
        n ^= n >> 13;
    }
    n ^= as_uint4(a) + as_uint4(c);
    out[id] = n.x ^ n.y ^ n.z ^ n.w;
}
__kernel void compare(__global const uint *x, __global const uint *ref, __global volatile uint *bad) {
    size_t i = get_global_id(0);
    if (x[i] != ref[i]) atomic_inc(bad);
}
__kernel void fill(__global uint4 *m, uint seed) {
    uint i = (uint)get_global_id(0);
    m[i] = (uint4)(i, ~i, i * 2654435761u, i ^ 0x55555555u) ^ seed;
}
__kernel void check(__global const uint4 *m, uint seed, __global volatile uint *bad) {
    uint i = (uint)get_global_id(0);
    uint4 want = (uint4)(i, ~i, i * 2654435761u, i ^ 0x55555555u) ^ seed;
    if (any(m[i] != want)) atomic_inc(bad);
}
"#;

const ITEMS: usize = 1 << 20;
const LOOPS: u32 = 600;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    /// Rekenen: belast de kern en het vermogen.
    Calc,
    /// Geheugen schrijven en teruglezen.
    Mem,
    /// Afwisselend rekenen, geheugen en korte pauzes, zoals de wisselende last van een game.
    Game,
}

struct Cl {
    lib: Library,
    ctx: P,
    queue: P,
    prog: P,
}

macro_rules! f {
    ($s:expr, $name:literal, fn($($t:ty),*) -> $r:ty) => {
        *$s.get::<unsafe extern "C" fn($($t),*) -> $r>(concat!($name, "\0").as_bytes())
            .map_err(|_| concat!($name, " ontbreekt").to_string())?
    };
}

fn ok(code: i32, what: &str) -> Result<(), String> {
    if code == 0 { Ok(()) } else { Err(tf!("OpenCL-fout {code} bij {what}", "OpenCL error {code} at {what}")) }
}

impl Cl {
    unsafe fn open() -> Result<Self, String> {
        let lib = Library::new("libOpenCL.so.1").map_err(|_| t("OpenCL niet gevonden", "OpenCL not found").to_string())?;
        let platforms = f!(lib, "clGetPlatformIDs", fn(u32, *mut P, *mut u32) -> i32);
        let info = f!(lib, "clGetPlatformInfo", fn(P, u32, usize, P, *mut usize) -> i32);
        let devices = f!(lib, "clGetDeviceIDs", fn(P, u64, u32, *mut P, *mut u32) -> i32);
        let mut n = 0;
        ok(platforms(0, null_mut(), &mut n), "platforms")?;
        let mut list = vec![null_mut(); n as usize];
        ok(platforms(n, list.as_mut_ptr(), null_mut()), "platforms")?;
        let mut dev: P = null_mut();
        for p in list {
            let mut b = [0u8; 256];
            info(p, 0x0902, b.len(), b.as_mut_ptr().cast(), null_mut());
            if String::from_utf8_lossy(&b).contains("NVIDIA") {
                ok(devices(p, 4, 1, &mut dev, null_mut()), "apparaat")?;
            }
        }
        if dev.is_null() {
            return Err(t("geen NVIDIA-GPU via OpenCL", "no NVIDIA GPU through OpenCL").into());
        }
        let mut e = 0;
        let ctx = f!(lib, "clCreateContext", fn(*const isize, u32, *const P, P, P, *mut i32) -> P)(null(), 1, &dev, null_mut(), null_mut(), &mut e);
        ok(e, "context")?;
        let queue = f!(lib, "clCreateCommandQueue", fn(P, P, u64, *mut i32) -> P)(ctx, dev, 0, &mut e);
        ok(e, "wachtrij")?;
        let src = CString::new(SRC).unwrap();
        let ptr: *const c_char = src.as_ptr();
        let prog = f!(lib, "clCreateProgramWithSource", fn(P, u32, *const *const c_char, *const usize, *mut i32) -> P)(ctx, 1, &ptr, null(), &mut e);
        ok(e, "programma")?;
        ok(f!(lib, "clBuildProgram", fn(P, u32, *const P, *const c_char, P, P) -> i32)(prog, 1, &dev, null(), null_mut(), null_mut()), "compileren")?;
        Ok(Cl { lib, ctx, queue, prog })
    }

    unsafe fn kernel(&self, name: &str) -> Result<P, String> {
        let mut e = 0;
        let n = CString::new(name).unwrap();
        let k = f!(self.lib, "clCreateKernel", fn(P, *const c_char, *mut i32) -> P)(self.prog, n.as_ptr(), &mut e);
        ok(e, name)?;
        Ok(k)
    }

    unsafe fn buffer(&self, bytes: usize) -> Result<P, String> {
        let mut e = 0;
        let b = f!(self.lib, "clCreateBuffer", fn(P, u64, usize, P, *mut i32) -> P)(self.ctx, 1, bytes, null_mut(), &mut e);
        ok(e, "geheugen reserveren")?;
        Ok(b)
    }

    unsafe fn arg<T>(&self, k: P, i: u32, v: &T) -> Result<(), String> {
        ok(f!(self.lib, "clSetKernelArg", fn(P, u32, usize, *const c_void) -> i32)(k, i, size_of::<T>(), (v as *const T).cast()), "argument")
    }

    unsafe fn run(&self, k: P, items: usize) -> Result<(), String> {
        ok(f!(self.lib, "clEnqueueNDRangeKernel", fn(P, P, u32, *const usize, *const usize, *const usize, u32, P, P) -> i32)(
            self.queue, k, 1, null(), &items, null(), 0, null_mut(), null_mut()), "starten")
    }

    unsafe fn finish(&self) -> Result<(), String> {
        ok(f!(self.lib, "clFinish", fn(P) -> i32)(self.queue), "rekenen")
    }

    unsafe fn read(&self, b: P, out: &mut [u32]) -> Result<(), String> {
        ok(f!(self.lib, "clEnqueueReadBuffer", fn(P, P, u32, usize, usize, P, u32, P, P) -> i32)(
            self.queue, b, 1, 0, size_of_val(out), out.as_mut_ptr().cast(), 0, null_mut(), null_mut()), "lezen")
    }

    unsafe fn write(&self, b: P, v: &[u32]) -> Result<(), String> {
        ok(f!(self.lib, "clEnqueueWriteBuffer", fn(P, P, u32, usize, usize, *const c_void, u32, P, P) -> i32)(
            self.queue, b, 1, 0, size_of_val(v), v.as_ptr().cast(), 0, null_mut(), null_mut()), "schrijven")
    }
}

fn hash(v: &[u32]) -> u64 {
    v.iter().fold(0xcbf2_9ce4_8422_2325, |h, x| (h ^ *x as u64).wrapping_mul(0x100_0000_01b3))
}

/// Draait `secs` seconden. Schrijft elke seconde: `calc=<rondes/s> mem=<GB/s> errors=<aantal>`.
/// Geeft het aantal fouten terug; stopt bij de eerste.
pub fn run(mode: Mode, secs: u64, expect: Option<u64>) -> Result<u32, String> {
    unsafe {
        let cl = Cl::open()?;
        let (calc, compare, fill, check) = (cl.kernel("calc")?, cl.kernel("compare")?, cl.kernel("fill")?, cl.kernel("check")?);
        let (out, reference, bad) = (cl.buffer(ITEMS * 4)?, cl.buffer(ITEMS * 4)?, cl.buffer(4)?);
        // 1 GB is genoeg om ver buiten de cache te komen en past naast een open bureaublad.
        let mut cells = 1usize << 26;
        let mem = loop {
            match cl.buffer(cells * 16).and_then(|b| {
                cl.arg(fill, 0, &b)?;
                cl.arg(fill, 1, &0u32)?;
                cl.run(fill, cells)?;
                cl.finish().map(|_| b)
            }) {
                Ok(b) => break b,
                Err(_) if cells > 1 << 23 => cells /= 2,
                Err(e) => return Err(e),
            }
        };
        cl.write(bad, &[0])?;

        cl.arg(calc, 1, &LOOPS)?;
        cl.arg(calc, 0, &reference)?;
        cl.run(calc, ITEMS)?;
        cl.finish()?;
        let mut v = vec![0u32; ITEMS];
        cl.read(reference, &mut v)?;
        let h = hash(&v);
        println!("ref={h:016x}");
        if expect.is_some_and(|e| e != h) {
            println!("calc=0 mem=0 errors=1");
            return Ok(1);
        }
        cl.arg(calc, 0, &out)?;
        cl.arg(compare, 0, &out)?;
        cl.arg(compare, 1, &reference)?;
        cl.arg(compare, 2, &bad)?;
        cl.arg(check, 0, &mem)?;
        cl.arg(check, 2, &bad)?;

        let start = Instant::now();
        let end = Duration::from_secs(secs);
        let mut tick = Instant::now();
        let (mut rounds, mut bytes, mut seed) = (0u32, 0f64, 1u32);
        let (mut t_calc, mut t_mem) = (0f64, 0f64);
        let mut step = 0u32;
        while start.elapsed() < end {
            let do_mem = match mode {
                Mode::Calc => false,
                Mode::Mem => true,
                Mode::Game => step % 4 == 3,
            };
            step += 1;
            let begin = Instant::now();
            if do_mem {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                cl.arg(fill, 1, &seed)?;
                cl.arg(check, 1, &seed)?;
                cl.run(fill, cells)?;
                cl.run(check, cells)?;
                cl.finish()?;
                bytes += cells as f64 * 32.0;
                t_mem += begin.elapsed().as_secs_f64();
            } else {
                for _ in 0..4 {
                    cl.run(calc, ITEMS)?;
                    cl.run(compare, ITEMS)?;
                }
                cl.finish()?;
                rounds += 4;
                t_calc += begin.elapsed().as_secs_f64();
            }
            if mode == Mode::Game && step % 16 == 0 {
                // Plotseling niets en dan weer vol: hier vallen krappe instellingen vaak om.
                std::thread::sleep(Duration::from_millis(40));
            }
            if tick.elapsed() >= Duration::from_secs(1) {
                let mut b = [0u32];
                cl.read(bad, &mut b)?;
                let per = |n: f64, secs: f64| if secs > 0.0 { n / secs } else { 0.0 };
                println!("calc={:.2} mem={:.2} errors={}", per(rounds as f64, t_calc), per(bytes / 1e9, t_mem), b[0]);
                let _ = std::io::stdout().flush();
                if b[0] > 0 {
                    return Ok(b[0]);
                }
                tick = Instant::now();
                (rounds, bytes, t_calc, t_mem) = (0, 0.0, 0.0, 0.0);
            }
        }
        let mut b = [0u32];
        cl.read(bad, &mut b)?;
        Ok(b[0])
    }
}
