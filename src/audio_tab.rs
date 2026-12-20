//! Verbindt de Audio-tab met de Razer (headset.rs), andere headsets (hsctl.rs) en PipeWire (eq.rs).

use crate::eq::{self, Gains, Preset};
use crate::headset::{self, Event, Status};
use crate::hsctl::{self, Setting};
use crate::lighting::{Effect, Light, RAZER_GREEN};
use crate::lang::t;
use crate::{config, strings, tf, AppWindow, Audio, OtherHeadset, Theme};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub const PAGE: i32 = 5;
const PROFILES: usize = 3;
const LOW_BATTERY: u8 = 15;
const MAX_PRESETS: usize = 12;

pub fn profile_name(i: usize) -> &'static str {
    match i {
        0 => t("Gamen", "Gaming"),
        1 => t("Werk", "Work"),
        _ => t("Stil", "Silent"),
    }
}

type Toast = Rc<dyn Fn(String)>;

struct State {
    light: Light,
    current: Preset,
    on: bool,
    user: Vec<Preset>,
}

pub struct AudioTab {
    ui: slint::Weak<AppWindow>,
    toast: Toast,
    state: RefCell<State>,
    gains: Rc<VecModel<i32>>,
    lamps: Rc<VecModel<Color>>,
    headset: RefCell<Option<headset::Handle>>,
    audio: Sender<eq::Cmd>,
    /// Andere headsets; `None` als HeadsetControl er niet is.
    other: Option<Sender<hsctl::Cmd>>,
    other_status: RefCell<Option<hsctl::Status>>,
    /// Wat je zelf hebt gekozen; de meeste headsets kunnen dat niet teruglezen.
    chosen: RefCell<Vec<(Setting, i32)>>,
    outputs: RefCell<Vec<(String, String)>>,
    epoch: Instant,
    preview: Timer,
    poll: Timer,
    other_poll: Timer,
    warned: Cell<bool>,
}

thread_local! {
    // De werkthreads melden zich via de event-loop; daar is de tab bereikbaar.
    static TAB: RefCell<Option<Rc<AudioTab>>> = const { RefCell::new(None) };
}

fn with_tab(f: impl FnOnce(&Rc<AudioTab>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        let tab = TAB.with(|t| t.borrow().clone());
        if let Some(t) = tab {
            f(&t);
        }
    });
}

fn no_headset() -> OtherHeadset {
    OtherHeadset { battery: -1, chatmix: -1, sidetone: -2, lights: -2, sleep: -2, voice: -2, rotate: -2, preset: -2, ..Default::default() }
}

fn color(c: [u8; 3]) -> Color {
    Color::from_rgb_u8(c[0], c[1], c[2])
}

fn rgb(c: Color) -> [u8; 3] {
    [c.red(), c.green(), c.blue()]
}

/// Huidige EQ en eigen presets uit het instellingenbestand.
pub fn load_eq() -> (Preset, bool, Vec<Preset>) {
    let current = config::get("eq_current").and_then(|s| Preset::parse(&s)).unwrap_or_else(|| eq::builtins()[0].clone());
    let on = config::get("eq_on").as_deref() != Some("0");
    let user = config::get_all("eq_preset").iter().filter_map(|s| Preset::parse(s)).collect();
    (current, on, user)
}

/// Wat een profiel met de koptelefoon doet: naam van een EQ-preset en/of verlichting.
#[derive(Default, Clone, PartialEq, Debug)]
struct ProfileExtra {
    eq: Option<String>,
    light: Option<Light>,
}

