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

// ---------------------------------------------------------------- public API

pub struct Ui<'a> {
    pub fonts: &'a crate::canvas::Fonts,
    pub accent: Color,
    pub background: Option<&'a RgbImage>,
}

impl Ui<'_> {
    fn bold(&self) -> &FontVec {
        &self.fonts.bold
    }

    fn regular(&self) -> &FontVec {
        &self.fonts.regular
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

fn bar(c: &mut Canvas, ui: &Ui, x0: f32, x1: f32, y: f32, h: f32, frac: f32, color: Color) {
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
    c.round_rect(x0, y, x0 + w, y + h, h / 2.0, color, 1.0);
}

fn dial_ring(c: &mut Canvas, ui: &Ui, s: &Stats, cx: f32, cy: f32, r: f32, th: f32) {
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
    let mut c = Canvas::new(480, 480);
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
    c.arc(240.0, 250.0, 125.0, 5.0, 225.0, 495.0, [34, 48, 66], 0.7);
    let load = (s.cpu_load_pct / 100.0).clamp(0.0, 1.0);
    if load > 0.003 {
        c.arc(
            240.0,
            250.0,
            125.0,
            5.0,
            225.0,
            225.0 + 270.0 * load,
            scale_color(load),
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

    let mut bottom = s.cpu_model.clone();
    if !s.uptime.is_empty() {
        if !bottom.is_empty() {
            bottom.push_str("  ·  ");
        }
        bottom.push_str(&format!("uptime {}", s.uptime));
    }
    if !bottom.is_empty() {
        c.text(
            regular,
            10.0,
            &bottom,
            240.0,
            448.0,
            [52, 66, 84],
            Align::Center,
        );
    }
    c.into_image()
}

fn draw_minimal(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = Canvas::new(480, 480);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());
    let temp = s.cpu_temp_c.unwrap_or(0.0);
    let color = temp_color(ui, temp);

    c.text(regular, 15.0, &time_str(), 240.0, 72.0, DIM, Align::Center);
    c.arc(240.0, 240.0, 196.0, 6.0, 225.0, 495.0, [40, 56, 76], 0.85);
    if s.cpu_temp_c.is_some() {
        c.arc(
            240.0,
            240.0,
            196.0,
            6.0,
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
    let mut c = Canvas::new(480, 480);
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
        let color = scale_color(*frac);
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
        bar(&mut c, ui, 70.0, 410.0, y + 24.0, 12.0, *frac, color);
    }

    let mut foot = format!("ПОМПА {}", fan_text(s));
    if let Some(t) = s.nvme_temp_c {
        foot.push_str(&format!("  ·  NVMe {t:.0}°C"));
    }
    c.text(regular, 11.0, &foot, 240.0, 436.0, DIM, Align::Center);
    c.into_image()
}

fn draw_dual(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = Canvas::new(480, 480);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());
    let cpu = s.cpu_temp_c;
    let gpu = s.gpu.as_ref().and_then(|g| g.temp_c);

    c.arc(240.0, 240.0, 178.0, 14.0, 225.0, 495.0, [40, 56, 76], 0.9);
    if cpu.is_some() {
        c.arc(
            240.0,
            240.0,
            178.0,
            14.0,
            225.0,
            225.0 + 270.0 * frac_temp(cpu),
            temp_color(ui, cpu.unwrap_or(0.0)),
            1.0,
        );
    }
    c.arc(240.0, 240.0, 148.0, 9.0, 225.0, 495.0, [40, 56, 76], 0.8);
    if gpu.is_some() {
        c.arc(
            240.0,
            240.0,
            148.0,
            9.0,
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
    let mut c = Canvas::new(480, 480);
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
    for (i, (label, value)) in cols.iter().enumerate() {
        let x = 96.0 + i as f32 * 96.0;
        let color = if *label == "CPU" {
            temp_color(ui, s.cpu_temp_c.unwrap_or(0.0))
        } else {
            WHITE
        };
        c.text(bold, 21.0, value, x, 316.0, color, Align::Center);
        c.text(
            regular,
            9.0,
            label,
            x,
            350.0,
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
    let mut c = Canvas::new(480, 480);
    ui.bg(&mut c);
    let (bold, regular) = (ui.bold(), ui.regular());
    let temp = s.cpu_temp_c.unwrap_or(0.0);
    let color = temp_color(ui, temp);

    c.disc(240.0, 240.0, 206.0, mix([10, 16, 24], color, 0.10), 1.0);
    c.arc(240.0, 240.0, 214.0, 8.0, 225.0, 495.0, [44, 60, 80], 0.9);
    if s.cpu_temp_c.is_some() {
        c.arc(
            240.0,
            240.0,
            214.0,
            8.0,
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
    let mut c = Canvas::new(480, 480);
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
        c.round_rect(
            x0 + 15.0,
            y1 - 13.0,
            x1 - 15.0,
            y1 - 8.0,
            2.5,
            [34, 48, 66],
            1.0,
        );
        let w = ((x1 - x0 - 30.0) * frac).max(5.0);
        c.round_rect(
            x0 + 15.0,
            y1 - 13.0,
            x0 + 15.0 + w,
            y1 - 8.0,
            2.5,
            scale_color(*frac),
            1.0,
        );
    }
    c.into_image()
}

fn draw_mono(ui: &Ui, s: &Stats) -> RgbImage {
    let mut c = Canvas::new(480, 480);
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
