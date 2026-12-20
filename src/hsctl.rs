//! Andere headsets (Logitech, SteelSeries, HyperX, Corsair, …) via het programma HeadsetControl.
//! https://github.com/Sapd/HeadsetControl kent per model de juiste commando's; wij sturen zelf niets.
//! Alleen wat het programma voor de aangesloten headset opgeeft, komt op het scherm.

use crate::hw::has_program;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Sender};

const PROGRAM: &str = "headsetcontrol";

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Status {
    pub name: String,
    caps: Vec<String>,
    pub battery: Option<u8>,
    pub charging: bool,
    pub sidetone: Option<i32>,
    pub presets: i32,
    pub preset: Option<i32>,
    pub chatmix: Option<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Setting {
    Sidetone,
    Lights,
    Sleep,
    Voice,
    Rotate,
    Preset,
}

const SETTINGS: [(Setting, &str, &str, &str, i32); 6] = [
    // instelling, naam op het scherm, mogelijkheid, optie, hoogste waarde
    (Setting::Sidetone, "sidetone", "CAP_SIDETONE", "-s", 128),
    (Setting::Lights, "lights", "CAP_LIGHTS", "-l", 1),
    (Setting::Sleep, "sleep", "CAP_INACTIVE_TIME", "-i", 90),
    (Setting::Voice, "voice", "CAP_VOICE_PROMPTS", "-v", 1),
    (Setting::Rotate, "rotate", "CAP_ROTATE_TO_MUTE", "-r", 1),
    (Setting::Preset, "preset", "CAP_EQUALIZER_PRESET", "-p", 255),
];

impl Setting {
    pub fn parse(s: &str) -> Option<Self> {
        SETTINGS.iter().find(|x| x.1 == s).map(|x| x.0)
    }
}

impl Status {
    pub fn can(&self, s: Setting) -> bool {
        SETTINGS.iter().any(|x| x.0 == s && self.caps.iter().any(|c| c == x.2))
    }

    /// Opties voor het programma; `None` als deze headset of waarde niet kan.
    fn args(&self, s: Setting, v: i32) -> Option<[String; 4]> {
        let x = SETTINGS.iter().find(|x| x.0 == s)?;
        let max = if s == Setting::Preset { self.presets - 1 } else { x.4 };
        (self.can(s) && (0..=max).contains(&v)).then(|| [x.3.into(), v.to_string(), "-o".into(), "env".into()])
    }
}

/// Waarde bij `key` uit de uitvoer van `-o env` (regels `NAAM=1` of `NAAM="tekst"`).
fn value<'a>(out: &'a str, key: &str) -> Option<&'a str> {
    out.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| v.trim().trim_matches('"'))
}

/// De eerste gevonden headset.
fn parse(out: &str) -> Option<Status> {
    let num = |k: &str| value(out, k).and_then(|v| v.parse::<i32>().ok());
    let count = num("DEVICE_0_CAPABILITIES_AMOUNT")?.clamp(0, 64);
    let state = value(out, "DEVICE_0_BATTERY_STATUS").unwrap_or_default();
    let known = matches!(state, "BATTERY_AVAILABLE" | "BATTERY_CHARGING");
    Some(Status {
        name: value(out, "DEVICE_0")?.to_string(),
        caps: (0..count).filter_map(|i| value(out, &format!("DEVICE_0_CAPABILITY_{i}"))).map(str::to_string).collect(),
        battery: num("DEVICE_0_BATTERY_LEVEL").filter(|b| known && (0..=100).contains(b)).map(|b| b as u8),
        charging: state == "BATTERY_CHARGING",
        sidetone: num("DEVICE_0_SIDETONE_LEVEL").filter(|v| *v >= 0),
        presets: num("DEVICE_0_EQUALIZER_PRESETS_COUNT").unwrap_or(0).clamp(0, 20),
        preset: num("DEVICE_0_ACTIVE_EQUALIZER_PRESET"),
        chatmix: num("DEVICE_0_CHATMIX"),
    })
}

fn run(args: &[String]) -> String {
    Command::new(PROGRAM)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

pub enum Cmd {
    Refresh,
    Set(Setting, i32),
}

pub enum Event {
    Status(Option<Status>),
    /// Uitkomst van een instelling: gelukt of niet.
    Done(Setting, i32, bool),
}

/// `None` als HeadsetControl niet is geïnstalleerd.
pub fn start(emit: impl Fn(Event) + Send + 'static) -> Option<Sender<Cmd>> {
    if !has_program(PROGRAM) {
        return None;
    }
    let (tx, rx) = channel::<Cmd>();
    std::thread::Builder::new()
        .name("hsctl".into())
        .stack_size(128 * 1024)
        .spawn(move || {
            let mut last = Status::default();
            while let Ok(c) = rx.recv() {
                match c {
                    Cmd::Refresh => {
                        let s = parse(&run(&["-o".into(), "env".into()]));
                        last = s.clone().unwrap_or_default();
                        emit(Event::Status(s));
                    }
                    Cmd::Set(s, v) => {
                        let ok = last.args(s, v).is_some_and(|a| value(&run(&a), "ACTION_0_STATUS") == Some("success"));
                        emit(Event::Done(s, v, ok));
                    }
                }
            }
        })
        .ok()?;
    Some(tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Opgebouwd volgens outputEnv() in cli/output/output.cpp van HeadsetControl 4.4.0.
    const OUT: &str = "HEADSETCONTROL_NAME=\"HeadsetControl\"\nACTION_COUNT=0\nDEVICE_COUNT=1\nDEVICE_0=\"SteelSeries Arctis Nova 7\"\nDEVICE_0_CAPABILITIES_AMOUNT=4\nDEVICE_0_CAPABILITY_0=\"CAP_SIDETONE\"\nDEVICE_0_CAPABILITY_1=\"CAP_BATTERY_STATUS\"\nDEVICE_0_CAPABILITY_2=\"CAP_INACTIVE_TIME\"\nDEVICE_0_CAPABILITY_3=\"CAP_EQUALIZER_PRESET\"\nDEVICE_0_BATTERY_STATUS=\"BATTERY_AVAILABLE\"\nDEVICE_0_BATTERY_LEVEL=75\nDEVICE_0_EQUALIZER_PRESETS_COUNT=4\nDEVICE_0_CHATMIX=64\n";

    #[test]
    fn reads_headset() {
        let s = parse(OUT).unwrap();
        assert_eq!((s.name.as_str(), s.battery, s.charging, s.presets), ("SteelSeries Arctis Nova 7", Some(75), false, 4));
        assert!(s.can(Setting::Sidetone) && !s.can(Setting::Lights));
        assert_eq!(parse("DEVICE_COUNT=0\n"), None);
        assert_eq!(parse(""), None);
        let off = OUT.replace("BATTERY_AVAILABLE", "BATTERY_UNAVAILABLE");
        assert_eq!(parse(&off).unwrap().battery, None);
    }

    #[test]
    fn only_supported_settings() {
        let s = parse(OUT).unwrap();
        assert_eq!(s.args(Setting::Sidetone, 64).unwrap(), ["-s", "64", "-o", "env"]);
        assert_eq!(s.args(Setting::Sidetone, 129), None);
        assert_eq!(s.args(Setting::Lights, 1), None);
        assert_eq!(s.args(Setting::Preset, 4), None);
        assert!(s.args(Setting::Preset, 3).is_some());
        assert_eq!(s.args(Setting::Sleep, -1), None);
    }
}