impl ProfileExtra {
    fn load(i: usize) -> Self {
        match config::get(&format!("profile{i}")) {
            Some(s) => Self::parse(&s),
            None if i == 0 => ProfileExtra {
                eq: Some("Gamen".into()),
                light: Some(Light { effect: Effect::Static, color: RAZER_GREEN, brightness: 100 }),
            },
            None => Self::default(),
        }
    }
    /// Formaat: `static,#44D62C,100|Gamen` (leeg = niets veranderen)
    fn parse(s: &str) -> Self {
        let (l, e) = s.split_once('|').unwrap_or((s, ""));
        ProfileExtra { eq: (!e.is_empty()).then(|| e.to_string()), light: Light::parse(l) }
    }
    fn to_text(&self) -> String {
        format!("{}|{}", self.light.map(Light::to_text).unwrap_or_default(), self.eq.as_deref().unwrap_or(""))
    }
    fn describe(&self) -> String {
        let mut v = Vec::new();
        if let Some(e) = &self.eq {
            v.push(format!("EQ {}", eq::label(e)));
        }
        if let Some(l) = self.light {
            v.push(match l.effect {
                Effect::Device => t("verlichting standaard", "default lighting").to_string(),
                Effect::Static => tf!("vaste kleur #{:02X}{:02X}{:02X}", "static #{:02X}{:02X}{:02X}", l.color[0], l.color[1], l.color[2]),
                Effect::Breathe => t("ademen", "breathing").to_string(),
                Effect::Spectrum => "spectrum".to_string(),
                Effect::Wheel => t("golf", "wave").to_string(),
                Effect::Off => t("verlichting uit", "lighting off").to_string(),
            });
        }
        if v.is_empty() { t("Verandert niets aan de koptelefoon", "Does not change the headset").into() } else { v.join(" · ") }
    }
}

impl AudioTab {
    pub fn new(ui: &AppWindow, toast: Toast) -> Rc<Self> {
        let (current, on, user) = load_eq();
        let light = config::get("light").and_then(|s| Light::parse(&s)).unwrap_or_default();
        let epoch = Instant::now();
        let installed = eq::installed();

        let audio = eq::start(|s| with_tab(move |t| t.show_audio(s)));
        let headset = headset::Handle::start(light, installed, epoch, |e| {
            with_tab(move |t| match e {
                Event::Status(s) => t.show_status(s),
                Event::Failed(m) => (t.toast)(m.into()),
            })
        });

        let other = hsctl::start(|e| {
            with_tab(move |t| match e {
                hsctl::Event::Status(s) => t.show_other(s),
                hsctl::Event::Done(s, v, ok) => t.other_done(s, v, ok),
            })
        });

        let tab = Rc::new(AudioTab {
            ui: ui.as_weak(),
            toast,
            gains: Rc::new(VecModel::from(current.gains.to_vec())),
            lamps: Rc::new(VecModel::from(vec![Color::default(); crate::lighting::LAMPS])),
            state: RefCell::new(State { light, current, on, user }),
            headset: RefCell::new(headset),
            audio,
            other,
            other_status: RefCell::new(None),
            chosen: RefCell::default(),
            outputs: RefCell::default(),
            epoch,
            preview: Timer::default(),
            poll: Timer::default(),
            other_poll: Timer::default(),
            warned: Cell::new(false),
        });
        TAB.with(|t| *t.borrow_mut() = Some(tab.clone()));

        let a = ui.global::<Audio>();
        a.set_eq_installed(installed);
        a.set_razer_known(config::get("light").is_some() || (installed && eq::target() == eq::SINK));
        a.set_hs_missing(tab.other.is_none());
        a.set_hs(no_headset());
        tab.show_target();
        a.set_eq_gains(ModelRc::from(tab.gains.clone()));
        a.set_lamps(ModelRc::from(tab.lamps.clone()));
        a.set_eq_presets(strings(&eq::builtins().into_iter().map(|p| p.name).collect::<Vec<_>>()));
        tab.connect(&a);
        tab.show_light();
        tab.show_eq();
        tab.show_profiles();
        if tab.other.is_some() {
            // Eén keer per minuut is genoeg voor de batterij.
            let t = tab.clone();
            tab.other_poll.start(TimerMode::Repeated, Duration::from_secs(60), move || t.refresh_other());
        }
        tab
    }

