//! Dashboard skins. Every skin draws a 480x480 frame for the round panel and
//! is kept inside a circle of radius ~226 so the bezel never cuts content.
//!
//! The same code renders the live dashboard and the previews in the settings
//! UI, so what the user picks is exactly what appears on the screen.

use ab_glyph::FontVec;
use chrono::{Datelike, Local, Timelike};
use image::RgbImage;

use crate::canvas::{mix, Align, Canvas, Color, DIM, MUTED, WHITE};
use crate::stats::Stats;

fn canvas_for(ui: &Ui) -> Canvas {
    Canvas::with_text_scale(480, 480, ui.text_scale)
}

// ---------------------------------------------------------------- public API

/// How progress bars are coloured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BarMode {
    /// Green -> yellow -> red depending on how full the bar is.
    Scale,
    /// One colour: the skin accent.
    Accent,
    /// One explicit colour.
    Fixed(Color),
}

impl BarMode {
    pub fn parse(value: &str) -> Self {
        let v = value.trim().to_ascii_lowercase();
        match v.as_str() {
            "" | "scale" | "auto" => BarMode::Scale,
            "accent" => BarMode::Accent,
            other if other.starts_with('#') => BarMode::Fixed(crate::canvas::hex(other)),
            _ => BarMode::Scale,
        }
    }

    pub fn as_str(&self) -> String {
        match self {
            BarMode::Scale => "scale".into(),
            BarMode::Accent => "accent".into(),
            BarMode::Fixed(c) => crate::canvas::to_hex(*c),
        }
    }
}

/// Default text multiplier for all skins.
pub const DEFAULT_TEXT_SCALE: f32 = 1.14;

pub struct Ui<'a> {
    pub fonts: &'a crate::canvas::Fonts,
    pub accent: Color,
    pub background: Option<&'a RgbImage>,
    pub text_scale: f32,
    pub bar_scale: f32,
    pub bar_mode: BarMode,
}

impl<'a> Ui<'a> {
    pub fn new(
        fonts: &'a crate::canvas::Fonts,
        accent: Color,
        background: Option<&'a RgbImage>,
    ) -> Self {
        Self {
            fonts,
            accent,
            background,
            text_scale: DEFAULT_TEXT_SCALE,
            bar_scale: 1.0,
            bar_mode: BarMode::Scale,
        }
    }

    /// Apply per-skin overrides from the config.
    pub fn with_overrides(mut self, cfg: Option<&crate::config::SkinCfg>) -> Self {
        if let Some(c) = cfg {
            if let Some(accent) = &c.accent {
                self.accent = crate::canvas::hex(accent);
            }
            if let Some(t) = c.text_scale {
                self.text_scale = t.clamp(0.8, 1.5);
            }
            if let Some(b) = c.bar_scale {
                self.bar_scale = b.clamp(0.4, 2.5);
            }
            if let Some(m) = &c.bar_colors {
                self.bar_mode = BarMode::parse(m);
            }
        }
        self
    }

    pub fn bar_color(&self, frac: f32) -> Color {
        match self.bar_mode {
            BarMode::Scale => scale_color(frac),
            BarMode::Accent => self.accent,
            BarMode::Fixed(c) => c,
        }
    }

    /// Thickness of gauges, ticks and bar heights.
    pub fn stroke(&self, t: f32) -> f32 {
        (t * self.bar_scale).max(1.0)
    }

    pub fn bar_h(&self, h: f32) -> f32 {
        (h * self.bar_scale).max(1.5)
    }
}

impl Ui<'_> {
    fn bold(&self) -> &FontVec {
        &self.fonts.bold
    }

    fn regular(&self) -> &FontVec {
        &self.fonts.regular
    }

    fn mono(&self) -> &FontVec {
        &self.fonts.mono
    }

    fn serif(&self) -> &FontVec {
        &self.fonts.serif
    }

    /// Shared background: photo (dimmed) or a radial gradient.
    fn bg(&self, c: &mut Canvas) {
        match self.background {
            Some(bg) => {
                c.blit(bg, 0, 0, 1.0);
                c.rect(0, 0, 480, 480, [4, 8, 14], 0.62);
            }
            None => c.radial_gradient(240.0, 235.0, 310.0, [18, 30, 46], [5, 9, 15]),
        }
    }
}

pub struct Skin {
    pub id: &'static str,
    pub title: &'static str,
    pub hint: &'static str,
    pub draw: fn(&Ui, &Stats) -> RgbImage,
}

pub static SKINS: &[Skin] = &[
    Skin {
        id: "dial",
        title: "Циферблат",
        hint: "Крупная дуга температуры, часы, GPU/RAM/помпа внизу",
        draw: draw_dial,
    },
    Skin {
        id: "minimal",
        title: "Минимализм",
        hint: "Только температура CPU и тонкая дуга — ничего лишнего",
        draw: draw_minimal,
    },
    Skin {
        id: "bars",
        title: "Полосы",
        hint: "CPU, GPU, память и нагрузка полосами — максимум данных",
        draw: draw_bars,
    },
    Skin {
        id: "dual",
        title: "Двойная дуга",
        hint: "CPU снаружи, GPU внутри, часы в центре",
        draw: draw_dual,
    },
    Skin {
        id: "clock",
        title: "Часы",
        hint: "Огромное время, четыре показателя строкой ниже",
        draw: draw_clock,
    },
    Skin {
        id: "thermal",
        title: "Термо",
        hint: "Круг заливается цветом температуры — видно издалека",
        draw: draw_thermal,
    },
    Skin {
        id: "grid",
        title: "Плитка",
        hint: "Четыре карточки: CPU, GPU, память, помпа",
        draw: draw_grid,
    },
    Skin {
        id: "mono",
        title: "Типографика",
        hint: "Монохромный список значений крупным шрифтом",
        draw: draw_mono,
    },
    Skin {
        id: "racing",
        title: "Рейсинг",
        hint: "Неоновый тахометр: дуга нагрузки, деления, крупная температура",
        draw: draw_racing,
    },
    Skin {
        id: "vault",
        title: "Убежище",
        hint: "Зелёный фосфорный терминал: скан-линии, список датчиков, курсор",
        draw: draw_vault,
    },
    Skin {
        id: "crystal",
        title: "Кристалл",
        hint: "Тёмно-синий фон, золотая двойная рамка, серифные цифры",
        draw: draw_crystal,
    },
    Skin {
        id: "vice",
        title: "Вайс",
        hint: "Синтвейв: закат, полосатое солнце, сетка и неон",
        draw: draw_vice,
    },
    Skin {
        id: "cyber",
        title: "Кибер",
        hint: "Жёлтый и циан, угловатые панели, вертикальная шкала нагрузки",
        draw: draw_cyber,
    },
    Skin {
        id: "doom",
        title: "Марс",
        hint: "Красный металл, крупные цифры, полосы с насечками",
        draw: draw_doom,
    },
];

