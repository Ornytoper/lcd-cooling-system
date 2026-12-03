//! turzx-lcd — dashboard for Turing / TURZX "Rev C" USB LCD panels
//! (480x480 round 2.1" screen used on many AIO water coolers).
//!
//! The daemon renders the selected skin and streams it to the panel. The
//! settings UI (`turzx-lcd-gui`) writes the config file; this process reloads
//! it on the fly, so "Применить" switches skin/rotation without a restart.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::RgbImage;

use turzx_lcd::canvas::{self, Fonts};
use turzx_lcd::config::Config;
use turzx_lcd::lcd::{Display, PixelFormat, Rotation};
use turzx_lcd::skins::{self, Ui};
use turzx_lcd::stats::Collector;

// ---------------------------------------------------------------------- CLI

#[derive(Default)]
struct Args {
    config: Option<String>,
    preview: Option<String>,
    image: Option<String>,
    port: Option<String>,
    brightness: Option<u8>,
    interval: Option<u64>,
    rotation: Option<u32>,
    record: Option<String>,
    hold: Option<u64>,
    dump: Option<String>,
    skins: Option<String>,
    frames: Option<u32>,
    accent_test: bool,
    demo: bool,
    once: bool,
    test: bool,
    off: bool,
    on: bool,
    list: bool,
    verbose: bool,
    help: bool,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-c" | "--config" => a.config = it.next(),
            "-p" | "--preview" => a.preview = it.next(),
            "-i" | "--image" => a.image = it.next(),
            "--port" => a.port = it.next(),
            "-b" | "--brightness" => a.brightness = it.next().and_then(|v| v.parse().ok()),
            "--interval" => a.interval = it.next().and_then(|v| v.parse().ok()),
            "--rotation" => a.rotation = it.next().and_then(|v| v.parse().ok()),
            "--record" => a.record = it.next(),
            "--hold" => a.hold = it.next().and_then(|v| v.parse().ok()),
            "--dump" => a.dump = it.next(),
            "--skins" => a.skins = it.next(),
            "--frames" => a.frames = it.next().and_then(|v| v.parse().ok()),
            "--accent-test" => a.accent_test = true,
            "--demo" => a.demo = true,
            "--once" => a.once = true,
            "--test" => a.test = true,
            "--off" => a.off = true,
            "--on" => a.on = true,
            "--list" => a.list = true,
            "-v" | "--verbose" => a.verbose = true,
            "-h" | "--help" => a.help = true,
            other => {
                eprintln!("неизвестный аргумент: {other}");
                a.help = true;
            }
        }
    }
    a
}

const HELP: &str = "\
turzx-lcd — панель мониторинга для USB-экрана водяного охлаждения (TURZX/Turing Rev C, 480x480)

ИСПОЛЬЗОВАНИЕ:
  turzx-lcd [ОПЦИИ]

ОПЦИИ:
  -c, --config <PATH>      файл конфигурации (по умолчанию ./config.toml)
  -p, --preview <PNG>      отрисовать кадр в PNG и выйти (без экрана)
  -i, --image <PATH>       показать картинку на экране и выйти
      --test               показать тестовую картинку (проверка ориентации)
      --off / --on         выключить / включить экран
      --list               перечислить найденные экраны
      --dump <PREFIX>      сохранить эталонный поток байт в <PREFIX>.bin (тест протокола)
      --skins <DIR>        отрисовать превью всех скинов в DIR и выйти
      --demo               с --skins/--preview: демо-данные вместо реальных
      --record <DIR>       сохранять каждый отрисованный кадр в <DIR> (отладка)
      --once               отправить один кадр дашборда и выйти
      --frames <N>         отправить N кадров и выйти (для автотестов)
      --port <DEV>         порт вручную (например /dev/ttyACM0)
  -b, --brightness <0-100> яркость подсветки
      --interval <MS>      период обновления, мс
      --rotation <DEG>     поворот против часовой стрелки: 0, 90, 180 или 270
      --hold <SEC>         после отправки держать порт открытым ещё SEC секунд
  -v, --verbose            подробный вывод
  -h, --help               эта справка