    fn connect(self: &Rc<Self>, a: &Audio) {
        macro_rules! on {
            ($setter:ident, |$t:ident $(, $arg:ident: $ty:ty)*| $body:expr) => {{
                let $t = self.clone();
                a.$setter(move |$($arg: $ty),*| $body);
            }};
        }
        on!(on_page_changed, |t| t.page_changed());
        on!(on_set_effect, |t, e: SharedString| if let Some(effect) = Effect::parse(&e) {
            let l = Light { effect, ..t.state.borrow().light };
            t.set_light(l, true);
        });
        on!(on_set_color, |t, c: Color, save: bool| {
            let old = t.state.borrow().light;
            // Een kleur kiezen terwijl er geen kleureffect aan staat: dan wil je die kleur zien.
            let effect = if old.effect == Effect::Breathe { old.effect } else { Effect::Static };
            t.set_light(Light { effect, color: rgb(c), ..old }, save);
        });
        on!(on_set_brightness, |t, b: i32| {
            let l = Light { brightness: b.clamp(0, 100) as u8, ..t.state.borrow().light };
            t.set_light(l, true);
        });
        on!(on_accent_color, |t| if let Some(u) = t.ui.upgrade() {
            let l = Light { effect: Effect::Static, color: rgb(u.global::<Theme>().get_accent()), ..t.state.borrow().light };
            t.set_light(l, true);
        });
        on!(on_set_gain, |t, i: i32, v: i32, save: bool| t.set_gain(i as usize, v, save));
        on!(on_set_eq_on, |t, v: bool| {
            t.state.borrow_mut().on = v;
            t.eq_changed(true);
        });
        on!(on_choose_preset, |t, n: SharedString| {
            t.choose_preset(&n);
        });
        on!(on_save_preset, |t, n: SharedString| t.save_preset(&n));
        on!(on_rename_preset, |t, from: SharedString, to: SharedString| t.rename_preset(&from, &to));
        on!(on_delete_preset, |t, n: SharedString| t.delete_preset(&n));
        on!(on_set_sidetone, |t, v: bool| t.send(headset::Cmd::Sidetone(v)));
        on!(on_set_sidetone_level, |t, v: i32| t.send(headset::Cmd::SidetoneLevel(v as u8)));
        on!(on_set_sleep, |t, v: i32| t.send(headset::Cmd::Sleep(v as u8)));
        on!(on_hs_set, |t, key: SharedString, v: i32| if let (Some(s), Some(o)) = (Setting::parse(&key), &t.other) {
            let _ = o.send(hsctl::Cmd::Set(s, v));
        });
        on!(on_choose_output, |t, name: SharedString| t.choose_output(&name));
        on!(on_setup_eq, |t| t.setup_eq());
        on!(on_hw_eq_off, |t| t.send(headset::Cmd::HwEqOff));
        on!(on_make_default, |t| {
            let _ = t.audio.send(eq::Cmd::MakeDefault);
        });
        on!(on_set_volume, |t, v: i32| {
            let _ = t.audio.send(eq::Cmd::Volume(v));
        });
        on!(on_store_profile, |t, i: i32| t.store_profile(i as usize, false));
        on!(on_clear_profile, |t, i: i32| t.store_profile(i as usize, true));
        let gains = self.gains.clone();
        a.on_eq_path(move |w, h, pad, closed, _rev| {
            let mut g: Gains = [0; eq::BANDS];
            for (o, v) in g.iter_mut().zip(gains.iter()) {
                *o = v;
            }
            eq::path(&g, w, h, pad, closed).into()
        });
    }

    fn send(&self, c: headset::Cmd) {
        if let Some(h) = &*self.headset.borrow() {
            h.send(c);
        }
    }

    fn saved(&self, r: Result<(), String>) {
        if let Err(e) = r {
            (self.toast)(e);
        }
    }

    // ---------- Wat er op het scherm staat ----------

    /// Alleen meten en animeren als je de tab ook echt ziet.
    pub fn page_changed(self: &Rc<Self>) {
        let Some(u) = self.ui.upgrade() else { return };
        if u.get_page() != PAGE {
            self.poll.stop();
            self.preview.stop();
            return;
        }
        let _ = self.audio.send(eq::Cmd::Refresh);
        self.refresh_other();
        let t = self.clone();
        self.poll.start(TimerMode::Repeated, Duration::from_secs(3), move || {
            if t.ui.upgrade().is_some_and(|u| !u.window().is_minimized()) {
                let _ = t.audio.send(eq::Cmd::Refresh);
            }
        });
        self.show_light();
    }

