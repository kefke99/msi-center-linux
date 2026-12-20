//! Hulpprogramma dat als root draait. Het venster start het via pkexec, systemd bij het opstarten.

use msi_autotune::gpuload::{self, Mode};
use msi_autotune::hw::{self, Laptop};
use msi_autotune::store::{Boot, Settings, Store, DIR};
use msi_autotune::tune::{tune, Event, Machine, Options};
use msi_autotune::lang::{self, t};
use msi_autotune::{detect, read, tf};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, IsTerminal, Write};
use std::os::fd::AsRawFd;
use std::process::{exit, Command, Stdio};
use std::time::Duration;

const LOG: &str = "/var/log/msi-autotune.log";

fn now() -> String {
    let mut b = [0u8; 32];
    unsafe {
        let secs = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        let n = libc::strftime(b.as_mut_ptr().cast(), b.len(), c"%Y-%m-%d %H:%M:%S".as_ptr(), &tm);
        String::from_utf8_lossy(&b[..n]).into_owned()
    }
}

fn log(s: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(LOG) {
        for l in s.lines() {
            let _ = writeln!(f, "{} {l}", now());
        }
    }
}

fn die(s: &str) -> ! {
    log(s);
    eprintln!("{s}");
    exit(1);
}

/// Voorkomt dat twee keer tegelijk wordt ingesteld. Het slot valt vrij als het programma stopt.
fn lock() -> File {
    let f = File::create("/run/msi-autotune.lock").unwrap_or_else(|e| die(&tf!("slot maken lukt niet: {e}", "cannot create the lock: {e}")));
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        eprintln!("{}", t("Auto Tune is al bezig. Stop dat eerst.", "Auto Tune is already running. Stop that first."));
        exit(1);
    }
    f
}

fn store() -> Store {
    Store::open(DIR).unwrap_or_else(|e| die(&tf!("map {DIR} niet bruikbaar: {e}", "folder {DIR} not usable: {e}")))
}

extern "C" fn on_signal(_: i32) {
    hw::request_stop();
}

fn cmd_tune(args: &[String]) {
    let lock = lock();
    let tty = std::io::stdout().is_terminal();
    let memory = args.iter().any(|a| a == "--geheugen");
    let opt = if args.iter().any(|a| a == "--proef") { Options::trial(memory) } else { Options::full(memory) };
    let fail = |s: &str| -> ! {
        log(s);
        println!("FOUT {s}");
        exit(1)
    };
    for s in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        unsafe { libc::signal(s, on_signal as *const () as usize) };
    }
    // Venster dicht (einde invoer) of "stop": netjes stoppen en terugzetten.
    if !std::io::stdin().is_terminal() {
        std::thread::spawn(|| {
            for l in std::io::stdin().lock().lines().map_while(Result::ok) {
                if l.trim() == "stop" {
                    break;
                }
            }
            hw::request_stop();
        });
    }
    let store = store();
    if let Err(e) = store.recover_tuning() {
        fail(&tf!("crashbeveiliging niet leesbaar: {e}", "cannot read the crash protection: {e}"));
    }
    let mut laptop = Laptop::open(&store).unwrap_or_else(|e| fail(&e));
    if !laptop.on_adapter() {
        fail(t("sluit eerst de lader aan", "connect the charger first"));
    }
    if Command::new("stress-ng").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
        fail(t("stress-ng ontbreekt; installeer het met: sudo pacman -S stress-ng", "stress-ng is missing; install it with: sudo pacman -S stress-ng"));
    }
    // Niet in slaapstand vallen tijdens de test. `cat` stopt vanzelf als dit programma stopt.
    let awake = Command::new("systemd-inhibit")
        .args(["--what=idle:sleep:handle-lid-switch", "--who=Auto Tune", "--why=Stabiliteitstest bezig", "cat"])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();

    log(&tf!("===== Auto Tune gestart ({}) =====", "===== Auto Tune started ({}) =====", if opt.trial { t("proefrit", "trial run") } else { t("volledig", "full") }));
    let r = tune(&mut laptop, &store, opt, &mut |e| {
        match e {
            Event::Progress(p, left, name) if tty => print!("\r\x1b[K{:>3}%  ~{} min  {name}  ", p / 10, left.div_ceil(60)),
            Event::Progress(p, left, name) => println!("P {p} {left} {name}"),
            Event::Live(m) if tty => print!("CPU {:.0}°C {:.0}W  GPU {:.0}°C {:.0}W", m.cpu_c, m.cpu_w, m.gpu_c, m.gpu_w),
            Event::Live(m) => println!("L {:.0} {:.0} {:.0} {:.0}", m.cpu_c, m.gpu_c, m.cpu_w, m.gpu_w),
            Event::Note(s) => {
                log(&s);
                println!("{}{s}", if tty { "\r\x1b[K" } else { "R " });
            }
        }
        let _ = std::io::stdout().flush();
    });
    if let Ok(mut c) = awake {
        drop(c.stdin.take());
        let _ = c.wait();
    }
    match r {
        Ok(r) => {
            log(&r.text());
            if tty {
                println!("\n{}", r.text());
            }
            println!("KLAAR");
            if !opt.trial {
                // De service moet draaien: die merkt bij het afsluiten dat alles netjes ging.
                drop(lock);
                let _ = Command::new("systemctl").args(["start", "--no-block", "msi-autotune.service"]).status();
            }
        }
        Err(f) => fail(&f.to_string()),
    }
}

