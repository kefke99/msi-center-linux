//! Live-metingen voor het Overzicht. Leest alleen /proc en /sys, geen externe programma's.

use crate::lang::t;
use crate::tf;
use crate::gpu::{Gpu, GpuState};
use crate::hw::{battery_dir, read, read_num};
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

const N: usize = 60;

struct History(VecDeque<f32>);

impl History {
    fn new() -> Self {
        History(VecDeque::from(vec![0.0; N]))
    }
    fn push(&mut self, v: f32) {
        if self.0.len() >= N {
            self.0.pop_front();
        }
        self.0.push_back(v);
    }
    /// Waarden 0..1 voor de mini-grafiek. `max` = waarde bovenaan.
    fn bars(&self, max: f32) -> Vec<f32> {
        let max = if max > 0.0 { max } else { 1.0 };
        self.0.iter().map(|v| (v / max).clamp(0.0, 1.0)).collect()
    }
    fn max(&self) -> f32 {
        self.0.iter().cloned().fold(0.0, f32::max)
    }
}

/// Getal met komma (Nederlandse notatie).
pub fn nl(v: f64, dec: usize) -> String {
    let s = format!("{v:.dec$}");
    if crate::lang::english() { s } else { s.replace('.', ",") }
}

fn rate(bps: f64) -> String {
    if bps >= 1e9 {
        format!("{} GB/s", nl(bps / 1e9, 1))
    } else if bps >= 1e6 {
        format!("{} MB/s", nl(bps / 1e6, 1))
    } else if bps >= 1e3 {
        format!("{} kB/s", nl(bps / 1e3, 0))
    } else {
        format!("{} B/s", nl(bps, 0))
    }
}

#[derive(Default)]
pub struct Snapshot {
    pub cpu_big: String,
    pub cpu_line: String,
    pub cpu_cores: Vec<f32>,
    pub cpu_spark: Vec<f32>,
    pub gpu_big: String,
    pub gpu_line: String,
    pub gpu_spark: Vec<f32>,
    pub ram_big: String,
    pub ram_line: String,
    pub ram_spark: Vec<f32>,
    pub fan_big: String,
    pub fan_line: String,
    pub bat_big: String,
    pub bat_line: String,
    pub bat_health: String,
    pub disk_big: String,
    pub disk_line: String,
    pub net_big: String,
    pub net_line: String,
    pub net_spark: Vec<f32>,
}

pub struct Monitor {
    last: Option<Instant>,
    cpu_prev: Vec<(u64, u64)>,
    core_temp: Option<PathBuf>,
    freq_files: Vec<PathBuf>,
    rapl: Option<PathBuf>,
    rapl_max: u64,
    rapl_prev: Option<u64>,
    fans: Vec<PathBuf>,
    named_fans: bool,
    nvme_temps: Vec<PathBuf>,
    bat: Option<PathBuf>,
    disk_prev: Option<(u64, u64)>,
    net_prev: Option<(u64, u64)>,
    gpu: Gpu,
    h_cpu: History,
    h_gpu: History,
    h_ram: History,
    h_net: History,
}

