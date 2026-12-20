//! NVIDIA-GPU uitlezen via NVML, of een AMD-GPU via sysfs, maar alleen als de GPU al wakker is.
//! Slaapt hij (runtime power management), dan raken we hem niet aan.
//!
//! NVML houdt na nvmlInit ruim 20 MB vast, ook na nvmlShutdown. Daarom laden we de bibliotheek
//! per meting en laten we hem daarna weer los (kost ongeveer 11 ms rekentijd per keer).

use crate::hw::read;
use libloading::Library;
use std::ffi::{c_char, c_void, CStr};
use std::fs;
use std::path::{Path, PathBuf};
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
    /// Geen NVIDIA- of AMD-GPU gevonden
    Absent,
    /// GPU slaapt (D3), wordt niet aangeraakt
    Sleeping,
    /// GPU is wakker maar doet niets; we laten hem even met rust zodat hij kan inslapen
    Resting,
    Active(GpuSample),
}

pub struct Gpu {
    pci: Option<PathBuf>,
    amd: bool,
    /// Een GPU die het scherm aanstuurt slaapt nooit; die hoeven we geen rust te geven.
    rests: bool,
    /// NVML ontbreekt: niet elke seconde opnieuw zoeken.
    no_nvml: bool,
    idle_ticks: u32,
    pause_until: Option<Instant>,
}

fn find_gpus(vendor: &str) -> Vec<PathBuf> {
    let Ok(d) = fs::read_dir("/sys/bus/pci/devices") else { return Vec::new() };
    let mut v: Vec<PathBuf> = d
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            read(p.join("vendor")).as_deref() == Some(vendor)
                && read(p.join("class")).is_some_and(|c| c.starts_with("0x03"))
        })
        .collect();
    v.sort();
    v
}

fn drives_display(pci: &Path) -> bool {
    read(pci.join("boot_vga")).as_deref() == Some("1")
}

/// Waarden van de amdgpu-driver. `None` als de driver (nog) niets geeft.
fn amd_sample(pci: &Path) -> Option<GpuSample> {
    let num = |p: PathBuf| read(p).and_then(|v| v.parse::<u64>().ok());
    let util = num(pci.join("gpu_busy_percent"))? as u32;
    let mon = fs::read_dir(pci.join("hwmon")).ok().and_then(|mut d| d.next()?.ok()).map(|e| e.path()).unwrap_or_default();
    let mb = |f: &str| num(pci.join(f)).unwrap_or(0) / 1_048_576;
    Some(GpuSample {
        name: "AMD Radeon".into(),
        util,
        temp: num(mon.join("temp1_input")).map(|t| (t / 1000) as u32),
        vram_used_mb: mb("mem_info_vram_used"),
        vram_total_mb: mb("mem_info_vram_total"),
        power_w: num(mon.join("power1_average")).or_else(|| num(mon.join("power1_input"))).map(|p| p as f32 / 1e6),
        clock_mhz: num(mon.join("freq1_input")).map(|f| (f / 1_000_000) as u32),
    })
}

impl Gpu {
    pub fn new() -> Self {
        // NVIDIA gaat voor. Bij twee AMD-GPU's is de aparte kaart degene die het scherm niet aanstuurt.
        let nvidia = find_gpus("0x10de").into_iter().next();
        let amd = nvidia.is_none();
        let pci = nvidia.or_else(|| {
            let v = find_gpus("0x1002");
            v.iter().find(|p| !drives_display(p)).or(v.first()).cloned()
        });
        let rests = pci.as_deref().is_some_and(|p| !drives_display(p));
        Gpu { pci, amd, rests, no_nvml: false, idle_ticks: 0, pause_until: None }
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
        let s = if self.amd {
            amd_sample(pci)
        } else if self.no_nvml {
            None
        } else if let Some(n) = Nvml::load() {
            unsafe { Self::query(&n) } // daarna gaat `n` weg en is het geheugen van NVML terug
        } else {
            self.no_nvml = true;
            None
        };
        match s {
            Some(s) => {
                if s.util == 0 && self.rests {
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

    #[test]
    fn amd_values_from_sysfs() {
        let d = std::env::temp_dir().join(format!("msi-center-amd-{}", std::process::id()));
        let m = d.join("hwmon/hwmon3");
        fs::create_dir_all(&m).unwrap();
        assert!(amd_sample(&d).is_none());
        for (f, v) in [("gpu_busy_percent", "37"), ("mem_info_vram_used", "1073741824"), ("mem_info_vram_total", "8589934592")] {
            fs::write(d.join(f), format!("{v}\n")).unwrap();
        }
        for (f, v) in [("temp1_input", "61000"), ("power1_average", "42500000"), ("freq1_input", "2105000000")] {
            fs::write(m.join(f), format!("{v}\n")).unwrap();
        }
        let s = amd_sample(&d).unwrap();
        fs::remove_dir_all(&d).unwrap();
        assert_eq!((s.util, s.temp, s.vram_used_mb, s.vram_total_mb, s.power_w, s.clock_mhz), (37, Some(61), 1024, 8192, Some(42.5), Some(2105)));
    }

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