    fn show_status(&self, s: Status) {
        let Some(u) = self.ui.upgrade() else { return };
        let a = u.global::<Audio>();
        let was_linked = a.get_link();
        a.set_dongle(s.present);
        a.set_access(s.access);
        a.set_link(s.link);
        a.set_battery(s.battery.map_or(-1, i32::from));
        a.set_charging(s.charging);
        a.set_mic(match s.mic_muted {
            None => -1,
            Some(muted) => muted as i32,
        });
        a.set_has_sidetone(s.sidetone.is_some() && s.sidetone_level.is_some());
        a.set_sidetone(s.sidetone.unwrap_or(false));
        a.set_sidetone_level(s.sidetone_level.map_or(0, i32::from));
        a.set_sleep(s.sleep.map_or(-1, i32::from));
        a.set_hw_eq(match (s.hw_eq, s.hw_curve) {
            (Some(7), _) => "Game",
            (Some(8), _) => "Music",
            (Some(9), _) => "Movie",
            (Some(headset::EQ_CUSTOM), Some(c)) if c != [0; 10] => "Custom",
            _ => "",
        }
        .into());
        if s.present {
            self.show_other(None);
            a.set_razer_known(true);
        }
        if was_linked != s.link && u.get_page() == PAGE {
            let _ = self.audio.send(eq::Cmd::Refresh);
        }
        self.warn_battery(s.battery, s.charging);
    }

    /// Eén melding bij 15 %; pas opnieuw na opladen.
    fn warn_battery(&self, battery: Option<u8>, charging: bool) {
        let Some(b) = battery else { return };
        if charging || b > LOW_BATTERY + 5 {
            self.warned.set(false);
        } else if b <= LOW_BATTERY && !self.warned.replace(true) {
            let _ = Command::new("notify-send")
                .args(["-a", "MSI Center", "-i", "audio-headphones", t("Koptelefoon bijna leeg", "Headset battery low")])
                .arg(tf!("Nog {b} %. Tijd om op te laden.", "{b} % left. Time to charge."))
                .spawn();
        }
    }

    fn show_audio(&self, s: eq::AudioState) {
        let Some(u) = self.ui.upgrade() else { return };
        let a = u.global::<Audio>();
        a.set_has_sink(s.present);
        a.set_is_default(s.default);
        a.set_volume(s.volume);
        a.set_eq_running(s.eq_running);
        // Alleen bij een verandering, anders wordt de lijst elke keer opnieuw opgebouwd.
        if *self.outputs.borrow() != s.outputs {
            let (names, labels): (Vec<String>, Vec<String>) = s.outputs.iter().cloned().unzip();
            *self.outputs.borrow_mut() = s.outputs;
            a.set_outputs(strings(&names));
            a.set_output_labels(strings(&labels));
            self.show_target();
        }
    }

    // ---------- Andere headsets ----------

    fn show_target(&self) {
        let Some(u) = self.ui.upgrade() else { return };
        let a = u.global::<Audio>();
        let target = eq::target();
        let label = self.outputs.borrow().iter().find(|(n, _)| *n == target).map(|(_, l)| l.clone());
        a.set_target_label(if target == eq::SINK { String::new() } else { label.unwrap_or_else(|| target.clone()) }.into());
        a.set_target(target.into());
    }

    /// De equalizer en het volume horen voortaan bij deze uitgang.
    fn choose_output(&self, name: &str) {
        if eq::target() == name {
            return;
        }
        if let Err(e) = eq::set_target(name) {
            (self.toast)(e);
            return;
        }
        self.show_target();
        if eq::installed() {
            self.setup_eq();
        } else {
            let _ = self.audio.send(eq::Cmd::Refresh);
        }
    }

    /// Niet nodig als de Razer er is: die bedienen we zelf.
    fn refresh_other(&self) {
        let razer = self.ui.upgrade().is_some_and(|u| u.global::<Audio>().get_dongle());
        if let (false, Some(o)) = (razer, &self.other) {
            let _ = o.send(hsctl::Cmd::Refresh);
        }
    }

