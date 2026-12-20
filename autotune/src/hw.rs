//! De echte laptop: instellingen zetten, belasten en ondertussen alles bewaken.

use crate::cpu;
use crate::lang::{flag, t};
use crate::tf;
use crate::nvml::{Clock, Nvml};
use crate::store::{Settings, Store};
use crate::tune::{Fail, Load, Machine, Measure};
use crate::{read, read_num};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

/// Hierboven stopt een test meteen. De CPU grijpt zelf pas in bij 100 graden, de GPU rond 87.
const CPU_HOT: f64 = 97.0;
const GPU_HOT: f64 = 86.0;
const NOBODY: u32 = 65534;

static STOP: AtomicBool = AtomicBool::new(false);

pub fn request_stop() {
    STOP.store(true, Ordering::SeqCst);
}

pub struct Laptop {
    gpu: Nvml,
    factory: BTreeMap<String, String>,
    /// Energiestand zoals die was; die hoort bij de schuif van het bureaublad.
    epp: String,
    /// Metingen hierboven zijn onzin: de sensor gaf hier eens 588 W op een kaart van 90 W.
    gpu_max_w: f64,
    coretemp: PathBuf,
    adapter: Option<PathBuf>,
    /// Controlewaarde van de GPU, gemaakt op fabrieksinstellingen.
    reference: Option<String>,
    at_factory: bool,
}

fn cpu_files(name: &str) -> Vec<PathBuf> {
    fs::read_dir("/sys/devices/system/cpu")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("cpufreq").join(name))
        .filter(|p| p.exists())
        .collect()
}

fn find(dir: &str, file: &str, want: &str) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| read(p.join(file)).as_deref() == Some(want))
}

fn domain(l: &cpu::Limits) -> &'static str {
    if l.dir.ends_with("intel-rapl:0") { "msr" } else { "mmio" }
}

impl Laptop {
    pub fn open(store: &Store) -> Result<Self, String> {
        // Eerst kijken of deze laptop geschikt is, dan pas iets opslaan of aanpassen.
        if cpu::limits().is_empty() {
            return Err(t("Auto Tune werkt alleen met een Intel-processor waarvan het vermogen instelbaar is", "Auto Tune only works with an Intel processor whose power limit can be set").into());
        }
        let gpu = Nvml::open()?;
        gpu.offset(Clock::Core).and(gpu.offset(Clock::Memory)).map_err(|e| tf!("de klok van de videokaart is niet instelbaar: {e}", "the graphics card clock cannot be set: {e}"))?;
        let epp = cpu::epp().ok_or(t("energiestand van de CPU niet gevonden", "CPU energy mode not found"))?.current;
        let factory = store
            .factory(|| {
                cpu::limits()
                    .iter()
                    .map(|l| format!("{0}_pl1={1}\n{0}_pl2={2}\n", domain(l), l.pl1_uw, l.pl2_uw))
                    .chain([format!("epp={epp}\n")])
                    .collect()
            })
            .map_err(|e| tf!("fabriekswaarden bewaren lukt niet: {e}", "cannot save the factory values: {e}"))?;
        // Komt de huidige stand van ons, dan is de fabriekswaarde de oude.
        let ours = store.is_active() && store.good().is_some_and(|g| g.epp.is_some());
        Ok(Laptop {
            gpu_max_w: gpu.max_power_mw().map_or(250.0, |mw| mw as f64 / 1000.0 * 1.5),
            gpu,
            epp: if ours { factory.get("epp").cloned().unwrap_or(epp) } else { epp },
            coretemp: find("/sys/class/hwmon", "name", "coretemp").ok_or(t("temperatuursensor van de CPU niet gevonden", "CPU temperature sensor not found"))?.join("temp1_input"),
            adapter: find("/sys/class/power_supply", "type", "Mains").map(|p| p.join("online")),
            factory,
            reference: None,
            at_factory: false,
        })
    }

