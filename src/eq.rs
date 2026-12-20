//! Equalizer en volume via PipeWire, dat toch al draait.
//!
//! De filter-chain in ~/.config/pipewire/filter-chain.conf.d/ hoort alleen bij de Razer-uitgang
//! (`filter.smart.target`). Wijzigingen gaan live naar PipeWire én in het bestand, zodat de EQ
//! ook werkt als de app dicht is.

use crate::lang::t;
use crate::tf;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Sender};

pub const BANDS: usize = 10;
pub const MAX: i32 = 12;
pub type Gains = [i32; BANDS];

const FREQ: [f64; BANDS] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
const Q: f64 = 1.41;
// Buitenste banden zijn "shelves": die nemen ook alles eronder of erboven mee.
const LOW: (f64, f64) = (44.0, 0.7);
const HIGH: (f64, f64) = (11300.0, 0.7);

const NODE: &str = "effect_input.msi_center_eq";
const SINK: &str = "alsa_output.usb-MediaTek_Inc_Razer_Barracuda_X_Chroma_0000000000000000-00.analog-stereo";

#[derive(Clone, PartialEq, Debug)]
pub struct Preset {
    pub name: String,
    pub gains: Gains,
    /// Vaste voorversterking in dB; `None` = automatisch (nooit harder dan het origineel).
    pub preamp: Option<i32>,
}

pub fn builtins() -> Vec<Preset> {
    [
        ("Plat", [0; BANDS]),
        ("Gamen", [-5, -4, -3, -1, 0, 1, 4, 5, 2, 0]),
        ("Film", [4, 3, 2, 0, -1, 1, 2, 2, 2, 1]),
        ("Muziek", [3, 2, 1, 0, -1, 0, 1, 2, 3, 2]),
        ("Bass Boost", [9, 8, 6, 3, 0, 0, 0, 0, 0, 0]),
        ("Stem/Podcast", [-8, -6, -2, 0, 2, 4, 4, 3, 0, -2]),
    ]
    .into_iter()
    .map(|(n, gains)| Preset { name: n.into(), gains, preamp: None })
    .collect()
}

/// De vaste presets worden onder hun Nederlandse naam bewaard; dit is wat je ziet.
pub fn label(name: &str) -> &str {
    match name {
        "Plat" => t("Plat", "Flat"),
        "Gamen" => t("Gamen", "Gaming"),
        "Film" => t("Film", "Movie"),
        "Muziek" => t("Muziek", "Music"),
        "Stem/Podcast" => t("Stem/Podcast", "Voice/Podcast"),
        other => other,
    }
}

/// De eerdere EQ van de maker (razer-barracuda-eq.conf), omgerekend naar 10 banden
/// (gemiddeld 0,5 dB verschil).
pub fn mijn_eq() -> Preset {
    Preset { name: "Mijn EQ".into(), gains: [11, 8, 3, -2, 0, 0, 0, 2, 0, 0], preamp: Some(-3) }
}

impl Preset {
    /// Formaat in het instellingenbestand: `naam|auto|0,0,0,0,0,0,0,0,0,0`
    pub fn parse(s: &str) -> Option<Self> {
        let mut p = s.split('|');
        let name = p.next()?.to_string();
        let preamp = match p.next()? {
            "auto" => None,
            v => Some(v.parse::<i32>().ok()?.clamp(-24, 0)),
        };
        let g: Vec<i32> = p.next()?.split(',').filter_map(|v| v.parse().ok()).collect();
        let mut gains: Gains = g.try_into().ok()?;
        gains.iter_mut().for_each(|v| *v = (*v).clamp(-MAX, MAX));
        Some(Preset { name, gains, preamp })
    }

    pub fn to_text(&self) -> String {
        let g: Vec<String> = self.gains.iter().map(i32::to_string).collect();
        let pre = self.preamp.map_or("auto".into(), |v| v.to_string());
        format!("{}|{pre}|{}", self.name, g.join(","))
    }

    /// Voorversterking en banden zoals ze naar PipeWire gaan.
    fn values(&self, on: bool) -> (i32, Gains) {
        if !on {
            return (0, [0; BANDS]);
        }
        let boost = self.gains.iter().copied().max().unwrap_or(0).max(0);
        (self.preamp.unwrap_or(-boost), self.gains)
    }
}