";

/// Representative values for screenshots and the `--demo` mode.
fn demo_stats() -> turzx_lcd::stats::Stats {
    use turzx_lcd::stats::{Fan, GpuStats, Stats};
    Stats {
        cpu_model: "Intel Core i7-13700K".into(),
        cpu_temp_c: Some(47.0),
        cpu_load_pct: 24.0,
        cpu_mhz_avg: Some(3120.0),
        cpu_mhz_max: Some(4900.0),
        cpu_package_w: Some(43.0),
        load_avg: Some(1.03),
        mem_used_gb: 27.4,
        mem_total_gb: 32.0,
        nvme_temp_c: Some(45.0),
        gpu: Some(GpuStats {
            name: "GeForce RTX 5070".into(),
            temp_c: Some(72.0),
            load_pct: Some(88.0),
            mem_used_mb: Some(6100.0),
            mem_total_mb: Some(12288.0),
            power_w: Some(185.0),
            clock_mhz: Some(2790.0),
            mem_clock_mhz: Some(13801.0),
            fan_pct: Some(35.0),
        }),
        fans: vec![Fan {
            label: "pump".into(),
            rpm: 2450,
        }],
        uptime: "3 ч 12 м".into(),
    }
}

// ------------------------------------------------------------------- images

fn fit_cover(img: &RgbImage, w: u32, h: u32) -> RgbImage {
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let scale = (w as f32 / iw).max(h as f32 / ih);
    let nw = (iw * scale).round().max(1.0) as u32;
    let nh = (ih * scale).round().max(1.0) as u32;
    let resized = image::imageops::resize(img, nw, nh, FilterType::Lanczos3);
    let x = (nw.saturating_sub(w)) / 2;
    let y = (nh.saturating_sub(h)) / 2;
    image::imageops::crop_imm(&resized, x, y, w, h).to_image()
}

fn load_background(path: &str, w: u32, h: u32) -> Option<RgbImage> {
    if path.is_empty() {
        return None;
    }
    match image::open(path) {
        Ok(img) => Some(fit_cover(&img.to_rgb8(), w, h)),
        Err(e) => {
            eprintln!("не удалось загрузить фон {path}: {e}");
            None
        }
    }
}

fn test_pattern(w: u32, h: u32, fonts: &Fonts) -> RgbImage {
    let mut c = canvas::Canvas::new(w, h);
    let bars = [
        [235, 64, 52],
        [246, 168, 42],
        [242, 222, 76],
        [96, 200, 96],
        [64, 176, 232],
        [86, 110, 226],
        [176, 96, 214],
        [235, 235, 235],
    ];
    let bw = w / bars.len() as u32;
    for (i, col) in bars.iter().enumerate() {
        c.rect(
            (i as u32 * bw) as i32,
            0,
            ((i as u32 + 1) * bw) as i32,
            40,
            *col,
            1.0,
        );
    }
    c.rect(0, 40, w as i32, h as i32, [16, 16, 18], 1.0);
    c.text(
        &fonts.bold,
        34.0,
        "ВЕРХ",
        w as f32 / 2.0,
        54.0,
        canvas::WHITE,
        canvas::Align::Center,
    );
    c.text(
        &fonts.regular,
        22.0,
        "ЛЕВО",
        14.0,
        h as f32 / 2.0 - 12.0,
        canvas::WHITE,
        canvas::Align::Left,
    );
    c.text(
        &fonts.regular,
        22.0,
        "ПРАВО",
        w as f32 - 14.0,
        h as f32 / 2.0 - 12.0,
        canvas::WHITE,
        canvas::Align::Right,
    );
    c.text(
        &fonts.bold,
        34.0,
        "НИЗ",
        w as f32 / 2.0,
        h as f32 - 92.0,
        canvas::WHITE,
        canvas::Align::Center,
    );
    for x in (0..w as i32).step_by(48) {
        c.rect(x, 0, x + 1, h as i32, [60, 60, 66], 0.5);
    }
    for y in (0..h as i32).step_by(48) {
        c.rect(0, y, w as i32, y + 1, [60, 60, 66], 0.5);
    }
    c.into_image()
}

