//! Eigen instellingen (accentkleur, autostart) en het state-bestand
//! dat de opstart-service gebruikt om je laatste keuzes terug te zetten.

use crate::hw::Controls;
use std::fs;
use std::path::PathBuf;

pub const STATE: &str = "/var/lib/msi-center/state";
pub const DEFAULT_ACCENT: &str = "#E4002B";

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
}

fn settings_file() -> PathBuf {
    config_home().join("msi-center").join("settings")
}

pub fn load_accent() -> String {
    fs::read_to_string(settings_file())
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("accent=").map(|v| v.trim().to_string()))
        })
        .unwrap_or_else(|| DEFAULT_ACCENT.to_string())
}

pub fn save_accent(hex: &str) {
    let f = settings_file();
    if let Some(dir) = f.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(f, format!("accent={hex}\n"));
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
    if let Some(p) = c.charge_end {
        s += &format!("charge_end={p}\n");
    }
    fs::write(STATE, s).map_err(|e| format!("Opslaan voor herstart mislukt: {e}"))
}
