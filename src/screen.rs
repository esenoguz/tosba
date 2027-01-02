//! One independently decodable JPEG per packet. The screen has no audio track.
use crate::control::ViewerState;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
mod interaction;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use jpeg_decoder::{Decoder, PixelFormat};
use jpeg_encoder::{ColorType, Encoder};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Gdi::*,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
use windows_sys::core::w;

const MAX_BYTES: usize = 400_000;
const MAX_WIDTH: i32 = 1920;
const MAX_HEIGHT: i32 = 1080;
const BYTES_PER_SECOND: f64 = 375_000.0;
fn frame_period(bytes: usize, fps: u32) -> Duration {
    Duration::from_secs_f64((bytes as f64 / BYTES_PER_SECOND).max(1.0 / fps.clamp(5, 30) as f64))
}

// windows-sys places this user32 call behind the unrelated Storage_Xps feature.
#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(hwnd: HWND, dc: HDC, flags: u32) -> i32;
}
const PW_RENDERFULLCONTENT: u32 = 2;

#[derive(Clone, Debug)]
pub struct Monitor {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
    handle: isize,
    device: [u16; 32],
}

impl Monitor {
    pub(crate) fn device_id(&self) -> String {
        String::from_utf16_lossy(&self.device).trim_end_matches('\0').to_string()
    }
    pub(crate) fn handle(&self) -> HMONITOR {
        self.handle as HMONITOR
    }
    fn identify(handle: HMONITOR) -> Option<Self> {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(handle, (&raw mut info).cast()) } == 0 {
            return None;
        }
        let bounds = info.monitorInfo.rcMonitor;
        let width = bounds.right.checked_sub(bounds.left)?;
        let height = bounds.bottom.checked_sub(bounds.top)?;
        if width <= 0 || height <= 0 {
            return None;
        }
        Some(Self {
            name: String::new(),
            x: bounds.left,
            y: bounds.top,
            width,
            height,
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            handle: handle as isize,
            device: info.szDevice,
        })
    }

    fn matches(&self, other: &Self) -> bool {
        self.handle == other.handle
            && self.device == other.device
            && self.primary == other.primary
            && (self.x, self.y, self.width, self.height)
                == (other.x, other.y, other.width, other.height)
    }

    pub(crate) fn check(&self) -> Result<(i32, i32)> {
        ensure!(
            Self::identify(self.handle as HMONITOR).is_some_and(|now| self.matches(&now)),
            "Ekran bağlantısı veya düzeni değişti. Paylaşılacak ekranı yeniden seçin."
        );
        Ok((self.width, self.height))
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        if let Some(monitor) = Monitor::identify(handle) {
            // EnumDisplayMonitors runs the callback synchronously.
            unsafe { (&mut *(data as *mut Vec<Monitor>)).push(monitor) };
        }
        1
    }
    let mut list: Vec<Monitor> = Vec::new();
    if unsafe { EnumDisplayMonitors(null_mut(), null(), Some(collect), (&raw mut list) as LPARAM) }
        == 0
    {
        return Vec::new();
    }
    list.sort_by_key(|m| (!m.primary, m.x, m.y));
    for (index, monitor) in list.iter_mut().enumerate() {
        monitor.name = format!("Ekran {}", index + 1);
    }
    list
}

enum Source {
    Display(Monitor),
    App(Window),
}

