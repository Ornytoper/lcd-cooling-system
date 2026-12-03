//! Driver for Turing / TURZX "Rev C" USB LCD panels (2.1", 2.8", 5", 8").
//!
//! The panel speaks a small serial protocol over a USB CDC-ACM port. All
//! multi-byte numbers are big-endian. Every command is zero-padded to a
//! multiple of 250 bytes, and bulk image data is split into 249-byte chunks
//! separated by 0x00.
//!
//! The device has two USB personalities:
//!
//!   - sleeping: 1a86:ca21 ("Turing UsbMonitor", serial CT21INCH)
//!   - awake:    1d6b:0121 (serial 20080411) -- this one accepts commands
//!
//! Opening the sleeping port wakes the panel up; it then re-enumerates.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use image::imageops;
use image::RgbImage;
use serialport::{FlowControl, SerialPort};
use std::os::fd::AsRawFd;

const BAUD: u32 = 115_200;
const BLOCK: usize = 250;
const CHUNK: usize = 249;
const READ_TIMEOUT: Duration = Duration::from_millis(50);
const WRITE_TIMEOUT: Duration = Duration::from_secs(8);

// ---------------------------------------------------------------- commands

const HELLO: [u8; 12] = [
    0x01, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xC5, 0xD3,
];
const OPTIONS: [u8; 11] = [
    0x7D, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x2D,
];
const SET_BRIGHTNESS: [u8; 10] = [0x7B, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00];
#[allow(dead_code)]
const RESTART: [u8; 7] = [0x84, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01];
const TURN_OFF: [u8; 7] = [0x83, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01];
const TURN_ON: [u8; 7] = [0x83, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x00];
const STOP_VIDEO: [u8; 7] = [0x79, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01];
const STOP_MEDIA: [u8; 7] = [0x96, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01];
const PRE_UPDATE_BITMAP: [u8; 7] = [0x86, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01];
const QUERY_STATUS: [u8; 7] = [0xCF, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01];
const START_DISPLAY_BITMAP: u8 = 0x2C;
const DISPLAY_BITMAP: [u8; 4] = [0xC8, 0xEF, 0x69, 0x00];
const UPDATE_BITMAP: [u8; 4] = [0xCC, 0xEF, 0x69, 0x00];

// ------------------------------------------------------------ USB plumbing

#[derive(Debug, Clone)]
pub struct PortInfo {
    pub dev: PathBuf,
    pub vid: u16,
    pub pid: u16,
    pub serial: String,
}

impl PortInfo {
    fn is_awake(&self) -> bool {
        self.serial == "20080411"
            || (self.vid == 0x1D6B && (self.pid == 0x0121 || self.pid == 0x0106))
            || (self.vid == 0x0525 && self.pid == 0xA4A7)
    }

    fn is_sleeping(&self) -> bool {
        matches!(self.serial.as_str(), "USB7INCH" | "CT21INCH" | "CT88INCH")
            || (self.vid == 0x1A86 && self.pid == 0xCA21)
    }
}

fn read_sysfs(path: PathBuf) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// Enumerate serial ports and read their USB VID/PID/serial from sysfs.
pub fn enumerate() -> Vec<PortInfo> {
    let mut out = Vec::new();
    for dir in ["/dev"] {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !(name.starts_with("ttyACM") || name.starts_with("ttyUSB")) {
                continue;
            }
            let base = PathBuf::from("/sys/class/tty").join(&name).join("device");
            let usb = match fs::canonicalize(&base) {
                Ok(p) => p.parent().map(|p| p.to_path_buf()).unwrap_or(p),
                Err(_) => continue,
            };
            let parse_hex = |f: &str| -> Option<u16> {
                u16::from_str_radix(&read_sysfs(usb.join(f))?, 16).ok()
            };
            let (Some(vid), Some(pid)) = (parse_hex("idVendor"), parse_hex("idProduct")) else {
                continue;
            };
            out.push(PortInfo {
                dev: PathBuf::from("/dev").join(&name),
                vid,
                pid,
                serial: read_sysfs(usb.join("serial")).unwrap_or_default(),
            });
        }
    }
    out.sort_by(|a, b| a.dev.cmp(&b.dev));
    out
}