fn hwmons() -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = fs::read_dir("/sys/class/hwmon")
        .map(|d| {
            d.flatten()
                .map(|e| (read(e.path().join("name")).unwrap_or_default(), e.path()))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

fn read_cpu() -> Vec<(u64, u64)> {
    fs::read_to_string("/proc/stat")
        .unwrap_or_default()
        .lines()
        .take_while(|l| l.starts_with("cpu"))
        .map(|l| {
            let v: Vec<u64> = l.split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
            let total = v.iter().sum();
            let idle = v.get(3).copied().unwrap_or(0) + v.get(4).copied().unwrap_or(0);
            (total, idle)
        })
        .collect()
}

fn meminfo() -> (u64, u64, u64, u64) {
    let s = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let get = |k: &str| {
        s.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    };
    (get("MemTotal:"), get("MemAvailable:"), get("SwapTotal:"), get("SwapFree:"))
}

/// Hele schijven (NVMe en SATA), geen partities: die zouden dubbel tellen.
fn is_whole_disk(name: &str) -> bool {
    (name.starts_with("nvme") && !name.contains('p'))
        || (name.starts_with("sd") && !name.ends_with(|c: char| c.is_ascii_digit()))
}

fn disk_bytes() -> (u64, u64) {
    let mut r = 0;
    let mut w = 0;
    for l in fs::read_to_string("/proc/diskstats").unwrap_or_default().lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() > 9 && is_whole_disk(f[2]) {
            r += f[5].parse::<u64>().unwrap_or(0) * 512;
            w += f[9].parse::<u64>().unwrap_or(0) * 512;
        }
    }
    (r, w)
}

fn net_bytes() -> (u64, u64) {
    let mut rx = 0;
    let mut tx = 0;
    for l in fs::read_to_string("/proc/net/dev").unwrap_or_default().lines().skip(2) {
        let Some((name, rest)) = l.split_once(':') else { continue };
        if name.trim() == "lo" {
            continue;
        }
        let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if f.len() > 8 {
            rx += f[0];
            tx += f[8];
        }
    }
    (rx, tx)
}

fn hm(hours: f64) -> String {
    let m = (hours * 60.0).round() as i64;
    format!("{}:{:02}", m / 60, m % 60)
}

impl Monitor {
    pub fn new() -> Self {
        let mons = hwmons();
        let find = |n: &str| -> Vec<PathBuf> {
            mons.iter().filter(|(name, _)| name == n).map(|(_, p)| p.clone()).collect()
        };

        let core_temp = find("coretemp").into_iter().next().map(|d| {
            (1..64)
                .map(|i| d.join(format!("temp{i}_label")))
                .find(|l| read(l).is_some_and(|t| t.starts_with("Package")))
                .map(|l| PathBuf::from(l.to_string_lossy().replace("_label", "_input")))
                .unwrap_or_else(|| d.join("temp1_input"))
        });
        // AMD-processors melden hun temperatuur via k10temp.
        let core_temp = core_temp.or_else(|| {
            ["k10temp", "zenpower"].iter().flat_map(|n| find(n)).map(|d| d.join("temp1_input")).find(|p| p.exists())
        });

        let mut freq_files: Vec<PathBuf> = fs::read_dir("/sys/devices/system/cpu")
            .map(|d| {
                d.flatten()
                    .map(|e| e.path().join("cpufreq/scaling_cur_freq"))
                    .filter(|p| p.exists())
                    .collect()
            })
            .unwrap_or_default();
        freq_files.sort();

        let rapl_dir = PathBuf::from("/sys/class/powercap/intel-rapl:0");
        let rapl = fs::read_to_string(rapl_dir.join("energy_uj")).ok().map(|_| rapl_dir.join("energy_uj"));
        let rapl_max = read_num(rapl_dir.join("max_energy_range_uj")).unwrap_or(u64::MAX);

        let fans: Vec<PathBuf> = find("msi_wmi_platform")
            .into_iter()
            .next()
            .map(|d| {
                (1..=2).map(|i| d.join(format!("fan{i}_input"))).filter(|p| p.exists()).collect()
            })
            .unwrap_or_default();

        // Andere pc's: de fans van het moederbord, zonder vaste namen.
        let named_fans = !fans.is_empty();
        let fans = if named_fans {
            fans
        } else {
            mons.iter()
                .filter(|(n, _)| !matches!(n.as_str(), "amdgpu" | "nouveau"))
                .map(|(_, d)| (1..=8).map(|i| d.join(format!("fan{i}_input"))).filter(|p| p.exists()).collect::<Vec<_>>())
                .find(|v| !v.is_empty())
                .unwrap_or_default()
        };

        let nvme_temps = find("nvme").into_iter().map(|d| d.join("temp1_input")).collect();

        Monitor {
            last: None,
            cpu_prev: read_cpu(),
            core_temp,
            freq_files,
            rapl,
            rapl_max,
            rapl_prev: None,
            fans,
            named_fans,
            nvme_temps,
            bat: battery_dir(),
            disk_prev: None,
            net_prev: None,
            gpu: Gpu::new(),
            h_cpu: History::new(),
            h_gpu: History::new(),
            h_ram: History::new(),
            h_net: History::new(),
        }
    }

    pub fn sample(&mut self) -> Snapshot {
        let now = Instant::now();
        let dt = self.last.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(1.0).max(0.05);
        let first = self.last.is_none();
        self.last = Some(now);
        let mut s = Snapshot::default();

        // ---- CPU ----
        let cur = read_cpu();
        let usage: Vec<f32> = cur
            .iter()
            .zip(self.cpu_prev.iter())
            .map(|((t, i), (pt, pi))| {
                let dt = t.saturating_sub(*pt) as f32;
                let di = i.saturating_sub(*pi) as f32;
                if dt > 0.0 { (1.0 - di / dt).clamp(0.0, 1.0) } else { 0.0 }
            })
            .collect();
        self.cpu_prev = cur;
        let total = usage.first().copied().unwrap_or(0.0) * 100.0;
        s.cpu_cores = usage.iter().skip(1).copied().collect();
        self.h_cpu.push(total);
        s.cpu_big = format!("{} %", nl(total as f64, 0));
        let mut parts = Vec::new();
        let freqs: Vec<u64> = self.freq_files.iter().filter_map(read_num::<u64>).collect();
        if !freqs.is_empty() {
            let avg = freqs.iter().sum::<u64>() as f64 / freqs.len() as f64 / 1e6;
            parts.push(format!("{} GHz", nl(avg, 1)));
        }
        if let Some(t) = self.core_temp.as_ref().and_then(read_num::<i64>) {
            parts.push(format!("{} °C", t / 1000));
        }
        if let Some(p) = &self.rapl {
            if let Some(e) = read_num::<u64>(p) {
                if let Some(prev) = self.rapl_prev {
                    let d = if e >= prev { e - prev } else { self.rapl_max - prev + e };
                    parts.push(format!("{} W", nl(d as f64 / 1e6 / dt, 1)));
                }
                self.rapl_prev = Some(e);
            }
        }
        s.cpu_line = parts.join("  ·  ");
        s.cpu_spark = self.h_cpu.bars(100.0);

        // ---- GPU ----
        match self.gpu.sample() {
            GpuState::Absent => {
                s.gpu_big = "—".into();
                s.gpu_line = t("Geen NVIDIA- of AMD-GPU gevonden", "No NVIDIA or AMD GPU found").into();
                self.h_gpu.push(0.0);
            }
            GpuState::Sleeping => {
                s.gpu_big = t("Slaapt", "Asleep").into();
                s.gpu_line = t("GPU slaapt · bespaart stroom", "GPU is asleep · saving power").into();
                self.h_gpu.push(0.0);
            }
            GpuState::Resting => {
                s.gpu_big = t("Rust", "Idle").into();
                s.gpu_line = t("GPU is wakker maar niet in gebruik", "GPU is awake but not in use").into();
                self.h_gpu.push(0.0);
            }
            GpuState::Active(g) => {
                s.gpu_big = format!("{} %", g.util);
                let mut p = vec![g.name];
                if let Some(t) = g.temp {
                    p.push(format!("{t} °C"));
                }
                p.push(format!(
                    "{} / {} GB",
                    nl(g.vram_used_mb as f64 / 1024.0, 1),
                    nl(g.vram_total_mb as f64 / 1024.0, 0)
                ));
                if let Some(w) = g.power_w {
                    p.push(format!("{} W", nl(w as f64, 0)));
                }
                if let Some(c) = g.clock_mhz {
                    p.push(format!("{c} MHz"));
                }
                s.gpu_line = p.join("  ·  ");
                self.h_gpu.push(g.util as f32);
            }
        }
        s.gpu_spark = self.h_gpu.bars(100.0);

        // ---- RAM ----
        let (mt, ma, st, sf) = meminfo();
        let used = mt.saturating_sub(ma);
        let pct = if mt > 0 { used as f32 / mt as f32 * 100.0 } else { 0.0 };
        self.h_ram.push(pct);
        let gb = |kb: u64| nl(kb as f64 / 1_048_576.0, 1);
        s.ram_big = format!("{} / {} GB", gb(used), gb(mt));
        s.ram_line = if st > 0 { tf!("Swap (zram)  {} GB gebruikt", "Swap (zram)  {} GB used", gb(st - sf)) } else { t("Geen swap", "No swap").into() };
        s.ram_spark = self.h_ram.bars(100.0);

        // ---- Fans ----
        let rpm: Vec<u64> = self.fans.iter().filter_map(read_num::<u64>).collect();
        if rpm.is_empty() {
            s.fan_big = "—".into();
            s.fan_line = t("Geen fan-sensor", "No fan sensor").into();
        } else {
            let max = rpm.iter().copied().max().unwrap_or(0);
            s.fan_big = if max == 0 { t("Stil", "Silent").into() } else { format!("{max} RPM") };
            s.fan_line = rpm
                .iter()
                .enumerate()
                .filter(|(_, r)| self.named_fans || **r > 0) // lege aansluitingen op een moederbord
                .map(|(i, r)| match (self.named_fans, i) {
                    (true, 0) => format!("CPU {r}"),
                    (true, 1) => format!("GPU {r}"),
                    _ => format!("Fan {} {r}", i + 1),
                })
                .collect::<Vec<_>>()
                .join("  ·  ");
        }

        // ---- Batterij ----
        if let Some(b) = &self.bat {
            let cap: i64 = read_num(b.join("capacity")).unwrap_or(0);
            let status = read(b.join("status")).unwrap_or_default();
            let watts = read_num::<f64>(b.join("power_now")).map(|p| p / 1e6).unwrap_or_else(|| {
                let c = read_num::<f64>(b.join("current_now")).unwrap_or(0.0);
                let v = read_num::<f64>(b.join("voltage_now")).unwrap_or(0.0);
                c * v / 1e12
            });
            let now = read_num::<f64>(b.join("charge_now")).unwrap_or(0.0);
            let full = read_num::<f64>(b.join("charge_full")).unwrap_or(0.0);
            let design = read_num::<f64>(b.join("charge_full_design")).unwrap_or(0.0);
            let cur = read_num::<f64>(b.join("current_now")).unwrap_or(0.0);
            let limit = read_num::<f64>(b.join("charge_control_end_threshold")).unwrap_or(100.0);
            s.bat_big = format!("{cap} %");
            s.bat_line = match status.as_str() {
                "Discharging" if cur > 0.0 => {
                    tf!("Ontlaadt  ·  {} W  ·  nog {}", "Discharging  ·  {} W  ·  {} left", nl(watts, 1), hm(now / cur))
                }
                "Discharging" => tf!("Ontlaadt  ·  {} W", "Discharging  ·  {} W", nl(watts, 1)),
                "Charging" if cur > 0.0 => {
                    let left = (full * limit / 100.0 - now).max(0.0);
                    tf!("Laadt  ·  {} W  ·  klaar over {}", "Charging  ·  {} W  ·  done in {}", nl(watts, 1), hm(left / cur))
                }
                "Charging" => tf!("Laadt  ·  {} W", "Charging  ·  {} W", nl(watts, 1)),
                "Full" => t("Vol  ·  aan de lader", "Full  ·  plugged in").into(),
                "Not charging" => tf!("Aan de lader  ·  laadlimiet {}%", "Plugged in  ·  charge limit {}%", limit as i64),
                other => other.into(),
            };
            if design > 0.0 {
                s.bat_health = tf!(
                    "Gezondheid {} %  ·  {} van {} Wh",
                    "Health {} %  ·  {} of {} Wh",
                    nl(full / design * 100.0, 0),
                    nl(full * read_num::<f64>(b.join("voltage_min_design")).unwrap_or(0.0) / 1e12, 1),
                    nl(design * read_num::<f64>(b.join("voltage_min_design")).unwrap_or(0.0) / 1e12, 1),
                );
            }
        } else {
            s.bat_big = "—".into();
            s.bat_line = t("Geen batterij", "No battery").into();
        }

        // ---- Schijf ----
        let temps: Vec<String> = self
            .nvme_temps
            .iter()
            .filter_map(read_num::<i64>)
            .map(|t| format!("{}°", t / 1000))
            .collect();
        s.disk_big = if temps.is_empty() { "—".into() } else { temps.join(" / ") };
        let (r, w) = disk_bytes();
        if let (Some((pr, pw)), false) = (self.disk_prev, first) {
            s.disk_line = tf!(
                "Lezen {}\nSchrijven {}",
                "Read {}\nWrite {}",
                rate(r.saturating_sub(pr) as f64 / dt),
                rate(w.saturating_sub(pw) as f64 / dt)
            );
        } else {
            s.disk_line = t("Lezen —\nSchrijven —", "Read —\nWrite —").into();
        }
        self.disk_prev = Some((r, w));

        // ---- Netwerk ----
        let (rx, tx) = net_bytes();
        if let Some((prx, ptx)) = self.net_prev {
            let down = rx.saturating_sub(prx) as f64 / dt;
            let up = tx.saturating_sub(ptx) as f64 / dt;
            self.h_net.push(down as f32);
            s.net_big = rate(down);
            s.net_line = tf!("Op {}", "Up {}", rate(up));
        } else {
            s.net_big = "—".into();
            s.net_line = t("Op —", "Up —").into();
        }
        self.net_prev = Some((rx, tx));
        s.net_spark = self.h_net.bars(self.h_net.max());

        s
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn whole_disks_only() {
        for (n, want) in [("nvme0n1", true), ("nvme0n1p2", false), ("sda", true), ("sda1", false), ("zram0", false), ("dm-0", false)] {
            assert_eq!(super::is_whole_disk(n), want, "{n}");
        }
    }
}
