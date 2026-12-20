//! Opgeslagen instellingen en crashbeveiliging.
//!
//! Twee markeringen op schijf vertellen na een herstart wat er misging:
//! - `bezig`: er werd getuned. De geteste waarden zijn door de herstart al weg; de waarde waarbij het
//!   misging wordt onthouden, zodat een volgende zoektocht daar ruim onder blijft.
//! - `actief`: de opgeslagen instellingen stonden aan en de laptop is niet netjes afgesloten. Ze worden
//!   dan niet opnieuw toegepast: de laptop blijft op fabrieksinstellingen.

use crate::read;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const DIR: &str = "/var/lib/msi-autotune";

/// Grenzen waar de tool nooit overheen gaat, ook niet als een bestand is aangepast.
pub const MAX_CORE_OFFSET: i32 = 240;
pub const MAX_MEM_OFFSET: i32 = 1000;
pub const CPU_WATT: std::ops::RangeInclusive<u32> = 15..=200;
pub const GPU_CAP: std::ops::RangeInclusive<u32> = 900..=4000;

/// `None` en 0 betekenen: zoals af fabriek.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub cpu_w: Option<u32>,
    pub epp: Option<String>,
    pub core_offset: i32,
    pub mem_offset: i32,
    pub gpu_cap: Option<u32>,
}

impl Settings {
    pub fn to_text(&self) -> String {
        let mut s = format!("core_offset={}\nmem_offset={}\n", self.core_offset, self.mem_offset);
        if let Some(w) = self.cpu_w {
            s += &format!("cpu_w={w}\n");
        }
        if let Some(e) = &self.epp {
            s += &format!("epp={e}\n");
        }
        if let Some(c) = self.gpu_cap {
            s += &format!("gpu_cap={c}\n");
        }
        s
    }

    /// Geeft None als er iets in staat dat niet klopt of buiten de grenzen valt.
    pub fn parse(text: &str) -> Option<Self> {
        let m = pairs(text);
        let num = |k: &str| m.get(k).map(|v| v.parse::<i32>().ok());
        let opt = |k: &str| match num(k) {
            None => Some(None),
            Some(v) => v.and_then(|v| u32::try_from(v).ok()).map(Some),
        };
        let s = Settings {
            cpu_w: opt("cpu_w")?,
            epp: m.get("epp").cloned(),
            core_offset: num("core_offset")??,
            mem_offset: num("mem_offset")??,
            gpu_cap: opt("gpu_cap")?,
        };
        s.valid().then_some(s)
    }

    pub fn valid(&self) -> bool {
        (0..=MAX_CORE_OFFSET).contains(&self.core_offset)
            && (0..=MAX_MEM_OFFSET).contains(&self.mem_offset)
            && self.cpu_w.is_none_or(|w| CPU_WATT.contains(&w))
            && self.gpu_cap.is_none_or(|c| GPU_CAP.contains(&c))
            && self.epp.as_deref().is_none_or(|e| ["performance", "balance_performance", "balance_power", "power", "default"].contains(&e))
    }
}

pub fn pairs(text: &str) -> BTreeMap<String, String> {
    text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect()
}

pub struct Store {
    dir: PathBuf,
    boot: String,
}

/// Wat er bij het opstarten moet gebeuren.
#[derive(Debug, PartialEq)]
pub enum Boot {
    Nothing,
    Apply(Settings),
    /// De opgeslagen instellingen zijn uitgezet na een crash.
    Disabled,
}

impl Store {
    pub fn open(dir: impl AsRef<Path>) -> io::Result<Self> {
        Self::with_boot(dir, &read("/proc/sys/kernel/random/boot_id").unwrap_or_default())
    }

