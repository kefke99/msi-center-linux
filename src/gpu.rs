//! NVIDIA-GPU uitlezen via NVML, maar alleen als de GPU al wakker is.
//! Slaapt hij (runtime power management), dan raken we hem niet aan.
//!
//! NVML houdt na nvmlInit ruim 20 MB vast, ook na nvmlShutdown. Daarom laden we de bibliotheek
//! per meting en laten we hem daarna weer los (kost ongeveer 11 ms rekentijd per keer).

use crate::hw::read;
use libloading::Library;
use std::ffi::{c_char, c_void, CStr};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type Dev = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct Util {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Default)]
struct Mem {
    total: u64,
    free: u64,
    used: u64,
}

struct Nvml {
    _lib: Library,
    init: unsafe extern "C" fn() -> i32,
    shutdown: unsafe extern "C" fn() -> i32,
    handle: unsafe extern "C" fn(u32, *mut Dev) -> i32,
    name: Option<unsafe extern "C" fn(Dev, *mut c_char, u32) -> i32>,
    util: unsafe extern "C" fn(Dev, *mut Util) -> i32,
    temp: Option<unsafe extern "C" fn(Dev, u32, *mut u32) -> i32>,
    mem: unsafe extern "C" fn(Dev, *mut Mem) -> i32,
    power: Option<unsafe extern "C" fn(Dev, *mut u32) -> i32>,
    clock: Option<unsafe extern "C" fn(Dev, u32, *mut u32) -> i32>,
}

impl Nvml {
    fn load() -> Option<Self> {
        unsafe {
            let lib = Library::new("libnvidia-ml.so.1").ok()?;
            macro_rules! req {
                ($n:literal) => {
                    *lib.get($n).ok()?
                };
            }
            macro_rules! opt {
                ($n:literal) => {
                    lib.get($n).ok().map(|s| *s)
                };
            }
            Some(Nvml {
                init: req!(b"nvmlInit_v2\0"),
                shutdown: req!(b"nvmlShutdown\0"),
                handle: req!(b"nvmlDeviceGetHandleByIndex_v2\0"),
                name: opt!(b"nvmlDeviceGetName\0"),
                util: req!(b"nvmlDeviceGetUtilizationRates\0"),
                temp: opt!(b"nvmlDeviceGetTemperature\0"),
                mem: req!(b"nvmlDeviceGetMemoryInfo\0"),
                power: opt!(b"nvmlDeviceGetPowerUsage\0"),
                clock: opt!(b"nvmlDeviceGetClockInfo\0"),
                _lib: lib,
            })
        }
    }
}

pub struct GpuSample {
    pub name: String,
    pub util: u32,
    pub temp: Option<u32>,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub power_w: Option<f32>,
    pub clock_mhz: Option<u32>,
}

pub enum GpuState {
    /// Geen NVIDIA-GPU gevonden
    Absent,
    /// GPU slaapt (D3), wordt niet aangeraakt
    Sleeping,
    /// GPU is wakker maar doet niets; we laten hem even met rust zodat hij kan inslapen
    Resting,
    Active(GpuSample),
}

pub struct Gpu {
    pci: Option<PathBuf>,
    /// NVML ontbreekt: niet elke seconde opnieuw zoeken.
    no_nvml: bool,
    idle_ticks: u32,
    pause_until: Option<Instant>,
}

fn find_nvidia() -> Option<PathBuf> {
    fs::read_dir("/sys/bus/pci/devices").ok()?.flatten().map(|e| e.path()).find(|p| {
        read(p.join("vendor")).as_deref() == Some("0x10de")
            && read(p.join("class")).is_some_and(|c| c.starts_with("0x03"))
    })
}

impl Gpu {
    pub fn new() -> Self {
        Gpu { pci: find_nvidia(), no_nvml: false, idle_ticks: 0, pause_until: None }
    }

    pub fn sample(&mut self) -> GpuState {
        let Some(pci) = &self.pci else { return GpuState::Absent };
        // 1. Slaapt de GPU? Dan niets doen (anders maken we hem wakker en kost het batterij).
        if read(pci.join("power/runtime_status")).as_deref() != Some("active") {
            self.idle_ticks = 0;
            self.pause_until = None;
            return GpuState::Sleeping;
        }
        // 2. Even rust na een paar seconden 0 % gebruik, zodat hij kan inslapen.
        if let Some(t) = self.pause_until {
            if Instant::now() < t {
                return GpuState::Resting;
            }
            self.pause_until = None;
        }
        if self.no_nvml {
            return GpuState::Resting;
        }
        let Some(n) = Nvml::load() else {
            self.no_nvml = true;
            return GpuState::Resting;
        };
        let s = unsafe { Self::query(&n) };
        drop(n); // geeft het geheugen van NVML terug
        match s {
            Some(s) => {
                if s.util == 0 {
                    self.idle_ticks += 1;
                    if self.idle_ticks >= 3 {
                        self.idle_ticks = 0;
                        self.pause_until = Some(Instant::now() + Duration::from_secs(20));
                    }
                } else {
                    self.idle_ticks = 0;
                }
                GpuState::Active(s)
            }
            None => GpuState::Resting,
        }
    }

    unsafe fn query(n: &Nvml) -> Option<GpuSample> {
        if (n.init)() != 0 {
            return None;
        }
        let mut dev: Dev = std::ptr::null_mut();
        let result = if (n.handle)(0, &mut dev) == 0 {
            let mut u = Util::default();
            let mut m = Mem::default();
            (n.util)(dev, &mut u);
            (n.mem)(dev, &mut m);
            let mut buf = [0 as c_char; 96];
            let name = match n.name {
                Some(f) if f(dev, buf.as_mut_ptr(), buf.len() as u32) == 0 => {
                    CStr::from_ptr(buf.as_ptr()).to_string_lossy().replace("NVIDIA GeForce ", "")
                }
                _ => "NVIDIA".into(),
            };
            let get = |f: Option<unsafe extern "C" fn(Dev, u32, *mut u32) -> i32>, arg: u32| {
                let mut v = 0u32;
                f.and_then(|f| (f(dev, arg, &mut v) == 0).then_some(v))
            };
            let power = n.power.and_then(|f| {
                let mut mw = 0u32;
                (f(dev, &mut mw) == 0).then_some(mw as f32 / 1000.0)
            });
            Some(GpuSample {
                name,
                util: u.gpu,
                temp: get(n.temp, 0),
                vram_used_mb: m.used / 1_048_576,
                vram_total_mb: m.total / 1_048_576,
                power_w: power,
                clock_mhz: get(n.clock, 0),
            })
        } else {
            None
        };
        (n.shutdown)();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Alleen met een wakkere NVIDIA-GPU: cargo test -- --ignored --nocapture gpu
    #[test]
    #[ignore]
    fn gpu_awake_gives_full_sample() {
        let mut g = Gpu::new();
        for _ in 0..2 {
            let GpuState::Active(s) = g.sample() else { panic!("GPU is niet wakker") };
            println!("{} {} % {:?} C {}/{} MB {:?} W {:?} MHz", s.name, s.util, s.temp, s.vram_used_mb, s.vram_total_mb, s.power_w, s.clock_mhz);
            assert!(s.name != "NVIDIA" && s.temp.is_some() && s.vram_total_mb > 0 && s.clock_mhz.is_some());
        }
    }
}
