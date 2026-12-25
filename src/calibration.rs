//! Batterij kalibreren: vol laden, leeg laten lopen en weer vol laden, zodat het percentage weer klopt.
//! De driver kan niet ontladen met de lader erin, dus de app begeleidt je en regelt alleen de laadlimiet.
//! De stand staat in de instellingen: na het sluiten van de app of een herstart gaat het verder waar het was.

use crate::hw::{self, battery_dir, read, read_num};
use crate::lang::t;
use crate::{config, monitor::nl, tf, AppWindow, Calib};
use slint::{ComponentHandle, Timer, TimerMode};
use std::cell::RefCell;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

/// Hier moet de lader er weer in. Net boven de 5 % waarbij veel systemen zelf in slaapstand gaan.
const LOW: i32 = 7;
const KEY: &str = "calibration";
const RESULT: &str = "calibration_result";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Charge,
    Drain,
    Recharge,
}

/// Een lopende kalibratie: `limit` is de laadlimiet van de gebruiker (0 = niet instelbaar).
#[derive(Clone, PartialEq, Debug)]
struct Run {
    phase: Phase,
    limit: i32,
    before: f64,
}

impl Run {
    fn parse(s: &str) -> Option<Self> {
        let mut p = s.split(';');
        let phase = match p.next()? {
            "charge" => Phase::Charge,
            "drain" => Phase::Drain,
            "recharge" => Phase::Recharge,
            _ => return None,
        };
        let limit = p.next()?.parse().ok().filter(|l| *l == 0 || (50..=100).contains(l))?;
        Some(Run { phase, limit, before: p.next()?.parse().ok()? })
    }

    fn to_text(&self) -> String {
        let phase = match self.phase {
            Phase::Charge => "charge",
            Phase::Drain => "drain",
            Phase::Recharge => "recharge",
        };
        format!("{phase};{};{:.1}", self.limit, self.before)
    }

    fn load() -> Option<Self> {
        Self::parse(&config::get(KEY)?)
    }

    fn save(&self) -> Result<(), String> {
        config::set(KEY, &self.to_text())
    }
}

/// De laadlimiet die de gebruiker wil, zolang de kalibratie hem tijdelijk op 100 % heeft staan.
pub fn user_limit() -> Option<i32> {
    Run::load().map(|r| r.limit).filter(|l| *l > 0)
}

/// Laadlimiet kiezen. Tijdens een kalibratie geldt de keuze pas daarna.
pub fn set_charge(pct: i32) -> Result<(), String> {
    match Run::load() {
        Some(r) if r.limit > 0 => Run { limit: pct.clamp(50, 100), ..r }.save(),
        _ => hw::set_charge_end(pct),
    }
}

struct Battery {
    cap: i32,
    status: String,
    plugged: bool,
    health: f64,
}

fn battery() -> Option<Battery> {
    let b = battery_dir()?;
    let status = read(b.join("status")).unwrap_or_default();
    let supplies: Vec<bool> = std::fs::read_dir("/sys/class/power_supply")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| matches!(read(p.join("type")).as_deref(), Some("Mains" | "USB")))
        .filter(|p| read(p.join("scope")).as_deref() != Some("Device"))
        .filter_map(|p| read_num::<i32>(p.join("online")).map(|v| v > 0))
        .collect();
    let ratio = |full: &str, design: &str| {
        let (f, d) = (read_num::<f64>(b.join(full))?, read_num::<f64>(b.join(design))?);
        (d > 0.0).then_some(f / d * 100.0)
    };
    Some(Battery {
        cap: read_num(b.join("capacity"))?,
        plugged: if supplies.is_empty() { status != "Discharging" } else { supplies.contains(&true) },
        health: ratio("charge_full", "charge_full_design").or_else(|| ratio("energy_full", "energy_full_design")).unwrap_or(0.0),
        status,
    })
}

/// De volgende stap; None = klaar.
fn next(phase: Phase, cap: i32, status: &str, plugged: bool) -> Option<Phase> {
    // Sommige batterijen blijven op 99 % staan en melden dan "Not charging".
    let full = plugged && cap >= 99 && matches!(status, "Full" | "Not charging");
    match phase {
        Phase::Charge if full => Some(Phase::Drain),
        Phase::Drain if cap <= LOW => Some(Phase::Recharge),
        Phase::Recharge if full => None,
        p => Some(p),
    }
}