// --------------------------------------------------------------- diff / send

const TILE: u32 = 48;

fn tile_changed(a: &RgbImage, b: &RgbImage, tx: u32, ty: u32) -> bool {
    let w = a.width();
    let x0 = tx * TILE;
    for row in 0..TILE {
        let y = ty * TILE + row;
        if y >= a.height() {
            break;
        }
        let off = ((y * w + x0) * 3) as usize;
        let len = (TILE * 3) as usize;
        if a.as_raw()[off..off + len] != b.as_raw()[off..off + len] {
            return true;
        }
    }
    false
}

fn changed_rects(prev: &RgbImage, cur: &RgbImage) -> Vec<(u32, u32, u32, u32)> {
    let cols = cur.width() / TILE;
    let rows = cur.height() / TILE;
    let mut out: Vec<(u32, u32, u32, u32)> = Vec::new();
    for ty in 0..rows {
        let mut tx = 0;
        while tx < cols {
            if !tile_changed(prev, cur, tx, ty) {
                tx += 1;
                continue;
            }
            let start = tx;
            while tx < cols && tile_changed(prev, cur, tx, ty) {
                tx += 1;
            }
            let (x, w, y, h) = (start * TILE, (tx - start) * TILE, ty * TILE, TILE);
            match out.last_mut() {
                Some(last) if last.0 == x && last.2 == w && last.1 + last.3 == y => last.3 += h,
                _ => out.push((x, y, w, h)),
            }
        }
    }
    out
}

fn hold(args: &Args) -> Result<()> {
    if let Some(secs) = args.hold {
        if secs > 0 {
            println!("держу кадр {secs} с (Ctrl+C — выйти)");
            sleep(Duration::from_secs(secs));
        }
    }
    Ok(())
}

/// Small status file the settings UI reads to show whether the daemon is alive.
fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_heartbeat(path: &std::path::Path, frame: u32, skin: &str, rotation: u32, drained: usize) {
    let ts = now_secs();
    let _ = std::fs::write(
        path,
        format!("{ts}\t{frame}\t{skin}\t{rotation}\t{drained}\n"),
    );
}

// --------------------------------------------------------------------- main

