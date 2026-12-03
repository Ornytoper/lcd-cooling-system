//! Settings window: pick a skin, adjust rotation/brightness, apply.
//!
//! The window never touches the serial port: it renders the same skin code the
//! daemon uses, writes `config.toml`, and the running daemon picks the change
//! up on the fly.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use image::RgbImage;

use turzx_lcd::canvas::{self, Color, Fonts};
use turzx_lcd::config::{Config, SkinCfg};
use turzx_lcd::metrics::Metric;
use turzx_lcd::skins::{self, Ui};
use turzx_lcd::stats::{Collector, Stats};

const THUMB: f32 = 112.0;
const PREVIEW: f32 = 450.0;

const MUTED: egui::Color32 = egui::Color32::from_rgb(130, 148, 168);
const DIM: egui::Color32 = egui::Color32::from_rgb(92, 108, 126);
const OK: egui::Color32 = egui::Color32::from_rgb(120, 220, 150);
const ERR: egui::Color32 = egui::Color32::from_rgb(255, 120, 120);
const WARN: egui::Color32 = egui::Color32::from_rgb(255, 196, 110);

const PALETTE: [(&str, [u8; 3]); 7] = [
    ("#35C8FF", [0x35, 0xC8, 0xFF]),
    ("#4BE3B0", [0x4B, 0xE3, 0xB0]),
    ("#FFB020", [0xFF, 0xB0, 0x20]),
    ("#FF6FAE", [0xFF, 0x6F, 0xAE]),
    ("#A970FF", [0xA9, 0x70, 0xFF]),
    ("#FF5A5A", [0xFF, 0x5A, 0x5A]),
    ("#E8F0FA", [0xE8, 0xF0, 0xFA]),
];