impl Source {
    fn dimensions(&self) -> Result<(i32, i32)> {
        match self {
            Self::App(window) => window.check(),
            Self::Display(monitor) => monitor.check(),
        }
    }
    fn origin(&self) -> (i32, i32) {
        match self {
            Self::App(_) => (0, 0),
            Self::Display(monitor) => (monitor.x, monitor.y),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Window {
    handle: isize,
    process: u32,
    thread: u32,
}

// Save the owner at selection time. A window title is never used for lookup.
static LISTED: Mutex<Vec<Window>> = Mutex::new(Vec::new());

impl Window {
    fn identify(hwnd: HWND) -> Option<Self> {
        let mut process = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
        if thread == 0 || process == 0 || process == std::process::id() {
            return None;
        }
        Some(Self {
            handle: hwnd as isize,
            process,
            thread,
        })
    }

    fn check(self) -> Result<(i32, i32)> {
        let hwnd = self.handle as HWND;
        let mut rect = RECT::default();
        let mut cloaked = 0u32;
        unsafe {
            ensure!(
                Self::identify(hwnd) == Some(self),
                "Seçilen pencere kapandı."
            );
            DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
            ensure!(
                IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && cloaked == 0,
                "Seçilen pencere küçültüldü veya gizlendi."
            );
            ensure!(
                IsHungAppWindow(hwnd) == 0 && GetWindowRect(hwnd, &mut rect) != 0,
                "Seçilen pencere yanıt vermiyor."
            );
        }
        let w = rect.right.saturating_sub(rect.left);
        let h = rect.bottom.saturating_sub(rect.top);
        ensure!(
            w > 0 && h > 0 && i64::from(w) * i64::from(h) <= 16_777_216,
            "Pencere boyutu desteklenmiyor."
        );
        Ok((w, h))
    }
}

pub fn windows() -> Vec<(isize, String)> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
        let Some(window) = Window::identify(hwnd) else {
            return 1;
        };
        unsafe {
            if hwnd == GetShellWindow()
                || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
                || window.check().is_err()
            {
                return 1;
            }
            let mut title = [0u16; 512];
            let len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
            if len > 0 {
                let list = &mut *(data as *mut Vec<(Window, String)>);
                list.push((window, String::from_utf16_lossy(&title[..len as usize])));
            }
        }
        1
    }
    let mut list: Vec<(Window, String)> = Vec::new();
    // EnumWindows invokes callbacks synchronously before returning.
    unsafe { EnumWindows(Some(collect), (&raw mut list) as LPARAM) };
    *LISTED.lock().unwrap_or_else(|e| e.into_inner()) = list.iter().map(|x| x.0).collect();
    list.into_iter()
        .map(|(id, title)| (id.handle, title))
        .collect()
}

pub struct Capture {
    pub frames: Receiver<Vec<u8>>,
    pub errors: Receiver<String>,
    // Disconnecting this channel wakes the rate limiter even on an idle screen.
    _stop: mpsc::Sender<()>,
}

pub struct Viewer {
    pub control: Arc<Mutex<ViewerState>>,
    pub frames: SyncSender<Vec<u8>>,
    pub errors: Receiver<String>,
    _stop: mpsc::Sender<()>,
}

#[cfg(test)]
pub fn mock_capture() -> Capture {
    Capture {
        frames: mpsc::channel().1,
        errors: mpsc::channel().1,
        _stop: mpsc::channel().0,
    }
}

pub fn capture() -> Result<Capture> {
    let primary = monitors()
        .into_iter()
        .find(|m| m.primary)
        .context("Birincil ekran bulunamadı.")?;
    capture_monitor(primary)
}

pub fn capture_monitor(monitor: Monitor) -> Result<Capture> {
    monitor.check()?;
    start_capture(Source::Display(monitor))
}

fn listed_window(hwnd: isize) -> Result<Window> {
    let window = LISTED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|item| item.handle == hwnd)
        .copied()
        .context("Paylaşmak istediğiniz pencereyi yeniden seçin.")?;
    window.check()?;
    Ok(window)
}

pub fn window_is_ready(hwnd: isize) -> bool {
    listed_window(hwnd).is_ok()
}

pub fn capture_window(hwnd: isize) -> Result<Capture> {
    start_capture(Source::App(listed_window(hwnd)?))
}

fn start_capture(source: Source) -> Result<Capture> {
    let (tx, frames) = mpsc::sync_channel(1);
    let (report, errors) = mpsc::channel();
    let (stop, stopped) = mpsc::channel();
    thread::Builder::new()
        .name("ses-yayin".into())
        .spawn(move || {
            if let Err(error) = produce(tx, stopped, source) {
                let _ = report.send(format!("Ekran paylaşımı durdu. {error:#}"));
            }
        })?;
    Ok(Capture {
        frames,
        errors,
        _stop: stop,
    })
}

pub fn view() -> Result<Viewer> {
    let control = Arc::new(Mutex::new(ViewerState::default()));
    let state = control.clone();
    let (frames, rx) = mpsc::sync_channel(1);
    let (report, errors) = mpsc::channel();
    let (stop, stopped) = mpsc::channel();
    thread::Builder::new()
        .name("ses-izleyici".into())
        .spawn(move || {
            if let Err(error) = consume(rx, stopped, state) {
                let _ = report.send(format!("{error:#}"));
            }
        })?;
    Ok(Viewer {
        control,
        frames,
        errors,
        _stop: stop,
    })
}

