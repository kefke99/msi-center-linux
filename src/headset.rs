//! Razer Barracuda X Chroma (USB 1532:0574) via /dev/hidraw, zonder root en zonder daemon.
//!
//! Er worden alleen commando's verstuurd die voor precies dit apparaat bekend zijn:
//! - Instellingen (rapport 0x02): https://github.com/openrazer/openrazer/issues/2704
//!   (opgenomen verkeer van Synapse), zelfde opbouw als Godera3/razer-headset-linux (MIT),
//!   headset/headset/protocol.py.
//! - Verlichting (rapporten 0x34 en 0x36): de HID LampArray-standaard, HID Usage Tables 1.6
//!   hoofdstuk 26. OpenRGB stuurt dit apparaat op dezelfde manier aan (HIDLampArrayController).
//!
//! Alle code draait in één thread die alleen bestaat zolang het venster open is.

use crate::lang::t;
use crate::tf;
use crate::lighting::{Effect, Light, Rgb, LAMPS};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const HID_ID: &str = "HID_ID=0003:00001532:00000574";
const DESCRIPTOR_LEN: usize = 518;

const BATTERY: u8 = 0x21;
const CHARGING: u8 = 0x2A;
const EQ_PRESET: u8 = 0x13;
const EQ_CURVE: u8 = 0x15;
const SIDETONE: u8 = 0x18;
const SIDETONE_LEVEL: u8 = 0x19;
const SLEEP: u8 = 0x2C;
const LINK: u8 = 0x20;
const MIC_MUTED: u8 = 0x55;

pub const EQ_CUSTOM: u8 = 0xFF;
pub const SIDETONE_MAX: u8 = 15;

const REPLY_TIMEOUT: Duration = Duration::from_millis(700);
const FRAME: Duration = Duration::from_millis(40);
/// De koptelefoon geeft zelf aan (rapport 0x31) dat er minstens 20 ms tussen twee beelden moet zitten.
const MIN_GAP: Duration = Duration::from_millis(20);
/// Zonder verbinding: zo vaak opnieuw vragen of de koptelefoon er is.
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Status {
    /// De USB-dongle zit erin.
    pub present: bool,
    /// De udev-regel is geïnstalleerd (we mogen het apparaat openen).
    pub access: bool,
    /// De koptelefoon staat aan en is via 2.4 GHz verbonden.
    pub link: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    pub mic_muted: Option<bool>,
    pub sidetone: Option<bool>,
    pub sidetone_level: Option<u8>,
    /// Automatisch uit na zoveel minuten (0 = nooit).
    pub sleep: Option<u8>,
    /// EQ-stand in de koptelefoon zelf.
    pub hw_eq: Option<u8>,
    pub hw_curve: Option<[i8; 10]>,
}

impl Status {
    fn unlink(&mut self) {
        *self = Status { present: self.present, access: self.access, ..Default::default() };
    }

    fn apply(&mut self, m: &Message) {
        let v = m.data[0];
        match m.prop {
            LINK => {
                if v == 0 {
                    self.unlink()
                } else {
                    self.link = true
                }
            }
            BATTERY if v <= 100 => self.battery = Some(v),
            CHARGING if v <= 1 => self.charging = v == 1,
            MIC_MUTED if v <= 1 => self.mic_muted = Some(v == 1),
            SIDETONE if v <= 1 => self.sidetone = Some(v == 1),
            SIDETONE_LEVEL if v <= SIDETONE_MAX => self.sidetone_level = Some(v),
            SLEEP => self.sleep = Some(v),
            EQ_PRESET => self.hw_eq = Some(v),
            EQ_CURVE if m.data.len() == 10 => {
                let mut c = [0i8; 10];
                for (o, b) in c.iter_mut().zip(&m.data) {
                    *o = *b as i8;
                }
                self.hw_curve = Some(c);
            }
            _ => {}
        }
    }
}

// ---------- Protocol ----------

fn xor(data: &[u8]) -> u8 {
    data.iter().fold(0, |a, b| a ^ b)
}

