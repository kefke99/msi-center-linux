//! Eigen instellingen (accentkleur, koptelefoon, autostart) en het state-bestand
//! dat de opstart-service gebruikt om je laatste keuzes terug te zetten.

use crate::hw::Controls;
use crate::tf;
use std::fs;
use std::path::PathBuf;

pub const STATE: &str = "/var/lib/msi-center/state";
pub const DEFAULT_ACCENT: &str = "#E4002B";

pub fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
}

fn settings_file() -> PathBuf {
    config_home().join("msi-center").join("settings")
}

/// Alle waarden bij `key`. Het bestand bestaat uit regels `naam=waarde`; een naam mag vaker voorkomen.
pub fn get_all(key: &str) -> Vec<String> {
    fs::read_to_string(settings_file())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| *k == key)
        .map(|(_, v)| v.trim().to_string())
        .collect()
}

pub fn get(key: &str) -> Option<String> {
    get_all(key).into_iter().next()
}

/// Vervangt alle regels van `key`; de rest van het bestand blijft staan.
pub fn set_all(key: &str, values: &[String]) -> Result<(), String> {
    let f = settings_file();
    if let Some(dir) = f.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let old = match fs::read_to_string(&f) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(tf!("Instellingen lezen mislukt: {e}", "Could not read settings: {e}")),
    };
    let mut out: String = old
        .lines()
        .filter(|l| l.split_once('=').is_none_or(|(k, _)| k != key))
        .map(|l| format!("{l}\n"))
        .collect();
    for v in values {
        out += &format!("{key}={v}\n");
    }
    write_atomic(&f, &out).map_err(|e| tf!("Instellingen opslaan mislukt: {e}", "Could not save settings: {e}"))
}

pub fn set(key: &str, value: &str) -> Result<(), String> {
    set_all(key, &[value.to_string()])
}

/// Eerst een tijdelijk bestand, dan hernoemen: nooit een half bestand bij een storing.
pub fn write_atomic(f: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = f.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(tmp, f)
}

pub fn load_accent() -> String {
    get("accent").unwrap_or_else(|| DEFAULT_ACCENT.to_string())
}

pub fn save_accent(hex: &str) {
    let _ = set("accent", hex);
}

// ---------- Autostart ----------

fn autostart_file() -> PathBuf {
    config_home().join("autostart").join("msi-center.desktop")
}

pub fn autostart_enabled() -> bool {
    autostart_file().exists()
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let f = autostart_file();
    if !on {
        return match fs::remove_file(&f) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(dir) = f.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=MSI Center\nExec={}\nIcon=msi-center\nX-KDE-autostart-phase=2\n",
        exe.display()
    );
    fs::write(f, content).map_err(|e| e.to_string())
}

// ---------- Terugzetten bij opstarten ----------

pub fn restore_enabled() -> bool {
    // Standaard aan, tenzij je het uitzet.
    !fs::read_to_string(STATE)
        .unwrap_or_default()
        .lines()
        .any(|l| l.trim() == "restore=0")
}

pub fn state_installed() -> bool {
    std::path::Path::new(STATE).exists()
}

/// Slaat de huidige stand op, zodat de opstart-service hem kan terugzetten.
pub fn save_state(c: &Controls, restore: bool) -> Result<(), String> {
    if !state_installed() {
        return Ok(()); // systeemdeel nog niet geïnstalleerd: stil overslaan
    }
    let mut s = format!("restore={}\n", if restore { 1 } else { 0 });
    if !c.shift_mode.is_empty() {
        s += &format!("shift_mode={}\n", c.shift_mode);
    }
    if !c.fan_mode.is_empty() {
        s += &format!("fan_mode={}\n", c.fan_mode);
    }
    let onoff = |b: bool| if b { "on" } else { "off" };
    if let Some(b) = c.super_battery {
        s += &format!("super_battery={}\n", onoff(b));
    }
    if let Some(b) = c.webcam {
        s += &format!("webcam={}\n", onoff(b));
    }
    if let Some(b) = c.fn_swap {
        s += &format!("fn_key={}\n", if b { "left" } else { "right" });
    }
    if let Some((cur, _)) = c.kbd {
        s += &format!("kbd_backlight={cur}\n");
    }
    // Een kalibratie zet de limiet tijdelijk op 100 %; bewaar dan de eigen keuze.
    if let Some(p) = crate::calibration::user_limit().or(c.charge_end) {
        s += &format!("charge_end={p}\n");
    }
    fs::write(STATE, s).map_err(|e| tf!("Opslaan voor herstart mislukt: {e}", "Could not save for the next startup: {e}"))
}
