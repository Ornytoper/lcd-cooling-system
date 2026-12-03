//! Metrics that can be shown on a skin, and their formatting.

use crate::stats::Stats;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    CpuTemp,
    CpuLoad,
    CpuMhz,
    CpuPower,
    GpuTemp,
    GpuLoad,
    GpuMem,
    GpuClock,
    GpuPower,
    RamPct,
    NvmeTemp,
    PumpRpm,
    Uptime,
    LoadAvg,
}

pub const ALL: &[Metric] = &[
    Metric::CpuTemp,
    Metric::CpuLoad,
    Metric::CpuMhz,
    Metric::CpuPower,
    Metric::GpuTemp,
    Metric::GpuLoad,
    Metric::GpuMem,
    Metric::GpuClock,
    Metric::GpuPower,
    Metric::RamPct,
    Metric::NvmeTemp,
    Metric::PumpRpm,
    Metric::Uptime,
    Metric::LoadAvg,
];

pub const DEFAULT_PRIMARY: Metric = Metric::CpuTemp;

pub const DEFAULT_ROWS: &[Metric] = &[
    Metric::GpuTemp,
    Metric::CpuLoad,
    Metric::RamPct,
    Metric::PumpRpm,
];

fn temp_text(t: Option<f32>) -> String {
    match t {
        Some(v) => format!("{v:.0}°C"),
        None => "—".into(),
    }
}

fn num_text(t: Option<f32>) -> String {
    match t {
        Some(v) => format!("{v:.0}"),
        None => "—".into(),
    }
}

fn frac_of(t: Option<f32>, min: f32, max: f32) -> Option<f32> {
    t.map(|v| ((v - min) / (max - min)).clamp(0.0, 1.0))
}