/// Vraag (geen data) of instelling (met data). Alleen bekende eigenschappen en waarden.
fn request(prop: u8, data: Option<&[u8]>) -> Option<[u8; 64]> {
    if let Some(d) = data {
        let ok = match (prop, d) {
            (EQ_PRESET, [v]) => *v == EQ_CUSTOM,
            (SIDETONE, [v]) => *v <= 1,
            (SIDETONE_LEVEL, [v]) => *v <= SIDETONE_MAX,
            (SLEEP, [v]) => matches!(v, 0 | 15 | 30),
            _ => false,
        };
        if !ok {
            return None;
        }
    }
    let d = data.unwrap_or(&[]);
    let mut b = [0u8; 64];
    b[0] = 0x02;
    b[2] = 0x60;
    b[6] = 4 + d.len() as u8;
    b[9] = 0x80;
    b[10] = if data.is_some() { prop | 0x80 } else { prop };
    b[12] = d.len() as u8;
    b[13..13 + d.len()].copy_from_slice(d);
    b[62] = xor(&b[..62]);
    Some(b)
}

#[derive(Debug, PartialEq)]
struct Message {
    reply: bool,
    prop: u8,
    data: Vec<u8>,
}

fn parse(b: &[u8]) -> Option<Message> {
    if b.len() != 64 || b[0] != 0x02 || b[2] != 0x60 || b[8] != 0x80 || b[9] != 0x80 {
        return None;
    }
    let n = b[12] as usize;
    if !(n == 1 || n == 10) || xor(&b[1..62]) != b[62] {
        return None;
    }
    let reply = match (b[1], b[11]) {
        (0x02, 0x01) => true,
        (0x0A, 0x02) => false,
        _ => return None,
    };
    Some(Message { reply, prop: b[10], data: b[13..13 + n].to_vec() })
}

/// LampMultiUpdate: alle zes zones in één rapport (losse rapporten negeert dit apparaat).
fn lamp_report(colors: &[Rgb; LAMPS]) -> [u8; 51] {
    let mut b = [0u8; 51];
    b[0] = 0x34;
    b[1] = LAMPS as u8;
    b[2] = 1; // in één keer tonen
    for (i, c) in colors.iter().enumerate() {
        b[3 + 2 * i] = i as u8;
        b[19 + 4 * i..22 + 4 * i].copy_from_slice(c);
        b[22 + 4 * i] = 255;
    }
    b
}

// ---------- Apparaat ----------

enum Found {
    None,
    NoAccess,
    Open(Device),
}

struct Device {
    file: File,
    pending: Vec<Message>,
    gone: bool,
}

fn poll(fds: &mut [libc::pollfd], timeout: Duration) {
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    // SAFETY: geldige slice met bijbehorende lengte.
    unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms) };
}

fn pollfd(fd: RawFd) -> libc::pollfd {
    libc::pollfd { fd, events: libc::POLLIN, revents: 0 }
}

impl Device {
    fn find() -> Found {
        let Ok(dir) = fs::read_dir("/sys/class/hidraw") else { return Found::None };
        for e in dir.flatten() {
            let p = e.path().join("device");
            let uevent = fs::read_to_string(p.join("uevent")).unwrap_or_default();
            if !uevent.lines().any(|l| l == HID_ID) {
                continue;
            }
            // Andere firmware met een andere indeling? Dan sturen we niets.
            if fs::read(p.join("report_descriptor")).map(|d| d.len()).ok() != Some(DESCRIPTOR_LEN) {
                continue;
            }
            let dev = std::path::Path::new("/dev").join(e.file_name());
            return match OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(dev)
            {
                Ok(file) => Found::Open(Device { file, pending: Vec::new(), gone: false }),
                Err(_) => Found::NoAccess,
            };
        }
        Found::None
    }

    /// Leest alles wat klaarstaat.
    fn drain(&mut self) {
        let mut buf = [0u8; 64];
        for _ in 0..256 {
            match self.file.read(&mut buf) {
                Ok(0) => {
                    self.gone = true;
                    return;
                }
                Ok(n) => self.pending.extend(parse(&buf[..n])),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => {
                    self.gone |= e.kind() != ErrorKind::WouldBlock;
                    return;
                }
            }
        }
    }

