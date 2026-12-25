//! Instellingen lezen en schrijven via de msi-ec-driver en standaard sysfs.
//! Er wordt nooit rechtstreeks naar EC-registers geschreven.

use crate::lang::t;
use crate::tf;
use std::fs;
use std::path::{Path, PathBuf};

pub const EC: &str = "/sys/devices/platform/msi-ec";
const KBD: &str = "/sys/class/leds/msiacpi::kbd_backlight";

pub fn read(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

pub fn read_num<T: std::str::FromStr>(p: impl AsRef<Path>) -> Option<T> {
    read(p)?.parse().ok()
}

fn write(p: impl AsRef<Path>, v: &str) -> Result<(), String> {
    fs::write(p.as_ref(), v).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            t(
                "Geen rechten. Is het systeemdeel geïnstalleerd en ben je opnieuw ingelogd?",
                "No permission. Is the system part installed, and did you log in again?",
            )
            .to_string()
        }
        _ => tf!("Mislukt: {e}", "Failed: {e}"),
    })
}

fn ec(attr: &str) -> PathBuf {
    Path::new(EC).join(attr)
}

pub fn battery_dir() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir("/sys/class/power_supply")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| read(p.join("type")).as_deref() == Some("Battery"))
        // Een draadloze muis of koptelefoon meldt zich ook als batterij.
        .filter(|p| read(p.join("scope")).as_deref() != Some("Device"))
        .collect();
    dirs.sort();
    dirs.into_iter().next()
}

/// Alles wat de app kan bedienen. `None` of een lege lijst = niet ondersteund (wordt verborgen).
#[derive(Default, Clone)]
pub struct Controls {
    /// De msi-ec-driver is er en biedt minstens één instelling aan.
    pub ec: bool,
    pub shift_modes: Vec<String>,
    pub shift_mode: String,
    pub fan_modes: Vec<String>,
    pub fan_mode: String,
    pub cooler_boost: Option<bool>,
    pub super_battery: Option<bool>,
    pub webcam: Option<bool>,
    /// Some(true) = Fn en Win zijn gewisseld
    pub fn_swap: Option<bool>,
    pub charge_end: Option<i32>,
    /// (huidig, maximum)
    pub kbd: Option<(i32, i32)>,
}

fn on_off(attr: &str) -> Option<bool> {
    read(ec(attr)).map(|v| v == "on")
}

fn ordered(list: Option<String>, order: &[&str]) -> Vec<String> {
    let have: Vec<String> = list
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let mut out: Vec<String> = order
        .iter()
        .filter(|m| have.iter().any(|h| h == *m))
        .map(|m| m.to_string())
        .collect();
    // Onbekende modi (nieuwere driver) achteraan toevoegen.
    for h in have {
        if !out.contains(&h) {
            out.push(h);
        }
    }
    out
}

pub const SHIFT_ORDER: &[&str] = &["eco", "comfort", "sport", "turbo"];
const FAN_ORDER: &[&str] = &["auto", "silent", "basic", "advanced"];

pub fn detect() -> Controls {
    let mut c = Controls::default();
    if Path::new(EC).exists() {
        c.shift_modes = ordered(read(ec("available_shift_modes")), SHIFT_ORDER);
        c.shift_mode = read(ec("shift_mode")).unwrap_or_default();
        c.fan_modes = ordered(read(ec("available_fan_modes")), FAN_ORDER);
        c.fan_mode = read(ec("fan_mode")).unwrap_or_default();
        c.cooler_boost = on_off("cooler_boost");
        c.super_battery = on_off("super_battery");
        c.webcam = on_off("webcam");
        c.fn_swap = read(ec("fn_key")).map(|v| v == "left");
        c.ec = !c.shift_modes.is_empty()
            || !c.fan_modes.is_empty()
            || [c.cooler_boost, c.super_battery, c.webcam, c.fn_swap].iter().any(Option::is_some);
    }
    if let Some(b) = battery_dir() {
        c.charge_end = read_num(b.join("charge_control_end_threshold"));
    }
    if let (Some(cur), Some(max)) = (
        read_num::<i32>(Path::new(KBD).join("brightness")),
        read_num::<i32>(Path::new(KBD).join("max_brightness")),
    ) {
        c.kbd = Some((cur, max));
    }
    c
}

