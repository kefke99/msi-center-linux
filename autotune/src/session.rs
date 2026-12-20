//! Start het hulpprogramma vanuit een venster (via pkexec) en leest de voortgang.
//! Valt het venster weg, dan stopt de zoektocht en zet het hulpprogramma alles terug.

use crate::lang::{flag, t};
use crate::store::{Store, DIR};
use crate::tf;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};

/// Uit het pakket (/usr/lib) of via install-system.sh (/usr/local/lib).
pub fn helper() -> Option<&'static str> {
    ["/usr/lib/msi-center/msi-autotune", "/usr/local/lib/msi-center/msi-autotune"].into_iter().find(|p| Path::new(p).exists())
}

fn missing() -> String {
    t("het systeemdeel van Auto Tune ontbreekt", "the Auto Tune system part is missing").into()
}

#[derive(Debug, PartialEq)]
pub enum Msg {
    Progress { part: f32, left_secs: u64, phase: String },
    Live { cpu_c: f32, gpu_c: f32, cpu_w: f32, gpu_w: f32 },
    Note(String),
    Done,
    Failed(String),
}

pub fn parse(l: &str) -> Option<Msg> {
    let (kind, rest) = l.split_once(' ').unwrap_or((l, ""));
    Some(match kind {
        "P" => {
            let mut p = rest.splitn(3, ' ');
            Msg::Progress { part: p.next()?.parse::<f32>().ok()? / 1000.0, left_secs: p.next()?.parse().ok()?, phase: p.next()?.into() }
        }
        "L" => {
            let v: Vec<f32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect();
            let [cpu_c, gpu_c, cpu_w, gpu_w] = v[..] else { return None };
            Msg::Live { cpu_c, gpu_c, cpu_w, gpu_w }
        }
        "R" => Msg::Note(rest.into()),
        "KLAAR" => Msg::Done,
        "FOUT" => Msg::Failed(rest.into()),
        _ => return None,
    })
}

pub struct Session(ChildStdin);

impl Session {
    /// `on` wordt vanuit een andere thread aangeroepen en eindigt altijd met Done of Failed.
    pub fn start(memory: bool, on: impl Fn(Msg) + Send + 'static) -> Result<Self, String> {
        let mut c = Command::new("pkexec");
        c.args([helper().ok_or_else(missing)?, "tune", flag()]);
        if memory {
            c.arg("--geheugen");
        }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| tf!("starten lukt niet: {e}", "cannot start: {e}"))?;
        let stdin = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        std::thread::spawn(move || {
            let mut ended = false;
            for m in BufReader::new(out).lines().map_while(Result::ok).filter_map(|l| parse(&l)) {
                ended |= matches!(m, Msg::Done | Msg::Failed(_));
                on(m);
            }
            let code = child.wait().ok().and_then(|s| s.code());
            if !ended {
                on(Msg::Failed(match code {
                    Some(126 | 127) => t("geen toestemming gegeven", "no permission given").into(),
                    _ => t("het hulpprogramma stopte onverwacht; herstart de laptop voor de zekerheid", "the helper stopped unexpectedly; restart the laptop to be safe").into(),
                }));
            }
        });
        Ok(Session(stdin))
    }

    pub fn stop(&mut self) {
        let _ = self.0.write_all(b"stop\n");
    }
}

/// Alles terug naar fabriek.
pub fn reset() -> Result<(), String> {
    let o = Command::new("pkexec").args([helper().ok_or_else(missing)?, "reset", flag()]).output().map_err(|e| e.to_string())?;
    match o.status.code() {
        Some(0) => Ok(()),
        Some(126 | 127) => Err(t("geen toestemming gegeven", "no permission given").into()),
        _ => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
    }
}

/// Alleen een laptop met instelbare Intel-processor en een NVIDIA-kaart. Wekt de kaart niet.
pub fn supported() -> bool {
    !crate::cpu::limits().is_empty() && Path::new("/proc/driver/nvidia/version").exists()
}

#[derive(Default)]
pub struct State {
    pub installed: bool,
    pub active: bool,
    pub disabled_after_crash: bool,
    pub report: BTreeMap<String, String>,
}

impl State {
    pub fn load() -> Self {
        let installed = helper().is_some();
        if !Path::new(DIR).is_dir() {
            return State { installed, ..Default::default() };
        }
        match Store::open(DIR) {
            Ok(s) => State {
                installed,
                active: s.is_active() && s.good().is_some(),
                disabled_after_crash: s.was_disabled(),
                report: s.report().unwrap_or_default(),
            },
            Err(_) => State { installed, ..Default::default() },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leest_voortgang() {
        assert_eq!(parse("P 250 1800 Lange eindtest"), Some(Msg::Progress { part: 0.25, left_secs: 1800, phase: "Lange eindtest".into() }));
        assert_eq!(parse("L 71 66 45 60"), Some(Msg::Live { cpu_c: 71.0, gpu_c: 66.0, cpu_w: 45.0, gpu_w: 60.0 }));
        assert_eq!(parse("FOUT te warm: 98"), Some(Msg::Failed("te warm: 98".into())));
        assert_eq!(parse("KLAAR"), Some(Msg::Done));
        assert_eq!(parse("rommel"), None);
    }
}