pub fn all() -> &'static [Skin] {
    SKINS
}

pub fn find(id: &str) -> &'static Skin {
    SKINS
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(id.trim()))
        .unwrap_or(&SKINS[0])
}

// ------------------------------------------------------------------- helpers

/// The accent colour drives the gauge; it only shifts to amber/red when the
/// temperature actually gets dangerous, so the user's colour stays visible.
fn temp_color(ui: &Ui, temp: f32) -> Color {
    if temp < 70.0 {
        ui.accent
    } else if temp < 85.0 {
        mix(ui.accent, [255, 170, 60], (temp - 70.0) / 15.0)
    } else {
        mix(
            [255, 170, 60],
            [255, 76, 76],
            ((temp - 85.0) / 10.0).clamp(0.0, 1.0),
        )
    }
}

fn gpu_color(ui: &Ui) -> Color {
    mix(ui.accent, [120, 230, 180], 0.55)
}

/// Green -> yellow -> red for progress bars, depending on how full they are.
fn scale_color(t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let green = [63, 214, 107];
    let yellow = [242, 214, 75];
    let red = [255, 75, 75];
    if t < 0.5 {
        mix(green, yellow, t / 0.5)
    } else {
        mix(yellow, red, (t - 0.5) / 0.5)
    }
}

fn frac_temp(t: Option<f32>) -> f32 {
    ((t.unwrap_or(0.0) - 20.0) / 80.0).clamp(0.0, 1.0)
}

fn group(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out
}

fn time_str() -> String {
    let now = Local::now();
    format!("{:02}:{:02}", now.hour(), now.minute())
}

fn date_str() -> String {
    const WEEKDAYS: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
    const MONTHS: [&str; 12] = [
        "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
    ];
    let now = Local::now();
    format!(
        "{}, {} {}",
        WEEKDAYS[now.weekday().num_days_from_monday() as usize],
        now.day(),
        MONTHS[now.month0() as usize]
    )
}

fn temp_text(t: Option<f32>) -> String {
    match t {
        Some(v) => format!("{v:.0}°C"),
        None => "—".into(),
    }
}

fn mem_pct(s: &Stats) -> f32 {
    if s.mem_total_gb > 0.0 {
        s.mem_used_gb / s.mem_total_gb * 100.0
    } else {
        0.0
    }
}