fn fit(source: (i32, i32), bounds: (i32, i32)) -> (i32, i32) {
    let scale = (bounds.0 as f64 / source.0 as f64).min(bounds.1 as f64 / source.1 as f64);
    let scaled = |side| ((side as f64 * scale).round() as i32).max(1);
    (scaled(source.0), scaled(source.1))
}

fn bitmap_info((width, height): (i32, i32)) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top-down, BGRA with no scanline padding
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

// All GDI handles and the borrowed DIB memory stay on the capture thread.
struct Surface {
    screen: HDC,
    scaled: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    pixels: *mut u8,
    source: (i32, i32),
    size: (i32, i32),
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.old_bitmap.is_null() {
                SelectObject(self.scaled, self.old_bitmap);
            }
            if !self.scaled.is_null() {
                DeleteDC(self.scaled);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.screen.is_null() {
                ReleaseDC(null_mut(), self.screen);
            }
        }
    }
}

impl Surface {
    fn new(source: (i32, i32), size: (i32, i32)) -> Result<Self> {
        ensure!(source.0 > 0 && source.1 > 0, "Birincil ekran bulunamadı.");
        unsafe {
            let mut desktop = Self {
                screen: GetDC(null_mut()),
                scaled: null_mut(),
                bitmap: null_mut(),
                old_bitmap: null_mut(),
                pixels: null_mut(),
                source,
                size,
            };
            ensure!(!desktop.screen.is_null(), "Ekrana erişilemiyor.");
            desktop.scaled = CreateCompatibleDC(desktop.screen);
            ensure!(!desktop.scaled.is_null(), "Ekran bağlamı açılamadı.");
            let mut bits = null_mut();
            desktop.bitmap = CreateDIBSection(
                desktop.screen,
                &bitmap_info(size),
                DIB_RGB_COLORS,
                &mut bits,
                null_mut(),
                0,
            );
            ensure!(
                !desktop.bitmap.is_null() && !bits.is_null(),
                "Görüntü belleği ayrılamadı."
            );
            desktop.pixels = bits.cast();
            desktop.old_bitmap = SelectObject(desktop.scaled, desktop.bitmap);
            ensure!(!desktop.old_bitmap.is_null(), "Ekran tamponu seçilemedi.");
            SetStretchBltMode(desktop.scaled, HALFTONE);
            SetBrushOrgEx(desktop.scaled, 0, 0, null_mut());
            Ok(desktop)
        }
    }

    fn draw_window(&mut self, window: Window) -> Result<()> {
        let (w, h) = self.size;
        unsafe {
            // Ask only the chosen HWND to paint into a private, blank bitmap.
            // Do not substitute pixels from the desktop if an app refuses.
            ensure!(
                PatBlt(self.scaled, 0, 0, w, h, BLACKNESS) != 0 && GdiFlush() != 0,
                "Pencere tamponu temizlenemedi."
            );
            ensure!(
                PrintWindow(window.handle as HWND, self.scaled, PW_RENDERFULLCONTENT) != 0,
                "Uygulama pencere paylaşımını desteklemiyor."
            );
        }
        window.check()?;
        Ok(())
    }

    fn grab(&mut self, window_buffer: Option<&Surface>, origin: (i32, i32)) -> Result<&[u8]> {
        let (width, height) = self.size;
        let (input, op) = match window_buffer {
            Some(buffer) => (buffer.scaled, SRCCOPY),
            None => (self.screen, SRCCOPY | CAPTUREBLT),
        };
        unsafe {
            let copied = StretchBlt(
                self.scaled,
                0,
                0,
                width,
                height,
                input,
                origin.0,
                origin.1,
                self.source.0,
                self.source.1,
                op,
            );
            ensure!(copied != 0 && GdiFlush() != 0, "Ekran okunamadı.");
            // GdiFlush completed the write. The next grab requires exclusive access.
            Ok(std::slice::from_raw_parts(
                self.pixels,
                (width * height * 4) as usize,
            ))
        }
    }
}

fn encode(pixels: &[u8], (width, height): (i32, i32), quality: u8) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(64 * 1024);
    Encoder::new(&mut bytes, quality).encode(
        pixels,
        width as u16,
        height as u16,
        ColorType::Bgra,
    )?;
    Ok(bytes)
}

