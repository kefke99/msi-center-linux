//! De zoektocht zelf. Kent de hardware alleen via `Machine`, zodat alle foutgevallen te testen zijn.

use crate::lang::t;
use crate::tf;
use crate::store::{Settings, Store, MAX_CORE_OFFSET, MAX_MEM_OFFSET};
use std::fmt::Write;

/// Onderdelen van de zoektocht, in beide talen.
mod phase {
    pub type Name = (&'static str, &'static str);
    pub const STOCK: Name = ("Fabrieksprestaties meten", "Measuring factory performance");
    pub const CPU: Name = ("Beste CPU-vermogen zoeken", "Finding the best CPU power");
    pub const EPP: Name = ("Energiestand van de CPU vergelijken", "Comparing CPU energy modes");
    pub const CORE: Name = ("Videokaart: grens van de kern zoeken", "Graphics card: finding the core limit");
    pub const CAP: Name = ("Videokaart: zuinigste klok zoeken", "Graphics card: finding the most efficient clock");
    pub const MEM: Name = ("Videokaart: geheugen proberen", "Graphics card: trying the memory");
    pub const FINAL: Name = ("Lange eindtest", "Long final test");
    pub const COMPARE: Name = ("Oud en nieuw vergelijken", "Comparing old and new");
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Load {
    Cpu,
    /// Alle rekenmethodes van stress-ng door elkaar, voor de eindtest.
    CpuAll,
    Gpu,
    GpuMem,
    Both,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measure {
    pub cpu_score: f64,
    pub gpu_calc: f64,
    pub gpu_mem: f64,
    pub cpu_w: f64,
    pub gpu_w: f64,
    pub cpu_c: f64,
    pub gpu_c: f64,
    pub cpu_mhz: f64,
    pub gpu_mhz: f64,
}

impl Measure {
    /// Rekenen en geheugen tellen even zwaar.
    pub fn gpu_score(&self) -> f64 {
        (self.gpu_calc * self.gpu_mem).sqrt()
    }

    fn mean(&self, o: &Measure) -> Measure {
        let m = |a: f64, b: f64| (a + b) / 2.0;
        Measure {
            cpu_score: m(self.cpu_score, o.cpu_score),
            gpu_calc: m(self.gpu_calc, o.gpu_calc),
            gpu_mem: m(self.gpu_mem, o.gpu_mem),
            cpu_w: m(self.cpu_w, o.cpu_w),
            gpu_w: m(self.gpu_w, o.gpu_w),
            cpu_c: m(self.cpu_c, o.cpu_c),
            gpu_c: m(self.gpu_c, o.gpu_c),
            cpu_mhz: m(self.cpu_mhz, o.cpu_mhz),
            gpu_mhz: m(self.gpu_mhz, o.gpu_mhz),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// Verkeerd antwoord van CPU of GPU.
    Wrong(String),
    /// Foutmelding, reset of vastloper van de driver.
    Driver(String),
    Hot(String),
    Power,
    Stopped,
    Setup(String),
}

impl Fail {
    fn unstable(&self) -> bool {
        matches!(self, Fail::Wrong(_) | Fail::Driver(_))
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Fail::Wrong(s) => write!(f, "{}: {s}", t("rekenfout", "calculation error")),
            Fail::Driver(s) => write!(f, "{}: {s}", t("probleem met de videokaart", "graphics card problem")),
            Fail::Hot(s) => write!(f, "{}: {s}", t("te warm", "too hot")),
            Fail::Power => write!(f, "{}", t("de lader is losgekoppeld", "the charger was unplugged")),
            Fail::Stopped => write!(f, "{}", t("gestopt op jouw verzoek", "stopped at your request")),
            Fail::Setup(s) => write!(f, "{s}"),
        }
    }
}

pub trait Machine {
    /// Zet alle instellingen en controleert of ze staan. `Settings::default()` is fabriek.
    fn apply(&mut self, s: &Settings) -> Result<(), String>;
    /// Belast de laptop en bewaakt alles. Stopt zelf bij een fout.
    fn test(&mut self, load: Load, secs: u64, tick: &mut dyn FnMut(u64, &Measure)) -> Result<Measure, Fail>;
    fn epp_choices(&self) -> Vec<String>;
}

pub enum Event<'a> {
    /// Promille klaar, resterende seconden, wat er gebeurt.
    Progress(u32, u64, &'a str),
    Live(&'a Measure),
    Note(String),
}

#[derive(Clone, Copy)]
pub struct Times {
    pub measure: u64,
    pub search: u64,
    pub low: u64,
    pub final_cpu: u64,
    pub final_gpu: u64,
    pub final_both: u64,
}

#[derive(Clone, Copy)]
pub struct Options {
    /// Ook het geheugen van de videokaart proberen.
    pub memory: bool,
    /// Proefrit: niets opslaan, aan het eind terug naar hoe het was.
    pub trial: bool,
    pub times: Times,
}

impl Options {
    pub fn full(memory: bool) -> Self {
        Options { memory, trial: false, times: Times { measure: 60, search: 20, low: 8, final_cpu: 600, final_gpu: 600, final_both: 900 } }
    }

    pub fn trial(memory: bool) -> Self {
        Options { memory, trial: true, times: Times { measure: 20, search: 10, low: 5, final_cpu: 20, final_gpu: 30, final_both: 40 } }
    }
}

const CORE_STEP: i32 = 30;
const CORE_MARGIN: i32 = 45;
const MEM_STEP: i32 = 200;
/// De CPU mag onder volle last hoogstens zoveel inleveren.
const CPU_KEEP: f64 = 0.92;
/// Een stap omlaag moet per procent minder watt minder dan dit deel aan prestatie kosten.
const CPU_KNEE: f64 = 0.6;
/// De videokaart mag (op meetruis na) niets inleveren.
const GPU_KEEP: f64 = 0.995;
const LOW_CLOCK: u32 = 1500;
const MAX_RETRIES: u32 = 2;

pub struct Report {
    pub settings: Settings,
    pub cpu: (Measure, Measure),
    pub gpu: (Measure, Measure),
    pub final_secs: u64,
    pub trial: bool,
}

struct Run<'a> {
    m: &'a mut dyn Machine,
    store: &'a Store,
    out: &'a mut dyn FnMut(Event),
    opt: Options,
    phases: Vec<(phase::Name, u64)>,
    phase: usize,
    used: u64,
}

impl Run<'_> {
    fn note(&mut self, s: String) {
        (self.out)(Event::Note(s));
    }

    fn next(&mut self, name: phase::Name) {
        self.phase = self.phases.iter().position(|p| p.0 == name).expect("onbekende fase");
        self.used = 0;
        self.note(format!("== {}", t(name.0, name.1)));
    }

    fn test(&mut self, s: &Settings, load: Load, secs: u64) -> Result<Measure, Fail> {
        // Eerst de markering op schijf, dan pas de instelling.
        self.store.mark_tuning(s).map_err(|e| Fail::Setup(tf!("kan de crashbeveiliging niet schrijven: {e}", "cannot write the crash protection: {e}")))?;
        self.m.apply(s).map_err(Fail::Setup)?;
        let total: u64 = self.phases.iter().map(|p| p.1).sum();
        let before: u64 = self.phases[..self.phase].iter().map(|p| p.1).sum();
        let (name, planned) = self.phases[self.phase];
        let (used, out) = (self.used, &mut self.out);
        let r = self.m.test(load, secs, &mut |at, live| {
            let done = before + (used + at).min(planned);
            out(Event::Progress((done * 1000 / total) as u32, total - done, t(name.0, name.1)));
            out(Event::Live(live));
        });
        self.used += secs;
        r
    }

    /// Na een fout: terug naar fabriek en kijken of de videokaart weer gezond is.
    fn recover(&mut self) -> Result<(), Fail> {
        let secs = self.opt.times.low;
        match self.test(&Settings::default(), Load::Gpu, secs) {
            Err(f) if f.unstable() => Err(Fail::Driver(t("herstelt niet vanzelf; herstart de laptop", "does not recover; restart the laptop").into())),
            r => r.map(|_| ()),
        }
    }

    fn cpu(&mut self, stock: &Measure) -> Result<Settings, Fail> {
        let secs = self.opt.times.search;
        self.next(phase::CPU);
        let mut best = Settings::default();
        let mut prev = *stock;
        // Stappen van ongeveer 10%: 5 W bij een zuinige CPU, meer bij een zware.
        let step = ((stock.cpu_w / 50.0).round() as u32).max(1) * 5;
        let mut w = (stock.cpu_w / 5.0).floor() as u32 * 5;
        if w as f64 > stock.cpu_w - 2.0 {
            w = w.saturating_sub(5);
        }
        while w >= 25 {
            let s = Settings { cpu_w: Some(w), ..Default::default() };
            let r = self.test(&s, Load::Cpu, secs)?;
            let lost = 1.0 - r.cpu_score / prev.cpu_score;
            let saved = 1.0 - r.cpu_w / prev.cpu_w;
            self.note(tf!("CPU {w} W: {:.1}% snelheid, {:.0} °C", "CPU {w} W: {:.1}% speed, {:.0} °C", r.cpu_score / stock.cpu_score * 100.0, r.cpu_c));
            if r.cpu_score < stock.cpu_score * CPU_KEEP || lost > saved * CPU_KNEE {
                break;
            }
            (best, prev) = (s, r);
            w -= step;
        }

        self.next(phase::EPP);
        for e in self.m.epp_choices() {
            let s = Settings { epp: Some(e.clone()), ..best.clone() };
            let r = self.test(&s, Load::Cpu, secs)?;
            self.note(tf!("Energiestand {e}: {:.1}% snelheid, {:.0} W", "Energy mode {e}: {:.1}% speed, {:.0} W", r.cpu_score / stock.cpu_score * 100.0, r.cpu_w));
            // Alleen wisselen als het duidelijk zuiniger is zonder snelheid te kosten.
            if r.cpu_score >= prev.cpu_score * 0.99 && r.cpu_score / r.cpu_w > prev.cpu_score / prev.cpu_w * 1.03 {
                (best, prev) = (s, r);
            }
        }
        Ok(best)
    }

    /// Hoogste offset die foutloos werkte, min de veiligheidsmarge.
    fn core_offset(&mut self) -> Result<i32, Fail> {
        self.next(phase::CORE);
        let (secs, low) = (self.opt.times.search, self.opt.times.low);
        let max = self.store.limit("core_offset", MAX_CORE_OFFSET);
        let (mut good, mut off) = (0, CORE_STEP);
        while off <= max {
            let s = Settings { core_offset: off, ..Default::default() };
            let slow = Settings { gpu_cap: Some(LOW_CLOCK), ..s.clone() };
            // Ook op lage klok: daar is de spanning laag en valt een offset soms eerder om.
            match self.test(&s, Load::Gpu, secs).and_then(|r| self.test(&slow, Load::Gpu, low).map(|_| r)) {
                Ok(r) => self.note(tf!("Kern +{off} MHz: goed, {:.0} MHz bij {:.0} W", "Core +{off} MHz: good, {:.0} MHz at {:.0} W", r.gpu_mhz, r.gpu_w)),
                Err(f) if f.unstable() => {
                    self.note(tf!("Kern +{off} MHz: {f}", "Core +{off} MHz: {f}"));
                    self.recover()?;
                    break;
                }
                Err(Fail::Hot(h)) => {
                    self.note(tf!("Kern +{off} MHz: te warm ({h})", "Core +{off} MHz: too hot ({h})"));
                    break;
                }
                Err(f) => return Err(f),
            }
            good = off;
            off += CORE_STEP;
        }
        let safe = (good - CORE_MARGIN).max(0);
        self.note(tf!("Grens bij +{good} MHz, met marge wordt het +{safe} MHz", "Limit at +{good} MHz, with margin it becomes +{safe} MHz"));
        Ok(safe)
    }

    /// Zuinigste maximale klok die minstens zo snel is als af fabriek.
    fn gpu_cap(&mut self, offset: i32, stock: &Measure) -> Result<Option<u32>, Fail> {
        self.next(phase::CAP);
        if offset == 0 {
            return Ok(None);
        }
        let top = ((stock.gpu_mhz as u32 + offset as u32) / 15) * 15;
        let mut best = None;
        let mut best_eff = 0.0;
        for cap in (0..6).map(|i| top - i * 45) {
            let s = Settings { core_offset: offset, gpu_cap: Some(cap), ..Default::default() };
            let r = self.test(&s, Load::Gpu, self.opt.times.search)?;
            let speed = r.gpu_score() / stock.gpu_score();
            self.note(tf!("Klok {cap} MHz: {:.1}% snelheid, {:.0} W", "Clock {cap} MHz: {:.1}% speed, {:.0} W", speed * 100.0, r.gpu_w));
            if speed < GPU_KEEP {
                break;
            }
            if r.gpu_score() / r.gpu_w > best_eff {
                best_eff = r.gpu_score() / r.gpu_w;
                best = Some(cap);
            }
        }
        Ok(best)
    }

    fn mem_offset(&mut self, base: &Settings) -> Result<i32, Fail> {
        self.next(phase::MEM);
        let secs = self.opt.times.search;
        let max = self.store.limit("mem_offset", MAX_MEM_OFFSET);
        let mut last = self.test(base, Load::GpuMem, secs)?.gpu_mem;
        let (mut good, mut off) = (0, MEM_STEP);
        while off <= max {
            let s = Settings { mem_offset: off, ..base.clone() };
            match self.test(&s, Load::GpuMem, secs) {
                // Dit geheugen herstelt kleine fouten zelf, en wordt daar trager van.
                Ok(r) if r.gpu_mem > last * 1.005 => {
                    self.note(tf!("Geheugen +{off} MHz: goed, {:.0} GB/s", "Memory +{off} MHz: good, {:.0} GB/s", r.gpu_mem));
                    last = r.gpu_mem;
                }
                Ok(r) => {
                    self.note(tf!("Geheugen +{off} MHz: niet sneller ({:.0} GB/s)", "Memory +{off} MHz: not faster ({:.0} GB/s)", r.gpu_mem));
                    break;
                }
                Err(f) if f.unstable() => {
                    self.note(tf!("Geheugen +{off} MHz: {f}", "Memory +{off} MHz: {f}"));
                    self.recover()?;
                    break;
                }
                Err(f) => return Err(f),
            }
            good = off;
            off += MEM_STEP;
        }
        Ok((good - MEM_STEP).max(0))
    }

    fn final_test(&mut self, s: &mut Settings) -> Result<(), Fail> {
        let times = self.opt.times;
        for attempt in 0.. {
            self.next(phase::FINAL);
            let mut result = Ok(());
            for (load, secs, what) in [
                (Load::Both, times.final_both, t("CPU en videokaart samen", "CPU and graphics card together")),
                (Load::Gpu, times.final_gpu, t("videokaart", "graphics card")),
                (Load::CpuAll, times.final_cpu, "CPU"),
            ] {
                match self.test(s, load, secs) {
                    Ok(r) => self.note(tf!("Eindtest {what}: goed ({:.0} °C CPU, {:.0} °C GPU)", "Final test {what}: good ({:.0} °C CPU, {:.0} °C GPU)", r.cpu_c, r.gpu_c)),
                    Err(f) => {
                        self.note(tf!("Eindtest {what}: {f}", "Final test {what}: {f}"));
                        result = Err((f, load));
                        break;
                    }
                }
            }
            match result {
                Ok(()) => return Ok(()),
                Err((f, _)) if attempt >= MAX_RETRIES => return Err(f),
                Err((f, load)) if f.unstable() && load != Load::CpuAll && (s.core_offset > 0 || s.mem_offset > 0) => {
                    self.recover()?;
                    s.mem_offset = 0;
                    s.core_offset = (s.core_offset - CORE_MARGIN).max(0);
                    self.note(tf!("Voorzichtiger: kern +{} MHz, geheugen +0", "More careful: core +{} MHz, memory +0", s.core_offset));
                }
                Err((Fail::Hot(_), _)) if s.cpu_w.is_some_and(|w| w >= 30) => {
                    s.cpu_w = s.cpu_w.map(|w| w - 5);
                    self.note(tf!("Koeler: CPU naar {} W", "Cooler: CPU to {} W", s.cpu_w.unwrap_or(0)));
                }
                Err((f, _)) => return Err(f),
            }
        }
        unreachable!()
    }

    /// Meet oud, nieuw, nieuw, oud. Zo telt het opwarmen of afkoelen van de laptop voor beide even zwaar.
    fn compare(&mut self, s: &Settings, load: Load) -> Result<(Measure, Measure), Fail> {
        let (secs, stock) = (self.opt.times.measure, Settings::default());
        let a = self.test(&stock, load, secs)?;
        let b = self.test(s, load, secs)?.mean(&self.test(s, load, secs)?);
        Ok((a.mean(&self.test(&stock, load, secs)?), b))
    }

    fn all(&mut self) -> Result<Report, Fail> {
        let times = self.opt.times;
        let stock = Settings::default();
        self.next(phase::STOCK);
        let at_factory = |f: Fail| if f.unstable() { Fail::Setup(tf!("er gaat al iets mis op fabrieksinstellingen ({f})", "something already goes wrong at factory settings ({f})")) } else { f };
        let cpu0 = self.test(&stock, Load::Cpu, times.measure).map_err(at_factory)?;
        let gpu0 = self.test(&stock, Load::Gpu, times.measure).map_err(at_factory)?;
        self.note(tf!("Fabriek: CPU {:.0} W en {:.0} °C, videokaart {:.0} W en {:.0} °C", "Factory: CPU {:.0} W and {:.0} °C, graphics card {:.0} W and {:.0} °C", cpu0.cpu_w, cpu0.cpu_c, gpu0.gpu_w, gpu0.gpu_c));

        let mut s = self.cpu(&cpu0)?;
        s.core_offset = self.core_offset()?;
        s.gpu_cap = self.gpu_cap(s.core_offset, &gpu0)?;
        if self.opt.memory {
            s.mem_offset = self.mem_offset(&s)?;
        }
        self.final_test(&mut s)?;

        // Pas na de eindtest meten: die kan de instellingen nog voorzichtiger hebben gemaakt.
        self.next(phase::COMPARE);
        let cpu = self.compare(&s, Load::Cpu)?;
        let gpu = self.compare(&s, Load::Gpu)?;
        Ok(Report {
            settings: s,
            cpu,
            gpu,
            final_secs: times.final_both + times.final_gpu + times.final_cpu,
            trial: self.opt.trial,
        })
    }
}

/// Zoekt, test en bewaart. Bij elke andere afloop staat de laptop weer zoals ervoor.
pub fn tune(m: &mut dyn Machine, store: &Store, opt: Options, out: &mut dyn FnMut(Event)) -> Result<Report, Fail> {
    let times = opt.times;
    let io = |e: std::io::Error| Fail::Setup(tf!("opslaan lukt niet: {e}", "saving failed: {e}"));
    let previous = store.good().filter(|_| store.is_active());
    // Crasht het vanaf hier, dan ligt dat aan het tunen en niet aan de opgeslagen instellingen.
    store.mark_tuning(&Settings::default()).map_err(io)?;
    store.end_active().map_err(io)?;

    let mut phases = vec![
        (phase::STOCK, 2 * times.measure),
        (phase::CPU, 4 * times.search),
        (phase::EPP, m.epp_choices().len() as u64 * times.search),
        (phase::CORE, 8 * (times.search + times.low)),
        (phase::CAP, 6 * times.search),
    ];
    if opt.memory {
        phases.push((phase::MEM, 6 * times.search));
    }
    phases.push((phase::FINAL, times.final_both + times.final_gpu + times.final_cpu));
    phases.push((phase::COMPARE, 8 * times.measure));

    let mut run = Run { m: &mut *m, store, out: &mut *out, opt, phases, phase: 0, used: 0 };
    // Ook bij een fout in dit programma zelf moet er worden teruggezet.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run.all()))
        .unwrap_or_else(|_| Err(Fail::Setup(t("interne fout in Auto Tune", "internal error in Auto Tune").into())));

    let saved = match &result {
        Ok(r) if !opt.trial => store.save_good(&r.settings).map_err(io).map(|_| Some(r.settings.clone())),
        _ => Ok(None),
    };
    let keep = saved.as_ref().ok().cloned().flatten();
    let target = keep.or(previous);
    if let Err(e) = m.apply(&target.clone().unwrap_or_default()) {
        let _ = m.apply(&Settings::default());
        out(Event::Note(tf!("LET OP: terugzetten gaf een fout ({e}). Herstart de laptop.", "WARNING: restoring gave an error ({e}). Restart the laptop.")));
        return Err(Fail::Setup(tf!("terugzetten lukt niet ({e}); herstart de laptop", "restoring failed ({e}); restart the laptop")));
    }
    if target.is_some() {
        store.mark_active().map_err(io)?;
    }
    store.end_tuning().map_err(io)?;
    saved?;
    if let (Ok(r), false) = (&result, opt.trial) {
        store.clear_disabled().map_err(io)?;
        store.save_report(&r.data(), &r.text()).map_err(io)?;
    }
    result
}

impl Report {
    fn rows(&self) -> [(&'static str, &'static str, f64, f64); 8] {
        let ((c0, c1), (g0, g1)) = (&self.cpu, &self.gpu);
        [
            ("cpu_score", t("CPU-score (fabriek = 100)", "CPU score (factory = 100)"), 100.0, 100.0 * c1.cpu_score / c0.cpu_score),
            ("cpu_w", t("CPU-verbruik (W)", "CPU power (W)"), c0.cpu_w, c1.cpu_w),
            ("cpu_c", t("CPU-temperatuur (°C)", "CPU temperature (°C)"), c0.cpu_c, c1.cpu_c),
            ("cpu_mhz", t("CPU-klok, gemiddeld (MHz)", "CPU clock, average (MHz)"), c0.cpu_mhz, c1.cpu_mhz),
            ("gpu_score", t("GPU-score (fabriek = 100)", "GPU score (factory = 100)"), 100.0, 100.0 * g1.gpu_score() / g0.gpu_score()),
            ("gpu_w", t("GPU-verbruik (W)", "GPU power (W)"), g0.gpu_w, g1.gpu_w),
            ("gpu_c", t("GPU-temperatuur (°C)", "GPU temperature (°C)"), g0.gpu_c, g1.gpu_c),
            ("gpu_mhz", t("GPU-klok (MHz)", "GPU clock (MHz)"), g0.gpu_mhz, g1.gpu_mhz),
        ]
    }

    /// Voor het venster: `naam=voor;na`.
    pub fn data(&self) -> String {
        self.rows().iter().fold(String::new(), |s, (k, _, a, b)| s + &format!("{k}={a:.0};{b:.0}\n"))
    }

    pub fn text(&self) -> String {
        let mut s = format!("{}{}\n\n{:<28}{:>10}{:>10}{:>10}\n", t("AUTO TUNE RAPPORT", "AUTO TUNE REPORT"), if self.trial { t(" (proefrit)", " (trial run)") } else { "" },
            t("Onder volle last", "Under full load"), t("voor", "before"), t("na", "after"), t("verschil", "change"));
        for (_, name, a, b) in self.rows() {
            let _ = writeln!(s, "{name:<28}{a:>10.0}{b:>10.0}{:>+9.0}%", (b / a - 1.0) * 100.0);
        }
        let x = &self.settings;
        let factory = || t("fabriek", "factory").to_string();
        let _ = writeln!(s, "\n{}", t("Gekozen instellingen", "Chosen settings"));
        for (name, value) in [
            (t("CPU-vermogen", "CPU power"), x.cpu_w.map_or_else(factory, |w| tf!("hoogstens {w} W", "at most {w} W"))),
            (t("Energiestand", "Energy mode"), x.epp.clone().unwrap_or_else(factory)),
            (t("Videokaart, kern", "Graphics card, core"), format!("+{} MHz", x.core_offset)),
            (t("Videokaart, klok", "Graphics card, clock"), x.gpu_cap.map_or_else(factory, |c| tf!("hoogstens {c} MHz", "at most {c} MHz"))),
            (t("Videokaart, geheugen", "Graphics card, memory"), format!("+{} MHz", x.mem_offset)),
        ] {
            let _ = writeln!(s, "  {name:<24}{value}");
        }
        let _ = writeln!(s, "\n{}: {}", t("Eindtest zonder fouten", "Final test without errors"), if self.final_secs < 120 { tf!("{} seconden", "{} seconds", self.final_secs) } else { tf!("{} minuten", "{} minutes", self.final_secs / 60) });
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{tests::temp, Boot};

    /// Nagebootste laptop met een instelbare grens en storingen.
    struct Fake {
        now: Settings,
        core_limit: i32,
        /// In de lange test valt hij eerder om.
        long_limit: i32,
        mem_limit: i32,
        fail_at: Option<(usize, Fail)>,
        tests: usize,
        applied: Vec<Settings>,
        broken: bool,
    }

    impl Fake {
        fn new() -> Self {
            Fake { now: Settings::default(), core_limit: 170, long_limit: 170, mem_limit: 700, fail_at: None, tests: 0, applied: vec![], broken: false }
        }
    }

    impl Machine for Fake {
        fn apply(&mut self, s: &Settings) -> Result<(), String> {
            assert!(s.valid(), "ongeldige instelling: {s:?}");
            self.now = s.clone();
            self.applied.push(s.clone());
            Ok(())
        }
        fn epp_choices(&self) -> Vec<String> {
            vec!["balance_power".into()]
        }
        fn test(&mut self, load: Load, secs: u64, tick: &mut dyn FnMut(u64, &Measure)) -> Result<Measure, Fail> {
            self.tests += 1;
            if let Some((n, f)) = &self.fail_at {
                if *n == self.tests {
                    return Err(f.clone());
                }
            }
            let s = &self.now;
            let gpu = matches!(load, Load::Gpu | Load::Both | Load::GpuMem);
            let limit = if secs >= 500 { self.long_limit } else { self.core_limit };
            if gpu && s.core_offset > limit {
                return Err(Fail::Wrong("1 fout".into()));
            }
            if gpu && s.mem_offset > self.mem_limit {
                return Err(Fail::Driver("Xid".into()));
            }
            if self.broken && s.core_offset == 0 && self.applied.iter().any(|a| a.core_offset > limit) {
                return Err(Fail::Driver("Xid 79".into()));
            }
            // Vermogen loopt ongeveer met de derde macht van de klok.
            let watt = (s.cpu_w.unwrap_or(200) as f64).min(55.0);
            let cpu = 100.0 * (watt / 55.0).powf(0.4);
            let mhz = (2595.0 + s.core_offset as f64).min(s.gpu_cap.unwrap_or(3105) as f64);
            let m = Measure {
                cpu_score: cpu, cpu_w: watt, cpu_c: 40.0 + watt * 0.65 + self.tests as f64, cpu_mhz: 35.5 * cpu,
                gpu_calc: mhz / 50.0, gpu_mem: 250.0 + s.mem_offset as f64 / 32.0, gpu_mhz: mhz,
                gpu_w: 70.0 * ((mhz - s.core_offset as f64) / 2595.0).powi(3) * mhz / 2595.0, gpu_c: 70.0,
            };
            for t in 0..=secs {
                tick(t, &m);
            }
            Ok(m)
        }
    }

    fn go(f: &mut Fake, store: &Store, opt: Options) -> (Result<Report, Fail>, Vec<u32>) {
        let mut p = vec![];
        let r = tune(f, store, opt, &mut |e| if let Event::Progress(x, _, _) = e { p.push(x) });
        (r, p)
    }

    #[test]
    fn vindt_grens_met_marge_en_bewaart() {
        let (store, mut f) = (Store::with_boot(temp(), "1").unwrap(), Fake::new());
        let (r, p) = go(&mut f, &store, Options::full(true));
        let r = r.ok().unwrap();
        // Grens 170: +150 is de laatste goede, min 45 marge.
        assert_eq!(r.settings.core_offset, 105);
        assert_eq!(r.settings.mem_offset, 400);
        assert!(r.gpu.1.gpu_score() >= r.gpu.0.gpu_score() * GPU_KEEP);
        assert!(r.gpu.1.gpu_w < r.gpu.0.gpu_w);
        // De laptop wordt elke test 1 graad warmer; dat mag het verschil (0,65 graad per watt) niet vertekenen.
        let (old, new) = r.cpu;
        assert!(((old.cpu_c - new.cpu_c) - (old.cpu_w - new.cpu_w) * 0.65).abs() < 1e-9);
        assert!(r.cpu.1.cpu_score >= r.cpu.0.cpu_score * CPU_KEEP && r.cpu.1.cpu_w < r.cpu.0.cpu_w);
        assert_eq!(store.good(), Some(r.settings.clone()));
        assert_eq!(f.now, r.settings);
        assert!(store.is_active() && store.recover_tuning().unwrap().is_none());
        assert!(store.report().is_some());
        assert!(p.windows(2).all(|w| w[0] <= w[1]), "voortgang loopt terug");
        assert_eq!(p.last(), Some(&1000));
    }

    #[test]
    fn eindtest_maakt_voorzichtiger() {
        let (store, mut f) = (Store::with_boot(temp(), "1").unwrap(), Fake::new());
        f.long_limit = 70;
        let r = go(&mut f, &store, Options::full(false)).0.ok().unwrap();
        assert_eq!(r.settings.core_offset, 60);
    }

    #[test]
    fn stoppen_en_storingen_zetten_altijd_terug() {
        for fail in [Fail::Stopped, Fail::Power, Fail::Hot("98".into()), Fail::Setup("x".into())] {
            for n in 1..50 {
                let (store, mut f) = (Store::with_boot(temp(), "1").unwrap(), Fake::new());
                f.fail_at = Some((n, fail.clone()));
                let r = go(&mut f, &store, Options::full(true)).0;
                if r.is_err() {
                    assert_eq!(f.now, Settings::default(), "{fail} bij test {n}");
                    assert!(store.good().is_none() && !store.is_active() && store.recover_tuning().unwrap().is_none());
                }
            }
        }
    }

    #[test]
    fn mislukte_poging_houdt_vorige_goede() {
        let (store, mut f) = (Store::with_boot(temp(), "1").unwrap(), Fake::new());
        let old = Settings { cpu_w: Some(45), core_offset: 60, ..Default::default() };
        store.save_good(&old).unwrap();
        store.mark_active().unwrap();
        f.fail_at = Some((9, Fail::Stopped));
        assert!(go(&mut f, &store, Options::full(false)).0.is_err());
        assert_eq!(f.now, old);
        assert!(store.is_active());
    }

    #[test]
    fn proefrit_bewaart_niets() {
        let (store, mut f) = (Store::with_boot(temp(), "1").unwrap(), Fake::new());
        assert!(go(&mut f, &store, Options::trial(false)).0.is_ok());
        assert_eq!(f.now, Settings::default());
        assert!(store.good().is_none() && store.report().is_none() && !store.is_active());
    }

    #[test]
    fn kapotte_videokaart_stopt_de_zoektocht() {
        let (store, mut f) = (Store::with_boot(temp(), "1").unwrap(), Fake::new());
        f.broken = true;
        assert!(matches!(go(&mut f, &store, Options::full(false)).0, Err(Fail::Driver(_))));
        assert_eq!(f.now, Settings::default());
    }

    #[test]
    fn na_een_crash_blijft_hij_onder_die_waarde() {
        let d = temp();
        let a = Store::with_boot(&d, "1").unwrap();
        a.mark_tuning(&Settings { core_offset: 120, ..Default::default() }).unwrap();
        let b = Store::with_boot(&d, "2").unwrap();
        assert_eq!(b.at_boot().unwrap(), Boot::Nothing);
        let mut f = Fake::new();
        go(&mut f, &b, Options::full(false)).0.ok().unwrap();
        assert!(f.applied.iter().all(|s| s.core_offset <= 90));
    }

    #[test]
    fn markering_staat_er_voor_de_instelling() {
        struct Check<'a>(Fake, &'a std::path::Path);
        impl Machine for Check<'_> {
            fn apply(&mut self, s: &Settings) -> Result<(), String> {
                if *s != Settings::default() {
                    if let Some(t) = crate::read(self.1.join("bezig")) {
                        assert_eq!(Settings::parse(&t).as_ref(), Some(s));
                    } else {
                        panic!("geen markering");
                    }
                }
                self.0.apply(s)
            }
            fn test(&mut self, l: Load, s: u64, t: &mut dyn FnMut(u64, &Measure)) -> Result<Measure, Fail> {
                self.0.test(l, s, t)
            }
            fn epp_choices(&self) -> Vec<String> {
                self.0.epp_choices()
            }
        }
        let d = temp();
        let store = Store::with_boot(&d, "1").unwrap();
        let mut c = Check(Fake::new(), &d);
        tune(&mut c, &store, Options::trial(true), &mut |_| {}).ok().unwrap();
    }
}
