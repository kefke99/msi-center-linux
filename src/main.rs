// MSI Center voor Linux: licht, zonder achtergrond-daemon, zonder root.
mod audio_tab;
mod calibration;
mod config;
mod eq;
mod gpu;
mod headset;
mod hsctl;
mod hw;
mod lang;
mod lighting;
mod monitor;
mod tune_tab;

use lang::t;
use slint::{Color, ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

slint::include_modules!();

fn strings(v: &[String]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.iter().map(SharedString::from).collect::<Vec<_>>()))
}

fn parse_hex(hex: &str) -> Option<Color> {
    let h = hex.trim_start_matches('#');
    let n = u32::from_str_radix(h, 16).ok()?;
    (h.len() == 6).then(|| Color::from_rgb_u8((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

fn to_hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue())
}

/// Zet alle bedieningselementen gelijk aan de echte stand van de hardware.
fn refresh_controls(ui: &AppWindow) -> hw::Controls {
    let c = hw::detect();
    ui.set_shift_modes(strings(&c.shift_modes));
    ui.set_shift_mode(c.shift_mode.as_str().into());
    ui.set_fan_modes(strings(&c.fan_modes));
    ui.set_fan_mode(c.fan_mode.as_str().into());
    ui.set_has_cooler(c.cooler_boost.is_some());
    ui.set_cooler(c.cooler_boost.unwrap_or(false));
    ui.set_has_super(c.super_battery.is_some());
    ui.set_super_battery(c.super_battery.unwrap_or(false));
    ui.set_has_webcam(c.webcam.is_some());
    ui.set_webcam(c.webcam.unwrap_or(false));
    ui.set_has_fn(c.fn_swap.is_some());
    ui.set_fn_swap(c.fn_swap.unwrap_or(false));
    ui.set_has_charge(c.charge_end.is_some());
    ui.set_charge(c.charge_end.unwrap_or(100));
    ui.set_has_kbd(c.kbd.is_some());
    let (k, kmax) = c.kbd.unwrap_or((0, 0));
    ui.set_kbd(k);
    ui.set_kbd_max(kmax);
    ui.set_has_ec(c.ec);
    c
}

fn apply_snapshot(ui: &AppWindow, s: monitor::Snapshot) {
    ui.set_cpu_big(s.cpu_big.into());
    ui.set_cpu_line(s.cpu_line.into());
    ui.set_cpu_cores(ModelRc::new(VecModel::from(s.cpu_cores)));
    ui.set_cpu_spark(ModelRc::new(VecModel::from(s.cpu_spark)));
    ui.set_gpu_big(s.gpu_big.into());
    ui.set_gpu_line(s.gpu_line.into());
    ui.set_gpu_spark(ModelRc::new(VecModel::from(s.gpu_spark)));
    ui.set_ram_big(s.ram_big.into());
    ui.set_ram_line(s.ram_line.into());
    ui.set_ram_spark(ModelRc::new(VecModel::from(s.ram_spark)));
    ui.set_fan_big(s.fan_big.into());
    ui.set_fan_line(s.fan_line.into());
    ui.set_bat_big(s.bat_big.clone().into());
    ui.set_bat_line(s.bat_line.into());
    ui.set_bat_health(s.bat_health.into());
    ui.set_disk_big(s.disk_big.into());
    ui.set_disk_line(s.disk_line.into());
    ui.set_net_big(s.net_big.into());
    ui.set_net_line(s.net_line.into());
    ui.set_net_spark(ModelRc::new(VecModel::from(s.net_spark)));
}

fn query_gpu_mode(ui: slint::Weak<AppWindow>) {
    std::thread::spawn(move || {
        let mode = Command::new("envycontrol")
            .arg("--query")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase())
            .unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_gpu_mode(mode.into());
            }
        });
    });
}

// ---------- Opdrachtregel (voor een sneltoets) ----------

fn notify(msg: &str) {
    let _ = Command::new("notify-send")
        .args(["-a", "MSI Center", "-i", "msi-center", "-t", "1500", "MSI Center", msg])
        .spawn();
}

