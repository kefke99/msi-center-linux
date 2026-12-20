//! Verbindt de Auto Tune-tab met het hulpprogramma (map autotune), dat via pkexec als root draait.

use crate::lang::{self, t};
use crate::{config, hw, tf, AppWindow, Tune, TuneRow};
use msi_autotune::session::{self, Msg, Session, State};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

fn rows(s: &State) -> Vec<TuneRow> {
    [
        ("cpu_score", t("CPU-score (fabriek is 100)", "CPU score (factory is 100)"), ""),
        ("cpu_c", t("CPU-temperatuur", "CPU temperature"), " °C"),
        ("cpu_w", t("CPU-verbruik", "CPU power"), " W"),
        ("cpu_mhz", t("CPU-klok", "CPU clock"), " MHz"),
        ("gpu_score", t("GPU-score (fabriek is 100)", "GPU score (factory is 100)"), ""),
        ("gpu_c", t("GPU-temperatuur", "GPU temperature"), " °C"),
        ("gpu_w", t("GPU-verbruik", "GPU power"), " W"),
        ("gpu_mhz", t("GPU-klok", "GPU clock"), " MHz"),
    ]
    .into_iter()
    .filter_map(|(key, name, unit)| {
        let (a, b) = s.report.get(key)?.split_once(';')?;
        Some(TuneRow { name: name.into(), before: format!("{a}{unit}").into(), after: format!("{b}{unit}").into() })
    })
    .collect()
}

fn message(ui: &AppWindow, text: &str, problem: bool) {
    let g = ui.global::<Tune>();
    g.set_message(text.into());
    g.set_problem(problem);
}

/// Leest de opgeslagen stand. Ook na een taalwissel, zodat alle teksten meegaan.
pub fn refresh(ui: &AppWindow) {
    msi_autotune::lang::set(lang::english());
    let g = ui.global::<Tune>();
    let s = State::load();
    g.set_available(session::supported() && hw::battery_dir().is_some());
    g.set_installed(s.installed);
    g.set_active(s.active);
    g.set_rows(ModelRc::new(VecModel::from(rows(&s))));
    if s.disabled_after_crash {
        message(ui, t(
            "De laptop is de vorige keer niet netjes afgesloten. Voor de zekerheid staat alles weer op fabriek. Start Auto Tune opnieuw om nieuwe instellingen te zoeken.",
            "The laptop did not shut down cleanly last time. To be safe, everything is back to factory settings. Start Auto Tune again to find new settings.",
        ), true);
    } else {
        message(ui, "", false);
    }
}

fn show(ui: &AppWindow, m: Msg) {
    let g = ui.global::<Tune>();
    match m {
        Msg::Progress { part, left_secs, phase } => {
            g.set_progress(part);
            g.set_phase(phase.into());
            let min = left_secs.div_ceil(60);
            g.set_remaining(if left_secs < 60 { t("bijna klaar", "almost done").into() } else { tf!("nog ongeveer {min} min", "about {min} min left").into() });
        }
        Msg::Live { cpu_c, gpu_c, cpu_w, gpu_w } => g.set_live(format!("CPU {cpu_c:.0} °C, {cpu_w:.0} W     GPU {gpu_c:.0} °C, {gpu_w:.0} W").into()),
        Msg::Note(s) => g.set_note(s.trim_start_matches("== ").into()),
        Msg::Done => {
            g.set_running(false);
            refresh(ui);
            message(ui, t(
                "Klaar. De eindtest is geslaagd. De nieuwe instellingen staan aan en blijven dat na een herstart.",
                "Done. The final test passed. The new settings are on and stay on after a reboot.",
            ), false);
        }
        Msg::Failed(s) => {
            g.set_running(false);
            refresh(ui);
            message(ui, &tf!("Niet afgerond: {s}.", "Not finished: {s}."), true);
        }
    }
}

pub fn setup(ui: &AppWindow) {
    refresh(ui);
    let g = ui.global::<Tune>();
    g.set_memory(config::get("tune_memory").as_deref() == Some("1"));
    let w = ui.as_weak();
    g.on_memory_changed(move |on| {
        if let (Some(ui), Err(e)) = (w.upgrade(), config::set("tune_memory", if on { "1" } else { "0" })) {
            message(&ui, &e, true);
        }
    });
    // Het systeemdeel kan geïnstalleerd zijn terwijl de app al open stond.
    let w = ui.as_weak();
    g.on_opened(move || {
        if let Some(ui) = w.upgrade().filter(|ui| !ui.global::<Tune>().get_installed()) {
            refresh(&ui);
        }
    });
    // Valt de app weg, dan sluit de verbinding en zet het hulpprogramma alles terug.
    let session: Rc<RefCell<Option<Session>>> = Rc::default();

    let (w, s) = (ui.as_weak(), session.clone());
    g.on_start(move || {
        let Some(ui) = w.upgrade() else { return };
        let g = ui.global::<Tune>();
        message(&ui, "", false);
        g.set_progress(0.0);
        g.set_phase(t("Wachten op je wachtwoord", "Waiting for your password").into());
        g.set_remaining("".into());
        g.set_live("".into());
        g.set_note("".into());
        let w = w.clone();
        match Session::start(g.get_memory(), move |m| {
            let _ = w.upgrade_in_event_loop(move |ui| show(&ui, m));
        }) {
            Ok(new) => {
                *s.borrow_mut() = Some(new);
                g.set_running(true);
            }
            Err(e) => message(&ui, &tf!("Niet gestart: {e}.", "Not started: {e}."), true),
        }
    });

    let w = ui.as_weak();
    g.on_stop(move || {
        if let (Some(ui), Some(s)) = (w.upgrade(), session.borrow_mut().as_mut()) {
            s.stop();
            ui.global::<Tune>().set_phase(t("Stoppen en terugzetten", "Stopping and restoring").into());
        }
    });

    let w = ui.as_weak();
    g.on_reset(move || {
        let Some(ui) = w.upgrade() else { return };
        ui.global::<Tune>().set_busy(true);
        let w = w.clone();
        std::thread::spawn(move || {
            let r = session::reset();
            let _ = w.upgrade_in_event_loop(move |ui| {
                ui.global::<Tune>().set_busy(false);
                refresh(&ui);
                match r {
                    Ok(()) => message(&ui, t("Alles staat weer op de fabrieksinstellingen.", "Everything is back to factory settings."), false),
                    Err(e) => message(&ui, &tf!("Terugzetten is niet gelukt: {e}", "Restoring failed: {e}"), true),
                }
            });
        });
    });
}
