//! NVIDIA-GPU via NVML. Werkt onder Wayland; nvidia-settings en X11 zijn niet nodig.

use crate::lang::t;
use crate::tf;
use libloading::Library;
use std::ffi::{c_char, c_void, CStr};

type Dev = *mut c_void;

#[derive(Clone, Copy, PartialEq)]
pub enum Clock {
    Core = 0,
    Memory = 2,
}

/// nvmlClockOffset_v1_t
#[repr(C)]
#[derive(Default)]
struct RawOffset {
    version: u32,
    kind: u32,
    pstate: u32,
    offset: i32,
    min: i32,
    max: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offset {
    pub now: i32,
    pub min: i32,
    pub max: i32,
}

pub struct Nvml {
    lib: Library,
    dev: Dev,
}

type R<T> = Result<T, String>;

impl Nvml {
    pub fn open() -> R<Self> {
        unsafe {
            let lib = Library::new("libnvidia-ml.so.1").map_err(|_| t("NVIDIA-driver niet gevonden", "NVIDIA driver not found").to_string())?;
            let mut n = Nvml { lib, dev: std::ptr::null_mut() };
            let init: unsafe extern "C" fn() -> i32 = n.sym(b"nvmlInit_v2\0")?;
            n.check(init())?;
            let get: unsafe extern "C" fn(u32, *mut Dev) -> i32 = n.sym(b"nvmlDeviceGetHandleByIndex_v2\0")?;
            let mut dev = std::ptr::null_mut();
            n.check(get(0, &mut dev))?;
            n.dev = dev;
            Ok(n)
        }
    }

    unsafe fn sym<T: Copy>(&self, name: &[u8]) -> R<T> {
        self.lib.get::<T>(name).map(|s| *s).map_err(|_| t("niet aanwezig in deze driver", "not present in this driver").to_string())
    }

    fn check(&self, code: i32) -> R<()> {
        match code {
            0 => Ok(()),
            3 => Err(t("niet ondersteund op deze GPU", "not supported on this GPU").into()),
            4 => Err(t("rootrechten nodig", "root access needed").into()),
            c => Err(tf!("NVML-fout {c}", "NVML error {c}")),
        }
    }

    pub fn name(&self) -> R<String> {
        let mut b = [0 as c_char; 96];
        unsafe {
            let f: unsafe extern "C" fn(Dev, *mut c_char, u32) -> i32 = self.sym(b"nvmlDeviceGetName\0")?;
            self.check(f(self.dev, b.as_mut_ptr(), b.len() as u32))?;
            Ok(CStr::from_ptr(b.as_ptr()).to_string_lossy().into_owned())
        }
    }

    pub fn driver(&self) -> R<String> {
        let mut b = [0 as c_char; 80];
        unsafe {
            let f: unsafe extern "C" fn(*mut c_char, u32) -> i32 = self.sym(b"nvmlSystemGetDriverVersion\0")?;
            self.check(f(b.as_mut_ptr(), b.len() as u32))?;
            Ok(CStr::from_ptr(b.as_ptr()).to_string_lossy().into_owned())
        }
    }

    fn u32_of(&self, name: &[u8]) -> R<u32> {
        let mut v = 0;
        unsafe {
            let f: unsafe extern "C" fn(Dev, *mut u32) -> i32 = self.sym(name)?;
            self.check(f(self.dev, &mut v))?;
        }
        Ok(v)
    }

    /// Fabriekslimiet van het vermogen in mW.
    pub fn default_power_mw(&self) -> R<u32> {
        self.u32_of(b"nvmlDeviceGetPowerManagementDefaultLimit\0")
    }

    /// Hoogste vermogen dat de fabrikant in deze kaart heeft vastgelegd, in mW.
    pub fn max_power_mw(&self) -> R<u32> {
        let (mut min, mut max) = (0, 0);
        unsafe {
            let f: unsafe extern "C" fn(Dev, *mut u32, *mut u32) -> i32 = self.sym(b"nvmlDeviceGetPowerManagementLimitConstraints\0")?;
            self.check(f(self.dev, &mut min, &mut max))?;
        }
        Ok(max)
    }

    pub fn power_w(&self) -> R<f64> {
        self.u32_of(b"nvmlDeviceGetPowerUsage\0").map(|mw| mw as f64 / 1000.0)
    }

