//! Stap 1: kijken wat er op deze laptop kan. Elke proefwaarde wordt direct teruggezet.

use crate::lang::t;
use crate::tf;
use crate::msr::{self, Msr, Plane, Undervolt};
use crate::nvml::{Clock, Nvml};
use crate::{cpu, read};
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Can {
    Yes,
    No,
    Unknown,
}

pub struct Item {
    pub can: Can,
    pub what: &'static str,
    pub detail: String,
}

#[derive(Default)]
pub struct Report {
    pub system: Vec<(&'static str, String)>,
    pub items: Vec<Item>,
}

impl Report {
    fn add(&mut self, what: &'static str, r: Result<String, String>) {
        let (can, detail) = match r {
            Ok(d) => (Can::Yes, d),
            Err(d) => (Can::No, d),
        };
        self.items.push(Item { can, what, detail });
    }

    fn unknown(&mut self, what: &'static str) {
        self.items.push(Item { can: Can::Unknown, what, detail: t("alleen te testen met rootrechten", "can only be tested with root access").into() });
    }

    pub fn text(&self) -> String {
        let mut s = format!("{}\n", t("JOUW LAPTOP", "YOUR LAPTOP"));
        for (k, v) in &self.system {
            let _ = writeln!(s, "  {k:<12} {v}");
        }
        for (can, title) in [(Can::Yes, t("DIT KAN WEL", "THIS WORKS")), (Can::No, t("DIT KAN NIET", "THIS DOES NOT WORK")), (Can::Unknown, t("NOG NIET GETEST", "NOT TESTED YET"))] {
            let mut items = self.items.iter().filter(|i| i.can == can).peekable();
            if items.peek().is_some() {
                let _ = writeln!(s, "\n{title}");
                for i in items {
                    let _ = writeln!(s, "  - {}: {}", i.what, i.detail);
                }
            }
        }
        s
    }
}

fn cpu_name() -> String {
    read("/proc/cpuinfo")
        .and_then(|x| x.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(": ").nth(1)).map(String::from))
        .unwrap_or_else(|| t("onbekend", "unknown").into())
}

/// `root`: ook de korte schrijfproeven doen. Anders alleen lezen.
pub fn run(root: bool) -> Report {
    let mut r = Report::default();
    let dmi = |f: &str| read(format!("/sys/class/dmi/id/{f}")).unwrap_or_else(|| t("onbekend", "unknown").into());
    r.system.push(("Model", dmi("product_name")));
    r.system.push(("BIOS", dmi("bios_version")));
    r.system.push(("CPU", cpu_name()));

    let uv_core = "CPU-undervolt (core)";
    let uv_cache = "CPU-undervolt (cache)";
    if root {
        match Msr::open() {
            Ok(m) => {
                let yn = |v: Option<bool>| match v {
                    Some(true) => t("aan", "on"),
                    Some(false) => t("uit", "off"),
                    None => t("niet uit te lezen", "unreadable"),
                };
                r.system.push((t("BIOS-sloten", "BIOS locks"), tf!(
                    "overklok-slot: {}, undervolt-beveiliging: {}, vermogensslot: {}", "overclock lock: {}, undervolt protection: {}, power lock: {}",
                    yn(m.oc_lock()), yn(m.undervolt_protection()), yn(m.power_limit_lock())
                )));
                for (what, plane) in [(uv_core, Plane::Core), (uv_cache, Plane::Cache)] {
                    r.add(what, match msr::test_undervolt(&m, plane) {
                        Undervolt::Works => Ok(t("proefwaarde van -10 mV bleef staan en is teruggezet", "test value of -10 mV stuck and was restored").into()),
                        Undervolt::Blocked(e) => Err(e),
                        Undervolt::NotRestored(e) => Err(tf!("LET OP: herstart de laptop ({e})", "WARNING: restart the laptop ({e})")),
                    });
                }
            }
            Err(e) => r.add(uv_core, Err(tf!("MSR niet te openen: {e}", "cannot open the MSR: {e}"))),
        }
    } else {
        r.unknown(uv_core);
        r.unknown(uv_cache);
    }

    for l in cpu::limits() {
        let what = if l.dir.ends_with("intel-rapl:0") { t("CPU-vermogenslimiet (MSR)", "CPU power limit (MSR)") } else { t("CPU-vermogenslimiet (MMIO)", "CPU power limit (MMIO)") };
        let now = tf!("nu PL1 {} W / PL2 {} W, Intel-norm {} W", "now PL1 {} W / PL2 {} W, Intel spec {} W", l.pl1_uw / 1_000_000, l.pl2_uw / 1_000_000, l.tdp_uw / 1_000_000);
        if root {
            r.add(what, cpu::test_limit(&l).map(|_| now));
        } else {
            r.unknown(what);
        }
    }
    r.add(t("CPU-energievoorkeur (EPP)", "CPU energy preference (EPP)"), cpu::epp()
        .map(|e| tf!("nu {}, keuze uit {} standen ({})", "now {}, {} modes available ({})", e.current, e.choices.len(), e.driver))
        .ok_or_else(|| t("niet aanwezig", "not present").into()));

    let n = match Nvml::open() {
        Ok(n) => n,
        Err(e) => {
            r.add("GPU-tuning", Err(e));
            return r;
        }
    };
    r.system.push(("GPU", n.name().unwrap_or_else(|e| e)));
    r.system.push((t("GPU-driver", "GPU driver"), n.driver().unwrap_or_else(|e| e)));
    if let Ok(mw) = n.default_power_mw() {
        r.system.push((t("GPU-limiet", "GPU limit"), match n.max_power_mw() {
            Ok(max) if max > mw => tf!("{} W, automatisch tot {} W onder belasting", "{} W, automatically up to {} W under load", mw / 1000, max / 1000),
            _ => format!("{} W", mw / 1000),
        }));
    }
    for (what, c) in [(t("GPU-klokoffset", "GPU clock offset"), Clock::Core), (t("GPU-geheugenoffset", "GPU memory offset"), Clock::Memory)] {
        match n.offset(c) {
            Err(e) => r.add(what, Err(e)),
            Ok(_) if !root => r.unknown(what),
            Ok(o) => r.add(what, n.test_offset(c).map(|_| tf!("nu {:+} MHz, driver staat {} tot {:+} MHz toe", "now {:+} MHz, driver allows {} to {:+} MHz", o.now, o.min, o.max))),
        }
    }
    let lock = t("GPU-klok begrenzen", "Limiting the GPU clock");
    if root {
        r.add(lock, n.test_lock().map(|_| match n.max_clock(Clock::Core) {
            Ok(m) => tf!("werkt, hoogste klok is {m} MHz", "works, highest clock is {m} MHz"),
            Err(_) => t("werkt", "works").into(),
        }));
    } else {
        r.unknown(lock);
    }
    r
}