// ---------- Curve voor op het scherm ----------

/// Versterking in dB bij frequentie `f` (zelfde formules als PipeWire: Audio EQ Cookbook).
fn response(gains: &Gains, f: f64) -> f64 {
    let mag = |b: [f64; 3], a: [f64; 3]| {
        let w = 2.0 * std::f64::consts::PI * f / 48000.0;
        let p = |c: [f64; 3]| {
            let re = c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos();
            let im = c[1] * w.sin() + c[2] * (2.0 * w).sin();
            re * re + im * im
        };
        10.0 * (p(b) / p(a)).log10()
    };
    let mut db = 0.0;
    for (i, g) in gains.iter().enumerate() {
        if *g == 0 {
            continue;
        }
        let (f0, q) = match i {
            0 => LOW,
            i if i == BANDS - 1 => HIGH,
            i => (FREQ[i], Q),
        };
        let a = 10f64.powf(*g as f64 / 40.0);
        let w = 2.0 * std::f64::consts::PI * f0 / 48000.0;
        let (al, c) = (w.sin() / (2.0 * q), w.cos());
        db += if i == 0 || i == BANDS - 1 {
            let d = if i == 0 { 1.0 } else { -1.0 };
            let s = 2.0 * a.sqrt() * al;
            let (p, m) = (a + 1.0, a - 1.0);
            mag(
                [a * (p - d * m * c + s), d * 2.0 * a * (m - d * p * c), a * (p - d * m * c - s)],
                [p + d * m * c + s, -d * 2.0 * (m + d * p * c), p + d * m * c - s],
            )
        } else {
            mag([1.0 + al * a, -2.0 * c, 1.0 - al * a], [1.0 + al / a, -2.0 * c, 1.0 - al / a])
        };
    }
    db
}

/// De curve als lijn voor een vlak van `w` bij `h`; `pad` is de halve dikte van een schuifknop.
pub fn path(gains: &Gains, w: f32, h: f32, pad: f32, closed: bool) -> String {
    use std::fmt::Write;
    const N: usize = 80;
    let mut s = String::with_capacity(N * 14);
    for i in 0..=N {
        let x = i as f64 / N as f64;
        // Elke band is precies één octaaf breed, met de frequentie in het midden.
        let f = 31.25 * 2f64.powf(x * BANDS as f64 - 0.5);
        let db = response(gains, f.min(23000.0)).clamp(-MAX as f64, MAX as f64) as f32;
        let y = pad + (MAX as f32 - db) / (2 * MAX) as f32 * (h - 2.0 * pad);
        let _ = write!(s, "{}{:.1} {:.1} ", if i == 0 { 'M' } else { 'L' }, x as f32 * w, y);
    }
    if closed {
        let mid = h / 2.0;
        let _ = write!(s, "L{w:.1} {mid:.1} L0 {mid:.1} Z");
    }
    s
}

// ---------- PipeWire-configuratie ----------

pub fn conf_file() -> PathBuf {
    crate::config::config_home().join("pipewire/filter-chain.conf.d/msi-center-headset-eq.conf")
}

pub fn installed() -> bool {
    conf_file().exists()
}

