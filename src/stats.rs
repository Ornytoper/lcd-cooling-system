//! Hardware statistics: CPU, memory, GPU, fans and NVMe temperatures.

use std::fs;
use std::process::Command;

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct GpuStats {
    pub name: String,
    pub temp_c: Option<f32>,
    pub load_pct: Option<f32>,
    pub mem_used_mb: Option<f32>,
    pub mem_total_mb: Option<f32>,
    pub power_w: Option<f32>,
    pub clock_mhz: Option<f32>,
    pub mem_clock_mhz: Option<f32>,
    pub fan_pct: Option<f32>,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct Fan {
    pub label: String,
    pub rpm: u32,
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub cpu_model: String,
    pub cpu_temp_c: Option<f32>,
    pub cpu_load_pct: f32,
    pub cpu_mhz_avg: Option<f32>,
    pub cpu_mhz_max: Option<f32>,
    pub cpu_package_w: Option<f32>,
    pub load_avg: Option<f32>,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub nvme_temp_c: Option<f32>,
    pub gpu: Option<GpuStats>,
    pub fans: Vec<Fan>,
    pub uptime: String,
}

pub struct Collector {
    prev_total: u64,
    prev_idle: u64,
    have_prev: bool,
    gpu_enabled: bool,
    gpu_name: Option<String>,
    rapl_prev: Option<(std::time::Instant, u64)>,
}

impl Collector {
    pub fn new(gpu_enabled: bool) -> Self {
        Self {
            prev_total: 0,
            prev_idle: 0,
            have_prev: false,
            gpu_enabled,
            gpu_name: None,
            rapl_prev: None,
        }
    }

    pub fn sample(&mut self) -> Stats {
        let cpu_load = self.cpu_load();
        let (mhz_avg, mhz_max) = cpu_mhz();
        Stats {
            cpu_model: cpu_model(),
            cpu_temp_c: cpu_temp(),
            cpu_load_pct: cpu_load,
            cpu_mhz_avg: mhz_avg,
            cpu_mhz_max: mhz_max,
            cpu_package_w: self.package_watts(),
            load_avg: load_avg(),
            mem_used_gb: 0.0,
            mem_total_gb: 0.0,
            nvme_temp_c: nvme_temp(),
            gpu: self.gpu(),
            fans: fans(),
            uptime: uptime(),
        }
        .with_memory()
    }

    /// Package power from Intel RAPL (root only; None otherwise).
    fn package_watts(&mut self) -> Option<f32> {
        let path = "/sys/class/powercap/intel-rapl:0/energy_uj";
        let now = std::time::Instant::now();
        let value: u64 = fs::read_to_string(path).ok()?.trim().parse().ok()?;
        let previous = self.rapl_prev.replace((now, value))?;
        let dt = now.duration_since(previous.0).as_secs_f32();
        if dt < 0.2 || value < previous.1 {
            return None;
        }
        Some((value - previous.1) as f32 / 1_000_000.0 / dt)
    }

    fn cpu_load(&mut self) -> f32 {
        let Ok(text) = fs::read_to_string("/proc/stat") else {
            return 0.0;
        };
        let Some(line) = text.lines().next() else {
            return 0.0;
        };
        let mut it = line.split_whitespace().skip(1);
        let vals: Vec<u64> = it.by_ref().take(8).filter_map(|v| v.parse().ok()).collect();
        if vals.len() < 4 {
            return 0.0;
        }
        let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
        let total: u64 = vals.iter().sum();
        let load = if self.have_prev && total > self.prev_total {
            let dt = (total - self.prev_total) as f32;
            let di = (idle.saturating_sub(self.prev_idle)) as f32;
            ((dt - di) / dt * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        self.prev_total = total;
        self.prev_idle = idle;
        self.have_prev = true;
        load
    }

    fn gpu(&mut self) -> Option<GpuStats> {
        if !self.gpu_enabled {
            return None;
        }
        let out = Command::new("nvidia-smi")
            .args([
                "--query-gpu=name,temperature.gpu,utilization.gpu,memory.used,memory.total,power.draw,clocks.gr,clocks.mem,fan.speed",
                "--format=csv,noheader,nounits",
            ])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().next()?.trim();
        let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        if parts.len() < 6 {
            return None;
        }
        let num = |s: &str| -> Option<f32> {
            s.trim_matches(|c: char| !c.is_ascii_digit() && c != '.')
                .parse()
                .ok()
        };
        let name = self
            .gpu_name
            .get_or_insert_with(|| parts[0].to_string())
            .clone();
        Some(GpuStats {
            name,
            temp_c: num(parts[1]),
            load_pct: num(parts[2]),
            mem_used_mb: num(parts[3]),
            mem_total_mb: num(parts[4]),
            power_w: num(parts[5]),
            clock_mhz: parts.get(6).and_then(|v| num(v)),
            mem_clock_mhz: parts.get(7).and_then(|v| num(v)),
            fan_pct: parts.get(8).and_then(|v| num(v)),
        })
    }
}

impl Stats {
    fn with_memory(mut self) -> Self {
        if let Ok(text) = fs::read_to_string("/proc/meminfo") {
            let field = |name: &str| -> Option<u64> {
                text.lines()
                    .find(|l| l.starts_with(name))
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|v| v.parse().ok())
            };
            if let (Some(total), Some(avail)) = (field("MemTotal:"), field("MemAvailable:")) {
                self.mem_total_gb = total as f32 / 1024.0 / 1024.0;
                self.mem_used_gb = (total.saturating_sub(avail)) as f32 / 1024.0 / 1024.0;
            }
        }
        self
    }
}

fn hwmon_dirs() -> Vec<(String, std::path::PathBuf)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(name) = fs::read_to_string(path.join("name")) {
            out.push((name.trim().to_string(), path));
        }
    }
    out
}