    pub fn with_boot(dir: impl AsRef<Path>, boot: &str) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Store { dir: dir.as_ref().into(), boot: boot.into() })
    }

    /// Schrijft zo dat het bestand ook een plotselinge crash vlak erna overleeft.
    fn write(&self, name: &str, text: &str) -> io::Result<()> {
        let tmp = self.dir.join(format!("{name}.nieuw"));
        let mut f = File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, self.dir.join(name))?;
        File::open(&self.dir)?.sync_all()
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        match fs::remove_file(self.dir.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            Ok(()) => File::open(&self.dir)?.sync_all(),
            _ => Ok(()),
        }
    }

    fn text(&self, name: &str) -> Option<String> {
        read(self.dir.join(name))
    }

    /// Bewaart de fabriekswaarden één keer, vóór de eerste wijziging.
    pub fn factory(&self, current: impl FnOnce() -> String) -> io::Result<BTreeMap<String, String>> {
        if self.text("fabriek").is_none() {
            self.write("fabriek", &current())?;
        }
        Ok(pairs(&self.text("fabriek").unwrap_or_default()))
    }

    /// Is er ooit iets ingesteld? Zo niet, dan valt er niets terug te zetten.
    pub fn used(&self) -> bool {
        self.dir.join("fabriek").exists()
    }

    pub fn good(&self) -> Option<Settings> {
        Settings::parse(&self.text("goed")?)
    }

    pub fn save_good(&self, s: &Settings) -> io::Result<()> {
        self.write("goed", &s.to_text())
    }

    /// Vlak vóór elke geteste instelling.
    pub fn mark_tuning(&self, s: &Settings) -> io::Result<()> {
        self.write("bezig", &format!("boot={}\n{}", self.boot, s.to_text()))
    }

    pub fn end_tuning(&self) -> io::Result<()> {
        self.remove("bezig")
    }

    pub fn mark_active(&self) -> io::Result<()> {
        self.write("actief", &format!("boot={}\n", self.boot))
    }

    pub fn end_active(&self) -> io::Result<()> {
        self.remove("actief")
    }

    /// Staan de opgeslagen instellingen aan sinds deze start van de laptop?
    pub fn is_active(&self) -> bool {
        self.text("actief").is_some_and(|t| pairs(&t).get("boot") == Some(&self.boot))
    }

    /// Hoogste offset die nog geprobeerd mag worden, na eerdere crashes.
    pub fn limit(&self, key: &str, max: i32) -> i32 {
        self.text("grenzen").and_then(|t| pairs(&t).get(key)?.parse().ok()).unwrap_or(max).min(max)
    }

    fn learn(&self, crashed: &Settings) -> io::Result<()> {
        let mut m = pairs(&self.text("grenzen").unwrap_or_default());
        // Was het geheugen aan de beurt, dan is dat de verdachte; anders de kern.
        let (key, value) = match crashed {
            s if s.mem_offset > 0 => ("mem_offset", s.mem_offset - 200),
            s if s.core_offset > 0 => ("core_offset", s.core_offset - 30),
            _ => return Ok(()),
        };
        let old = m.get(key).and_then(|v| v.parse().ok()).unwrap_or(i32::MAX);
        m.insert(key.into(), value.max(0).min(old).to_string());
        self.write("grenzen", &m.iter().map(|(k, v)| format!("{k}={v}\n")).collect::<String>())
    }

    /// Ruimt een onderbroken zoektocht op. Geeft de instelling terug waarbij het misging.
    pub fn recover_tuning(&self) -> io::Result<Option<Settings>> {
        let Some(t) = self.text("bezig") else { return Ok(None) };
        let s = Settings::parse(&t).unwrap_or_default();
        // Zelfde start van de laptop: alleen het programma is gestopt, de hardware crashte niet.
        if pairs(&t).get("boot") != Some(&self.boot) {
            self.learn(&s)?;
        }
        self.end_tuning()?;
        Ok(Some(s))
    }

    pub fn at_boot(&self) -> io::Result<Boot> {
        self.recover_tuning()?;
        if self.text("actief").is_some() && !self.is_active() {
            self.end_active()?;
            if self.text("goed").is_some() {
                fs::rename(self.dir.join("goed"), self.dir.join("goed.uitgezet"))?;
                File::open(&self.dir)?.sync_all()?;
                return Ok(Boot::Disabled);
            }
        }
        match self.good() {
            Some(s) => {
                self.mark_active()?;
                Ok(Boot::Apply(s))
            }
            None => Ok(Boot::Nothing),
        }
    }

    /// Alles terug naar fabriek: ook na een herstart.
    pub fn forget(&self) -> io::Result<()> {
        for f in ["goed", "goed.uitgezet", "actief", "bezig"] {
            self.remove(f)?;
        }
        Ok(())
    }

    pub fn was_disabled(&self) -> bool {
        self.dir.join("goed.uitgezet").exists()
    }

    pub fn clear_disabled(&self) -> io::Result<()> {
        self.remove("goed.uitgezet")
    }

    pub fn save_report(&self, data: &str, human: &str) -> io::Result<()> {
        self.write("rapport.conf", data)?;
        self.write("rapport.txt", human)
    }

    pub fn report(&self) -> Option<BTreeMap<String, String>> {
        self.text("rapport.conf").map(|t| pairs(&t))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Eigen lege map per test.
    pub fn temp() -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("autotune-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn some() -> Settings {
        Settings { cpu_w: Some(45), epp: Some("balance_power".into()), core_offset: 120, mem_offset: 0, gpu_cap: Some(2500) }
    }

    #[test]
    fn opslaan_en_lezen() {
        assert_eq!(Settings::parse(&some().to_text()), Some(some()));
        assert_eq!(Settings::parse(&Settings::default().to_text()), Some(Settings::default()));
    }

    #[test]
    fn onveilige_bestanden_worden_geweigerd() {
        for bad in ["", "core_offset=900\nmem_offset=0", "core_offset=-5\nmem_offset=0", "core_offset=0\nmem_offset=0\ncpu_w=999",
                    "core_offset=0\nmem_offset=0\ncpu_w=abc", "core_offset=0\nmem_offset=0\nepp=../../x", "core_offset=0\nmem_offset=9000"] {
            assert_eq!(Settings::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn netjes_afgesloten_past_opnieuw_toe() {
        let d = temp();
        let a = Store::with_boot(&d, "1").unwrap();
        a.save_good(&some()).unwrap();
        a.mark_active().unwrap();
        a.end_active().unwrap();
        let b = Store::with_boot(&d, "2").unwrap();
        assert_eq!(b.at_boot().unwrap(), Boot::Apply(some()));
        assert!(b.is_active());
    }

    #[test]
    fn crash_met_opgeslagen_instellingen_geeft_fabriek() {
        let d = temp();
        let a = Store::with_boot(&d, "1").unwrap();
        a.save_good(&some()).unwrap();
        assert_eq!(a.at_boot().unwrap(), Boot::Apply(some()));
        // Geen end_active: de laptop viel uit.
        let b = Store::with_boot(&d, "2").unwrap();
        assert_eq!(b.at_boot().unwrap(), Boot::Disabled);
        assert!(b.was_disabled() && b.good().is_none() && !b.is_active());
        assert_eq!(Store::with_boot(&d, "3").unwrap().at_boot().unwrap(), Boot::Nothing);
    }

    #[test]
    fn crash_tijdens_tunen_houdt_laatste_goede_en_leert() {
        let d = temp();
        let a = Store::with_boot(&d, "1").unwrap();
        a.save_good(&some()).unwrap();
        a.mark_tuning(&Settings { core_offset: 180, ..Default::default() }).unwrap();
        let b = Store::with_boot(&d, "2").unwrap();
        assert_eq!(b.at_boot().unwrap(), Boot::Apply(some()));
        assert_eq!(b.limit("core_offset", 240), 150);
        assert_eq!(b.limit("mem_offset", 1000), 1000);
    }

    #[test]
    fn afgebroken_programma_is_geen_crash() {
        let d = temp();
        let a = Store::with_boot(&d, "1").unwrap();
        a.mark_tuning(&Settings { core_offset: 180, ..Default::default() }).unwrap();
        assert!(a.recover_tuning().unwrap().is_some());
        assert_eq!(a.limit("core_offset", 240), 240);
    }

    #[test]
    fn fabriekswaarden_worden_nooit_overschreven() {
        let s = Store::with_boot(temp(), "1").unwrap();
        s.factory(|| "pl1=200\n".into()).unwrap();
        assert_eq!(s.factory(|| "pl1=45\n".into()).unwrap()["pl1"], "200");
    }
}