fn fan_text(s: &Stats) -> String {
    match s.fans.first() {
        Some(f) => format!("{} об/мин", group(f.rpm)),
        None => "—".into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn bar(c: &mut Canvas, ui: &Ui, x0: f32, x1: f32, y: f32, h: f32, frac: f32) {
    let h = ui.bar_h(h);
    // the empty part of the track keeps a hint of the chosen accent colour
    c.round_rect(
        x0,
        y,
        x1,
        y + h,
        h / 2.0,
        mix([26, 38, 54], ui.accent, 0.16),
        1.0,
    );
    let w = ((x1 - x0) * frac.clamp(0.0, 1.0)).max(h);
    c.round_rect(x0, y, x0 + w, y + h, h / 2.0, ui.bar_color(frac), 1.0);
}

fn dial_ring(c: &mut Canvas, ui: &Ui, s: &Stats, cx: f32, cy: f32, r: f32, th: f32) {
    let th = ui.stroke(th);
    let temp = s.cpu_temp_c.unwrap_or(0.0);
    let color = temp_color(ui, temp);
    c.arc(cx, cy, r, th * 2.5, 225.0, 495.0, color, 0.05);
    c.arc(cx, cy, r, th, 225.0, 495.0, [46, 64, 86], 0.95);
    if s.cpu_temp_c.is_some() {
        c.arc(
            cx,
            cy,
            r,
            th,
            225.0,
            225.0 + 270.0 * frac_temp(s.cpu_temp_c),
            color,
            1.0,
        );
    }
    let cap = |ang: f32| {
        let rad = ang.to_radians();
        (cx + rad.sin() * r, cy - rad.cos() * r)
    };
    let (sx, sy) = cap(225.0);
    c.arc(sx, sy, th / 2.0 - 0.5, th, 0.0, 360.0, [46, 64, 86], 1.0);
    if s.cpu_temp_c.is_some() && frac_temp(s.cpu_temp_c) > 0.01 {
        let (ex, ey) = cap(225.0 + 270.0 * frac_temp(s.cpu_temp_c));
        c.arc(ex, ey, th / 2.0 - 0.5, th, 0.0, 360.0, color, 1.0);
    }
}

// --------------------------------------------------------------------- skins

fn draw_dial(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());

    c.text(bold, 31.0, &time_str(), 240.0, 20.0, WHITE, Align::Center);
    c.text(
        regular,
        11.0,
        &date_str(),
        240.0,
        58.0,
        MUTED,
        Align::Center,
    );

    c.disc(240.0, 250.0, 134.0, [26, 42, 62], 0.30);
    dial_ring(&mut c, ui, s, 240.0, 250.0, 150.0, 22.0);

    let color = temp_color(ui, s.cpu_temp_c.unwrap_or(0.0));
    c.arc(
        240.0,
        250.0,
        125.0,
        ui.stroke(5.0),
        225.0,
        495.0,
        [34, 48, 66],
        0.7,
    );
    let load = (s.cpu_load_pct / 100.0).clamp(0.0, 1.0);
    if load > 0.003 {
        c.arc(
            240.0,
            250.0,
            125.0,
            ui.stroke(5.0),
            225.0,
            225.0 + 270.0 * load,
            ui.bar_color(load),
            0.95,
        );
    }

    c.text(
        regular,
        12.0,
        "ТЕМПЕРАТУРА CPU",
        240.0,
        186.0,
        MUTED,
        Align::Center,
    );
    match s.cpu_temp_c {
        Some(t) => {
            c.text(
                bold,
                68.0,
                &format!("{t:.0}°C"),
                240.0,
                202.0,
                mix(color, WHITE, 0.62),
                Align::Center,
            );
        }
        None => {
            c.text(bold, 68.0, "—", 240.0, 202.0, WHITE, Align::Center);
        }
    }
    c.text(
        regular,
        12.0,
        &format!("нагрузка {:.0}%", s.cpu_load_pct),
        240.0,
        288.0,
        mix(color, WHITE, 0.4),
        Align::Center,
    );

    let gpu = match &s.gpu {
        Some(g) => {
            let mut t = String::from("GPU ");
            t.push_str(&temp_text(g.temp_c));
            if let Some(l) = g.load_pct {
                t.push_str(&format!("  ·  {l:.0}%"));
            }
            t
        }
        None => "GPU —".into(),
    };
    c.text(bold, 14.0, &gpu, 240.0, 374.0, WHITE, Align::Center);
    c.text(
        regular,
        12.0,
        &format!(
            "RAM {:.0}%  ·  {:.1} / {:.1} ГБ",
            mem_pct(s),
            s.mem_used_gb,
            s.mem_total_gb
        ),
        240.0,
        400.0,
        MUTED,
        Align::Center,
    );
    let mut last = format!("ПОМПА {}", fan_text(s));
    if let Some(t) = s.nvme_temp_c {
        last.push_str(&format!("  ·  NVMe {t:.0}°C"));
    }
    c.text(regular, 11.0, &last, 240.0, 426.0, DIM, Align::Center);

    if !s.cpu_model.is_empty() {
        let model: String = s.cpu_model.chars().take(24).collect();
        c.text(
            regular,
            9.0,
            &model,
            240.0,
            446.0,
            [52, 66, 84],
            Align::Center,
        );
    }
    c.into_image()
}

fn draw_minimal(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());
    let temp = s.cpu_temp_c.unwrap_or(0.0);
    let color = temp_color(ui, temp);

    c.text(regular, 15.0, &time_str(), 240.0, 72.0, DIM, Align::Center);
    c.arc(
        240.0,
        240.0,
        196.0,
        ui.stroke(6.0),
        225.0,
        495.0,
        [40, 56, 76],
        0.85,
    );
    if s.cpu_temp_c.is_some() {
        c.arc(
            240.0,
            240.0,
            196.0,
            ui.stroke(6.0),
            225.0,
            225.0 + 270.0 * frac_temp(s.cpu_temp_c),
            color,
            1.0,
        );
    }
    c.text(regular, 13.0, "CPU", 240.0, 158.0, MUTED, Align::Center);
    c.text(
        bold,
        84.0,
        &temp_text(s.cpu_temp_c),
        240.0,
        182.0,
        mix(ui.accent, WHITE, 0.3),
        Align::Center,
    );
    c.text(
        regular,
        14.0,
        &format!("загрузка {:.0}%", s.cpu_load_pct),
        240.0,
        330.0,
        MUTED,
        Align::Center,
    );
    c.text(regular, 11.0, &date_str(), 240.0, 420.0, DIM, Align::Center);
    c.into_image()
}

fn draw_bars(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());

    c.text(bold, 22.0, &time_str(), 240.0, 38.0, WHITE, Align::Center);
    c.text(
        regular,
        10.0,
        &date_str(),
        240.0,
        68.0,
        MUTED,
        Align::Center,
    );

    let gpu_temp = s.gpu.as_ref().and_then(|g| g.temp_c);
    let rows: [(&str, String, f32); 4] = [
        ("CPU", temp_text(s.cpu_temp_c), frac_temp(s.cpu_temp_c)),
        ("GPU", temp_text(gpu_temp), frac_temp(gpu_temp)),
        (
            "ПАМЯТЬ",
            format!("{:.0}%", mem_pct(s)),
            (mem_pct(s) / 100.0).clamp(0.0, 1.0),
        ),
        (
            "НАГРУЗКА",
            format!("{:.0}%", s.cpu_load_pct),
            (s.cpu_load_pct / 100.0).clamp(0.0, 1.0),
        ),
    ];

    for (i, (label, value, frac)) in rows.iter().enumerate() {
        let y = 120.0 + i as f32 * 78.0;
        let color = ui.bar_color(*frac);
        c.text(
            regular,
            11.0,
            label,
            70.0,
            y,
            mix(color, MUTED, 0.45),
            Align::Left,
        );
        c.text(bold, 19.0, value, 410.0, y - 7.0, color, Align::Right);
        bar(&mut c, ui, 70.0, 410.0, y + 24.0, 12.0, *frac);
    }

    let mut foot = format!("ПОМПА {}", fan_text(s));
    if let Some(t) = s.nvme_temp_c {
        foot.push_str(&format!("  ·  NVMe {t:.0}°C"));
    }
    c.text(regular, 11.0, &foot, 240.0, 436.0, DIM, Align::Center);
    c.into_image()
}