fn main() -> Result<()> {
    let args = parse_args();
    if args.help {
        print!("{HELP}");
        return Ok(());
    }

    let cfg_path = args
        .config
        .clone()
        .map(PathBuf::from)
        .unwrap_or_else(Config::default_path);
    let mut cfg = Config::load_or_default(&cfg_path);

    if args.list {
        println!("Найденные последовательные порты:");
        for p in turzx_lcd::lcd::enumerate() {
            let kind = if p.serial == "20080411" || (p.vid == 0x1d6b && p.pid == 0x0121) {
                "активен"
            } else if p.vid == 0x1a86 && p.pid == 0xca21 {
                "спит"
            } else {
                "—"
            };
            println!(
                "  {:<16} {:04x}:{:04x}  serial={:<10} {}",
                p.dev.display().to_string(),
                p.vid,
                p.pid,
                p.serial,
                kind
            );
        }
        return Ok(());
    }

    let fonts = Fonts::load()?;
    let (w, h) = (cfg.display.width, cfg.display.height);
    let rotate_override = args.rotation;
    let mut rotation_deg = rotate_override.unwrap_or(cfg.display.rotation);
    let format = PixelFormat::parse(&cfg.display.format);
    let mut skin = skins::find(&cfg.theme.skin);
    let mut accent = canvas::hex(&cfg.theme.accent);
    let mut background = load_background(&cfg.theme.background, w, h);

    if args.accent_test {
        use turzx_lcd::stats::{Fan, GpuStats, Stats};
        let st = Stats {
            cpu_model: "Intel Core i7-13700K".into(),
            cpu_temp_c: Some(55.0),
            cpu_load_pct: 23.0,
            cpu_mhz_avg: Some(3200.0),
            cpu_mhz_max: Some(5000.0),
            cpu_package_w: Some(45.0),
            load_avg: Some(1.1),
            mem_used_gb: 12.0,
            mem_total_gb: 32.0,
            nvme_temp_c: Some(45.0),
            gpu: Some(GpuStats {
                name: "RTX".into(),
                temp_c: Some(60.0),
                load_pct: Some(40.0),
                mem_used_mb: Some(4000.0),
                mem_total_mb: Some(12000.0),
                power_w: Some(150.0),
                clock_mhz: Some(2600.0),
                mem_clock_mhz: Some(13000.0),
                fan_pct: Some(30.0),
            }),
            fans: vec![Fan {
                label: "pump".into(),
                rpm: 2400,
            }],
            uptime: "2 ч 10 м".into(),
        };
        let a = canvas::hex("#FF5A5A");
        let b = canvas::hex("#35C8FF");
        println!("влияние цвета акцента на скин (средняя разница по каналам):");
        for skin in skins::all() {
            let ua = Ui::new(&fonts, a, None);
            let ub = Ui::new(&fonts, b, None);
            let ia = (skin.draw)(&ua, &st);
            let ib = (skin.draw)(&ub, &st);
            let mut sum = 0f64;
            for (p, q) in ia.pixels().zip(ib.pixels()) {
                for ch in 0..3 {
                    sum += (p.0[ch] as f64 - q.0[ch] as f64).abs();
                }
            }
            println!("  {:<10} {:6.2}", skin.id, sum / (w * h * 3) as f64);
        }
        return Ok(());
    }

    // ---------------------------------------------------------- dump/preview
    if let Some(prefix) = &args.dump {
        let mut img = RgbImage::new(w, h);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([
                (x * 255 / w.max(1)) as u8,
                (y * 255 / h.max(1)) as u8,
                ((x + y) * 255 / (w + h).max(1)) as u8,
            ]);
        }
        img.save(format!("{prefix}.png"))?;
        let stream = turzx_lcd::lcd::encode_full_stream(
            Rotation::from_deg(rotation_deg),
            w,
            h,
            format,
            &img,
        );
        std::fs::write(format!("{prefix}.bin"), &stream)?;
        println!("дамп: {prefix}.png + {prefix}.bin ({} байт)", stream.len());
        return Ok(());
    }

    if let Some(dir) = &args.skins {
        std::fs::create_dir_all(dir)?;
        let st = if args.demo {
            demo_stats()
        } else {
            Collector::new(cfg.stats.gpu).sample()
        };
        for skin in skins::all() {
            let ui =
                Ui::new(&fonts, accent, background.as_ref()).with_overrides(cfg.skins.get(skin.id));
            let img = (skin.draw)(&ui, &st);
            let path = format!("{dir}/{}.png", skin.id);
            img.save(&path)?;
            println!("{path}  — {}", skin.title);
        }
        return Ok(());
    }

    if let Some(path) = &args.preview {
        let st = if args.demo {
            demo_stats()
        } else {
            Collector::new(cfg.stats.gpu).sample()
        };
        let ui =
            Ui::new(&fonts, accent, background.as_ref()).with_overrides(cfg.skins.get(skin.id));
        let img = (skin.draw)(&ui, &st);
        img.save(path)
            .with_context(|| format!("не удалось сохранить {path}"))?;
        println!("сохранено: {path} (скин {})", skin.id);
        return Ok(());
    }

    // -------------------------------------------------------------- hardware
    let port_hint = args.port.clone().or_else(|| {
        if cfg.display.port.eq_ignore_ascii_case("auto") {
            None
        } else {
            Some(cfg.display.port.clone())
        }
    });
    if args.verbose {
        eprintln!("поиск экрана...");
    }
    let mut display = {
        let mut attempt = 0u32;
        loop {
            match Display::connect(
                port_hint.as_deref(),
                w,
                h,
                Rotation::from_deg(rotation_deg),
                format,
                cfg.display.flow_control,
                args.verbose,
            ) {
                Ok(d) => break d,
                Err(e) => {
                    attempt += 1;
                    eprintln!("подключение не удалось ({e}), сбрасываю USB и повторяю");
                    turzx_lcd::lcd::reset_usb_device();
                    sleep(Duration::from_secs(3));
                    if attempt >= 30 {
                        anyhow::bail!("экран не отвечает после 30 попыток");
                    }
                }
            }
        }
    };
    let mut brightness = args.brightness.unwrap_or(cfg.display.brightness);
    display.set_brightness(brightness)?;
    println!(
        "экран: {}  id={}  {}x{}  поворот {}°  формат {} байт/пиксель  скин {}",
        display.path.display(),
        display.id,
        w,
        h,
        rotation_deg,
        display.format.bytes_per_pixel(),
        skin.id
    );

    if args.off {
        display.screen_off()?;
        println!("экран выключен");
        return Ok(());
    }
    if args.on {
        display.screen_on()?;
        println!("экран включён");
        return Ok(());
    }

    if args.test {
        let img = test_pattern(w, h, &fonts);
        let start = Instant::now();
        display.show_full(&img)?;
        println!(
            "тестовая картинка отправлена за {:.2} с ({} КБ)",
            start.elapsed().as_secs_f32(),
            display.last_frame_bytes / 1024
        );
        hold(&args)?;
        return Ok(());
    }

    if let Some(path) = &args.image {
        let img = image::open(path)
            .with_context(|| format!("не удалось открыть {path}"))?
            .to_rgb8();
        let img = fit_cover(&img, w, h);
        let start = Instant::now();
        display.show_full(&img)?;
        println!(
            "картинка отправлена за {:.2} с",
            start.elapsed().as_secs_f32()
        );
        hold(&args)?;
        return Ok(());
    }

    // ------------------------------------------------------------------ loop
    let mut collector = Collector::new(cfg.stats.gpu);
    let mut prev_native: Option<RgbImage> = None;
    let mut frame_no: u32 = 0;
    let mut cfg_text = std::fs::read_to_string(&cfg_path).unwrap_or_default();
    let status_path = cfg_path
        .parent()
        .map(|p| p.join("turzx-lcd.status"))
        .unwrap_or_else(|| PathBuf::from("turzx-lcd.status"));

    // If a blocking tty write ever wedges us, reset the USB device and let
    // systemd restart the process instead of hanging forever.
    let last_frame_at = Arc::new(AtomicU64::new(now_secs()));
    {
        let last = Arc::clone(&last_frame_at);
        std::thread::spawn(move || loop {
            sleep(Duration::from_secs(5));
            if now_secs().saturating_sub(last.load(Ordering::Relaxed)) > 40 {
                eprintln!("watchdog: 40 с без кадров — сбрасываю USB и перезапускаюсь");
                turzx_lcd::lcd::reset_usb_device();
                sleep(Duration::from_secs(2));
                std::process::exit(2);
            }
        });
    }

    loop {
        let tick = Instant::now();
        last_frame_at.store(now_secs(), Ordering::Relaxed);

        // hot reload: the settings UI rewrites config.toml
        if let Ok(text) = std::fs::read_to_string(&cfg_path) {
            if text != cfg_text {
                if let Ok(new_cfg) = toml::from_str::<Config>(&text) {
                    cfg_text = text;
                    cfg = new_cfg;
                    skin = skins::find(&cfg.theme.skin);
                    accent = canvas::hex(&cfg.theme.accent);
                    background = load_background(&cfg.theme.background, w, h);
                    rotation_deg = rotate_override.unwrap_or(cfg.display.rotation);
                    display.rotation = Rotation::from_deg(rotation_deg);
                    let new_brightness = args.brightness.unwrap_or(cfg.display.brightness);
                    if new_brightness != brightness {
                        brightness = new_brightness;
                        let _ = display.set_brightness(brightness);
                    }
                    prev_native = None;
                    if args.verbose {
                        eprintln!(
                            "конфиг перезагружен: скин «{}», поворот {}°",
                            skin.title, rotation_deg
                        );
                    }
                }
            }
        }

        let st = collector.sample();
        let ui =
            Ui::new(&fonts, accent, background.as_ref()).with_overrides(cfg.skins.get(skin.id));
        let img = (skin.draw)(&ui, &st);
        if let Some(dir) = &args.record {
            let _ = std::fs::create_dir_all(dir);
            let _ = img.save(format!("{dir}/frame_{frame_no:04}.png"));
        }
        let native = turzx_lcd::lcd::native_copy(display.rotation, &img);

        let need_full = prev_native.is_none()
            || args.once
            || (cfg.update.full_frame_every > 0
                && frame_no.is_multiple_of(cfg.update.full_frame_every));

        let mut rects = Vec::new();
        if !need_full {
            if let Some(prev) = &prev_native {
                rects = changed_rects(prev, &native);
                let area: u32 = rects.iter().map(|r| r.2 * r.3).sum();
                if rects.len() > 12 || area * 2 > w * h {
                    rects.clear();
                }
            }
        }

        let full = need_full || (rects.is_empty() && prev_native.is_none());
        let sent = if full {
            display.show_full(&img)
        } else {
            display.show_rects(&native, &rects)
        };
        match sent {
            Ok(()) => {
                if args.verbose {
                    if full {
                        eprintln!(
                            "кадр {frame_no}: полный, {} КБ, {:.0} КБ/с",
                            display.last_frame_bytes / 1024,
                            display.last_frame_bytes as f32
                                / 1024.0
                                / display.last_frame_time.as_secs_f32().max(0.001)
                        );
                    } else {
                        eprintln!("кадр {frame_no}: {} областей обновления", rects.len());
                    }
                }
            }
            Err(e) => {
                eprintln!("кадр {frame_no}: связь с экраном потеряна ({e}), перезапускаю USB");
                drop(display);
                let mut attempt = 0u32;
                loop {
                    attempt += 1;
                    if attempt % 3 == 1 && turzx_lcd::lcd::reset_usb_device() {
                        eprintln!("USB-устройство сброшено (попытка {attempt})");
                        sleep(Duration::from_secs(3));
                    } else {
                        sleep(Duration::from_secs(2));
                    }
                    match Display::connect(
                        port_hint.as_deref(),
                        w,
                        h,
                        Rotation::from_deg(rotation_deg),
                        format,
                        cfg.display.flow_control,
                        args.verbose,
                    ) {
                        Ok(mut d) => {
                            d.set_brightness(brightness)?;
                            display = d;
                            break;
                        }
                        Err(e) => eprintln!("переподключение {attempt}: {e}"),
                    }
                }
                display.show_full(&img)?;
            }
        }
        prev_native = Some(native);
        frame_no = frame_no.wrapping_add(1);
        write_heartbeat(
            &status_path,
            frame_no,
            skin.id,
            rotation_deg,
            display.last_drain_bytes,
        );

        if args.once || args.frames.is_some_and(|n| frame_no >= n) {
            return Ok(());
        }
        let interval = Duration::from_millis(args.interval.unwrap_or(cfg.update.interval_ms));
        let spent = tick.elapsed();
        if spent < interval {
            sleep(interval - spent);
        }
    }
}