fn open_port(path: &std::path::Path, flow: FlowControl) -> Result<Box<dyn SerialPort>> {
    let port = serialport::new(path.to_string_lossy(), BAUD)
        .flow_control(flow)
        .timeout(READ_TIMEOUT)
        .open_native()
        .with_context(|| format!("не удалось открыть {}", path.display()))?;
    // The crate switches the tty back to blocking mode. A panel that stops
    // reading would then block write() forever, so force non-blocking I/O and
    // rely on poll() timeouts plus our own deadlines.
    unsafe {
        libc::fcntl(port.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK);
    }
    Ok(Box::new(port))
}

/// Poke the sleeping personality (1a86:ca21): the firmware then re-enumerates
/// as 1d6b:0121, which is the port that accepts commands.
fn wake_sleeping(verbose: bool) -> bool {
    let Some(sleeping) = enumerate().into_iter().find(|p| p.is_sleeping()) else {
        return false;
    };
    if verbose {
        eprintln!("  бужу панель через {}", sleeping.dev.display());
    }
    for _ in 0..2 {
        if let Ok(mut p) = open_port(&sleeping.dev, FlowControl::None) {
            let _ = p.write_all(&[0u8]);
            let _ = p.flush();
        }
        sleep(Duration::from_millis(300));
    }
    true
}

/// Find the port that accepts commands, waking the panel if needed.
pub fn find_display_port(verbose: bool) -> Result<PortInfo> {
    if let Some(p) = enumerate().into_iter().find(|p| p.is_awake()) {
        return Ok(p);
    }
    if !wake_sleeping(verbose) {
        bail!("экран не найден (нет ни 1d6b:0121, ни 1a86:ca21)");
    }
    for _ in 0..20 {
        sleep(Duration::from_millis(500));
        if let Some(p) = enumerate().into_iter().find(|p| p.is_awake()) {
            return Ok(p);
        }
    }
    bail!("не удалось разбудить экран: нет порта 1d6b:0121")
}

/// Reset the USB device through sysfs (`authorized` toggle). Needs root; used
/// by the daemon when the panel stops accepting data.
pub fn reset_usb_device() -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/bus/usb/devices") else {
        return false;
    };
    let mut done = false;
    for entry in entries.flatten() {
        let path = entry.path();
        let read = |f: &str| {
            std::fs::read_to_string(path.join(f))
                .ok()
                .map(|s| s.trim().to_string())
        };
        let matched = matches!(
            (read("idVendor").as_deref(), read("idProduct").as_deref()),
            (Some("1a86"), Some("ca21")) | (Some("1d6b"), Some("0121"))
        );
        if !matched {
            continue;
        }
        let authorized = path.join("authorized");
        if std::fs::write(&authorized, "0").is_ok() {
            sleep(Duration::from_millis(600));
            if std::fs::write(&authorized, "1").is_ok() {
                done = true;
            }
        }
    }
    done
}

// ------------------------------------------------------------------ framing

/// Pad a message to a multiple of 250 bytes, as the panel expects.
fn pad(msg: &mut Vec<u8>, filler: u8) {
    if !msg.len().is_multiple_of(BLOCK) {
        let pad_to = msg.len().div_ceil(BLOCK) * BLOCK;
        msg.resize(pad_to, filler);
    }
}

fn frame(header: &[u8], payload: &[u8], filler: u8) -> Vec<u8> {
    let mut msg = Vec::with_capacity(header.len() + payload.len() + BLOCK);
    msg.extend_from_slice(header);
    msg.extend_from_slice(payload);
    pad(&mut msg, filler);
    msg
}

/// Split image data into 249-byte chunks separated by 0x00.
pub fn chunk_data(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / CHUNK + 2);
    for (i, chunk) in data.chunks(CHUNK).enumerate() {
        if i > 0 {
            out.push(0x00);
        }
        out.extend_from_slice(chunk);
    }
    out
}