fn draw_dual(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());
    let cpu = s.cpu_temp_c;
    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);

    c.arc(
        240.0,
        240.0,
        178.0,
        ui.stroke(14.0),
        225.0,
        495.0,
        [40, 56, 76],
        0.9,
    );
    if cpu.is_some() {
        c.arc(
            240.0,
            240.0,
            178.0,
            ui.stroke(14.0),
            225.0,
            225.0 + 270.0 * frac_temp(cpu),
            temp_color(ui, cpu.unwrap_or(0.0)),
            1.0,
        );
    }
    c.arc(
        240.0,
        240.0,
        148.0,
        ui.stroke(9.0),
        225.0,
        495.0,
        [40, 56, 76],
        0.8,
    );
    if gpu.is_some() {
        c.arc(
            240.0,
            240.0,
            148.0,
            ui.stroke(9.0),
            225.0,
            225.0 + 270.0 * frac_temp(gpu),
            gpu_color(ui),
            1.0,
        );
    }

    c.text(bold, 40.0, &time_str(), 240.0, 196.0, WHITE, Align::Center);
    c.text(
        regular,
        11.0,
        &date_str(),
        240.0,
        246.0,
        MUTED,
        Align::Center,
    );
    c.text(
        regular,
        13.0,
        &format!("CPU {}   ·   GPU {}", temp_text(cpu), temp_text(gpu)),
        240.0,
        278.0,
        mix(WHITE, MUTED, 0.4),
        Align::Center,
    );
    c.text(
        regular,
        11.0,
        &format!("нагрузка {:.0}%  ·  RAM {:.0}%", s.cpu_load_pct, mem_pct(s)),
        240.0,
        306.0,
        DIM,
        Align::Center,
    );
    c.into_image()
}

fn draw_clock(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());

    c.text(
        bold,
        72.0,
        &time_str(),
        240.0,
        128.0,
        mix(ui.accent, WHITE, 0.25),
        Align::Center,
    );
    c.text(
        regular,
        13.0,
        &date_str(),
        240.0,
        222.0,
        MUTED,
        Align::Center,
    );
    c.round_rect(168.0, 214.0, 312.0, 217.0, 1.5, ui.accent, 0.55);

    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);
    let cols: [(&str, String); 4] = [
        ("CPU", temp_text(s.cpu_temp_c)),
        ("GPU", temp_text(gpu)),
        ("RAM", format!("{:.0}%", mem_pct(s))),
        (
            "ПОМПА",
            match s.fans.first() {
                Some(f) => group(f.rpm),
                None => "—".into(),
            },
        ),
    ];
    let positions = [
        (150.0, 292.0),
        (330.0, 292.0),
        (150.0, 350.0),
        (330.0, 350.0),
    ];
    for (i, (label, value)) in cols.iter().enumerate() {
        let (x, y) = positions[i];
        let color = if *label == "CPU" {
            temp_color(ui, s.cpu_temp_c.unwrap_or(0.0))
        } else {
            WHITE
        };
        c.text(bold, 22.0, value, x, y, color, Align::Center);
        c.text(
            regular,
            9.0,
            label,
            x,
            y + 30.0,
            mix(ui.accent, MUTED, 0.5),
            Align::Center,
        );
    }

    c.text(
        regular,
        11.0,
        &format!(
            "нагрузка {:.0}%  ·  RAM {:.1}/{:.1} ГБ",
            s.cpu_load_pct, s.mem_used_gb, s.mem_total_gb
        ),
        240.0,
        414.0,
        DIM,
        Align::Center,
    );
    c.into_image()
}

fn draw_thermal(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());
    let temp = s.cpu_temp_c.unwrap_or(0.0);
    let color = temp_color(ui, temp);

    c.disc(240.0, 240.0, 206.0, mix([10, 16, 24], color, 0.10), 1.0);
    c.arc(
        240.0,
        240.0,
        214.0,
        ui.stroke(8.0),
        225.0,
        495.0,
        [44, 60, 80],
        0.9,
    );
    if s.cpu_temp_c.is_some() {
        c.arc(
            240.0,
            240.0,
            214.0,
            ui.stroke(8.0),
            225.0,
            225.0 + 270.0 * frac_temp(s.cpu_temp_c),
            color,
            1.0,
        );
    }

    c.text(
        regular,
        13.0,
        "ТЕМПЕРАТУРА CPU",
        240.0,
        150.0,
        MUTED,
        Align::Center,
    );
    c.text(
        bold,
        86.0,
        &temp_text(s.cpu_temp_c),
        240.0,
        176.0,
        WHITE,
        Align::Center,
    );
    c.text(
        regular,
        15.0,
        &format!("нагрузка {:.0}%", s.cpu_load_pct),
        240.0,
        292.0,
        mix(color, WHITE, 0.5),
        Align::Center,
    );

    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);
    c.text(
        regular,
        13.0,
        &format!(
            "GPU {}   ·   RAM {:.0}%   ·   {}",
            temp_text(gpu),
            mem_pct(s),
            fan_text(s)
        ),
        240.0,
        360.0,
        MUTED,
        Align::Center,
    );
    c.text(regular, 11.0, &date_str(), 240.0, 396.0, DIM, Align::Center);
    c.into_image()
}