fn produce(tx: SyncSender<Vec<u8>>, stopped: Receiver<()>, source: Source) -> Result<()> {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let window = match &source {
        Source::App(window) => Some(*window),
        Source::Display(_) => None,
    };
    let origin = source.origin();
    let buffers = |source: (i32, i32), height: i32| -> Result<_> {
        let size = fit(
            source,
            (source.0.min(height * 16 / 9), source.1.min(height)),
        );
        let scaled = Surface::new(source, size)?;
        let scratch = window.map(|_| Surface::new(source, source)).transpose()?;
        Ok((scaled, scratch))
    };
    let mut prefs = crate::settings::get();
    let mut resolution = prefs.resolution.clamp(360, 1080) as i32;
    let (mut desktop, mut scratch) = buffers(source.dimensions()?, resolution)?;
    let mut quality = prefs.quality as u8;
    let mut last_pixels = Vec::new();
    let mut sent = Instant::now();
    while matches!(stopped.try_recv(), Err(TryRecvError::Empty)) {
        let start = Instant::now();
        let dimensions = source.dimensions()?;
        let next = crate::settings::get();
        if next.quality != prefs.quality {
            quality = next.quality as u8;
            last_pixels.clear();
        }
        prefs = next;
        if dimensions != desktop.source || resolution != prefs.resolution as i32 {
            resolution = prefs.resolution.clamp(360, 1080) as i32;
            (desktop, scratch) = buffers(dimensions, resolution)?;
            last_pixels.clear();
        }
        if let Some(window) = window {
            scratch
                .as_mut()
                .context("Pencere tamponu eksik.")?
                .draw_window(window)?;
        }
        let size = desktop.size;
        let pixels = desktop.grab(scratch.as_ref(), origin)?;
        // A topology change during StretchBlt can put a different desktop
        // at the same virtual coordinates. Discard that frame before encoding.
        if let Source::Display(monitor) = &source {
            monitor.check()?;
        }
        // Skip the relatively expensive JPEG encoder when a window stays still.
        // A periodic refresh also lets new viewers join a static presentation.
        if pixels == last_pixels && sent.elapsed() < Duration::from_secs(1) {
            if !matches!(
                stopped.recv_timeout(Duration::from_millis(80)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                break;
            }
            continue;
        }
        let mut bytes = encode(pixels, size, quality)?;
        while bytes.len() > MAX_BYTES && quality > 10 {
            quality = (quality / 2).max(10);
            bytes = encode(pixels, size, quality)?;
        }
        ensure!(
            bytes.len() <= MAX_BYTES,
            "Ekran karesi aktarım sınırını aştı."
        );
        let byte_count = bytes.len();
        let interval = frame_period(byte_count, prefs.fps);
        match tx.try_send(bytes) {
            Ok(()) => {
                last_pixels.clear();
                last_pixels.extend_from_slice(pixels);
                sent = Instant::now();
                if byte_count > 65_000 && quality > 38 {
                    quality -= 4;
                } else if byte_count < 30_000 && quality < prefs.quality as u8 {
                    quality = (quality + 2).min(prefs.quality as u8);
                }
            }
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => break,
        }
        if !matches!(
            stopped.recv_timeout(interval.saturating_sub(start.elapsed())),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
    Ok(())
}

struct Image {
    pixels: Vec<u8>,
    size: (i32, i32),
}

fn decode(bytes: &[u8]) -> Result<Image> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= MAX_BYTES,
        "Geçersiz yayın paketi."
    );
    let mut decoder = Decoder::new(bytes);
    decoder.set_max_decoding_buffer_size((MAX_WIDTH * MAX_HEIGHT * 3) as usize);
    decoder.read_info()?;
    let info = decoder.info().context("JPEG başlığı eksik.")?;
    let size = (i32::from(info.width), i32::from(info.height));
    ensure!(
        (1..=MAX_WIDTH).contains(&size.0)
            && (1..=MAX_HEIGHT).contains(&size.1)
            && info.pixel_format == PixelFormat::RGB24,
        "Yayın biçimi desteklenmiyor."
    );
    let rgb = decoder.decode()?;
    ensure!(
        rgb.len() == (size.0 * size.1 * 3) as usize,
        "Eksik görüntü."
    );
    let mut pixels = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    for pixel in rgb.chunks_exact(3) {
        pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }
    Ok(Image { pixels, size })
}

thread_local! {
    static IMAGE: RefCell<Option<Image>> = const { RefCell::new(None) };
    static BANNER:RefCell<String>=const{RefCell::new(String::new())};
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                let mut rect = RECT::default();
                GetClientRect(hwnd, &mut rect);
                FillRect(dc, &rect, GetStockObject(BLACK_BRUSH));
                let bar = interaction::banner(dc, rect);
                IMAGE.with_borrow(|frame| {
                    if let Some(image) = frame {
                        let (width, height) = fit(image.size, (rect.right, rect.bottom - bar));
                        SetStretchBltMode(dc, HALFTONE);
                        SetBrushOrgEx(dc, 0, 0, null_mut());
                        StretchDIBits(
                            dc,
                            (rect.right - width) / 2,
                            bar + (rect.bottom - bar - height) / 2,
                            width,
                            height,
                            0,
                            0,
                            image.size.0,
                            image.size.1,
                            image.pixels.as_ptr().cast(),
                            &bitmap_info(image.size),
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                });
                EndPaint(hwnd, &paint);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn consume(
    rx: Receiver<Vec<u8>>,
    stopped: Receiver<()>,
    state: Arc<Mutex<ViewerState>>,
) -> Result<()> {
    let hwnd = unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            hIcon: LoadIconW(GetModuleHandleW(null()), 1 as _),
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: w!("Tosba.Yayin"),
            ..Default::default()
        };
        // Registration is process-wide. Reopening the viewer reuses the class.
        RegisterClassW(&class);
        CreateWindowExW(
            0,
            class.lpszClassName,
            w!("Tosba • Ekran paylaşımı"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            960,
            580,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        )
    };
    ensure!(!hwnd.is_null(), "Yayın penceresi açılamadı.");
    while matches!(stopped.try_recv(), Err(TryRecvError::Empty)) {
        unsafe {
            interaction::refresh(hwnd, &state);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                ensure!(msg.message != WM_QUIT, "Yayın penceresi kapatıldı.");
                if msg.hwnd == hwnd && interaction::event(&msg, &state) {
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        match rx.try_recv() {
            Ok(bytes) => {
                // A corrupt packet never replaces the last good image.
                if let Ok(frame) = decode(&bytes) {
                    IMAGE.set(Some(frame));
                    state.lock().unwrap().last_frame = Some(Instant::now());
                    unsafe { InvalidateRect(hwnd, null(), 0) };
                }
            }
            Err(TryRecvError::Empty) => unsafe {
                MsgWaitForMultipleObjectsEx(0, null(), 16, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            },
            Err(TryRecvError::Disconnected) => break,
        }
    }
    unsafe { DestroyWindow(hwnd) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_identity_includes_position_size_and_device() {
        let chosen = Monitor {
            name: "Ekran 2".into(),
            x: -1920,
            y: -240,
            width: 1920,
            height: 1080,
            primary: false,
            handle: 42,
            device: [1; 32],
        };
        assert_eq!(Source::Display(chosen.clone()).origin(), (-1920, -240));
        assert!(chosen.matches(&chosen.clone()));
        for other in [
            Monitor {
                handle: 43,
                ..chosen.clone()
            },
            Monitor {
                device: [2; 32],
                ..chosen.clone()
            },
            Monitor {
                x: 0,
                ..chosen.clone()
            },
            Monitor {
                y: 0,
                ..chosen.clone()
            },
            Monitor {
                width: 1280,
                ..chosen.clone()
            },
            Monitor {
                height: 720,
                ..chosen.clone()
            },
            Monitor {
                primary: true,
                ..chosen.clone()
            },
        ] {
            assert!(!chosen.matches(&other));
        }
    }

    #[test]
    fn frame_rate_respects_the_upload_budget() {
        assert_eq!(frame_period(8_000, 30), Duration::from_secs_f64(1.0 / 30.0));
        assert_eq!(frame_period(8_000, 10), Duration::from_millis(100));
        assert_eq!(
            frame_period(25_000, 30),
            Duration::from_secs_f64(1.0 / 15.0)
        );
        assert_eq!(frame_period(75_000, 30), Duration::from_millis(200));
    }

    #[test]
    fn preserves_aspect_ratio_and_bgra_order() -> Result<()> {
        assert_eq!(fit((1920, 1080), (1280, 720)), (1280, 720));
        assert_eq!(fit((1080, 1920), (1280, 720)), (405, 720));
        let red = [0, 0, 240, 255].repeat(17 * 15);
        let image = decode(&encode(&red, (17, 15), 70)?)?;
        assert_eq!(image.size, (17, 15));
        assert!(image.pixels[2] > 225 && image.pixels[0] < 15);
        assert!(decode(&[1, 2, 3]).is_err());
        assert!(decode(&vec![0; MAX_BYTES + 1]).is_err());
        Ok(())
    }
}
