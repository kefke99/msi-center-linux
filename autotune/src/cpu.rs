//! Vermogenslimieten (intel-rapl) en energievoorkeur (EPP) van de CPU.

use crate::lang::t;
use crate::{read, read_num, tf};
use std::fs;
use std::path::{Path, PathBuf};

const RAPL: [&str; 2] = ["/sys/class/powercap/intel-rapl:0", "/sys/class/powercap/intel-rapl-mmio:0"];

#[derive(Clone, Debug)]
pub struct Limits {
    pub dir: PathBuf,
    pub pl1_uw: u64,
    pub pl2_uw: u64,
    pub tdp_uw: u64,
}

/// De CPU kent twee plekken voor dezelfde limiet; de laagste wint.
pub fn limits() -> Vec<Limits> {
    RAPL.iter()
        .map(PathBuf::from)
        .filter(|d| read(d.join("name")).as_deref() == Some("package-0"))
        .filter_map(|dir| {
            Some(Limits {
                pl1_uw: read_num(dir.join("constraint_0_power_limit_uw"))?,
                pl2_uw: read_num(dir.join("constraint_1_power_limit_uw"))?,
                tdp_uw: read_num(dir.join("constraint_0_max_power_uw")).unwrap_or(0),
                dir,
            })
        })
        .collect()
}

/// Zet PL1 heel even 1 W lager, leest terug en herstelt. Nooit hoger dan wat er stond.
pub fn test_limit(l: &Limits) -> Result<(), String> {
    let f = l.dir.join("constraint_0_power_limit_uw");
    let want = l.pl1_uw.saturating_sub(1_000_000);
    if want < 15_000_000 {
        return Err(t("huidige limiet is al heel laag", "the current limit is already very low").into());
    }
    let wrote = fs::write(&f, want.to_string());
    let seen = read_num(&f);
    let back = fs::write(&f, l.pl1_uw.to_string());
    if read_num(&f) != Some(l.pl1_uw) {
        return Err(tf!("LET OP: oude limiet niet teruggezet ({back:?}); herstart de laptop", "WARNING: old limit not restored ({back:?}); restart the laptop"));
    }
    wrote.map_err(|e| e.to_string())?;
    // De hardware rondt af op 1/8 W.
    match seen {
        Some(v) if v.abs_diff(want) <= 125_000 => Ok(()),
        v => Err(tf!("waarde blijft niet staan (gelezen {v:?})", "value does not stick (read {v:?})")),
    }
}

pub struct Epp {
    pub driver: String,
    pub current: String,
    pub choices: Vec<String>,
}

pub fn epp() -> Option<Epp> {
    let d = Path::new("/sys/devices/system/cpu/cpu0/cpufreq");
    Some(Epp {
        driver: read(d.join("scaling_driver"))?,
        current: read(d.join("energy_performance_preference"))?,
        choices: read(d.join("energy_performance_available_preferences"))?.split_whitespace().map(String::from).collect(),
    })
}