fn draw_grid(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());

    c.text(bold, 20.0, &time_str(), 240.0, 34.0, WHITE, Align::Center);
    c.text(
        regular,
        10.0,
        &date_str(),
        240.0,
        62.0,
        MUTED,
        Align::Center,
    );

    let gpu = s.gpu.as_ref();
    let cards: [(&str, String, String, Color, f32); 4] = [
        (
            "CPU",
            temp_text(s.cpu_temp_c),
            format!("{:.0}% нагрузки", s.cpu_load_pct),
            temp_color(ui, s.cpu_temp_c.unwrap_or(0.0)),
            (s.cpu_load_pct / 100.0).clamp(0.0, 1.0),
        ),
        (
            "GPU",
            temp_text(gpu.and_then(|g| g.temp_c)),
            match gpu.and_then(|g| g.load_pct) {
                Some(l) => format!("{l:.0}% загрузки"),
                None => "нет данных".into(),
            },
            gpu_color(ui),
            gpu.and_then(|g| g.load_pct)
                .map(|l| (l / 100.0).clamp(0.0, 1.0))
                .unwrap_or(0.0),
        ),
        (
            "ПАМЯТЬ",
            format!("{:.0}%", mem_pct(s)),
            format!("{:.1} / {:.1} ГБ", s.mem_used_gb, s.mem_total_gb),
            ui.accent,
            (mem_pct(s) / 100.0).clamp(0.0, 1.0),
        ),
        (
            "ПОМПА",
            match s.fans.first() {
                Some(f) => group(f.rpm),
                None => "—".into(),
            },
            "об/мин".into(),
            WHITE,
            (s.fans.first().map(|f| f.rpm).unwrap_or(0) as f32 / 3000.0).clamp(0.0, 1.0),
        ),
    ];
    let rects = [
        (60.0, 100.0, 215.0, 210.0),
        (265.0, 100.0, 420.0, 210.0),
        (60.0, 270.0, 215.0, 380.0),
        (265.0, 270.0, 420.0, 380.0),
    ];
    for (i, (label, value, sub, color, frac)) in cards.iter().enumerate() {
        let (x0, y0, x1, y1) = rects[i];
        c.round_rect(
            x0 - 1.0,
            y0 - 1.0,
            x1 + 1.0,
            y1 + 1.0,
            17.0,
            [38, 56, 78],
            0.85,
        );
        c.round_rect(
            x0,
            y0,
            x1,
            y1,
            16.0,
            mix([14, 24, 37], ui.accent, 0.07),
            0.95,
        );
        c.text(
            regular,
            10.0,
            label,
            x0 + 15.0,
            y0 + 12.0,
            MUTED,
            Align::Left,
        );
        c.text(bold, 26.0, value, x0 + 15.0, y0 + 34.0, *color, Align::Left);
        c.text(regular, 10.0, sub, x0 + 15.0, y0 + 72.0, DIM, Align::Left);
        let bh = ui.bar_h(5.0);
        c.round_rect(
            x0 + 15.0,
            y1 - 8.0 - bh,
            x1 - 15.0,
            y1 - 8.0,
            bh / 2.0,
            [34, 48, 66],
            1.0,
        );
        let w = ((x1 - x0 - 30.0) * frac).max(5.0);
        c.round_rect(
            x0 + 15.0,
            y1 - 8.0 - bh,
            x0 + 15.0 + w,
            y1 - 8.0,
            bh / 2.0,
            ui.bar_color(*frac),
            1.0,
        );
    }
    c.into_image()
}

fn draw_mono(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());

    c.text(regular, 12.0, &time_str(), 132.0, 62.0, MUTED, Align::Left);
    c.text(regular, 12.0, &date_str(), 348.0, 62.0, MUTED, Align::Right);

    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);
    let rows: [(&str, String, f32, Color); 3] = [
        (
            "ТЕМПЕРАТУРА CPU",
            temp_text(s.cpu_temp_c),
            52.0,
            temp_color(ui, s.cpu_temp_c.unwrap_or(0.0)),
        ),
        ("GPU", temp_text(gpu), 36.0, gpu_color(ui)),
        ("ПАМЯТЬ", format!("{:.0}%", mem_pct(s)), 36.0, WHITE),
    ];
    let mut y = 104.0f32;
    for (label, value, size, color) in rows.iter() {
        c.round_rect(114.0, y + 2.0, 118.0, y + 2.0 + *size, 2.0, ui.accent, 0.85);
        c.text(
            regular,
            10.0,
            label,
            132.0,
            y,
            mix(ui.accent, DIM, 0.35),
            Align::Left,
        );
        c.text(bold, *size, value, 132.0, y + 12.0, *color, Align::Left);
        y += size + 26.0;
        c.rect(132, y as i32, 348, y as i32 + 1, ui.accent, 0.28);
        y += 14.0;
    }
    c.text(regular, 10.0, "ПОМПА", 132.0, y, DIM, Align::Left);
    c.text(
        bold,
        24.0,
        &fan_text(s),
        132.0,
        y + 12.0,
        mix(ui.accent, WHITE, 0.5),
        Align::Left,
    );
    c.into_image()
}

// ------------------------------------------------------- themed skin helpers

fn scanlines(c: &mut Canvas, step: i32, alpha: f32) {
    let mut y = 0;
    while y < c.height as i32 {
        c.rect(0, y, c.width as i32, y + 1, [0, 0, 0], alpha);
        y += step;
    }
}

#[allow(clippy::too_many_arguments)]
fn ticks(
    c: &mut Canvas,
    cx: f32,
    cy: f32,
    r0: f32,
    r1: f32,
    count: u32,
    start: f32,
    span: f32,
    color: Color,
    alpha: f32,
    width: f32,
) {
    for i in 0..=count {
        let a = (start + span * i as f32 / count as f32).to_radians();
        let (sx, sy) = (cx + a.sin() * r0, cy - a.cos() * r0);
        let (ex, ey) = (cx + a.sin() * r1, cy - a.cos() * r1);
        c.line(sx, sy, ex, ey, width, color, alpha);
    }
}