/// `systemctl is-enabled turzx-lcd` without root.
fn autostart_enabled() -> bool {
    std::process::Command::new("systemctl")
        .args(["is-enabled", "turzx-lcd"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
        .unwrap_or(false)
}

fn to_color_image(img: &RgbImage) -> egui::ColorImage {
    egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw())
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for path in [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ] {
        if let Ok(data) = std::fs::read(path) {
            fonts.font_data.insert(
                "cyrillic".to_owned(),
                egui::FontData::from_owned(data).into(),
            );
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, "cyrillic".to_owned());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy, PartialEq)]
enum BarChoice {
    Scale,
    Accent,
    Fixed,
}

struct App {
    config_path: PathBuf,
    cfg: Config,
    fonts: Fonts,
    collector: Collector,
    stats: Stats,
    accent: Color,
    background: Option<RgbImage>,
    selected: usize,
    rotation: u32,
    brightness: u8,
    thumbs: Vec<egui::TextureHandle>,
    big: Option<egui::TextureHandle>,
    big_stamp: u64,
    last_refresh: Instant,
    status: String,
    status_ok: bool,
    daemon: Option<(u64, u32, String, u32)>,
    status_path: PathBuf,
    accent_rgb: [u8; 3],
    autostart: bool,
    autostart_busy: bool,
    pending: Option<mpsc::Receiver<Result<String, String>>>,
    skin_text_scale: f32,
    skin_bar_scale: f32,
    skin_bar_mode: BarChoice,
    skin_bar_fixed: [u8; 3],
    use_accent_override: bool,
    skin_accent_rgb: [u8; 3],
    skin_primary: Metric,
    skin_metrics: Vec<Metric>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, config_path: PathBuf) -> Self {
        install_fonts(&cc.egui_ctx);
        let cfg = Config::load_or_default(&config_path);
        let fonts = Fonts::load().expect("шрифты DejaVu не найдены");
        let accent = canvas::hex(&cfg.theme.accent);
        let background = load_bg(&cfg.theme.background);
        let collector = Collector::new(cfg.stats.gpu);
        let selected = skins::all()
            .iter()
            .position(|s| s.id == cfg.theme.skin)
            .unwrap_or(0);
        let status_path = config_path
            .parent()
            .map(|p| p.join("turzx-lcd.status"))
            .unwrap_or_else(|| PathBuf::from("turzx-lcd.status"));
        let mut app = Self {
            selected,
            rotation: cfg.display.rotation,
            brightness: cfg.display.brightness,
            config_path,
            cfg,
            fonts,
            collector,
            stats: Stats::default(),
            accent,
            background,
            thumbs: Vec::new(),
            big: None,
            big_stamp: 0,
            last_refresh: Instant::now() - Duration::from_secs(5),
            status: String::new(),
            status_ok: true,
            daemon: read_daemon(&status_path),
            status_path,
            accent_rgb: accent,
            autostart: autostart_enabled(),
            autostart_busy: false,
            pending: None,
            skin_text_scale: skins::DEFAULT_TEXT_SCALE,
            skin_bar_scale: 1.0,
            skin_bar_mode: BarChoice::Scale,
            skin_bar_fixed: [63, 214, 107],
            use_accent_override: false,
            skin_accent_rgb: accent,
            skin_primary: turzx_lcd::metrics::DEFAULT_PRIMARY,
            skin_metrics: turzx_lcd::metrics::DEFAULT_ROWS.to_vec(),
        };
        app.load_skin_cfg();
        app.stats = app.collector.sample();
        app.render_all(&cc.egui_ctx);
        app
    }

    fn draw_skin(&self, skin: &skins::Skin, stats: &Stats) -> RgbImage {
        let cfg = self.skin_cfg_for(skin.id);
        let ui =
            Ui::new(&self.fonts, self.accent, self.background.as_ref()).with_overrides(Some(&cfg));
        (skin.draw)(&ui, stats)
    }

    fn skin_cfg_for(&self, id: &str) -> SkinCfg {
        if id == skins::all()[self.selected].id {
            self.pending_skin_cfg()
        } else {
            self.cfg.skins.get(id).cloned().unwrap_or_default()
        }
    }

    fn pending_skin_cfg(&self) -> SkinCfg {
        let defaults = skins::DEFAULT_TEXT_SCALE;
        SkinCfg {
            accent: if self.use_accent_override {
                Some(canvas::to_hex(self.skin_accent_rgb))
            } else {
                None
            },
            text_scale: if (self.skin_text_scale - defaults).abs() > 0.005 {
                Some(self.skin_text_scale)
            } else {
                None
            },
            bar_scale: if (self.skin_bar_scale - 1.0).abs() > 0.005 {
                Some(self.skin_bar_scale)
            } else {
                None
            },
            bar_colors: match self.skin_bar_mode {
                BarChoice::Scale => None,
                BarChoice::Accent => Some("accent".into()),
                BarChoice::Fixed => Some(canvas::to_hex(self.skin_bar_fixed)),
            },
            primary: if self.skin_primary != turzx_lcd::metrics::DEFAULT_PRIMARY {
                Some(self.skin_primary.id().to_string())
            } else {
                None
            },
            metrics: if self.skin_metrics != turzx_lcd::metrics::DEFAULT_ROWS.to_vec() {
                Some(
                    self.skin_metrics
                        .iter()
                        .map(|m| m.id().to_string())
                        .collect(),
                )
            } else {
                None
            },
        }
    }

    fn load_skin_cfg(&mut self) {
        let id = skins::all()[self.selected].id;
        let c = self.cfg.skins.get(id).cloned().unwrap_or_default();
        self.use_accent_override = c.accent.is_some();
        self.skin_accent_rgb = c.accent.as_deref().map(canvas::hex).unwrap_or(self.accent);
        self.skin_text_scale = c.text_scale.unwrap_or(skins::DEFAULT_TEXT_SCALE);
        self.skin_bar_scale = c.bar_scale.unwrap_or(1.0);
        self.skin_bar_mode = match c
            .bar_colors
            .as_deref()
            .map(skins::BarMode::parse)
            .unwrap_or(skins::BarMode::Scale)
        {
            skins::BarMode::Scale => BarChoice::Scale,
            skins::BarMode::Accent => BarChoice::Accent,
            skins::BarMode::Fixed(color) => {
                self.skin_bar_fixed = color;
                BarChoice::Fixed
            }
        };
        self.skin_primary = c
            .primary
            .as_deref()
            .and_then(Metric::parse)
            .unwrap_or(turzx_lcd::metrics::DEFAULT_PRIMARY);
        self.skin_metrics = c
            .metrics
            .as_ref()
            .map(|list| list.iter().filter_map(|id| Metric::parse(id)).collect())
            .unwrap_or_else(|| turzx_lcd::metrics::DEFAULT_ROWS.to_vec());
    }

    fn render_all(&mut self, ctx: &egui::Context) {
        let stats = self.stats.clone();
        self.thumbs.clear();
        for (i, skin) in skins::all().iter().enumerate() {
            let img = self.draw_skin(skin, &stats);
            self.thumbs.push(ctx.load_texture(
                format!("thumb-{i}"),
                to_color_image(&img),
                egui::TextureOptions::LINEAR,
            ));
        }
        self.render_big(ctx);
        self.last_refresh = Instant::now();
    }

    fn render_big(&mut self, ctx: &egui::Context) {
        let stats = self.stats.clone();
        let skin = &skins::all()[self.selected];
        let img = self.draw_skin(skin, &stats);
        self.big = Some(ctx.load_texture(
            format!("big-{}", self.big_stamp),
            to_color_image(&img),
            egui::TextureOptions::LINEAR,
        ));
        self.big_stamp += 1;
    }

    fn apply(&mut self) {
        let skin = &skins::all()[self.selected];
        // Re-read from disk so edits made outside the window are not clobbered.
        let mut cfg = Config::load_or_default(&self.config_path);
        cfg.theme.skin = skin.id.to_string();
        cfg.theme.accent = canvas::to_hex(self.accent);
        cfg.display.rotation = self.rotation;
        cfg.display.brightness = self.brightness;
        let id = skin.id.to_string();
        let pending = self.pending_skin_cfg();
        if pending.is_empty() {
            cfg.skins.remove(&id);
        } else {
            cfg.skins.insert(id, pending);
        }
        self.cfg = cfg.clone();
        match cfg.save(&self.config_path) {
            Ok(()) => {
                self.status = format!(
                    "Применено: «{}», поворот {}°, яркость {}%, настройки скина сохранены",
                    skin.title, self.rotation, self.brightness
                );
                self.status_ok = true;
            }
            Err(e) => {
                self.status = format!("Ошибка сохранения: {e}");
                self.status_ok = false;
            }
        }
    }

    fn autostart_command(enable: bool) -> Vec<String> {
        let unit = Path::new("/etc/systemd/system/turzx-lcd.service");
        let project = Self::project_dir();
        if enable && !unit.exists() {
            vec![
                "bash".into(),
                project
                    .join("tools/install-service.sh")
                    .display()
                    .to_string(),
            ]
        } else {
            vec![
                "systemctl".into(),
                if enable { "enable" } else { "disable" }.into(),
                "turzx-lcd".into(),
            ]
        }
    }

    fn project_dir() -> PathBuf {
        Config::default_path()
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn set_autostart(&mut self, enable: bool) {
        let args = Self::autostart_command(enable);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = std::process::Command::new("pkexec").args(&args).output();
            let msg = match result {
                Ok(o) if o.status.success() => Ok(if enable {
                    "Автозапуск включён".to_string()
                } else {
                    "Автозапуск выключен".to_string()
                }),
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    Err(if err.is_empty() {
                        "pkexec завершился с ошибкой (диалог отменён?)".to_string()
                    } else {
                        err
                    })
                }
                Err(e) => Err(format!("не удалось запустить pkexec: {e}")),
            };
            let _ = tx.send(msg);
        });
        self.pending = Some(rx);
        self.autostart_busy = true;
        self.status = if enable {
            "Запрашиваю права для включения автозапуска…".into()
        } else {
            "Запрашиваю права для выключения автозапуска…".into()
        };
        self.status_ok = true;
    }

    fn poll_autostart(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(Ok(msg)) => {
                self.status = msg;
                self.status_ok = true;
                self.autostart = autostart_enabled();
                self.pending = None;
                self.autostart_busy = false;
            }
            Ok(Err(err)) => {
                self.status = format!("Автозапуск: {err}");
                self.status_ok = false;
                self.pending = None;
                self.autostart_busy = false;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                self.autostart_busy = false;
            }
        }
    }

    fn skin_row(&mut self, ui: &mut egui::Ui, index: usize) -> bool {
        let skin = &skins::all()[index];
        let selected = index == self.selected;
        let width = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(width, THUMB + 8.0), egui::Sense::click());

        let painter = ui.painter_at(rect);
        let bg = if selected {
            egui::Color32::from_rgb(26, 44, 64)
        } else if resp.hovered() {
            egui::Color32::from_rgb(22, 32, 44)
        } else {
            egui::Color32::from_rgb(16, 24, 34)
        };
        painter.rect_filled(rect, 9.0, bg);
        if selected {
            painter.rect_stroke(
                rect,
                9.0,
                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(53, 200, 255)),
                egui::StrokeKind::Inside,
            );
        }

        if let Some(tex) = self.thumbs.get(index) {
            let img_rect = egui::Rect::from_min_size(
                rect.min + egui::vec2(4.0, 4.0),
                egui::vec2(THUMB - 8.0, THUMB - 8.0),
            );
            egui::Image::new(egui::load::SizedTexture::new(tex.id(), img_rect.size()))
                .paint_at(ui, img_rect);
        }

        let tx = rect.left() + THUMB + 4.0;
        painter.text(
            egui::pos2(tx, rect.top() + 12.0),
            egui::Align2::LEFT_TOP,
            skin.title,
            egui::FontId::proportional(16.0),
            egui::Color32::WHITE,
        );
        painter.text(
            egui::pos2(tx, rect.top() + 36.0),
            egui::Align2::LEFT_TOP,
            skin.hint,
            egui::FontId::proportional(11.0),
            MUTED,
        );
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_autostart();
        if self.last_refresh.elapsed() > Duration::from_secs(1) {
            self.stats = self.collector.sample();
            self.daemon = read_daemon(&self.status_path);
            self.render_all(ctx);
        }

        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("Экран СЖО — оформление");
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("2.1″ круглый · 480×480")
                        .size(12.0)
                        .color(DIM),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let (text, color) = match &self.daemon {
                        Some((ts, frame, skin, _)) if now.saturating_sub(*ts) <= 5 => {
                            (format!("демон работает · кадр {frame} · скин {skin}"), OK)
                        }
                        _ => (
                            "демон не запущен — sudo bash tools/install-service.sh".to_string(),
                            WARN,
                        ),
                    };
                    ui.label(egui::RichText::new(text).color(color).size(12.0));
                });
            });
            ui.add_space(4.0);
        });

        egui::SidePanel::left("skins")
            .resizable(false)
            .exact_width(340.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Скины").size(13.0).color(MUTED));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for i in 0..skins::all().len() {
                        if self.skin_row(ui, i) {
                            self.selected = i;
                            self.load_skin_cfg();
                            self.render_big(ctx);
                        }
                        ui.add_space(4.0);
                        ui.separator();
                    }
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Скин: {}",
                                skins::all()[self.selected].title
                            ))
                            .size(15.0)
                            .strong(),
                        );
                        ui.add_space(2.0);
                        if let Some(tex) = &self.big {
                            let sized = egui::load::SizedTexture::new(
                                tex.id(),
                                egui::vec2(PREVIEW, PREVIEW),
                            );
                            ui.add(egui::Image::new(sized));
                        }
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label("Поворот экрана:");
                            for deg in [0u32, 90, 180, 270] {
                                if ui
                                    .selectable_label(self.rotation == deg, format!("{deg}°"))
                                    .clicked()
                                {
                                    self.rotation = deg;
                                }
                            }
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new("если текст на экране повёрнут")
                                    .size(11.0)
                                    .color(DIM),
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Цвет акцента:");
                            if ui.color_edit_button_srgb(&mut self.accent_rgb).changed() {
                                self.accent = self.accent_rgb;
                                self.render_big(ctx);
                            }
                            for (hex, rgb) in PALETTE {
                                let color = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                                let selected = self.accent == rgb;
                                let text = egui::RichText::new("●").color(color).size(16.0);
                                if ui
                                    .add(
                                        egui::Button::new(text)
                                            .frame(selected)
                                            .min_size(egui::vec2(22.0, 22.0)),
                                    )
                                    .on_hover_text(hex)
                                    .clicked()
                                {
                                    self.accent = rgb;
                                    self.accent_rgb = rgb;
                                    self.render_big(ctx);
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Яркость:");
                            ui.add(egui::Slider::new(&mut self.brightness, 5..=100).suffix("%"));
                        });

                        ui.add_space(6.0);
                        let skin_title = skins::all()[self.selected].title;
                        egui::CollapsingHeader::new(format!("Тонкая настройка «{skin_title}»"))
                            .default_open(true)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .checkbox(
                                            &mut self.use_accent_override,
                                            "Свой цвет акцента",
                                        )
                                        .changed()
                                    {
                                        self.render_all(ctx);
                                    }
                                    if self.use_accent_override
                                        && ui
                                            .color_edit_button_srgb(&mut self.skin_accent_rgb)
                                            .changed()
                                    {
                                        self.render_all(ctx);
                                    }
                                });
                                if ui
                                    .add(
                                        egui::Slider::new(&mut self.skin_text_scale, 0.8..=1.6)
                                            .text("Размер шрифта"),
                                    )
                                    .changed()
                                {
                                    self.render_big(ctx);
                                }
                                if ui
                                    .add(
                                        egui::Slider::new(&mut self.skin_bar_scale, 0.6..=1.8)
                                            .text("Размер элементов"),
                                    )
                                    .changed()
                                {
                                    self.render_big(ctx);
                                }
                                ui.horizontal(|ui| {
                                    ui.label("Цвет баров:");
                                    if ui
                                        .selectable_label(
                                            self.skin_bar_mode == BarChoice::Scale,
                                            "по значению",
                                        )
                                        .clicked()
                                    {
                                        self.skin_bar_mode = BarChoice::Scale;
                                        self.render_all(ctx);
                                    }
                                    if ui
                                        .selectable_label(
                                            self.skin_bar_mode == BarChoice::Accent,
                                            "акцент",
                                        )
                                        .clicked()
                                    {
                                        self.skin_bar_mode = BarChoice::Accent;
                                        self.render_all(ctx);
                                    }
                                    if ui
                                        .selectable_label(
                                            self.skin_bar_mode == BarChoice::Fixed,
                                            "свой",
                                        )
                                        .clicked()
                                    {
                                        self.skin_bar_mode = BarChoice::Fixed;
                                        self.render_all(ctx);
                                    }
                                    if self.skin_bar_mode == BarChoice::Fixed
                                        && ui
                                            .color_edit_button_srgb(&mut self.skin_bar_fixed)
                                            .changed()
                                    {
                                        self.render_big(ctx);
                                    }
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label("Главный показатель:");
                                    egui::ComboBox::from_id_salt("primary-metric")
                                        .width(220.0)
                                        .selected_text(self.skin_primary.title())
                                        .show_ui(ui, |ui| {
                                            for metric in turzx_lcd::metrics::ALL {
                                                if ui
                                                    .selectable_label(
                                                        self.skin_primary == *metric,
                                                        metric.title(),
                                                    )
                                                    .clicked()
                                                {
                                                    self.skin_primary = *metric;
                                                    self.render_all(ctx);
                                                }
                                            }
                                        });
                                });
                                ui.label(
                                    egui::RichText::new("Показывать в списке:")
                                        .size(11.0)
                                        .color(DIM),
                                );
                                let mut changed = false;
                                for metric in turzx_lcd::metrics::ALL {
                                    let mut on = self.skin_metrics.contains(metric);
                                    if ui.checkbox(&mut on, metric.title()).changed() {
                                        if on {
                                            if !self.skin_metrics.contains(metric) {
                                                self.skin_metrics.push(*metric);
                                            }
                                        } else {
                                            self.skin_metrics.retain(|m| m != metric);
                                        }
                                        changed = true;
                                    }
                                }
                                if changed {
                                    // keep the canonical order so previews and the screen match
                                    self.skin_metrics.sort_by_key(|m| {
                                        turzx_lcd::metrics::ALL
                                            .iter()
                                            .position(|x| x == m)
                                            .unwrap_or(99)
                                    });
                                    self.render_all(ctx);
                                }
                                ui.add_space(4.0);
                                if ui.button("Сбросить настройки скина").clicked()
                                {
                                    self.use_accent_override = false;
                                    self.skin_accent_rgb = self.accent;
                                    self.skin_text_scale = skins::DEFAULT_TEXT_SCALE;
                                    self.skin_bar_scale = 1.0;
                                    self.skin_bar_mode = BarChoice::Scale;
                                    self.skin_primary = turzx_lcd::metrics::DEFAULT_PRIMARY;
                                    self.skin_metrics = turzx_lcd::metrics::DEFAULT_ROWS.to_vec();
                                    self.render_all(ctx);
                                }
                            });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let mut checked = self.autostart;
                            let resp = ui.add_enabled(
                                !self.autostart_busy,
                                egui::Checkbox::new(&mut checked, "Запускать при старте системы"),
                            );
                            if resp.changed() {
                                self.set_autostart(checked);
                            }
                            if self.autostart_busy {
                                ui.spinner();
                            }
                            ui.label(
                                egui::RichText::new("через systemd (потребуется пароль)")
                                    .size(10.5)
                                    .color(DIM),
                            );
                        });
                        ui.add_space(10.0);
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Применить").size(15.0))
                                    .min_size(egui::vec2(200.0, 36.0)),
                            )
                            .clicked()
                        {
                            self.apply();
                        }
                        if !self.status.is_empty() {
                            ui.add_space(6.0);
                            let color = if self.status_ok { OK } else { ERR };
                            ui.label(egui::RichText::new(&self.status).color(color));
                        }
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(format!("конфиг: {}", self.config_path.display()))
                                .size(10.0)
                                .color(DIM),
                        );
                    });
                });
        });

        ctx.request_repaint_after(Duration::from_millis(700));
    }
}

