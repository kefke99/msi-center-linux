//! Spanningsoffset van de CPU via MSR 0x150 (de "overclocking mailbox" van Intel).
//!
//! Alleen offsets van 0 of lager zijn mogelijk: meer spanning wordt hier geweigerd.
//! Een vergrendeling wordt alleen gemeld, nooit omzeild.

use crate::lang::t;
use crate::tf;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::FileExt;

const MAILBOX: u64 = 0x150;
const OC_STATUS: u64 = 0x195;
const FLEX_RATIO: u64 = 0x194;
const PKG_POWER_LIMIT: u64 = 0x610;

/// Diepste offset die deze module ooit schrijft.
pub const LOWEST_MV: i32 = -150;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plane {
    Core = 0,
    Cache = 2,
}

pub struct Msr(File);

/// Offset als ruwe stappen van 1/1024 V. In de MSR staat dit getal (11 bits, met teken) op bit 21-31.
fn encode(steps: i32) -> u32 {
    ((steps as u32) & 0x7ff) << 21
}

fn decode(low: u32) -> i32 {
    (low as i32) >> 21
}

pub fn mv_to_steps(mv: i32) -> i32 {
    (mv as f64 * 1.024).round() as i32
}

pub fn steps_to_mv(steps: i32) -> f64 {
    steps as f64 / 1.024
}

fn command(plane: Plane, write: bool, data: u32) -> u64 {
    (1u64 << 63) | ((plane as u64) << 40) | (1u64 << 36) | ((write as u64) << 32) | data as u64
}

impl Msr {
    pub fn open() -> io::Result<Self> {
        OpenOptions::new().read(true).write(true).open("/dev/cpu/0/msr").map(Msr)
    }

    fn rd(&self, reg: u64) -> io::Result<u64> {
        let mut b = [0u8; 8];
        self.0.read_exact_at(&mut b, reg)?;
        Ok(u64::from_le_bytes(b))
    }

    fn wr(&self, reg: u64, v: u64) -> io::Result<()> {
        self.0.write_all_at(&v.to_le_bytes(), reg)
    }

    /// Stuurt een opdracht en wacht tot de CPU hem heeft verwerkt (bit 63 wordt dan 0).
    fn mailbox(&self, cmd: u64) -> io::Result<u32> {
        self.wr(MAILBOX, cmd)?;
        for _ in 0..1000 {
            let v = self.rd(MAILBOX)?;
            if v >> 63 == 0 {
                return match (v >> 32) & 0xff {
                    0 => Ok(v as u32),
                    code => Err(io::Error::other(tf!("CPU weigert de opdracht (code {code})", "the CPU refuses the command (code {code})"))),
                };
            }
            std::thread::sleep(std::time::Duration::from_micros(50));
        }
        Err(io::Error::other(t("CPU geeft geen antwoord", "the CPU does not answer")))
    }

    /// Huidige offset in ruwe stappen.
    pub fn offset(&self, plane: Plane) -> io::Result<i32> {
        self.mailbox(command(plane, false, 0)).map(decode)
    }

    pub fn set_offset(&self, plane: Plane, steps: i32) -> io::Result<()> {
        if steps > 0 || steps < mv_to_steps(LOWEST_MV) {
            return Err(io::Error::other(t("offset buiten het veilige bereik", "offset outside the safe range")));
        }
        self.mailbox(command(plane, true, encode(steps))).map(|_| ())
    }

    /// Overklok-slot van de BIOS (alleen lezen).
    pub fn oc_lock(&self) -> Option<bool> {
        self.rd(FLEX_RATIO).ok().map(|v| v >> 20 & 1 == 1)
    }

    /// "Undervolt protection" (alleen lezen). Geeft None als de CPU dit register niet heeft.
    pub fn undervolt_protection(&self) -> Option<bool> {
        self.rd(OC_STATUS).ok().map(|v| v >> 1 & 1 == 1)
    }

    /// Zitten de vermogenslimieten op slot (alleen lezen)?
    pub fn power_limit_lock(&self) -> Option<bool> {
        self.rd(PKG_POWER_LIMIT).ok().map(|v| v >> 63 == 1)
    }
}

#[derive(Debug, PartialEq)]
pub enum Undervolt {
    Works,
    Blocked(String),
    /// De oude waarde kon niet worden teruggezet: de gebruiker moet herstarten.
    NotRestored(String),
}

/// Schrijft kort -10 mV extra, leest terug en zet de oude waarde weer neer.
pub fn test_undervolt(m: &Msr, plane: Plane) -> Undervolt {
    let old = match m.offset(plane) {
        Ok(v) => v,
        Err(e) => return Undervolt::Blocked(tf!("uitlezen lukt niet: {e}", "cannot read: {e}")),
    };
    if old > 0 {
        return Undervolt::Blocked(tf!("er staat al een positieve offset ({:+.0} mV)", "a positive offset is already set ({:+.0} mV)", steps_to_mv(old)));
    }
    let want = old + mv_to_steps(-10);
    let written = m.set_offset(plane, want);
    std::thread::sleep(std::time::Duration::from_millis(200));
    let seen = m.offset(plane);

    // Altijd terugzetten, ook als het schrijven een fout gaf.
    let restored = m.set_offset(plane, old);
    match m.offset(plane) {
        Ok(v) if v == old => {}
        other => return Undervolt::NotRestored(tf!("terugzetten: {restored:?}, gelezen: {other:?}", "restoring: {restored:?}, read: {other:?}")),
    }
    match (written, seen) {
        (Ok(()), Ok(v)) if v == want => Undervolt::Works,
        (Err(e), _) => Undervolt::Blocked(tf!("schrijven geweigerd: {e}", "writing refused: {e}")),
        (_, Ok(v)) => Undervolt::Blocked(tf!("waarde blijft niet staan (gevraagd {want}, gelezen {v})", "value does not stick (asked {want}, read {v})")),
        (_, Err(e)) => Undervolt::Blocked(tf!("teruglezen lukt niet: {e}", "cannot read back: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codering_klopt_met_bekende_waarden() {
        // Bekende voorbeelden: -50 mV = 0xF9A00000, -100 mV = 0xF3400000.
        assert_eq!(encode(mv_to_steps(-50)), 0xF9A0_0000);
        assert_eq!(encode(mv_to_steps(-100)), 0xF340_0000);
        assert_eq!(command(Plane::Core, true, 0xF9A0_0000), 0x8000_0011_F9A0_0000);
        assert_eq!(command(Plane::Cache, true, 0), 0x8000_0211_0000_0000);
        assert_eq!(command(Plane::Core, false, 0), 0x8000_0010_0000_0000);
    }

    #[test]
    fn heen_en_terug() {
        for s in mv_to_steps(LOWEST_MV)..=0 {
            assert_eq!(decode(encode(s)), s);
        }
    }

    #[test]
    fn meer_spanning_wordt_geweigerd() {
        let m = Msr(OpenOptions::new().read(true).write(true).open("/dev/null").unwrap());
        for s in [1, 10, mv_to_steps(LOWEST_MV) - 1] {
            assert!(m.set_offset(Plane::Core, s).unwrap_err().to_string().contains("veilige bereik"));
        }
    }
}