/// Synthwave sun: disc with horizontal slits in the lower half.
fn striped_sun(c: &mut Canvas, cx: f32, cy: f32, r: f32, top: Color, bottom: Color) {
    let mut dy = -(r as i32);
    while dy <= r as i32 {
        let y = cy + dy as f32;
        let half = (r * r - (dy as f32).powi(2)).max(0.0).sqrt();
        let slit = dy > 0 && ((dy as f32 / 7.0) as i32) % 2 == 0;
        if !slit {
            let t = (dy as f32 + r) / (2.0 * r);
            let color = mix(top, bottom, t);
            c.rect(
                (cx - half) as i32,
                y as i32,
                (cx + half) as i32,
                y as i32 + 1,
                color,
                1.0,
            );
        }
        dy += 1;
    }
}

fn hazard(c: &mut Canvas, y0: i32, y1: i32) {
    c.rect(0, y0, c.width as i32, y1, [10, 10, 12], 1.0);
    let mut x = -200;
    while x < c.width as i32 + 200 {
        c.line(
            (x + 40) as f32,
            y1 as f32,
            x as f32,
            y0 as f32,
            9.0,
            [252, 214, 10],
            0.95,
        );
        x += 34;
    }
}

fn dotted_leader(c: &mut Canvas, x0: f32, x1: f32, y: f32, color: Color) {
    let mut x = x0;
    while x < x1 {
        c.rect(x as i32, y as i32, x as i32 + 2, y as i32 + 2, color, 1.0);
        x += 6.0;
    }
}

fn diamond(c: &mut Canvas, x: f32, y: f32, r: f32, color: Color, alpha: f32) {
    c.line(x, y - r, x + r, y, 1.5, color, alpha);
    c.line(x + r, y, x, y + r, 1.5, color, alpha);
    c.line(x, y + r, x - r, y, 1.5, color, alpha);
    c.line(x - r, y, x, y - r, 1.5, color, alpha);
}

// ------------------------------------------------------------ themed skins

fn draw_racing(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    c.vertical_gradient([4, 6, 10], [13, 8, 20]);
    for i in 0..14 {
        let x = 20.0 + i as f32 * 34.0;
        c.line(x, 480.0, x + 90.0, 0.0, 1.0, [90, 130, 170], 0.05);
    }
    let (bold, regular) = (ui.bold(), ui.regular());
    let temp = s.cpu_temp_c.unwrap_or(0.0);
    let load = (s.cpu_load_pct / 100.0).clamp(0.0, 1.0);
    let (cx, cy, r) = (240.0f32, 258.0f32, 168.0f32);

    ticks(
        &mut c,
        cx,
        cy,
        r - 6.0,
        r + 10.0,
        48,
        225.0,
        270.0,
        [92, 112, 132],
        0.5,
        ui.stroke(2.0),
    );
    c.arc(cx, cy, r, ui.stroke(10.0), 225.0, 495.0, [28, 36, 48], 0.9);
    c.arc(
        cx,
        cy,
        r,
        10.0,
        225.0,
        225.0 + 270.0 * load,
        [34, 224, 255],
        1.0,
    );
    let a = (225.0 + 270.0 * load).to_radians();
    c.disc(
        cx + a.sin() * r,
        cy - a.cos() * r,
        6.0,
        [190, 248, 255],
        1.0,
    );

    c.text(
        regular,
        11.0,
        "CPU TEMP",
        cx,
        cy - 96.0,
        [120, 150, 175],
        Align::Center,
    );
    let value = if s.cpu_temp_c.is_some() {
        format!("{temp:.0}°C")
    } else {
        "—".into()
    };
    c.text(bold, 58.0, &value, cx, cy - 62.0, WHITE, Align::Center);
    c.text(
        bold,
        20.0,
        &format!("{:.0}%", s.cpu_load_pct),
        cx,
        cy + 58.0,
        WHITE,
        Align::Center,
    );
    c.text(
        regular,
        9.0,
        "LOAD",
        cx,
        cy + 88.0,
        [100, 130, 155],
        Align::Center,
    );

    c.round_rect(
        cx + 96.0,
        cy + 44.0,
        cx + 134.0,
        cy + 92.0,
        8.0,
        [20, 30, 44],
        1.0,
    );
    c.text(
        bold,
        26.0,
        "D",
        cx + 115.0,
        cy + 52.0,
        [34, 224, 255],
        Align::Center,
    );

    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);
    c.text(
        regular,
        13.0,
        &format!(
            "GPU {}   ·   RAM {:.0}%   ·   {}",
            temp_text(gpu),
            mem_pct(s),
            fan_text(s)
        ),
        cx,
        404.0,
        [150, 170, 190],
        Align::Center,
    );
    c.into_image()
}

fn draw_vault(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    c.vertical_gradient([6, 12, 7], [3, 7, 4]);
    scanlines(&mut c, 3, 0.10);
    let (mono, bold) = (ui.mono(), ui.bold());
    let green = [72, 255, 128];
    let dim = [34, 132, 66];

    c.text(
        mono,
        11.0,
        "VAULT-TEC // S.P.E.C.I.A.L. MONITOR",
        240.0,
        24.0,
        dim,
        Align::Center,
    );
    c.rect(60, 44, 420, 45, green, 0.35);

    c.text(mono, 11.0, "CORE TEMP", 96.0, 62.0, dim, Align::Left);
    let value = if s.cpu_temp_c.is_some() {
        format!("{:.0}", s.cpu_temp_c.unwrap_or(0.0))
    } else {
        "--".into()
    };
    c.text(bold, 64.0, &value, 96.0, 82.0, green, Align::Left);
    c.text(mono, 20.0, "°C", 202.0, 132.0, green, Align::Left);

    // bracket frame around the big reading
    for (x0, y0, x1, y1) in [
        (60.0, 58.0, 88.0, 58.0),
        (60.0, 58.0, 60.0, 86.0),
        (420.0, 58.0, 392.0, 58.0),
        (420.0, 58.0, 420.0, 86.0),
        (60.0, 172.0, 88.0, 172.0),
        (60.0, 172.0, 60.0, 144.0),
        (420.0, 172.0, 392.0, 172.0),
        (420.0, 172.0, 420.0, 144.0),
    ] {
        c.line(x0, y0, x1, y1, 1.5, green, 0.5);
    }

    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);
    let rows = [
        ("CPU", temp_text(s.cpu_temp_c)),
        ("GPU", temp_text(gpu)),
        ("MEM", format!("{:.0}%", mem_pct(s))),
        ("PUMP", fan_text(s)),
        ("NVME", temp_text(s.nvme_temp_c)),
    ];
    let mut y = 206.0f32;
    for (label, value) in rows.iter() {
        c.text(mono, 13.0, label, 96.0, y, green, Align::Left);
        dotted_leader(&mut c, 170.0, 330.0, y + 8.0, dim);
        c.text(mono, 13.0, value, 384.0, y, green, Align::Right);
        y += 38.0;
    }

    c.rect(60, 412, 420, 413, green, 0.35);
    c.text(mono, 11.0, "STATUS: NOMINAL", 96.0, 426.0, dim, Align::Left);
    c.rect(394, 424, 406, 440, green, 0.9);
    c.into_image()
}