/// Houdt het scherm en de laptop wakker. Sluit de app, dan sluit de pijp en stopt dit vanzelf.
struct Awake(Child);

impl Awake {
    fn new() -> Option<Self> {
        Command::new("systemd-inhibit")
            .args(["--what=idle", "--who=MSI Center", "--why=Battery calibration", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .ok()
            .map(Awake)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

fn notify(text: &str, urgent: bool) {
    let _ = Command::new("notify-send")
        .args(["-a", "MSI Center", "-i", "msi-center", "-u", if urgent { "critical" } else { "normal" }, t("Batterij kalibreren", "Battery calibration"), text])
        .status();
}

fn show(ui: &AppWindow, r: Option<&Run>, b: Option<&Battery>) {
    let g = ui.global::<Calib>();
    g.set_running(r.is_some());
    let result = config::get(RESULT).unwrap_or_default();
    g.set_result(match result.split(';').collect::<Vec<_>>()[..] {
        [date, before, after] => tf!(
            "Laatste kalibratie: {date}. Gezondheid van {} naar {} %.",
            "Last calibration: {date}. Health from {} to {} %.",
            nl(before.parse().unwrap_or(0.0), 1),
            nl(after.parse().unwrap_or(0.0), 1)
        ),
        _ => String::new(),
    }.into());
    let (Some(r), Some(b)) = (r, b) else { return };
    let (step, part, text, action) = match (r.phase, b.plugged) {
        (Phase::Charge, false) => (1, b.cap, t("Sluit de lader aan.", "Connect the charger.").to_string(), true),
        (Phase::Charge, true) => (1, b.cap, t("De batterij laadt op tot 100 %. Je kunt de laptop gewoon gebruiken.", "Charging to 100 %. You can keep using the laptop.").into(), false),
        (Phase::Drain, true) => (2, 100 - b.cap, t("Haal nu de lader eruit.", "Unplug the charger now.").into(), true),
        (Phase::Drain, false) => (2, (100 - b.cap) * 100 / (100 - LOW), tf!(
            "De batterij loopt leeg. Gebruik de laptop gewoon door en bewaar af en toe je werk. Bij {LOW} % krijg je een melding.",
            "The battery is draining. Keep using the laptop and save your work now and then. You get a notification at {LOW} %."
        ), false),
        (Phase::Recharge, false) => (3, b.cap, t("Sluit nu de lader aan.", "Connect the charger now.").into(), true),
        (Phase::Recharge, true) => (3, b.cap, t("De batterij laadt weer op tot 100 %. Daarna is de kalibratie klaar.", "Charging back to 100 %. After that the calibration is done.").into(), false),
    };
    g.set_step(step);
    g.set_progress(part as f32 / 100.0);
    g.set_text(text.into());
    g.set_action(action);
}

/// Na een taalwissel gaan ook deze teksten mee.
pub fn refresh(ui: &AppWindow) {
    show(ui, Run::load().as_ref(), battery().as_ref());
}

/// `changed` leest na afloop de bediening opnieuw uit, `toast` toont een melding in de app.
pub fn setup(ui: &AppWindow, toast: Rc<dyn Fn(String)>, changed: Rc<dyn Fn()>) {
    let timer = Rc::new(Timer::default());
    let awake: Rc<RefCell<Option<Awake>>> = Rc::default();

    // Stopt de kalibratie en zet de eigen laadlimiet terug. Lukt dat niet, dan blijft hij lopen.
    let finish = {
        let (timer, awake) = (timer.clone(), awake.clone());
        move |r: &Run| -> Result<(), String> {
            if r.limit > 0 {
                hw::set_charge_end(r.limit)?;
            }
            config::set_all(KEY, &[])?;
            timer.stop();
            awake.borrow_mut().take();
            Ok(())
        }
    };

    let tick: Rc<dyn Fn()> = {
        let (w, finish, toast, changed, awake) = (ui.as_weak(), finish.clone(), toast.clone(), changed.clone(), awake.clone());
        Rc::new(move || {
            let (Some(ui), Some(mut r), Some(b)) = (w.upgrade(), Run::load(), battery()) else { return };
            // Na een herstart of de slaapstand kan de eigen limiet weer actief zijn.
            if r.limit > 0 && hw::charge_end() != Some(100) {
                if let Err(e) = hw::set_charge_end(100) {
                    toast(e);
                    return;
                }
            }
            match next(r.phase, b.cap, &b.status, b.plugged) {
                Some(p) if p != r.phase => {
                    r.phase = p;
                    if let Err(e) = r.save() {
                        toast(e);
                        return;
                    }
                    if p == Phase::Drain {
                        notify(t("De batterij is vol. Haal nu de lader eruit.", "The battery is full. Unplug the charger now."), false);
                    } else {
                        notify(t("De batterij is bijna leeg. Sluit nu de lader aan.", "The battery is almost empty. Connect the charger now."), true);
                    }
                }
                Some(_) => {}
                None => {
                    let date = Command::new("date").arg("+%d-%m-%Y").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                    if let Err(e) = finish(&r).and_then(|_| config::set(RESULT, &format!("{date};{:.1};{:.1}", r.before, b.health))) {
                        toast(e);
                        return;
                    }
                    notify(t("Klaar. Je batterij is gekalibreerd.", "Done. Your battery is calibrated."), false);
                    changed();
                    show(&ui, None, None);
                    return;
                }
            }
            let drain = r.phase == Phase::Drain;
            if drain != awake.borrow().is_some() {
                *awake.borrow_mut() = if drain { Awake::new() } else { None };
            }
            show(&ui, Some(&r), Some(&b));
        })
    };
    let run = {
        let (timer, tick) = (timer.clone(), tick.clone());
        move || {
            let tick2 = tick.clone();
            timer.start(TimerMode::Repeated, Duration::from_secs(5), move || tick2());
            tick();
        }
    };

    refresh(ui);
    if Run::load().is_some() {
        run();
    }

    let g = ui.global::<Calib>();
    {
        let toast = toast.clone();
        g.on_start(move || {
            let Some(b) = battery() else { return };
            let r = Run { phase: Phase::Charge, limit: hw::charge_end().unwrap_or(0), before: b.health };
            match r.save() {
                Ok(()) => run(),
                Err(e) => toast(e),
            }
        });
    }
    let w = ui.as_weak();
    g.on_stop(move || {
        let (Some(ui), Some(r)) = (w.upgrade(), Run::load()) else { return };
        match finish(&r) {
            Ok(()) => toast(t("Kalibratie gestopt. Je laadlimiet staat terug.", "Calibration stopped. Your charge limit is back.").into()),
            Err(e) => toast(e),
        }
        changed();
        refresh(&ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_each_other() {
        use Phase::*;
        assert_eq!(next(Charge, 80, "Not charging", true), Some(Charge)); // laadlimiet, nog niet vol
        assert_eq!(next(Charge, 100, "Charging", true), Some(Charge)); // laatste restje
        assert_eq!(next(Charge, 100, "Discharging", false), Some(Charge));
        assert_eq!(next(Charge, 100, "Full", true), Some(Drain));
        assert_eq!(next(Charge, 99, "Not charging", true), Some(Drain));
        assert_eq!(next(Drain, 100, "Full", true), Some(Drain)); // lader zit er nog in
        assert_eq!(next(Drain, LOW + 1, "Discharging", false), Some(Drain));
        assert_eq!(next(Drain, LOW, "Discharging", false), Some(Recharge));
        assert_eq!(next(Recharge, 4, "Discharging", false), Some(Recharge));
        assert_eq!(next(Recharge, 80, "Charging", true), Some(Recharge));
        assert_eq!(next(Recharge, 100, "Full", true), None);
    }

    #[test]
    fn saved_run_is_checked() {
        for s in ["charge;80;85.4", "drain;0;0.0", "recharge;100;91.2"] {
            assert_eq!(Run::parse(s).unwrap().to_text(), s);
        }
        for s in ["", "drain", "drain;80", "drain;20;85.4", "onzin;80;85.4", "drain;x;85.4"] {
            assert_eq!(Run::parse(s), None, "{s}");
        }
    }
}