    fn send(&mut self, report: &[u8]) -> bool {
        match self.file.write(report) {
            Ok(n) => n == report.len(),
            Err(e) => {
                self.gone |= e.raw_os_error() == Some(libc::ENODEV);
                false
            }
        }
    }

    fn get(&mut self, prop: u8) -> Option<Vec<u8>> {
        self.drain();
        let report = request(prop, None)?;
        if self.gone || !self.send(&report) {
            return None;
        }
        let end = Instant::now() + REPLY_TIMEOUT;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || self.gone {
                return None;
            }
            poll(&mut [pollfd(self.file.as_raw_fd())], left);
            self.drain();
            if let Some(i) = self.pending.iter().position(|m| m.reply && m.prop == prop) {
                let data = self.pending[i].data.clone();
                return Some(data); // blijft in `pending`, zodat de status wordt bijgewerkt
            }
        }
    }

    /// Stelt iets in en leest het terug: alleen `true` als de koptelefoon het echt overnam.
    fn set(&mut self, prop: u8, value: u8) -> bool {
        let Some(report) = request(prop, Some(&[value])) else { return false };
        match self.get(prop) {
            None => return false, // geen antwoord, dan ook niets versturen
            Some(v) if v == [value] => return true,
            Some(_) => {}
        }
        self.pending.retain(|m| m.prop != prop);
        if !self.send(&report) {
            return false;
        }
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(80));
            if self.get(prop).as_deref() == Some(&[value]) {
                return true;
            }
            self.pending.retain(|m| m.prop != prop);
        }
        false
    }

    /// HIDIOCSFEATURE
    fn feature(&mut self, data: &mut [u8]) -> bool {
        let req = (3u64 << 30) | ((data.len() as u64) << 16) | ((b'H' as u64) << 8) | 0x06;
        // SAFETY: de kernel leest precies data.len() bytes, zoals in `req` staat.
        let r = unsafe { libc::ioctl(self.file.as_raw_fd(), req as _, data.as_mut_ptr()) };
        if r < 0 {
            self.gone |= std::io::Error::last_os_error().raw_os_error() == Some(libc::ENODEV);
        }
        r >= 0
    }

    /// true = de app bepaalt de kleuren, false = de koptelefoon zelf.
    fn lamp_control(&mut self, host: bool) -> bool {
        self.feature(&mut [0x36, if host { 0 } else { 1 }])
    }

    fn lamps(&mut self, colors: &[Rgb; LAMPS]) -> bool {
        self.feature(&mut lamp_report(colors))
    }
}

// ---------- Thread ----------

pub enum Cmd {
    Light(Light),
    Sidetone(bool),
    SidetoneLevel(u8),
    /// Minuten: 0, 15 of 30.
    Sleep(u8),
    /// EQ in de koptelefoon uit (stand "Custom"), zodat alleen de app-EQ werkt.
    HwEqOff,
    Quit,
}