/// Convert an RGB image to the byte order the panel expects.
pub fn to_pixels(img: &RgbImage, format: PixelFormat) -> Vec<u8> {
    let mut out = Vec::with_capacity((img.width() * img.height() * 4) as usize);
    for px in img.pixels() {
        let [r, g, b] = px.0;
        match format {
            PixelFormat::Bgr => out.extend_from_slice(&[b, g, r]),
            PixelFormat::Bgra | PixelFormat::Auto => out.extend_from_slice(&[b, g, r, 0xFF]),
        }
    }
    out
}

// ------------------------------------------------------------ pixel format

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// Decided after the HELLO handshake from the ROM version.
    Auto,
    /// 3 bytes per pixel: B, G, R (older panels)
    Bgr,
    /// 4 bytes per pixel: B, G, R, A (panels with ROM > 88, incl. this 2.1")
    Bgra,
}

impl PixelFormat {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "bgra" | "bgra8888" | "4" => PixelFormat::Bgra,
            "bgr" | "rgb" | "3" => PixelFormat::Bgr,
            _ => PixelFormat::Auto,
        }
    }

    pub fn bytes_per_pixel(self) -> usize {
        match self {
            PixelFormat::Bgr => 3,
            PixelFormat::Bgra | PixelFormat::Auto => 4,
        }
    }
}

// ----------------------------------------------------------------- rotation

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    None,
    Ccw90,
    Ccw180,
    Ccw270,
}

impl Rotation {
    pub fn from_deg(deg: u32) -> Self {
        match deg % 360 {
            90 => Rotation::Ccw90,
            180 => Rotation::Ccw180,
            270 => Rotation::Ccw270,
            _ => Rotation::None,
        }
    }

    pub fn apply(self, img: &RgbImage) -> RgbImage {
        match self {
            Rotation::None => img.clone(),
            // `rotate270` turns the image 90 degrees counter-clockwise.
            Rotation::Ccw90 => imageops::rotate270(img),
            Rotation::Ccw180 => imageops::rotate180(img),
            Rotation::Ccw270 => imageops::rotate90(img),
        }
    }
}

// ------------------------------------------------------------------ display

pub struct Display {
    port: Box<dyn SerialPort>,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub rotation: Rotation,
    pub format: PixelFormat,
    pub rom: u32,
    pub id: String,
    pub last_status: String,
    pub last_frame_bytes: usize,
    pub last_frame_time: Duration,
    pub last_drain_bytes: usize,
    update_count: u32,
}