    fn show_other(&self, s: Option<hsctl::Status>) {
        let Some(u) = self.ui.upgrade() else { return };
        let a = u.global::<Audio>();
        let s = s.filter(|_| !a.get_dongle());
        if s.as_ref().map(|s| &s.name) != self.other_status.borrow().as_ref().map(|s| &s.name) {
            self.chosen.borrow_mut().clear();
        }
        a.set_hs(s.as_ref().map_or_else(no_headset, |s| {
            // -2 = kan niet, -1 = kan wel maar stand onbekend
            let pick = |k: Setting, read: Option<i32>| {
                if !s.can(k) {
                    return -2;
                }
                let own = self.chosen.borrow().iter().find(|(c, _)| *c == k).map(|(_, v)| *v);
                read.or(own).unwrap_or(-1)
            };
            OtherHeadset {
                name: s.name.as_str().into(),
                battery: s.battery.map_or(-1, i32::from),
                charging: s.charging,
                chatmix: s.chatmix.unwrap_or(-1),
                sidetone: pick(Setting::Sidetone, s.sidetone),
                lights: pick(Setting::Lights, None),
                sleep: pick(Setting::Sleep, None),
                voice: pick(Setting::Voice, None),
                rotate: pick(Setting::Rotate, None),
                presets: if s.can(Setting::Preset) { s.presets } else { 0 },
                preset: pick(Setting::Preset, s.preset),
            }
        }));
        if let Some(s) = &s {
            self.warn_battery(s.battery, s.charging);
        }
        *self.other_status.borrow_mut() = s;
    }

    fn other_done(&self, k: Setting, v: i32, ok: bool) {
        if ok {
            let mut c = self.chosen.borrow_mut();
            c.retain(|(x, _)| *x != k);
            c.push((k, v));
        } else {
            (self.toast)(t("De headset heeft dit niet aangenomen. Staat hij aan?", "The headset did not accept this. Is it turned on?").into());
        }
        let mut s = self.other_status.borrow().clone();
        if let Some(s) = s.as_mut().filter(|_| ok) {
            match k {
                Setting::Sidetone => s.sidetone = s.sidetone.map(|_| v),
                Setting::Preset => s.preset = s.preset.map(|_| v),
                _ => {}
            }
        }
        self.show_other(s);
    }

    fn show_light(self: &Rc<Self>) {
        let Some(u) = self.ui.upgrade() else { return };
        let l = self.state.borrow().light;
        let a = u.global::<Audio>();
        a.set_effect(l.effect.name().into());
        a.set_light_color(color(l.color));
        a.set_brightness(l.brightness as i32);
        self.draw_lamps();
        if l.effect.animated() && u.get_page() == PAGE {
            let t = self.clone();
            self.preview.start(TimerMode::Repeated, Duration::from_millis(80), move || {
                if t.ui.upgrade().is_some_and(|u| !u.window().is_minimized()) {
                    t.draw_lamps();
                }
            });
        } else {
            self.preview.stop();
        }
    }

    fn draw_lamps(&self) {
        let frame = self.state.borrow().light.frame(self.epoch.elapsed().as_secs_f32());
        for (i, c) in frame.into_iter().enumerate() {
            let c = color(c);
            if self.lamps.row_data(i) != Some(c) {
                self.lamps.set_row_data(i, c);
            }
        }
    }

    fn show_eq(&self) {
        let Some(u) = self.ui.upgrade() else { return };
        let s = self.state.borrow();
        for (i, g) in s.current.gains.iter().enumerate() {
            if self.gains.row_data(i) != Some(*g) {
                self.gains.set_row_data(i, *g);
            }
        }
        let a = u.global::<Audio>();
        a.set_eq_on(s.on);
        a.set_eq_preset(s.current.name.as_str().into());
        a.set_eq_label(eq::label(&s.current.name).into());
        a.set_eq_labels(strings(&eq::builtins().iter().map(|p| eq::label(&p.name).to_string()).collect::<Vec<_>>()));
        a.set_eq_user(strings(&s.user.iter().map(|p| p.name.clone()).collect::<Vec<_>>()));
        a.set_eq_rev(a.get_eq_rev().wrapping_add(1));
    }

    fn show_profiles(&self) {
        let Some(u) = self.ui.upgrade() else { return };
        let v: Vec<String> = (0..PROFILES).map(|i| ProfileExtra::load(i).describe()).collect();
        u.global::<Audio>().set_profiles(strings(&v));
    }

    // ---------- Verlichting ----------

    fn set_light(self: &Rc<Self>, l: Light, save: bool) {
        self.state.borrow_mut().light = l;
        self.send(headset::Cmd::Light(l));
        self.show_light();
        if save {
            self.saved(config::set("light", &l.to_text()));
        }
    }