fn cmd_reset() {
    let _lock = lock();
    let store = store();
    let done = t("Alles staat weer op de fabrieksinstellingen.", "Everything is back to factory settings.");
    if !store.used() {
        return println!("{done}");
    }
    let mut l = Laptop::open(&store).unwrap_or_else(|e| die(&e));
    // Eerst vergeten: mislukt het terugzetten, dan is na een herstart alsnog alles af fabriek.
    store.forget().unwrap_or_else(|e| die(&tf!("wissen lukt niet: {e}", "erasing failed: {e}")));
    l.apply(&Settings::default()).unwrap_or_else(|e| die(&tf!("terugzetten lukt niet ({e}). Herstart de laptop.", "restoring failed ({e}). Restart the laptop.")));
    log(done);
    println!("{done}");
}

fn cmd_boot() {
    let _lock = lock();
    let store = store();
    match store.at_boot() {
        Ok(Boot::Nothing) => {}
        Ok(Boot::Disabled) => log(t("Opstarten: de vorige sessie is niet netjes afgesloten. Instellingen uitgezet, laptop staat op fabriek.", "Startup: the previous session did not shut down cleanly. Settings turned off, laptop is at factory settings.")),
        Ok(Boot::Apply(s)) => {
            // De videokaart kan vlak na het opstarten nog niet klaar zijn.
            for attempt in 0..12 {
                match Laptop::open(&store).and_then(|mut l| if l.gpu_matches(&s) && attempt > 0 { Ok(false) } else { l.apply(&s).map(|_| true) }) {
                    Ok(true) => log(&tf!("Opstarten: instellingen toegepast\n{}", "Startup: settings applied\n{}", s.to_text())),
                    Ok(false) => {}
                    Err(e) => log(&tf!("Opstarten: nog niet gelukt ({e})", "Startup: not successful yet ({e})")),
                }
                std::thread::sleep(Duration::from_secs(10));
            }
        }
        Err(e) => die(&tf!("Opstarten: {e}", "Startup: {e}")),
    }
}

/// Na de slaapstand: opnieuw zetten, want de hardware kan ze vergeten zijn.
fn cmd_resume() {
    let _lock = lock();
    let store = store();
    if let Some(s) = store.good().filter(|_| store.is_active()) {
        match Laptop::open(&store).and_then(|mut l| l.apply(&s)) {
            Ok(()) => log(t("Na slaapstand: instellingen opnieuw toegepast", "After sleep: settings applied again")),
            Err(e) => die(&tf!("Na slaapstand: {e}", "After sleep: {e}")),
        }
    }
}

fn cmd_detect(root: bool) {
    if root {
        // Niet halverwege een proef afbreken met Ctrl-C of het sluiten van de terminal.
        for s in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            unsafe { libc::signal(s, libc::SIG_IGN) };
        }
    }
    let _lock = root.then(lock);
    let text = detect::run(root).text();
    if root {
        log(&text);
    }
    println!("{text}");
}

fn cmd_status() {
    match Store::open(DIR) {
        Ok(s) if s.is_active() && s.good().is_some() => println!("{}\n{}", t("Auto Tune staat aan:", "Auto Tune is on:"), s.good().unwrap().to_text()),
        Ok(s) if s.was_disabled() => println!("{}", t("Uitgezet na een crash. De laptop staat op fabriek.", "Turned off after a crash. The laptop is at factory settings.")),
        _ => println!("{}", t("De laptop staat op fabrieksinstellingen.", "The laptop is at factory settings.")),
    }
    if let Some(report) = read(format!("{DIR}/rapport.txt")) {
        println!("{report}");
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    lang::init(&mut args);
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let root = unsafe { libc::geteuid() } == 0;
    unsafe { libc::umask(0o022) };
    if matches!(cmd, "tune" | "reset" | "boot" | "session-end" | "resume") && !root {
        eprintln!("{}", t("Hiervoor zijn rootrechten nodig: start het met sudo.", "This needs root access: run it with sudo."));
        exit(1);
    }
    match cmd {
        "detect" => cmd_detect(root),
        "status" => cmd_status(),
        "tune" => cmd_tune(&args[1..]),
        "reset" => cmd_reset(),
        "boot" => cmd_boot(),
        "resume" => cmd_resume(),
        "session-end" => {
            let _ = store().end_active();
        }
        // Intern: de stresstest van de videokaart, als los proces zonder rootrechten.
        "gpuload" => {
            let mode = match args.get(1).map(String::as_str) {
                Some("mem") => Mode::Mem,
                Some("calc") => Mode::Calc,
                _ => Mode::Game,
            };
            let secs = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
            let expect = args.get(3).and_then(|h| u64::from_str_radix(h, 16).ok());
            match gpuload::run(mode, secs, expect) {
                Ok(0) => {}
                Ok(_) => exit(3),
                Err(e) => {
                    println!("{e}");
                    exit(4)
                }
            }
        }
        _ => {
            eprintln!("{} msi-autotune detect | status | tune [--geheugen] [--proef] | reset", t("gebruik:", "usage:"));
            exit(2);
        }
    }
}