    pub fn on_adapter(&self) -> bool {
        self.adapter.as_ref().is_none_or(|p| read(p).as_deref() != Some("0"))
    }

    fn set_cpu_limit(&self, watt: Option<u32>) -> Result<(), String> {
        for l in cpu::limits() {
            for (n, key) in [(0, "pl1"), (1, "pl2")] {
                let factory: u64 = self.factory.get(&format!("{}_{key}", domain(&l))).and_then(|v| v.parse().ok()).ok_or(t("fabriekswaarde van de CPU onbekend", "CPU factory value unknown"))?;
                // Nooit boven de fabriekswaarde.
                let want = watt.map_or(factory, |w| (w as u64 * 1_000_000).min(factory));
                let f = l.dir.join(format!("constraint_{n}_power_limit_uw"));
                if read_num(&f) != Some(want) {
                    fs::write(&f, want.to_string()).map_err(|e| tf!("CPU-vermogen instellen: {e}", "setting the CPU power: {e}"))?;
                }
                if !read_num(&f).is_some_and(|v| v.abs_diff(want) <= 125_000) {
                    return Err(t("CPU-vermogen blijft niet staan", "CPU power does not stick").into());
                }
            }
        }
        Ok(())
    }

    fn set_epp(&self, epp: &str) -> Result<(), String> {
        for f in cpu_files("energy_performance_preference") {
            if read(&f).as_deref() != Some(epp) {
                fs::write(&f, epp).map_err(|e| tf!("energiestand instellen: {e}", "setting the energy mode: {e}"))?;
            }
        }
        Ok(())
    }

    fn set_gpu(&self, s: &Settings) -> Result<(), String> {
        for (c, want) in [(Clock::Core, s.core_offset), (Clock::Memory, s.mem_offset)] {
            if self.gpu.offset(c)?.now != want {
                self.gpu.set_offset(c, want)?;
            }
            if self.gpu.offset(c)?.now.abs_diff(want) > 2 {
                return Err(t("GPU-offset blijft niet staan", "GPU offset does not stick").into());
            }
        }
        match s.gpu_cap {
            Some(c) => self.gpu.lock_clock(210, c),
            None => self.gpu.unlock_clock(),
        }
    }

    /// Staan de GPU-instellingen er nog? De driver vergeet ze als geen enkel programma de kaart gebruikt.
    pub fn gpu_matches(&self, s: &Settings) -> bool {
        self.gpu.offset(Clock::Core).is_ok_and(|o| o.now.abs_diff(s.core_offset) <= 2)
            && self.gpu.offset(Clock::Memory).is_ok_and(|o| o.now.abs_diff(s.mem_offset) <= 2)
    }

    fn sample(&self, energy: &mut Option<(u64, Instant)>) -> Measure {
        let mut m = Measure { cpu_c: read_num(&self.coretemp).unwrap_or(0) as f64 / 1000.0, ..Default::default() };
        let now = read_num("/sys/class/powercap/intel-rapl:0/energy_uj").map(|e| (e, Instant::now()));
        if let (Some((e0, t0)), Some((e1, t1))) = (*energy, now) {
            // Bij het omslaan van de teller deze ene meting overslaan.
            if e1 >= e0 {
                m.cpu_w = (e1 - e0) as f64 / 1e6 / (t1 - t0).as_secs_f64();
            }
        }
        *energy = now;
        let f: Vec<f64> = cpu_files("scaling_cur_freq").iter().filter_map(read_num).map(|v| v as f64 / 1000.0).collect();
        m.cpu_mhz = f.iter().sum::<f64>() / f.len().max(1) as f64;
        m.gpu_c = self.gpu.temperature().unwrap_or(0) as f64;
        m.gpu_w = self.gpu.power_w().ok().filter(|w| *w < self.gpu_max_w).unwrap_or(0.0);
        m.gpu_mhz = self.gpu.clock(Clock::Core).unwrap_or(0) as f64;
        m
    }
}