fn conf(p: &Preset, on: bool) -> String {
    let (pre, gains) = p.values(on);
    let mut nodes = format!(
        "                    {{ type = builtin name = preamp label = bq_highshelf control = {{ \"Freq\" = 0.0 \"Q\" = 1.0 \"Gain\" = {pre}.0 }} }}\n"
    );
    let mut links = String::new();
    let mut prev = "preamp".to_string();
    for (i, g) in gains.iter().enumerate() {
        let (label, f, q) = match i {
            0 => ("bq_lowshelf", LOW.0, LOW.1),
            i if i == BANDS - 1 => ("bq_highshelf", HIGH.0, HIGH.1),
            i => ("bq_peaking", FREQ[i], Q),
        };
        nodes += &format!(
            "                    {{ type = builtin name = b{i} label = {label} control = {{ \"Freq\" = {f:.1} \"Q\" = {q} \"Gain\" = {g}.0 }} }}\n"
        );
        links += &format!("                    {{ output = \"{prev}:Out\" input = \"b{i}:In\" }}\n");
        prev = format!("b{i}");
    }
    let head = t(
        "# Equalizer van MSI Center voor de Razer Barracuda X Chroma.\n# De app schrijft dit bestand zelf; pas de EQ aan op de Audio-tab.",
        "# MSI Center equalizer for the Razer Barracuda X Chroma.\n# The app writes this file itself; change the EQ on the Audio tab.",
    );
    let title = t("Koptelefoon-EQ (MSI Center)", "Headset EQ (MSI Center)");
    format!(
        r#"{head}
context.modules = [
    {{ name = libpipewire-module-filter-chain
        args = {{
            node.description = "{title}"
            media.name       = "{title}"
            filter.graph = {{
                nodes = [
{nodes}                ]
                links = [
{links}                ]
            }}
            audio.channels = 2
            audio.position = [ FL FR ]
            capture.props = {{
                node.name           = "{NODE}"
                media.class         = Audio/Sink
                filter.smart        = true
                filter.smart.name   = "msi-center-headset-eq"
                filter.smart.target = {{ node.name = "{SINK}" }}
            }}
            playback.props = {{
                node.name    = "effect_output.msi_center_eq"
                node.passive = true
            }}
        }}
    }}
]
"#
    )
}