/// `/tmp/turzx-lcd.status`: `timestamp<TAB>frame<TAB>skin<TAB>rotation`
fn read_daemon(path: &std::path::Path) -> Option<(u64, u32, String, u32)> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut it = text.trim().split('\t');
    let ts = it.next()?.parse().ok()?;
    let frame = it.next()?.parse().ok()?;
    let skin = it.next()?.to_string();
    let rotation = it.next()?.parse().ok()?;
    Some((ts, frame, skin, rotation))
}

fn load_bg(path: &str) -> Option<RgbImage> {
    if path.is_empty() {
        return None;
    }
    let img = image::open(path).ok()?.to_rgb8();
    Some(image::imageops::resize(
        &img,
        480,
        480,
        image::imageops::FilterType::Lanczos3,
    ))
}

fn main() -> eframe::Result<()> {
    let mut config_path = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        if arg == "-c" || arg == "--config" {
            config_path = it.next().map(PathBuf::from);
        }
    }
    let config_path = config_path.unwrap_or_else(Config::default_path);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 860.0])
            .with_min_inner_size([960.0, 680.0])
            .with_title("Экран СЖО — оформление"),
        ..Default::default()
    };

    eframe::run_native(
        "Экран СЖО — оформление",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, config_path)))),
    )
}