impl Display {
    #[allow(clippy::too_many_arguments)]
    pub fn connect(
        port_hint: Option<&str>,
        width: u32,
        height: u32,
        rotation: Rotation,
        format: PixelFormat,
        hardware_flow_control: bool,
        verbose: bool,
    ) -> Result<Self> {
        let flow = if hardware_flow_control {
            FlowControl::Hardware
        } else {
            FlowControl::None
        };
        let fixed = port_hint.map(|p| PortInfo {
            dev: PathBuf::from(p),
            vid: 0,
            pid: 0,
            serial: String::new(),
        });

        let mut last_err = None;
        for attempt in 0..3 {
            if attempt > 0 {
                sleep(Duration::from_millis(800));
            }
            if fixed.is_none() {
                // Harmless when the panel is already awake, essential when the
                // "awake" USB interface is stale after the panel went to sleep.
                wake_sleeping(verbose);
            }
            let info = match &fixed {
                Some(p) => p.clone(),
                None => match find_display_port(verbose) {
                    Ok(p) => p,
                    Err(e) => {
                        last_err = Some(e);
                        continue;
                    }
                },
            };
            match Self::open_and_init(info, width, height, rotation, format, flow, verbose) {
                Ok(d) => return Ok(d),
                Err(e) => {
                    if verbose {
                        eprintln!("  попытка {} не удалась: {e}", attempt + 1);
                    }
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow::anyhow!("не удалось подключиться к экрану")))
    }

    fn open_and_init(
        info: PortInfo,
        width: u32,
        height: u32,
        rotation: Rotation,
        format: PixelFormat,
        flow: FlowControl,
        _verbose: bool,
    ) -> Result<Self> {
        let port = open_port(&info.dev, flow)?;
        let mut disp = Display {
            port,
            path: info.dev.clone(),
            width,
            height,
            rotation,
            format,
            rom: 0,
            id: String::new(),
            last_status: String::new(),
            last_frame_bytes: 0,
            last_frame_time: Duration::ZERO,
            last_drain_bytes: 0,
            update_count: 0,
        };
        // These panels reset when the port is opened and re-enumerate for a
        // moment; give the firmware time to come back before talking to it.
        sleep(Duration::from_millis(1200));
        let _ = disp.read_reply(1024, Duration::from_millis(200));
        disp.handshake()?;
        if disp.format == PixelFormat::Auto {
            disp.format = if disp.rom > 88 {
                PixelFormat::Bgra
            } else {
                PixelFormat::Bgr
            };
        }
        // Same order the reference driver uses on connect.
        disp.send(&STOP_VIDEO, &[], 0x00)?;
        disp.send(&STOP_MEDIA, &[], 0x00)?;
        let _ = disp.read_reply(1024, Duration::from_millis(300));
        disp.set_options()?;
        Ok(disp)
    }

    /// Writes in small chunks: a single huge write(2) on a tty can block
    /// uninterruptibly and would never observe the deadline.
    fn write_all_deadline(&mut self, data: &[u8], deadline: Duration) -> Result<()> {
        const CHUNK: usize = 4096;
        let start = Instant::now();
        let mut off = 0;
        while off < data.len() {
            if start.elapsed() > deadline {
                bail!("таймаут записи в экран");
            }
            let end = (off + CHUNK).min(data.len());
            match self.port.write(&data[off..end]) {
                Ok(0) => sleep(Duration::from_millis(1)),
                Ok(n) => off += n,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e).context("ошибка записи в экран"),
            }
        }
        Ok(())
    }

    /// Read everything the panel sent, so its transmit queue never fills up.
    /// Returns (bytes, printable text).
    fn drain_all(&mut self) -> Result<(usize, String)> {
        let mut tmp = [0u8; 4096];
        let mut total = 0usize;
        let mut text = String::new();
        let mut last_data = Instant::now();
        loop {
            match self.port.read(&mut tmp) {
                Ok(0) => {
                    if last_data.elapsed() > Duration::from_millis(80) {
                        break;
                    }
                    sleep(Duration::from_millis(2));
                }
                Ok(n) => {
                    total += n;
                    if text.len() < 2048 {
                        text.push_str(&String::from_utf8_lossy(&tmp[..n]));
                    }
                    last_data = Instant::now();
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
                    ) =>
                {
                    if last_data.elapsed() > Duration::from_millis(80) {
                        break;
                    }
                }
                Err(e) => return Err(e).context("ошибка чтения из экрана"),
            }
            if total > 1_000_000 {
                break;
            }
        }
        let clean: String = text
            .chars()
            .filter(|c| c.is_ascii_graphic() || *c == ' ')
            .collect();
        Ok((total, clean))
    }

    fn send(&mut self, header: &[u8], payload: &[u8], filler: u8) -> Result<()> {
        let msg = frame(header, payload, filler);
        self.write_all_deadline(&msg, WRITE_TIMEOUT)
    }