/// Zo lang na het kiezen van een shift mode kan de laptop Super Battery nog zelf uitzetten.
pub const SHIFT_SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

pub fn set_shift(c: &Controls, mode: &str) -> Result<(), String> {
    if !c.shift_modes.iter().any(|m| m == mode) {
        return Err(tf!("Shift mode '{mode}' wordt niet ondersteund", "Shift mode '{mode}' is not supported"));
    }
    write(ec("shift_mode"), mode)
}

pub fn set_fan(c: &Controls, mode: &str) -> Result<(), String> {
    if !c.fan_modes.iter().any(|m| m == mode) {
        return Err(tf!("Fan mode '{mode}' wordt niet ondersteund", "Fan mode '{mode}' is not supported"));
    }
    write(ec("fan_mode"), mode)
}

fn set_switch(attr: &str, on: bool) -> Result<(), String> {
    write(ec(attr), if on { "on" } else { "off" })
}

pub fn set_cooler_boost(on: bool) -> Result<(), String> {
    set_switch("cooler_boost", on)
}

pub fn set_super_battery(on: bool) -> Result<(), String> {
    set_switch("super_battery", on)
}

pub fn set_webcam(on: bool) -> Result<(), String> {
    set_switch("webcam", on)
}

pub fn set_fn_swap(swapped: bool) -> Result<(), String> {
    write(ec("fn_key"), if swapped { "left" } else { "right" })
}

pub fn charge_end() -> Option<i32> {
    read_num(battery_dir()?.join("charge_control_end_threshold"))
}

pub fn set_charge_end(pct: i32) -> Result<(), String> {
    let pct = pct.clamp(50, 100);
    let b = battery_dir().ok_or(t("Geen batterij gevonden", "No battery found"))?;
    write(b.join("charge_control_end_threshold"), &pct.to_string())
}

pub fn set_kbd(level: i32) -> Result<(), String> {
    let max: i32 = read_num(Path::new(KBD).join("max_brightness")).unwrap_or(0);
    write(Path::new(KBD).join("brightness"), &level.clamp(0, max).to_string())
}

// ---------- GPU-modus ----------

pub fn has_program(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
        .unwrap_or(false)
}

fn vendor_name(id: &str) -> Option<&'static str> {
    match id {
        "0x10de" => Some("NVIDIA"),
        "0x8086" => Some("Intel"),
        "0x1002" => Some("AMD"),
        _ => None,
    }
}

/// Merken van alle videokaarten in deze computer.
pub fn gpu_vendors() -> Vec<&'static str> {
    let mut v: Vec<_> = fs::read_dir("/sys/bus/pci/devices")
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| read(p.join("class")).is_some_and(|c| c.starts_with("0x03")))
                .filter_map(|p| vendor_name(&read(p.join("vendor"))?))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Staat er "Micro-Star" (MSI) op het moederbord?
pub fn is_msi() -> bool {
    ["sys_vendor", "board_vendor"]
        .iter()
        .filter_map(|f| read(Path::new("/sys/class/dmi/id").join(f)))
        .any(|v| v.to_lowercase().contains("micro-star"))
}

/// Welke GPU stuurt het interne scherm aan? (alleen lezen)
pub fn panel_gpu() -> String {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return t("onbekend", "unknown").into();
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.contains("-eDP-") || read(e.path().join("status")).as_deref() != Some("connected") {
            continue;
        }
        let card = name.split('-').next().unwrap_or_default();
        let id = read(format!("/sys/class/drm/{card}/device/vendor")).unwrap_or_default();
        return match vendor_name(&id) {
            Some("NVIDIA") => "NVIDIA (dGPU via MUX)".into(),
            Some(v) if gpu_vendors().len() > 1 => tf!("{v} (hybride)", "{v} (hybrid)"),
            Some(v) => v.into(),
            None => t("onbekend", "unknown").into(),
        };
    }
    t("onbekend", "unknown").into()
}