pub enum Event {
    Status(Status),
    Failed(&'static str),
}

pub struct Handle {
    tx: Sender<Cmd>,
    wake: Arc<File>,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    /// `manage_hw_eq`: zet bij verbinden de EQ in de koptelefoon zelf uit.
    pub fn start(light: Light, manage_hw_eq: bool, epoch: Instant, emit: impl Fn(Event) + Send + 'static) -> Option<Self> {
        // SAFETY: eventfd geeft een nieuwe fd of -1.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return None;
        }
        // SAFETY: fd is nieuw en van ons.
        let wake = Arc::new(File::from(unsafe { OwnedFd::from_raw_fd(fd) }));
        let (tx, rx) = channel();
        let w = wake.clone();
        let thread = std::thread::Builder::new()
            .name("headset".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                Worker {
                    rx,
                    wake: w,
                    dev: None,
                    status: Status::default(),
                    sent: None,
                    light,
                    host_control: false,
                    last_frame: None,
                    last_sent: None,
                    manage_hw_eq,
                    epoch,
                    emit: Box::new(emit),
                }
                .run()
            })
            .ok()?;
        Some(Handle { tx, wake, thread: Some(thread) })
    }

    pub fn send(&self, c: Cmd) {
        if self.tx.send(c).is_ok() {
            let _ = (&*self.wake).write(&1u64.to_ne_bytes());
        }
    }

    pub fn quit(&mut self) {
        self.send(Cmd::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Worker {
    rx: Receiver<Cmd>,
    wake: Arc<File>,
    dev: Option<Device>,
    status: Status,
    sent: Option<Status>,
    light: Light,
    host_control: bool,
    last_frame: Option<[Rgb; LAMPS]>,
    last_sent: Option<Instant>,
    manage_hw_eq: bool,
    epoch: Instant,
    emit: Box<dyn Fn(Event) + Send>,
}

/// Meldingen van udev over in- en uitpluggen (zelfde bron als `udevadm monitor --udev`).
fn udev_socket() -> Option<OwnedFd> {
    // SAFETY: standaard socket + bind met een volledig ingevulde sockaddr_nl.
    unsafe {
        let fd = libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            libc::NETLINK_KOBJECT_UEVENT,
        );
        if fd < 0 {
            return None;
        }
        let fd = OwnedFd::from_raw_fd(fd);
        let mut addr: libc::sockaddr_nl = std::mem::zeroed();
        addr.nl_family = libc::AF_NETLINK as _;
        addr.nl_groups = 2; // na de udev-regels, dus de rechten kloppen dan al
        let r = libc::bind(
            fd.as_raw_fd(),
            &addr as *const _ as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_nl>() as _,
        );
        (r == 0).then_some(fd)
    }
}

fn hidraw_changed(fd: RawFd) -> bool {
    let mut buf = [0u8; 8192];
    let mut hit = false;
    loop {
        // SAFETY: schrijft hooguit buf.len() bytes.
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n <= 0 {
            return hit;
        }
        hit |= buf[..n as usize].windows(16).any(|w| w == b"SUBSYSTEM=hidraw");
    }
}

impl Worker {
    fn run(mut self) {
        let udev = udev_socket();
        self.rescan();
        let mut retry = Instant::now() + RETRY;
        loop {
            self.publish();
            let animate = self.status.link && self.light.effect.animated();
            let timeout = if animate {
                FRAME
            } else if self.dev.is_some() && !self.status.link {
                retry.saturating_duration_since(Instant::now())
            } else {
                Duration::from_secs(3600)
            };
            let mut fds = [
                pollfd(self.wake.as_raw_fd()),
                pollfd(udev.as_ref().map_or(-1, |f| f.as_raw_fd())),
                pollfd(self.dev.as_ref().map_or(-1, |d| d.file.as_raw_fd())),
            ];
            poll(&mut fds, timeout);

            if fds[0].revents != 0 {
                let _ = (&*self.wake).read(&mut [0u8; 8]);
                if !self.commands() {
                    self.leave();
                    return;
                }
            }
            if fds[1].revents != 0 && udev.as_ref().is_some_and(|f| hidraw_changed(f.as_raw_fd())) {
                self.rescan();
            }
            if fds[2].revents != 0 {
                if let Some(d) = &mut self.dev {
                    d.drain();
                }
            }
            let was = self.status.link;
            self.absorb();
            if self.dev.as_ref().is_some_and(|d| d.gone) {
                self.rescan();
            } else if self.dev.is_some() && !self.status.link && Instant::now() >= retry {
                self.sync();
                retry = Instant::now() + RETRY;
            } else if !was && self.status.link {
                self.sync(); // net aangezet
            }
            if !self.status.link && was {
                retry = Instant::now() + RETRY;
            }
            if self.status.link && self.light.effect.animated() {
                self.paint();
            }
        }
    }

    fn publish(&mut self) {
        if self.sent.as_ref() != Some(&self.status) {
            self.sent = Some(self.status.clone());
            (self.emit)(Event::Status(self.status.clone()));
        }
    }

    /// Verwerkt ontvangen berichten in de status.
    fn absorb(&mut self) {
        if let Some(d) = &mut self.dev {
            for m in d.pending.drain(..) {
                self.status.apply(&m);
            }
        }
    }

    fn rescan(&mut self) {
        // Nog steeds hetzelfde, werkende apparaat? Dan niets doen.
        if let Some(d) = &mut self.dev {
            d.drain();
            if !d.gone {
                return;
            }
        }
        self.dev = None;
        self.status = Status::default();
        match Device::find() {
            Found::None => {}
            Found::NoAccess => self.status.present = true,
            Found::Open(d) => {
                self.dev = Some(d);
                self.status.present = true;
                self.status.access = true;
                self.sync();
            }
        }
    }

    /// Vraagt de volledige stand op en zet de verlichting terug.
    fn sync(&mut self) {
        self.host_control = false;
        self.last_frame = None;
        let manage = self.manage_hw_eq;
        let Some(d) = &mut self.dev else { return };
        // De eerste vraag bepaalt of de koptelefoon er is (uit of op Bluetooth = geen antwoord).
        let alive = d.get(BATTERY).is_some() || d.get(BATTERY).is_some();
        if alive {
            for p in [CHARGING, SIDETONE, SIDETONE_LEVEL, SLEEP, EQ_PRESET] {
                d.get(p);
            }
            if manage {
                d.set(EQ_PRESET, EQ_CUSTOM);
            }
            d.get(EQ_CURVE);
        }
        self.absorb();
        if !alive {
            self.status.unlink();
            return;
        }
        self.status.link = true;
        self.paint();
    }

    /// Stuurt het huidige beeld, maar alleen als er iets verandert.
    fn paint(&mut self) {
        if self.light.effect == Effect::Device || !self.status.link {
            return;
        }
        let frame = self.light.frame(self.epoch.elapsed().as_secs_f32());
        let Some(d) = &mut self.dev else { return };
        if !self.host_control {
            self.host_control = d.lamp_control(true);
            self.last_frame = None;
        }
        if self.host_control && self.last_frame != Some(frame) {
            if let Some(t) = self.last_sent {
                std::thread::sleep(MIN_GAP.saturating_sub(t.elapsed()));
            }
            if d.lamps(&frame) {
                self.last_frame = Some(frame);
            }
            self.last_sent = Some(Instant::now());
        }
    }

    fn set(&mut self, prop: u8, value: u8, failed: &'static str) {
        let ok = self.status.link && self.dev.as_mut().is_some_and(|d| d.set(prop, value));
        self.absorb();
        if !ok {
            (self.emit)(Event::Failed(failed));
            self.sent = None; // scherm weer gelijkzetten aan de echte stand
        }
    }

    /// Geeft `false` terug als de app stopt.
    fn commands(&mut self) -> bool {
        let mut light = None;
        let mut level = None;
        while let Ok(c) = self.rx.try_recv() {
            match c {
                // Tijdens slepen telt alleen de laatste waarde.
                Cmd::Light(l) => light = Some(l),
                Cmd::SidetoneLevel(v) => level = Some(v),
                Cmd::Sidetone(on) => self.set(SIDETONE, on as u8, t("Sidetone kon niet worden aangepast", "Could not change sidetone")),
                Cmd::Sleep(v) => self.set(SLEEP, v, t("Automatisch uitschakelen kon niet worden aangepast", "Could not change automatic power-off")),
                Cmd::HwEqOff => self.set(EQ_PRESET, EQ_CUSTOM, t("EQ in de koptelefoon kon niet worden uitgezet", "Could not turn off the EQ in the headset")),
                Cmd::Quit => return false,
            }
        }
        if let Some(v) = level {
            self.set(SIDETONE_LEVEL, v, t("Sidetone kon niet worden aangepast", "Could not change sidetone"));
        }
        if let Some(l) = light {
            self.light = l;
            if l.effect == Effect::Device {
                if let (true, Some(d)) = (self.status.link, &mut self.dev) {
                    d.lamp_control(false);
                }
                self.host_control = false;
            } else {
                self.paint();
            }
        }
        true
    }

    /// Een bewegend effect stopt met de app: laat dan de gekozen vaste kleur achter.
    fn leave(&mut self) {
        if self.light.effect.animated() {
            self.light.effect = Effect::Static;
            self.paint();
        }
    }
}

// ---------- Opdrachtregel ----------

/// `msi-center --headset`: toont de stand, verandert niets.
pub fn print_status() -> i32 {
    let mut d = match Device::find() {
        Found::None => {
            println!("{}", t("Koptelefoon niet gevonden: zit de USB-dongle erin?", "Headset not found: is the USB dongle plugged in?"));
            return 1;
        }
        Found::NoAccess => {
            println!("{}", t("Dongle gevonden, maar geen toegang. Installeer eerst het systeemdeel.", "Dongle found, but no access. Install the system part first."));
            return 1;
        }
        Found::Open(d) => d,
    };
    let mut s = Status::default();
    for p in [BATTERY, CHARGING, SIDETONE, SIDETONE_LEVEL, EQ_PRESET, EQ_CURVE, SLEEP] {
        let v = d.get(p);
        if p == BATTERY && v.is_none() {
            println!("{}", t("Dongle gevonden, maar de koptelefoon antwoordt niet (uit of op Bluetooth).", "Dongle found, but the headset does not answer (off or on Bluetooth)."));
            return 1;
        }
    }
    for m in &d.pending {
        s.apply(m);
    }
    println!("{}", tf!("Batterij: {:?} %, opladen: {}", "Battery: {:?} %, charging: {}", s.battery, s.charging));
    println!("{}", tf!("Sidetone: {:?}, niveau {:?} van {SIDETONE_MAX}", "Sidetone: {:?}, level {:?} of {SIDETONE_MAX}", s.sidetone, s.sidetone_level));
    println!("{}", tf!("Automatisch uit na: {:?} minuten (0 = nooit)", "Automatic power-off after: {:?} minutes (0 = never)", s.sleep));
    println!("{}", tf!("EQ in koptelefoon: {:02X?}, curve {:?}", "EQ in headset: {:02X?}, curve {:?}", s.hw_eq, s.hw_curve));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let mut v: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.resize(64, 0);
        v
    }

    // Echte pakketten van dit apparaat, zoals opgenomen in itayavra/batterywatch
    // (contents/bin/tests/test_read_hid_devices.py).
    #[test]
    fn battery_request_matches_capture() {
        let mut want = hex("02 00 60 00 00 00 04 00 00 80 21");
        want[62] = 0xC7;
        assert_eq!(request(BATTERY, None).unwrap().to_vec(), want);
        let mut want = hex("02 00 60 00 00 00 04 00 00 80 2A");
        want[62] = 0xCC;
        assert_eq!(request(CHARGING, None).unwrap().to_vec(), want);
    }

    #[test]
    fn battery_reply_matches_capture() {
        let mut b = hex("02 02 60 00 00 00 05 00 80 80 21 01 01 64");
        b[62] = 0x22;
        assert_eq!(parse(&b), Some(Message { reply: true, prop: BATTERY, data: vec![100] }));
        b[13] = 0x63; // controlegetal klopt niet meer
        assert_eq!(parse(&b), None);
    }

    #[test]
    fn set_layout_and_limits() {
        let r = request(SIDETONE_LEVEL, Some(&[8])).unwrap();
        assert_eq!(r[..14], hex("02 00 60 00 00 00 05 00 00 80 99 00 01 08")[..14]);
        assert_eq!(xor(&r[..62]), r[62]);
        assert!(request(SIDETONE_LEVEL, Some(&[16])).is_none());
        assert!(request(EQ_PRESET, Some(&[7])).is_none());
        assert!(request(SLEEP, Some(&[30])).is_some());
        assert!(request(SLEEP, Some(&[7])).is_none());
        assert!(request(EQ_CURVE, Some(&[0; 10])).is_none());
        assert!(request(BATTERY, Some(&[1])).is_none());
    }

    #[test]
    fn link_loss_clears_values() {
        let mut s = Status { present: true, access: true, link: true, battery: Some(50), ..Default::default() };
        s.apply(&Message { reply: false, prop: LINK, data: vec![0] });
        assert_eq!(s, Status { present: true, access: true, ..Default::default() });
    }

    #[test]
    fn lamp_layout() {
        let b = lamp_report(&[[1, 2, 3]; LAMPS]);
        assert_eq!(b[..3], [0x34, 6, 1]);
        assert_eq!(b[3..19], [0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 0, 0, 0, 0]);
        assert_eq!(b[19..27], [1, 2, 3, 255, 1, 2, 3, 255]);
        assert_eq!(b[43..], [0; 8]);
    }
}