    /// Read up to `want` bytes. Stops early once the line has been quiet for 30 ms,
    /// so a status packet that never arrives cannot stall the frame loop.
    fn read_reply(&mut self, want: usize, timeout: Duration) -> Result<Vec<u8>> {
        let start = Instant::now();
        let mut buf: Vec<u8> = Vec::with_capacity(want);
        let mut tmp = [0u8; 1024];
        let mut last_data = Instant::now();
        while buf.len() < want && start.elapsed() < timeout {
            match self.port.read(&mut tmp) {
                Ok(0) => {
                    if !buf.is_empty() && last_data.elapsed() > Duration::from_millis(30) {
                        break;
                    }
                    sleep(Duration::from_millis(2));
                }
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    last_data = Instant::now();
                }
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                    if !buf.is_empty() && last_data.elapsed() > Duration::from_millis(30) {
                        break;
                    }
                }
                Err(e) => return Err(e).context("ошибка чтения из экрана"),
            }
        }
        Ok(buf)
    }

    fn handshake(&mut self) -> Result<()> {
        for _ in 0..4 {
            self.send(&HELLO, &[], 0x00)?;
            let reply = self.read_reply(23, Duration::from_millis(1500))?;
            let text: String = reply
                .iter()
                .filter(|b| b.is_ascii_graphic() || **b == b'_')
                .map(|b| *b as char)
                .collect();
            if text.starts_with("chs_") {
                // e.g. "chs_5inch.dev1_rom1.89" -> 89
                self.rom = text
                    .rsplit('.')
                    .next()
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                self.id = text;
                return Ok(());
            }
            sleep(Duration::from_millis(500));
        }
        bail!("экран не отвечает на HELLO: похоже, панель зависла после кадра неверного формата. Выполните: sudo bash tools/reset-screen.sh")
    }

    pub fn set_options(&mut self) -> Result<()> {
        // start mode = image, no flip, no sleep
        self.send(&OPTIONS, &[0x00, 0x00, 0x00, 0x00], 0x00)
    }

    pub fn set_brightness(&mut self, percent: u8) -> Result<()> {
        let level = ((percent.min(100) as u32 * 255) / 100) as u8;
        self.send(&SET_BRIGHTNESS, &[level], 0x00)
    }

    pub fn screen_off(&mut self) -> Result<()> {
        self.send(&STOP_VIDEO, &[], 0x00)?;
        self.send(&STOP_MEDIA, &[], 0x00)?;
        self.send(&TURN_OFF, &[], 0x00)
    }

    pub fn screen_on(&mut self) -> Result<()> {
        self.send(&STOP_VIDEO, &[], 0x00)?;
        self.send(&STOP_MEDIA, &[], 0x00)?;
        self.send(&TURN_ON, &[], 0x00)
    }

    #[allow(dead_code)]
    pub fn restart(&mut self) -> Result<()> {
        self.send(&RESTART, &[], 0x00)
    }

    /// Exact byte stream the panel expects for a full frame.
    fn encode_full(&self, img: &RgbImage) -> Vec<u8> {
        let native = self.rotation.apply(img);
        let packed = chunk_data(&to_pixels(&native, self.format));
        let blocks = (self.width * self.height / 64) as u16;
        let mut header = DISPLAY_BITMAP.to_vec();
        header.extend_from_slice(&blocks.to_be_bytes());

        let mut out = Vec::with_capacity(packed.len() + 2048);
        out.extend(frame(&PRE_UPDATE_BITMAP, &[], 0x00));
        out.extend(frame(&[START_DISPLAY_BITMAP], &[], START_DISPLAY_BITMAP));
        out.extend(frame(&header, &blocks.to_be_bytes(), 0x00));
        out.extend(frame(&[], &packed, 0x00));
        out.extend(frame(&QUERY_STATUS, &[], 0x00));
        out
    }

    /// Send a complete frame. `img` is in logical (upright) orientation.
    pub fn show_full(&mut self, img: &RgbImage) -> Result<()> {
        let stream = self.encode_full(img);
        let start = Instant::now();
        self.write_all_deadline(&stream, WRITE_TIMEOUT)?;
        self.last_frame_time = start.elapsed();
        self.last_frame_bytes = stream.len();
        let (drained, text) = self.drain_all()?;
        self.last_drain_bytes = drained;
        self.last_status = text;
        Ok(())
    }

    /// Encode a partial update of one rectangle of the native-orientation frame.
    fn encode_rect(&mut self, native: &RgbImage, x: u32, y: u32, w: u32, h: u32) -> Vec<u8> {
        let x = x.min(self.width.saturating_sub(1));
        let y = y.min(self.height.saturating_sub(1));
        let w = w.min(self.width - x).max(1);
        let h = h.min(self.height - y).max(1);

        let mut raw = Vec::with_capacity((w * h * 3 + h * 5) as usize);
        for row in 0..h {
            let offset = (y + row) * self.height + x;
            raw.extend_from_slice(&offset.to_be_bytes()[1..4]);
            raw.extend_from_slice(&(w as u16).to_be_bytes());
            for col in 0..w {
                let [r, g, b] = native.get_pixel(x + col, y + row).0;
                match self.format {
                    PixelFormat::Bgr => raw.extend_from_slice(&[b, g, r]),
                    PixelFormat::Bgra | PixelFormat::Auto => {
                        raw.extend_from_slice(&[b, g, r, 0xFF])
                    }
                }
            }
        }

        let mut header = UPDATE_BITMAP.to_vec();
        header.extend_from_slice(&((raw.len() + 2) as u32).to_be_bytes()[1..4]);
        header.extend_from_slice(&[0, 0, 0]);
        header.extend_from_slice(&self.update_count.to_be_bytes());
        self.update_count = self.update_count.wrapping_add(1);

        let mut packed = chunk_data(&raw);
        packed.extend_from_slice(&[0xEF, 0x69]);

        let mut out = Vec::with_capacity(packed.len() + 1024);
        out.extend(frame(&header, &[], 0x00));
        out.extend(frame(&[], &packed, 0x00));
        out
    }

    /// Send several rectangles of the native-orientation frame in one transfer.
    pub fn show_rects(&mut self, native: &RgbImage, rects: &[(u32, u32, u32, u32)]) -> Result<()> {
        if rects.is_empty() {
            return Ok(());
        }
        let mut stream = Vec::new();
        for (x, y, w, h) in rects {
            if *w == 0 || *h == 0 {
                continue;
            }
            stream.extend(self.encode_rect(native, *x, *y, *w, *h));
        }
        if stream.is_empty() {
            return Ok(());
        }
        stream.extend(frame(&QUERY_STATUS, &[], 0x00));
        self.last_frame_bytes = stream.len();
        let start = Instant::now();
        self.write_all_deadline(&stream, WRITE_TIMEOUT)?;
        self.last_frame_time = start.elapsed();
        let (drained, _) = self.drain_all()?;
        self.last_drain_bytes = drained;
        Ok(())
    }

    /// Send one rectangle of the native-orientation frame.
    #[allow(dead_code)]
    pub fn show_rect(&mut self, native: &RgbImage, x: u32, y: u32, w: u32, h: u32) -> Result<()> {
        self.show_rects(native, &[(x, y, w, h)])
    }
}

/// Encode a full frame without a connected display (used for tests and `--dump`).
pub fn encode_full_stream(
    rotation: Rotation,
    width: u32,
    height: u32,
    format: PixelFormat,
    img: &RgbImage,
) -> Vec<u8> {
    let native = rotation.apply(img);
    let packed = chunk_data(&to_pixels(&native, format));
    let blocks = (width * height / 64) as u16;
    let mut header = DISPLAY_BITMAP.to_vec();
    header.extend_from_slice(&blocks.to_be_bytes());
    let mut out = Vec::with_capacity(packed.len() + 2048);
    out.extend(frame(&PRE_UPDATE_BITMAP, &[], 0x00));
    out.extend(frame(&[START_DISPLAY_BITMAP], &[], START_DISPLAY_BITMAP));
    out.extend(frame(&header, &blocks.to_be_bytes(), 0x00));
    out.extend(frame(&[], &packed, 0x00));
    out.extend(frame(&QUERY_STATUS, &[], 0x00));
    out
}

// -------------------------------------------------------------------- image

/// Convert an RGB image to the panel-native orientation, for diffing.
pub fn native_copy(rotation: Rotation, img: &RgbImage) -> RgbImage {
    rotation.apply(img)
}