    pub fn temperature(&self) -> R<u32> {
        let mut v = 0;
        unsafe {
            let f: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32 = self.sym(b"nvmlDeviceGetTemperature\0")?;
            self.check(f(self.dev, 0, &mut v))?;
        }
        Ok(v)
    }

    pub fn clock(&self, c: Clock) -> R<u32> {
        let mut v = 0;
        unsafe {
            let f: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32 = self.sym(b"nvmlDeviceGetClockInfo\0")?;
            self.check(f(self.dev, c as u32, &mut v))?;
        }
        Ok(v)
    }

    pub fn max_clock(&self, c: Clock) -> R<u32> {
        let mut v = 0;
        unsafe {
            let f: unsafe extern "C" fn(Dev, u32, *mut u32) -> i32 = self.sym(b"nvmlDeviceGetMaxClockInfo\0")?;
            self.check(f(self.dev, c as u32, &mut v))?;
        }
        Ok(v)
    }

    fn raw(c: Clock, offset: i32) -> RawOffset {
        let version = std::mem::size_of::<RawOffset>() as u32 | 1 << 24;
        RawOffset { version, kind: c as u32, pstate: 0, offset, ..Default::default() }
    }

    /// Offset voor de hoogste prestatiestand (P0).
    pub fn offset(&self, c: Clock) -> R<Offset> {
        let mut r = Self::raw(c, 0);
        unsafe {
            let f: unsafe extern "C" fn(Dev, *mut RawOffset) -> i32 = self.sym(b"nvmlDeviceGetClockOffsets\0")?;
            self.check(f(self.dev, &mut r))?;
        }
        Ok(Offset { now: r.offset, min: r.min, max: r.max })
    }

    pub fn set_offset(&self, c: Clock, mhz: i32) -> R<()> {
        let mut r = Self::raw(c, mhz);
        unsafe {
            let f: unsafe extern "C" fn(Dev, *mut RawOffset) -> i32 = self.sym(b"nvmlDeviceSetClockOffsets\0")?;
            self.check(f(self.dev, &mut r))
        }
    }

    pub fn lock_clock(&self, min: u32, max: u32) -> R<()> {
        unsafe {
            let f: unsafe extern "C" fn(Dev, u32, u32) -> i32 = self.sym(b"nvmlDeviceSetGpuLockedClocks\0")?;
            self.check(f(self.dev, min, max))
        }
    }

    pub fn unlock_clock(&self) -> R<()> {
        unsafe {
            let f: unsafe extern "C" fn(Dev) -> i32 = self.sym(b"nvmlDeviceResetGpuLockedClocks\0")?;
            self.check(f(self.dev))
        }
    }

    /// Zet heel even een kleine offset (+15 MHz), leest terug en herstelt.
    pub fn test_offset(&self, c: Clock) -> R<()> {
        let old = self.offset(c)?;
        let want = old.now + 15;
        if want > old.max {
            return Err(t("geen ruimte voor een hogere offset", "no room for a higher offset").into());
        }
        let wrote = self.set_offset(c, want);
        let seen = self.offset(c);
        let back = self.set_offset(c, old.now);
        if self.offset(c).map(|o| o.now) != Ok(old.now) {
            return Err(tf!("LET OP: oude offset niet teruggezet ({back:?}); herstart de laptop", "WARNING: old offset not restored ({back:?}); restart the laptop"));
        }
        wrote?;
        match seen? {
            // De driver rondt af op zijn eigen stapgrootte (geheugen: even getallen).
            o if o.now != old.now && o.now.abs_diff(want) <= 2 => Ok(()),
            o => Err(tf!("waarde blijft niet staan (gevraagd {want}, gelezen {})", "value does not stick (asked {want}, read {})", o.now)),
        }
    }

    /// Begrenst de klok heel even en geeft hem meteen weer vrij.
    pub fn test_lock(&self) -> R<()> {
        let max = self.max_clock(Clock::Core)?;
        self.lock_clock(210, max)?;
        self.unlock_clock().map_err(|e| tf!("LET OP: klok niet vrijgegeven ({e}); herstart de laptop", "WARNING: clock not released ({e}); restart the laptop"))
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        unsafe {
            if let Ok(f) = self.sym::<unsafe extern "C" fn() -> i32>(b"nvmlShutdown\0") {
                f();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structversie_klopt() {
        // nvmlClockOffset_v1 uit nvml.h: 24 bytes, versie 1.
        assert_eq!(Nvml::raw(Clock::Core, 0).version, 0x0100_0018);
    }
}