fn title(mode: &str) -> String {
    let mut c = mode.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn cli(args: &[String]) -> i32 {
    match args[0].as_str() {
        "--headset" => return headset::print_status(),
        "--eq-remove" => return audio_tab::remove_eq(),
        "--eq-install" => return audio_tab::install_eq(args.iter().any(|a| a == "--mijn-eq")),
        _ => {}
    }
    let c = hw::detect();
    let target = match args[0].as_str() {
        "--cycle-shift" => {
            if c.shift_modes.is_empty() {
                eprintln!("{}", t("msi-ec niet gevonden", "msi-ec not found"));
                return 1;
            }
            let i = c.shift_modes.iter().position(|m| *m == c.shift_mode).map(|i| i + 1).unwrap_or(0);
            c.shift_modes[i % c.shift_modes.len()].clone()
        }
        "--shift" if args.len() > 1 => args[1].clone(),
        _ => {
            println!("{} msi-center [--cycle-shift | --shift eco|comfort|turbo | --headset | --eq-remove]", t("Gebruik:", "Usage:"));
            return 0;
        }
    };
    match hw::set_shift(&c, &target) {
        Ok(()) => {
            let _ = config::save_state(&hw::detect(), config::restore_enabled());
            notify(&format!("Shift mode: {}", title(&target)));
            if c.super_battery == Some(true) {
                std::thread::sleep(hw::SHIFT_SETTLE);
                let _ = config::save_state(&hw::detect(), config::restore_enabled());
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            notify(&e);
            1
        }
    }
}

// ---------- App ----------

fn main() {
    let started = std::time::Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    lang::init();
    if !args.is_empty() {
        std::process::exit(cli(&args));
    }

    let _ = slint::set_xdg_app_id("msi-center");
    let ui = AppWindow::new().expect("venster kon niet worden gemaakt");

    if let Some(c) = parse_hex(&config::load_accent()) {
        ui.global::<Theme>().set_accent(c);
    }
    ui.global::<Lang>().set_english(lang::english());
    refresh_controls(&ui);
    ui.set_autostart(config::autostart_enabled());
    ui.set_restore(config::restore_enabled());
    ui.set_system_installed(config::state_installed());
    ui.set_gpu_panel(hw::panel_gpu().into());
    let gpus = hw::gpu_vendors();
    let nvidia = gpus.contains(&"NVIDIA");
    ui.set_laptop(hw::battery_dir().is_some());
    ui.set_is_msi(hw::is_msi());
    ui.set_has_hybrid(gpus.len() > 1);
    ui.set_has_nvidia(nvidia);
    ui.set_igpu(gpus.iter().copied().find(|v| *v != "NVIDIA").unwrap_or("Intel").into());
    ui.set_gpu_switch(nvidia && hw::has_program("envycontrol"));
    if ui.get_gpu_switch() {
        query_gpu_mode(ui.as_weak());
    }

    // Melding onderaan, verdwijnt na een paar seconden.
    let toast_timer = Rc::new(Timer::default());
    let toast = {
        let ui = ui.as_weak();
        let t = toast_timer.clone();
        Rc::new(move |msg: String| {
            if let Some(u) = ui.upgrade() {
                u.set_toast(msg.into());
            }
            let ui = ui.clone();
            t.start(TimerMode::SingleShot, Duration::from_millis(3500), move || {
                if let Some(u) = ui.upgrade() {
                    u.set_toast("".into());
                }
            });
        })
    };

    // Audio-tab: koptelefoon en equalizer (eigen threads, alleen zolang de app draait).
    let audio = audio_tab::AudioTab::new(&ui, toast.clone());

    tune_tab::setup(&ui);

    // Na elke wijziging: echte stand teruglezen en opslaan voor de volgende opstart.
    let after = {
        let ui = ui.as_weak();
        let toast = toast.clone();
        Rc::new(move |res: Result<(), String>, ok_msg: &str| {
            let Some(u) = ui.upgrade() else { return };
            let c = refresh_controls(&u);
            match res.and_then(|_| config::save_state(&c, u.get_restore())) {
                Ok(()) if !ok_msg.is_empty() => toast(ok_msg.to_string()),
                Ok(()) => {}
                Err(e) => toast(e),
            }
        })
    };

    {
        let after = after.clone();
        calibration::setup(&ui, toast.clone(), Rc::new(move || after(Ok(()), "")));
    }

    // Een nieuwe shift mode kan Super Battery uitzetten; lees de stand daarom nog eens terug.
    let settle = {
        let after = after.clone();
        let timer = Rc::new(Timer::default());
        Rc::new(move || {
            let after = after.clone();
            timer.start(TimerMode::SingleShot, hw::SHIFT_SETTLE, move || after(Ok(()), ""));
        })
    };

    macro_rules! on {
        ($setter:ident, |$ui:ident, $($arg:ident: $t:ty),*| $body:expr) => {{
            let w = ui.as_weak();
            let after = after.clone();
            ui.$setter(move |$($arg: $t),*| {
                let Some($ui) = w.upgrade() else { return };
                let (res, msg): (Result<(), String>, String) = $body;
                let _ = &$ui;
                after(res, &msg);
            });
        }};
    }

    let settle_shift = settle.clone();
    on!(on_set_shift, |u, m: SharedString| {
        settle_shift();
        (hw::set_shift(&hw::detect(), &m), format!("Shift mode: {}", title(&m)))
    });
    on!(on_set_fan, |u, m: SharedString| (
        hw::set_fan(&hw::detect(), &m),
        format!("Fan mode: {}", title(&m))
    ));
    on!(on_set_cooler, |u, v: bool| (
        hw::set_cooler_boost(v),
        if v { t("Cooler Boost aan", "Cooler Boost on") } else { t("Cooler Boost uit", "Cooler Boost off") }.into()
    ));
    on!(on_set_super_battery, |u, v: bool| (hw::set_super_battery(v), String::new()));
    on!(on_set_webcam, |u, v: bool| (
        hw::set_webcam(v),
        if v { t("Webcam aan", "Webcam on") } else { t("Webcam uit", "Webcam off") }.into()
    ));
    on!(on_set_fn_swap, |u, v: bool| (hw::set_fn_swap(v), String::new()));
    on!(on_set_charge, |u, p: i32| (calibration::set_charge(p), tf!("Laadt tot {p} %", "Charges up to {p} %")));
    on!(on_set_kbd, |u, l: i32| (hw::set_kbd(l), String::new()));
    on!(on_set_restore, |u, v: bool| {
        u.set_restore(v);
        (Ok(()), String::new())
    });

    {
        let after = after.clone();
        let audio = audio.clone();
        ui.on_apply_profile(move |i| {
            let c = hw::detect();
            let (shift, fan, charge) = match i {
                0 => ("turbo", "auto", 100),
                1 => ("comfort", "auto", 80),
                _ => ("eco", "silent", 80),
            };
            let mut res = hw::set_shift(&c, shift);
            if res.is_ok() && c.fan_modes.iter().any(|m| m == fan) {
                res = hw::set_fan(&c, fan);
            }
            if res.is_ok() && c.charge_end.is_some() {
                res = calibration::set_charge(charge);
            }
            audio.apply_profile(i as usize);
            let name = audio_tab::profile_name(i as usize);
            after(res, &tf!("Profiel {name} actief", "Profile {name} active"));
            settle();
        });
    }

    {
        let w = ui.as_weak();
        ui.on_set_accent(move |c| {
            if let Some(u) = w.upgrade() {
                u.global::<Theme>().set_accent(c);
            }
            config::save_accent(&to_hex(c));
        });
    }

    {
        let w = ui.as_weak();
        let toast = toast.clone();
        let audio = audio.clone();
        ui.on_set_language(move |en| {
            let Some(u) = w.upgrade() else { return };
            lang::set(en);
            u.global::<Lang>().set_english(en);
            u.set_gpu_panel(hw::panel_gpu().into());
            audio.language_changed();
            tune_tab::refresh(&u);
            calibration::refresh(&u);
            if let Err(e) = config::set("language", if en { "en" } else { "nl" }) {
                toast(e);
            }
        });
    }

    {
        let w = ui.as_weak();
        let toast = toast.clone();
        ui.on_set_autostart(move |v| {
            let Some(u) = w.upgrade() else { return };
            if let Err(e) = config::set_autostart(v) {
                toast(e);
            }
            u.set_autostart(config::autostart_enabled());
        });
    }

    {
        let w = ui.as_weak();
        let toast = toast.clone();
        ui.on_set_gpu_mode(move |mode| {
            let w2 = w.clone();
            let mode = mode.to_string();
            toast(t("Wachtwoord gevraagd voor GPU-modus…", "Password needed to change the GPU mode…").into());
            std::thread::spawn(move || {
                // Uit het pakket (/usr/lib) of via install-system.sh (/usr/local/lib).
                let script = ["/usr/lib/msi-center/msi-center-gpumode", "/usr/local/lib/msi-center/msi-center-gpumode"]
                    .into_iter()
                    .find(|p| std::path::Path::new(p).exists())
                    .unwrap_or_default();
                let ok = Command::new("pkexec")
                    .args([script, &mode])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(u) = w2.upgrade() {
                        u.set_toast(
                            if ok {
                                t("GPU-modus aangepast. Herstart om hem te gebruiken.", "GPU mode changed. Reboot to use it.")
                            } else {
                                t("GPU-modus niet gewijzigd.", "GPU mode not changed.")
                            }
                            .into(),
                        );
                        query_gpu_mode(u.as_weak());
                    }
                });
            });
        });
    }

    // Overzicht: 1x per seconde meten, maar alleen als het venster zichtbaar is.
    let mon = Rc::new(RefCell::new(monitor::Monitor::new()));
    let tick = {
        let w = ui.as_weak();
        let mon = mon.clone();
        move || {
            let Some(u) = w.upgrade() else { return };
            if !u.window().is_visible() || u.window().is_minimized() {
                return;
            }
            let s = mon.borrow_mut().sample();
            apply_snapshot(&u, s);
        }
    };
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_secs(1), tick.clone());
    // Eerste meting meteen, zodat het venster niet leeg opent.
    let first = mon.borrow_mut().sample();
    apply_snapshot(&ui, first);

    // Meetmodus: MSI_CENTER_BENCH=1 msi-center  -> toont opstarttijd en sluit af.
    let bench = Timer::default();
    if let Some(p) = std::env::var("MSI_CENTER_PAGE").ok().and_then(|p| p.parse().ok()) {
        ui.set_page(p);
    }
    if let Some(p) = std::env::var("MSI_CENTER_SECTION").ok().and_then(|p| p.parse().ok()) {
        ui.set_audio_section(p);
    }
    if std::env::var_os("MSI_CENTER_BENCH").is_some() {
        bench.start(TimerMode::SingleShot, Duration::from_millis(1), move || {
            println!("venster klaar na {} ms", started.elapsed().as_millis());
        });
    }

    audio.page_changed();
    ui.run().expect("app gestopt met fout");
    audio.shutdown();
}