fn draw_crystal(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    c.radial_gradient(240.0, 232.0, 330.0, [13, 28, 56], [2, 4, 10]);
    for (x, y, a) in [
        (92.0, 120.0, 0.5),
        (384.0, 96.0, 0.4),
        (120.0, 384.0, 0.35),
        (362.0, 356.0, 0.45),
    ] {
        c.disc(x, y, 1.8, [200, 220, 255], a);
    }
    let (serif, regular) = (ui.serif(), ui.regular());
    let cream = [232, 223, 200];
    let gold = [201, 169, 97];

    c.arc(240.0, 236.0, 206.0, 2.5, 0.0, 360.0, gold, 0.8);
    c.arc(240.0, 236.0, 196.0, 1.0, 0.0, 360.0, cream, 0.3);
    for (dx, dy) in [(0.0, -206.0), (206.0, 0.0), (0.0, 206.0), (-206.0, 0.0)] {
        diamond(&mut c, 240.0 + dx, 236.0 + dy, 6.0, gold, 0.9);
    }

    c.text(
        regular,
        10.0,
        "C R Y S T A L",
        240.0,
        140.0,
        gold,
        Align::Center,
    );
    let value = if s.cpu_temp_c.is_some() {
        format!("{:.0}°", s.cpu_temp_c.unwrap_or(0.0))
    } else {
        "—".into()
    };
    c.text(serif, 74.0, &value, 240.0, 164.0, cream, Align::Center);
    c.text(regular, 12.0, "CPU", 240.0, 254.0, gold, Align::Center);
    c.line(190.0, 278.0, 290.0, 278.0, 1.0, gold, 0.5);

    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);
    c.text(
        serif,
        20.0,
        &format!("GPU {}", temp_text(gpu)),
        156.0,
        300.0,
        cream,
        Align::Center,
    );
    c.text(
        serif,
        20.0,
        &format!("RAM {:.0}%", mem_pct(s)),
        324.0,
        300.0,
        cream,
        Align::Center,
    );
    diamond(&mut c, 240.0, 312.0, 4.0, gold, 0.7);
    c.text(
        serif,
        18.0,
        &fan_text(s),
        240.0,
        336.0,
        cream,
        Align::Center,
    );
    c.text(
        regular,
        11.0,
        &date_str(),
        240.0,
        372.0,
        [140, 160, 190],
        Align::Center,
    );
    c.into_image()
}

fn draw_vice(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    for y in 0..300 {
        let t = y as f32 / 300.0;
        let col = mix([26, 10, 46], [255, 107, 53], t.powf(1.5));
        c.rect(0, y, 480, y + 1, col, 1.0);
    }
    striped_sun(&mut c, 240.0, 244.0, 92.0, [255, 226, 120], [255, 92, 160]);
    c.rect(0, 300, 480, 302, [255, 120, 190], 0.9);
    c.rect(0, 302, 480, 480, [6, 4, 12], 1.0);
    for i in 0..=10 {
        let x = 240.0 + (i as f32 - 5.0) * 48.0;
        c.line(240.0, 302.0, x, 480.0, 1.0, [255, 64, 160], 0.3);
    }
    for i in 1..8 {
        let y = 302.0 + (i * i) as f32 * 3.4;
        c.line(0.0, y, 480.0, y, 1.0, [255, 64, 160], 0.22);
    }

    let (bold, regular) = (ui.bold(), ui.regular());
    c.text(
        bold,
        13.0,
        "N I G H T   D R I V E",
        240.0,
        26.0,
        [255, 214, 240],
        Align::Center,
    );
    let value = if s.cpu_temp_c.is_some() {
        format!("{:.0}°C", s.cpu_temp_c.unwrap_or(0.0))
    } else {
        "—".into()
    };
    c.text(
        bold,
        54.0,
        &value,
        243.0,
        62.0,
        [120, 20, 90],
        Align::Center,
    );
    c.text(
        bold,
        54.0,
        &value,
        240.0,
        59.0,
        [255, 236, 250],
        Align::Center,
    );
    c.text(
        regular,
        11.0,
        "CPU",
        240.0,
        126.0,
        [255, 190, 225],
        Align::Center,
    );

    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);
    c.text(
        bold,
        15.0,
        &format!("GPU {}   ·   RAM {:.0}%", temp_text(gpu), mem_pct(s)),
        240.0,
        356.0,
        [120, 230, 255],
        Align::Center,
    );
    c.text(
        bold,
        15.0,
        &format!("ПОМПА {}", fan_text(s)),
        240.0,
        392.0,
        [255, 160, 220],
        Align::Center,
    );
    c.into_image()
}