pub fn write_conf(p: &Preset, on: bool) -> Result<(), String> {
    let f = conf_file();
    if let Some(d) = f.parent() {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    crate::config::write_atomic(&f, &conf(p, on)).map_err(|e| tf!("EQ opslaan mislukt: {e}", "Could not save the EQ: {e}"))
}

// ---------- Aan- en uitzetten ----------

const SERVICE: &str = "filter-chain.service";

/// Aanwezig als wij de PipeWire-service hebben aangezet; dan mag hij bij verwijderen ook weer uit.
fn marker() -> PathBuf {
    crate::config::config_home().join("msi-center/backup/filter-chain-aangezet")
}

fn systemctl(args: &[&str]) -> bool {
    Command::new("systemctl").arg("--user").args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Zet de standaardservice van PipeWire aan die de equalizer laadt (zelfde stappen als install.sh).
pub fn activate() -> bool {
    if !systemctl(&["is-enabled", "--quiet", SERVICE]) {
        if !systemctl(&["enable", "--quiet", SERVICE]) {
            return false;
        }
        if let Some(d) = marker().parent() {
            let _ = fs::create_dir_all(d);
        }
        let _ = fs::write(marker(), "");
    }
    systemctl(&["restart", SERVICE])
}

/// Haalt de equalizer weer weg.
pub fn remove() -> std::io::Result<()> {
    if !installed() {
        return Ok(());
    }
    fs::remove_file(conf_file())?;
    if marker().exists() {
        systemctl(&["disable", "--now", "--quiet", SERVICE]);
        let _ = fs::remove_file(marker());
    } else {
        systemctl(&["restart", SERVICE]);
    }
    Ok(())
}

// ---------- Praten met PipeWire ----------

#[derive(Clone, Default, PartialEq, Debug)]
pub struct AudioState {
    /// PipeWire-nummer van de Razer-uitgang, als die er is.
    sink: Option<u32>,
    pub present: bool,
    pub default: bool,
    pub volume: i32,
    /// Het EQ-filter draait.
    pub eq_running: bool,
}

/// Leest de uitvoer van `wpctl status -n`.
fn parse_status(s: &str) -> AudioState {
    let mut st = AudioState::default();
    for l in s.lines() {
        if l.contains(NODE) {
            st.eq_running = true;
        }
        let Some((left, right)) = l.split_once(SINK) else { continue };
        let Some(v) = right.split_once("[vol: ").and_then(|(_, v)| v.split([' ', ']']).next()) else {
            continue;
        };
        let id = left.trim_end().trim_end_matches('.').rsplit([' ', '*']).next();
        st.sink = id.and_then(|i| i.parse().ok());
        st.present = st.sink.is_some();
        st.default = left.contains('*');
        st.volume = (v.parse::<f32>().unwrap_or(0.0) * 100.0).round() as i32;
    }
    st
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(program)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

pub enum Cmd {
    Refresh,
    Live(Preset, bool),
    MakeDefault,
    Volume(i32),
}

/// Start de thread die PipeWire-opdrachten na elkaar uitvoert, zodat het venster nooit wacht.
pub fn start(emit: impl Fn(AudioState) + Send + 'static) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    let _ = std::thread::Builder::new().name("audio".into()).stack_size(128 * 1024).spawn(move || {
        while let Ok(first) = rx.recv() {
            // Tijdens slepen telt alleen de laatste stand.
            let (mut live, mut default, mut volume, mut refresh) = (None, false, None, false);
            for c in std::iter::once(first).chain(rx.try_iter()) {
                match c {
                    Cmd::Live(p, on) => live = Some((p, on)),
                    Cmd::MakeDefault => default = true,
                    Cmd::Volume(v) => volume = Some(v.clamp(0, 100)),
                    Cmd::Refresh => refresh = true,
                }
            }
            if let Some((p, on)) = live {
                let (pre, gains) = p.values(on);
                let mut props = format!("{{ params = [ \"preamp:Gain\" {pre}.0");
                for (i, g) in gains.iter().enumerate() {
                    props += &format!(" \"b{i}:Gain\" {g}.0");
                }
                props += " ] }";
                run("pw-cli", &["set-param", NODE, "Props", &props]);
            }
            if default || volume.is_some() || refresh {
                let read = || parse_status(&run("wpctl", &["status", "-n"]).unwrap_or_default());
                let mut st = read();
                if let Some(id) = st.sink.map(|i| i.to_string()) {
                    if default {
                        run("wpctl", &["set-default", &id]);
                    }
                    if let Some(v) = volume {
                        run("wpctl", &["set-volume", &id, &format!("{:.2}", v as f32 / 100.0)]);
                    }
                    if default || volume.is_some() {
                        st = read();
                    }
                }
                emit(st);
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wpctl_status() {
        let s = " ├─ Sinks:\n │  *   59. alsa_output.usb-MediaTek_Inc_Razer_Barracuda_X_Chroma_0000000000000000-00.analog-stereo [vol: 0.55 MUTED]\n │     131. alsa_output.x [vol: 0.40]\n ├─ Filters:\n │      37. effect_input.msi_center_eq      [Audio/Sink]\n";
        let want = AudioState { sink: Some(59), present: true, default: true, volume: 55, eq_running: true };
        assert_eq!(parse_status(s), want);
        let s = s.replace("  *  ", "     ");
        assert_eq!(parse_status(&s), AudioState { default: false, ..want });
        // Regel zonder volume (de standaardkeuze onderaan) telt niet als uitgang.
        assert_eq!(parse_status(&format!("  0. Audio/Sink    {SINK}\n")), AudioState::default());
    }

    #[test]
    fn preset_text() {
        let p = mijn_eq();
        assert_eq!(Preset::parse(&p.to_text()), Some(p));
        assert_eq!(Preset::parse("x|auto|1,2,3"), None);
        assert_eq!(Preset::parse("x|auto|99,0,0,0,0,0,0,0,0,-99").unwrap().gains[0], MAX);
    }

    #[test]
    fn preamp_prevents_clipping() {
        for p in builtins() {
            let (pre, g) = p.values(true);
            assert!(pre <= 0 && g.iter().all(|v| v + pre <= 0), "{}", p.name);
        }
        assert_eq!(mijn_eq().values(false), (0, [0; BANDS]));
        assert_eq!(mijn_eq().values(true).0, -3);
    }

    /// Vergelijkt met de oorspronkelijke EQ: lowshelf 110 Hz +11, 250 Hz -1,5 en 4500 Hz +2,5.
    #[test]
    fn mijn_eq_sounds_like_the_old_one() {
        let g = mijn_eq().gains;
        assert!((response(&g, 20.0) - 11.0).abs() < 1.0, "{}", response(&g, 20.0));
        assert!(response(&g, 1000.0).abs() < 0.8);
        assert!((response(&g, 4500.0) - 2.5).abs() < 1.0);
        let mut flat = [0; BANDS];
        assert_eq!(response(&flat, 1000.0), 0.0);
        flat[BANDS - 1] = 6;
        assert!((response(&flat, 22000.0) - 6.0).abs() < 0.7);
        assert!(response(&flat, 1000.0).abs() < 0.1);
    }
}