fn read_temp(path: &std::path::Path) -> Option<f32> {
    let raw: i64 = fs::read_to_string(path).ok()?.trim().parse().ok()?;
    if raw <= 0 {
        return None;
    }
    Some(raw as f32 / 1000.0)
}

fn cpu_model() -> String {
    let Ok(text) = fs::read_to_string("/proc/cpuinfo") else {
        return String::new();
    };
    text.lines()
        .find(|l| l.starts_with("model name"))
        .and_then(|l| l.split(':').nth(1))
        .map(|s| {
            s.trim()
                .replace("(R)", "")
                .replace("(TM)", "")
                .replace("CPU ", "")
        })
        .unwrap_or_default()
}

fn cpu_temp() -> Option<f32> {
    let mut best: Option<f32> = None;
    for (name, dir) in hwmon_dirs() {
        if !matches!(
            name.as_str(),
            "coretemp" | "k10temp" | "zenpower" | "cpu_thermal"
        ) {
            continue;
        }
        for i in 1..=64 {
            let p = dir.join(format!("temp{i}_input"));
            if let Some(t) = read_temp(&p) {
                best = Some(best.map_or(t, |b: f32| b.max(t)));
            }
        }
    }
    best
}

/// Average and maximum core frequency in MHz.
fn cpu_mhz() -> (Option<f32>, Option<f32>) {
    let mut values: Vec<f32> = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") {
        for entry in entries.flatten() {
            let path = entry.path().join("cpufreq/scaling_cur_freq");
            if let Ok(text) = fs::read_to_string(path) {
                if let Ok(khz) = text.trim().parse::<u32>() {
                    values.push(khz as f32 / 1000.0);
                }
            }
        }
    }
    if values.is_empty() {
        return (None, None);
    }
    let sum: f32 = values.iter().sum();
    let max = values.iter().cloned().fold(0.0f32, f32::max);
    (Some(sum / values.len() as f32), Some(max))
}

fn load_avg() -> Option<f32> {
    let text = fs::read_to_string("/proc/loadavg").ok()?;
    text.split_whitespace().next()?.parse().ok()
}

fn nvme_temp() -> Option<f32> {
    let mut best: Option<f32> = None;
    for (name, dir) in hwmon_dirs() {
        if name != "nvme" {
            continue;
        }
        if let Some(t) = read_temp(&dir.join("temp1_input")) {
            best = Some(best.map_or(t, |b: f32| b.max(t)));
        }
    }
    best
}

fn fans() -> Vec<Fan> {
    let mut out: Vec<Fan> = Vec::new();
    for (name, dir) in hwmon_dirs() {
        for i in 1..=16 {
            let input = dir.join(format!("fan{i}_input"));
            let Ok(text) = fs::read_to_string(&input) else {
                continue;
            };
            let Ok(rpm) = text.trim().parse::<u32>() else {
                continue;
            };
            if rpm == 0 {
                continue;
            }
            let label = fs::read_to_string(dir.join(format!("fan{i}_label")))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| format!("{name} fan{i}"));
            out.push(Fan { label, rpm });
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.rpm));
    out.truncate(4);
    out
}

fn uptime() -> String {
    let Ok(text) = fs::read_to_string("/proc/uptime") else {
        return String::new();
    };
    let secs: u64 = text
        .split_whitespace()
        .next()
        .and_then(|v| v.split('.').next())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{days} д {hours} ч")
    } else {
        format!("{hours} ч {mins:02} м")
    }
}