fn draw_cyber(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    c.vertical_gradient([9, 9, 12], [14, 11, 8]);
    let (bold, mono) = (ui.bold(), ui.mono());
    let yellow = [252, 238, 10];
    let cyan = [0, 240, 255];

    hazard(&mut c, 0, 16);
    hazard(&mut c, 464, 480);
    c.line(0.0, 58.0, 480.0, 18.0, 2.0, yellow, 0.45);

    c.text(mono, 11.0, "CPU // TEMP", 72.0, 62.0, cyan, Align::Left);
    let value = if s.cpu_temp_c.is_some() {
        format!("{:.0}", s.cpu_temp_c.unwrap_or(0.0))
    } else {
        "--".into()
    };
    c.text(bold, 86.0, &value, 70.0, 82.0, yellow, Align::Left);
    c.text(bold, 26.0, "°C", 200.0, 92.0, yellow, Align::Left);

    // vertical load bar
    let load = (s.cpu_load_pct / 100.0).clamp(0.0, 1.0);
    let bw = ui.stroke(16.0);
    let bx = 400.0 - bw / 2.0;
    c.round_rect(bx, 78.0, bx + bw, 320.0, bw / 2.0, [26, 30, 34], 1.0);
    let h = 242.0 * load;
    c.round_rect(
        bx,
        320.0 - h,
        bx + bw,
        320.0,
        bw / 2.0,
        ui.bar_color(load),
        1.0,
    );
    let mut y = 320.0;
    while y > 78.0 {
        c.rect(410, y as i32, 420, y as i32 + 1, [80, 90, 96], 0.8);
        y -= 24.2;
    }
    c.text(
        mono,
        9.0,
        "LOAD",
        400.0,
        332.0,
        [120, 140, 150],
        Align::Center,
    );

    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);
    let rows = [
        ("GPU", temp_text(gpu)),
        ("MEM", format!("{:.0}%", mem_pct(s))),
        ("PUMP", fan_text(s)),
    ];
    let mut yy = 352.0f32;
    for (label, v) in rows.iter() {
        c.text(mono, 11.0, label, 72.0, yy, cyan, Align::Left);
        c.text(mono, 15.0, v, 150.0, yy - 3.0, WHITE, Align::Left);
        c.rect(
            72,
            (yy + 26.0) as i32,
            408,
            (yy + 26.0) as i32 + 1,
            [70, 70, 60],
            0.6,
        );
        yy += 34.0;
    }
    c.text(
        mono,
        10.0,
        "SYS // ONLINE",
        240.0,
        440.0,
        [150, 150, 120],
        Align::Center,
    );
    c.into_image()
}

fn draw_doom(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = canvas_for(ui);
    c.vertical_gradient([14, 5, 5], [4, 2, 2]);
    for i in 0..90 {
        let x = i * 137 % 470;
        let y = i * 89 % 470;
        c.rect(x, y, x + 3, y + 3, [90, 22, 16], 0.22);
    }
    let (bold, mono) = (ui.bold(), ui.mono());
    let red = [255, 59, 31];
    let amber = [201, 162, 39];
    let white = [242, 232, 222];

    c.text(
        mono,
        11.0,
        "MARS BASE // SECTOR 07",
        240.0,
        26.0,
        amber,
        Align::Center,
    );
    let value = if s.cpu_temp_c.is_some() {
        format!("{:.0}", s.cpu_temp_c.unwrap_or(0.0))
    } else {
        "--".into()
    };
    c.text(bold, 92.0, &value, 214.0, 62.0, white, Align::Center);
    c.text(bold, 22.0, "°C", 322.0, 118.0, red, Align::Left);

    let gpu_load = s.gpu.as_ref().and_then(|g| g.load_pct);
    let rows: [(&str, f32); 3] = [
        ("CPU LOAD", (s.cpu_load_pct / 100.0).clamp(0.0, 1.0)),
        (
            "GPU LOAD",
            (gpu_load.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0),
        ),
        ("MEMORY", (mem_pct(s) / 100.0).clamp(0.0, 1.0)),
    ];
    let mut y = 232.0f32;
    for (label, frac) in rows.iter() {
        c.text(mono, 10.0, label, 96.0, y, amber, Align::Left);
        c.text(
            mono,
            11.0,
            &format!("{:.0}%", frac * 100.0),
            384.0,
            y,
            white,
            Align::Right,
        );
        let bh = ui.bar_h(14.0);
        c.round_rect(96.0, y + 20.0, 384.0, y + 20.0 + bh, 3.0, [40, 18, 14], 1.0);
        let w = 288.0 * frac;
        c.round_rect(
            96.0,
            y + 20.0,
            96.0 + w.max(6.0),
            y + 20.0 + bh,
            3.0,
            ui.bar_color(*frac),
            1.0,
        );
        // hatch marks
        let mut hx = 110.0;
        while hx < 384.0 {
            c.rect(
                hx as i32,
                (y + 20.0) as i32,
                hx as i32 + 1,
                (y + 34.0) as i32,
                [0, 0, 0],
                0.25,
            );
            hx += 16.0;
        }
        y += 62.0;
    }

    let gpu_temp = s.gpu.as_ref().and_then(|g| g.temp_c);
    c.text(
        mono,
        11.0,
        &format!("GPU {}   ·   {}", temp_text(gpu_temp), fan_text(s)),
        240.0,
        424.0,
        [170, 120, 110],
        Align::Center,
    );
    c.into_image()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_ids_are_unique_and_resolvable() {
        let mut ids: Vec<&str> = all().iter().map(|s| s.id).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "id скинов должны быть уникальны");
        assert!(count >= 5);
        for skin in all() {
            assert_eq!(find(skin.id).id, skin.id);
        }
        assert_eq!(find("nope").id, all()[0].id);
    }
}