enum Line {
    Cpu(String),
    Gpu(String),
}

/// Start een belasting zonder rootrechten; stopt vanzelf als dit programma wegvalt.
fn spawn(mut c: Command, tx: Sender<Line>, wrap: fn(String) -> Line) -> Result<Child, Fail> {
    c.uid(NOBODY).gid(NOBODY).current_dir("/tmp").env("LC_ALL", "C").env("HOME", "/nonexistent");
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            // Eigen groep, zodat Ctrl-C eerst bij de tuner aankomt en die netjes terugzet.
            libc::setpgid(0, 0);
            Ok(())
        });
    }
    let mut child = c.spawn().map_err(|e| Fail::Setup(tf!("stresstest start niet: {e}", "stress test does not start: {e}")))?;
    let pipes: [Option<Box<dyn Read + Send>>; 2] =
        [child.stdout.take().map(|p| Box::new(p) as _), child.stderr.take().map(|p| Box::new(p) as _)];
    for p in pipes.into_iter().flatten() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(p).lines().map_while(Result::ok) {
                let _ = tx.send(wrap(l));
            }
        });
    }
    Ok(child)
}

/// Kernelmeldingen vanaf nu. Een Xid is een foutmelding van de NVIDIA-driver.
struct KernelLog(Option<File>);

impl KernelLog {
    fn open() -> Self {
        let mut f = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open("/dev/kmsg").ok();
        if let Some(f) = &mut f {
            unsafe { libc::lseek(std::os::fd::AsRawFd::as_raw_fd(f), 0, libc::SEEK_END) };
        }
        KernelLog(f)
    }

    fn check(&mut self) -> Result<(), Fail> {
        let Some(f) = &mut self.0 else { return Ok(()) };
        let mut b = [0u8; 8192];
        loop {
            match f.read(&mut b) {
                Ok(0) => return Ok(()),
                Ok(n) => kernel_line(&String::from_utf8_lossy(&b[..n]))?,
                // Oude berichten zijn overschreven: verder met de volgende.
                Err(e) if e.raw_os_error() == Some(libc::EPIPE) => {}
                Err(_) => return Ok(()),
            }
        }
    }
}

fn kernel_line(l: &str) -> Result<(), Fail> {
    let text = l.split_once(';').map_or(l, |x| x.1).lines().next().unwrap_or("").to_string();
    if text.contains("NVRM: Xid") || text.contains("GPU has fallen off the bus") {
        Err(Fail::Driver(text))
    } else if text.contains("[Hardware Error]") {
        Err(Fail::Wrong(text))
    } else {
        Ok(())
    }
}

/// Haalt "bogo ops/s (real time)" uit de tabel van stress-ng.
fn cpu_score(l: &str) -> Option<f64> {
    let t: Vec<&str> = l.split("metrc:").nth(1)?.split(']').nth(1)?.split_whitespace().collect();
    if t.first() != Some(&"cpu") {
        return None;
    }
    t.get(5)?.parse().ok()
}

fn kill(children: &mut Vec<(Child, &'static str)>) {
    for (c, _) in children.iter_mut() {
        unsafe { libc::kill(-(c.id() as i32), libc::SIGKILL) };
    }
    // Een vastgelopen GPU-proces is soms niet te stoppen; daar niet eeuwig op wachten.
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) && children.iter_mut().any(|(c, _)| matches!(c.try_wait(), Ok(None))) {
        std::thread::sleep(Duration::from_millis(50));
    }
    children.clear();
}

impl Machine for Laptop {
    fn apply(&mut self, s: &Settings) -> Result<(), String> {
        if !s.valid() {
            return Err(t("instelling buiten de veilige grenzen", "setting outside the safe limits").into());
        }
        self.at_factory = *s == Settings::default();
        // Alles proberen, ook als één onderdeel faalt: bij terugzetten telt elk onderdeel.
        let r = [self.set_gpu(s), self.set_cpu_limit(s.cpu_w), self.set_epp(s.epp.as_deref().unwrap_or(&self.epp))];
        r.into_iter().collect()
    }