    // ---------- Equalizer ----------

    fn eq_changed(&self, save: bool) {
        let (current, on) = {
            let s = self.state.borrow();
            (s.current.clone(), s.on)
        };
        self.show_eq();
        if eq::installed() {
            let _ = self.audio.send(eq::Cmd::Live(current.clone(), on));
            if save {
                self.saved(eq::write_conf(&current, on));
            }
        }
        if save {
            self.saved(config::set("eq_current", &current.to_text()));
            self.saved(config::set("eq_on", if on { "1" } else { "0" }));
        }
    }

    /// Knop "Stel in", of na een andere uitgang: schrijft het EQ-bestand en zet het PipeWire-filter aan.
    fn setup_eq(&self) {
        let (current, on) = {
            let s = self.state.borrow();
            (s.current.clone(), s.on)
        };
        if let Err(e) = eq::write_conf(&current, on) {
            (self.toast)(e);
            return;
        }
        std::thread::spawn(|| {
            let ok = eq::activate();
            with_tab(move |tab| {
                let Some(u) = tab.ui.upgrade() else { return };
                let a = u.global::<Audio>();
                a.set_eq_installed(true);
                // Niet twee equalizers over elkaar.
                if !matches!(a.get_hw_eq().as_str(), "" | "Custom") {
                    tab.send(headset::Cmd::HwEqOff);
                }
                let _ = tab.audio.send(eq::Cmd::Refresh);
                (tab.toast)(
                    if ok { t("Equalizer ingesteld", "Equalizer is ready") } else { t("Het PipeWire-filter kon niet worden gestart", "Could not start the PipeWire filter") }
                        .into(),
                );
            });
        });
    }

    pub fn language_changed(&self) {
        self.show_eq();
        self.show_profiles();
    }

    fn set_gain(&self, i: usize, v: i32, save: bool) {
        {
            let mut s = self.state.borrow_mut();
            let Some(g) = s.current.gains.get_mut(i) else { return };
            let v = v.clamp(-eq::MAX, eq::MAX);
            if *g != v {
                *g = v;
                s.current.name.clear(); // aangepast, dus geen preset meer
            } else if !save {
                return;
            }
        }
        self.eq_changed(save);
    }

    fn find_preset(&self, name: &str) -> Option<Preset> {
        let s = self.state.borrow();
        eq::builtins().into_iter().chain(s.user.iter().cloned()).find(|p| p.name == name)
    }

    fn choose_preset(&self, name: &str) -> bool {
        let Some(p) = self.find_preset(name) else { return false };
        {
            let mut s = self.state.borrow_mut();
            s.current = p;
            s.on = true;
        }
        self.eq_changed(true);
        true
    }

    /// Controleert een nieuwe naam; `None` met een melding als hij niet kan.
    fn clean_name(&self, name: &str) -> Option<String> {
        let n: String = name.chars().filter(|c| !c.is_control() && *c != '|').take(24).collect();
        let n = n.trim().to_string();
        if n.is_empty() {
            return None;
        }
        if self.find_preset(&n).is_some() || eq::builtins().iter().any(|p| eq::label(&p.name) == n) {
            (self.toast)(tf!("Er is al een preset \"{n}\"", "There is already a preset \"{n}\""));
            return None;
        }
        Some(n)
    }

    fn save_user(&self) {
        let v: Vec<String> = self.state.borrow().user.iter().map(Preset::to_text).collect();
        self.saved(config::set_all("eq_preset", &v));
    }

    fn save_preset(&self, name: &str) {
        let Some(n) = self.clean_name(name) else { return };
        if self.state.borrow().user.len() >= MAX_PRESETS {
            (self.toast)(tf!("Je kunt {MAX_PRESETS} eigen presets bewaren. Verwijder er eerst een.", "You can keep {MAX_PRESETS} presets. Delete one first."));
            return;
        }
        {
            let mut s = self.state.borrow_mut();
            s.current.name = n.clone();
            let p = s.current.clone();
            s.user.push(p);
        }
        self.save_user();
        self.eq_changed(true);
        (self.toast)(tf!("Preset \"{n}\" opgeslagen", "Preset \"{n}\" saved"));
    }