impl Metric {
    pub fn id(self) -> &'static str {
        match self {
            Metric::CpuTemp => "cpu_temp",
            Metric::CpuLoad => "cpu_load",
            Metric::CpuMhz => "cpu_mhz",
            Metric::CpuPower => "cpu_power",
            Metric::GpuTemp => "gpu_temp",
            Metric::GpuLoad => "gpu_load",
            Metric::GpuMem => "gpu_mem",
            Metric::GpuClock => "gpu_clock",
            Metric::GpuPower => "gpu_power",
            Metric::RamPct => "ram_pct",
            Metric::NvmeTemp => "nvme_temp",
            Metric::PumpRpm => "pump_rpm",
            Metric::Uptime => "uptime",
            Metric::LoadAvg => "load_avg",
        }
    }

    /// Full name for the settings window.
    pub fn title(self) -> &'static str {
        match self {
            Metric::CpuTemp => "Температура CPU",
            Metric::CpuLoad => "Загрузка CPU",
            Metric::CpuMhz => "Частота CPU, МГц",
            Metric::CpuPower => "Пакет CPU, Вт",
            Metric::GpuTemp => "Температура GPU",
            Metric::GpuLoad => "Загрузка GPU",
            Metric::GpuMem => "Видеопамять, %",
            Metric::GpuClock => "Частота GPU, МГц",
            Metric::GpuPower => "GPU, Вт",
            Metric::RamPct => "Память, %",
            Metric::NvmeTemp => "Температура NVMe",
            Metric::PumpRpm => "Помпа, об/мин",
            Metric::Uptime => "Время работы",
            Metric::LoadAvg => "Load average",
        }
    }

    /// Short caption used inside a skin.
    pub fn short(self) -> &'static str {
        match self {
            Metric::CpuTemp => "CPU",
            Metric::CpuLoad => "CPU %",
            Metric::CpuMhz => "CPU МГц",
            Metric::CpuPower => "CPU Вт",
            Metric::GpuTemp => "GPU",
            Metric::GpuLoad => "GPU %",
            Metric::GpuMem => "VRAM",
            Metric::GpuClock => "GPU МГц",
            Metric::GpuPower => "GPU Вт",
            Metric::RamPct => "RAM",
            Metric::NvmeTemp => "NVMe",
            Metric::PumpRpm => "ПОМПА",
            Metric::Uptime => "UPTIME",
            Metric::LoadAvg => "LA",
        }
    }

    pub fn value(self, s: &Stats) -> String {
        let gpu = s.gpu.as_ref();
        match self {
            Metric::CpuTemp => temp_text(s.cpu_temp_c),
            Metric::CpuLoad => format!("{:.0}%", s.cpu_load_pct),
            Metric::CpuMhz => num_text(s.cpu_mhz_avg),
            Metric::CpuPower => num_text(s.cpu_package_w),
            Metric::GpuTemp => temp_text(gpu.and_then(|g| g.temp_c)),
            Metric::GpuLoad => match gpu.and_then(|g| g.load_pct) {
                Some(v) => format!("{v:.0}%"),
                None => "—".into(),
            },
            Metric::GpuMem => match gpu.and_then(|g| g.mem_used_mb.zip(g.mem_total_mb)) {
                Some((used, total)) if total > 0.0 => format!("{:.0}%", used / total * 100.0),
                _ => "—".into(),
            },
            Metric::GpuClock => num_text(gpu.and_then(|g| g.clock_mhz)),
            Metric::GpuPower => num_text(gpu.and_then(|g| g.power_w)),
            Metric::RamPct => {
                if s.mem_total_gb > 0.0 {
                    format!("{:.0}%", s.mem_used_gb / s.mem_total_gb * 100.0)
                } else {
                    "—".into()
                }
            }
            Metric::NvmeTemp => temp_text(s.nvme_temp_c),
            Metric::PumpRpm => match s.fans.first() {
                Some(f) => crate::skins::group(f.rpm),
                None => "—".into(),
            },
            Metric::Uptime => {
                if s.uptime.is_empty() {
                    "—".into()
                } else {
                    s.uptime.clone()
                }
            }
            Metric::LoadAvg => match s.load_avg {
                Some(v) => format!("{v:.2}"),
                None => "—".into(),
            },
        }
    }

    /// Fill fraction for gauges and bars (0..1), if the metric has a scale.
    pub fn frac(self, s: &Stats) -> Option<f32> {
        let gpu = s.gpu.as_ref();
        match self {
            Metric::CpuTemp => frac_of(s.cpu_temp_c, 20.0, 100.0),
            Metric::CpuLoad => Some((s.cpu_load_pct / 100.0).clamp(0.0, 1.0)),
            Metric::CpuMhz => frac_of(s.cpu_mhz_avg, 800.0, 5500.0),
            Metric::CpuPower => frac_of(s.cpu_package_w, 0.0, 125.0),
            Metric::GpuTemp => frac_of(gpu.and_then(|g| g.temp_c), 20.0, 100.0),
            Metric::GpuLoad => gpu.and_then(|g| g.load_pct).map(|v| v / 100.0),
            Metric::GpuMem => gpu
                .and_then(|g| g.mem_used_mb.zip(g.mem_total_mb))
                .filter(|(_, total)| *total > 0.0)
                .map(|(used, total)| (used / total).clamp(0.0, 1.0)),
            Metric::GpuClock => frac_of(gpu.and_then(|g| g.clock_mhz), 0.0, 3000.0),
            Metric::GpuPower => frac_of(gpu.and_then(|g| g.power_w), 0.0, 250.0),
            Metric::RamPct => {
                if s.mem_total_gb > 0.0 {
                    Some((s.mem_used_gb / s.mem_total_gb).clamp(0.0, 1.0))
                } else {
                    None
                }
            }
            Metric::NvmeTemp => frac_of(s.nvme_temp_c, 20.0, 100.0),
            Metric::PumpRpm => s
                .fans
                .first()
                .map(|f| (f.rpm as f32 / 3000.0).clamp(0.0, 1.0)),
            Metric::Uptime | Metric::LoadAvg => None,
        }
    }

    pub fn is_temp(self) -> bool {
        matches!(self, Metric::CpuTemp | Metric::GpuTemp | Metric::NvmeTemp)
    }

    pub fn parse(id: &str) -> Option<Metric> {
        ALL.iter()
            .copied()
            .find(|m| m.id().eq_ignore_ascii_case(id.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_parse() {
        let mut ids: Vec<&str> = ALL.iter().map(|m| m.id()).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
        for metric in ALL {
            assert_eq!(Metric::parse(metric.id()), Some(*metric));
        }
        assert_eq!(Metric::parse("nope"), None);
    }
}