    fn epp_choices(&self) -> Vec<String> {
        ["balance_performance", "balance_power"].iter().filter(|e| **e != self.epp).map(|e| e.to_string()).collect()
    }

    fn test(&mut self, load: Load, secs: u64, tick: &mut dyn FnMut(u64, &Measure)) -> Result<Measure, Fail> {
        let mut kernel = KernelLog::open();
        let (tx, rx) = mpsc::channel();
        let mut children = vec![];
        let r = self.start(load, secs, &tx, &mut children).and_then(|_| self.watch(secs, &rx, &mut children, &mut kernel, tick));
        kill(&mut children);
        r
    }
}

impl Laptop {
    fn start(&self, load: Load, secs: u64, tx: &Sender<Line>, children: &mut Vec<(Child, &'static str)>) -> Result<(), Fail> {
        if matches!(load, Load::Gpu | Load::GpuMem | Load::Both) {
            let exe = std::env::current_exe().map_err(|e| Fail::Setup(e.to_string()))?;
            let mut c = Command::new(exe);
            c.args(["gpuload", if load == Load::GpuMem { "mem" } else { "game" }, &secs.to_string()]);
            c.args(&self.reference).arg(flag());
            children.push((spawn(c, tx.clone(), Line::Gpu)?, "videokaart"));
        }
        if matches!(load, Load::Cpu | Load::CpuAll | Load::Both) {
            let mut c = Command::new("stress-ng");
            c.args(["--cpu", "0", "--cpu-method", if load == Load::Cpu { "matrixprod" } else { "all" }]);
            c.args(["--verify", "--metrics", "--temp-path", "/tmp", "-t", &format!("{secs}s")]);
            children.push((spawn(c, tx.clone(), Line::Cpu)?, "CPU"));
        }
        Ok(())
    }

    fn watch(&mut self, secs: u64, rx: &Receiver<Line>, children: &mut [(Child, &'static str)], kernel: &mut KernelLog,
             tick: &mut dyn FnMut(u64, &Measure)) -> Result<Measure, Fail> {
        let start = Instant::now();
        let mut energy = None;
        self.sample(&mut energy);
        let (mut hot, mut seen, mut score) = (0, Vec::<Measure>::new(), 0.0);
        let mut errors = String::new();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let at = start.elapsed().as_secs_f64();
            let mut m = self.sample(&mut energy);
            let mut done = true;
            for (c, what) in children.iter_mut() {
                match c.try_wait() {
                    Ok(Some(s)) if s.success() => {}
                    Ok(Some(s)) => {
                        // Even wachten tot de laatste regels binnen zijn.
                        std::thread::sleep(Duration::from_millis(100));
                        let last = rx.try_iter().map(|l| match l { Line::Cpu(s) | Line::Gpu(s) => s }).last().unwrap_or(errors.clone());
                        return Err(match (*what, s.code()) {
                            ("videokaart", Some(3)) => Fail::Wrong(t("de videokaart gaf een verkeerd antwoord", "the graphics card gave a wrong answer").into()),
                            ("videokaart", _) => Fail::Driver(tf!("stresstest viel uit ({last})", "stress test failed ({last})")),
                            // 3 en 4: stress-ng kon niet starten. Al het andere is een echte fout.
                            (_, Some(1 | 3 | 4)) => Fail::Setup(tf!("stress-ng werkt niet ({last})", "stress-ng does not work ({last})")),
                            _ => Fail::Wrong(tf!("de CPU-test vond een fout ({last}, signaal {:?})", "the CPU test found an error ({last}, signal {:?})", s.signal())),
                        });
                    }
                    _ => done = false,
                }
            }
            if done {
                std::thread::sleep(Duration::from_millis(100));
            }
            for l in rx.try_iter() {
                match l {
                    Line::Cpu(l) => {
                        if let Some(v) = cpu_score(&l) {
                            score = v;
                        }
                        errors = l;
                    }
                    Line::Gpu(l) => {
                        if let Some(h) = l.strip_prefix("ref=") {
                            if self.at_factory && self.reference.is_none() {
                                self.reference = Some(h.into());
                            }
                        } else if let Some((c, g)) = gpu_score(&l) {
                            (m.gpu_calc, m.gpu_mem) = (c, g);
                        }
                        errors = l;
                    }
                }
            }
            kernel.check()?;
            if STOP.load(Ordering::SeqCst) {
                return Err(Fail::Stopped);
            }
            if !self.on_adapter() {
                return Err(Fail::Power);
            }
            hot = if m.cpu_c >= CPU_HOT || m.gpu_c >= GPU_HOT { hot + 1 } else { 0 };
            if hot >= 2 {
                return Err(Fail::Hot(tf!("CPU {:.0} °C, videokaart {:.0} °C", "CPU {:.0} °C, graphics card {:.0} °C", m.cpu_c, m.gpu_c)));
            }
            tick(at as u64, &m);
            if done {
                break;
            }
            if at > secs as f64 * 0.4 && at < secs as f64 - 0.5 {
                seen.push(m);
            }
            if at > secs as f64 + 30.0 {
                return Err(Fail::Driver(t("stresstest reageert niet meer", "stress test no longer responds").into()));
            }
        }
        // Nullen zijn gemiste metingen (bijvoorbeeld tijdens een korte pauze tussen twee regels).
        let avg = |f: fn(&Measure) -> f64| {
            let v: Vec<f64> = seen.iter().map(f).filter(|v| *v > 0.0).collect();
            v.iter().sum::<f64>() / v.len().max(1) as f64
        };
        Ok(Measure {
            cpu_score: score,
            gpu_calc: avg(|m| m.gpu_calc),
            gpu_mem: avg(|m| m.gpu_mem),
            cpu_w: avg(|m| m.cpu_w),
            gpu_w: avg(|m| m.gpu_w),
            cpu_c: avg(|m| m.cpu_c),
            gpu_c: avg(|m| m.gpu_c),
            cpu_mhz: avg(|m| m.cpu_mhz),
            gpu_mhz: avg(|m| m.gpu_mhz),
        })
    }
}

fn gpu_score(l: &str) -> Option<(f64, f64)> {
    let mut v = l.split_whitespace().filter_map(|p| p.split_once('=')?.1.parse().ok());
    Some((v.next()?, v.next()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leest_uitvoer_van_de_tests() {
        // Regels zoals ze op deze laptop zijn gemeten.
        assert_eq!(cpu_score("stress-ng: metrc: [80784] cpu              789740     40.00    636.03      0.10     19742.76        1241.48        99.39          4956"), Some(19742.76));
        assert_eq!(cpu_score("stress-ng: metrc: [80784] stressor       bogo ops real time  usr time"), None);
        assert_eq!(gpu_score("calc=47.93 mem=249.31 errors=0"), Some((47.93, 249.31)));
    }

    #[test]
    fn herkent_alleen_echte_kernelfouten() {
        assert!(matches!(kernel_line("4,1,2,-;NVRM: Xid (PCI:0000:01:00): 79, GPU has fallen off the bus."), Err(Fail::Driver(_))));
        assert!(matches!(kernel_line("0,1,2,-;mce: [Hardware Error]: CPU 3: Machine Check"), Err(Fail::Wrong(_))));
        assert!(kernel_line("4,1,2,-;NVRM: nvAssertOkFailedNoLog: Assertion failed: Invalid data").is_ok());
        assert!(kernel_line("6,1,2,-;r8169 0000:04:00.0 eth0: RTL8168h/8111h, XID 541, IRQ 185").is_ok());
    }
}