    fn rename_preset(&self, from: &str, to: &str) {
        if from == to.trim() {
            return;
        }
        let Some(n) = self.clean_name(to) else { return };
        {
            let mut s = self.state.borrow_mut();
            let Some(p) = s.user.iter_mut().find(|p| p.name == from) else { return };
            p.name = n.clone();
            if s.current.name == from {
                s.current.name = n.clone();
            }
        }
        // Profielen verwijzen naar de naam.
        for i in 0..PROFILES {
            let mut x = ProfileExtra::load(i);
            if x.eq.as_deref() == Some(from) {
                x.eq = Some(n.clone());
                self.saved(config::set(&format!("profile{i}"), &x.to_text()));
            }
        }
        self.save_user();
        self.eq_changed(true);
        self.show_profiles();
    }

    fn delete_preset(&self, name: &str) {
        {
            let mut s = self.state.borrow_mut();
            s.user.retain(|p| p.name != name);
            if s.current.name == name {
                s.current.name.clear(); // de klank blijft, alleen de naam is weg
            }
        }
        for i in 0..PROFILES {
            let mut x = ProfileExtra::load(i);
            if x.eq.as_deref() == Some(name) {
                x.eq = None;
                self.saved(config::set(&format!("profile{i}"), &x.to_text()));
            }
        }
        self.save_user();
        self.eq_changed(true);
        self.show_profiles();
        (self.toast)(tf!("Preset \"{name}\" verwijderd", "Preset \"{name}\" deleted"));
    }

    // ---------- Profielen ----------

    pub fn apply_profile(self: &Rc<Self>, i: usize) {
        let x = ProfileExtra::load(i);
        if let Some(e) = &x.eq {
            self.choose_preset(e);
        }
        if let Some(l) = x.light {
            self.set_light(l, true);
        }
    }

    fn store_profile(&self, i: usize, clear: bool) {
        if i >= PROFILES {
            return;
        }
        let name = profile_name(i);
        let x = if clear {
            ProfileExtra::default()
        } else {
            let s = self.state.borrow();
            if s.current.name.is_empty() {
                (self.toast)(t("Je EQ is aangepast. Sla hem eerst op als preset (Audio-tab).", "Your EQ was changed. Save it as a preset first (Audio tab).").into());
                return;
            }
            ProfileExtra { eq: Some(s.current.name.clone()), light: Some(s.light) }
        };
        self.saved(config::set(&format!("profile{i}"), &x.to_text()));
        self.show_profiles();
        (self.toast)(if clear {
            tf!("{name} verandert niets meer aan de koptelefoon", "{name} no longer changes the headset")
        } else {
            tf!("Huidige EQ en verlichting bewaard bij {name}", "Current EQ and lighting saved with {name}")
        });
    }

    pub fn shutdown(&self) {
        if let Some(mut h) = self.headset.borrow_mut().take() {
            h.quit();
        }
    }
}

/// `msi-center --eq-remove`: haalt de equalizer weg (voor het verwijderen van het pakket).
pub fn remove_eq() -> i32 {
    match eq::remove() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// `msi-center --eq-install [--mijn-eq]`: schrijft de PipeWire-configuratie (gebruikt door install.sh).
pub fn install_eq(with_mijn_eq: bool) -> i32 {
    let (mut current, on, mut user) = load_eq();
    let mine = eq::mijn_eq();
    if with_mijn_eq && !user.iter().any(|p| p.name == mine.name) {
        user.push(mine.clone());
        current = mine;
        let v: Vec<String> = user.iter().map(Preset::to_text).collect();
        if let Err(e) = config::set_all("eq_preset", &v).and_then(|_| config::set("eq_current", &current.to_text())) {
            eprintln!("{e}");
            return 1;
        }
    }
    match eq::write_conf(&current, on) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_text() {
        let x = ProfileExtra {
            eq: Some("Mijn EQ".into()),
            light: Some(Light { effect: Effect::Wheel, color: [1, 2, 3], brightness: 50 }),
        };
        assert_eq!(ProfileExtra::parse(&x.to_text()), x);
        assert_eq!(ProfileExtra::parse(&ProfileExtra::default().to_text()), ProfileExtra::default());
    }

    #[test]
    fn accent_is_valid() {
        assert!(crate::parse_hex(config::DEFAULT_ACCENT).is_some());
    }
}
