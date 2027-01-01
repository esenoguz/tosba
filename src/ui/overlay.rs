//! A passive desktop layer. It never owns focus or enters the game's process.
use super::*;
use crate::settings::Settings;
use std::hash::{DefaultHasher, Hash, Hasher};
mod games;

const CLASS: *const u16 = w!("Tosba.VoiceOverlay");
const CLEAR: u32 = 0x010103;
const GAP: i32 = 10;
const MARGIN: i32 = 16;

unsafe extern "system" fn proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, message, wp, lp),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Layout {
    x: i32,
    y: i32,
    dpi: i32,
    size: i32,
    width: i32,
    height: i32,
    right: bool,
}

impl Layout {
    fn new(bounds: RECT, dpi: i32, count: i32, s: &Settings) -> Self {
        let right = s.overlay_corner & 1 != 0;
        let bottom = s.overlay_corner & 2 != 0;
        let available = (bounds.bottom - bounds.top) * 96 / dpi - 2 * MARGIN;
        let size = (s.overlay_size.clamp(24, 48) as i32).min((available / count - GAP).max(16));
        let width = size + GAP + if s.overlay_names { 162 } else { 0 };
        let height = (size + GAP) * count;
        let margin = scaled(MARGIN, dpi);
        Self {
            x: if right {
                bounds.right - margin - scaled(width, dpi)
            } else {
                bounds.left + margin
            },
            y: if bottom {
                bounds.bottom - margin - scaled(height, dpi)
            } else {
                bounds.top + margin
            },
            dpi,
            size,
            width,
            height,
            right,
        }
    }
}

pub(super) struct Overlay {
    game: games::Detector,
    hwnd: HWND,
    previous: Option<(Layout, u64)>,
    foreground: HWND,
    hidden: bool,
    held: bool,
}

impl Overlay {
    pub(super) fn new() -> Self {
        Self {
            game: games::Detector::default(),
            hwnd: null_mut(),
            previous: None,
            foreground: null_mut(),
            hidden: false,
            held: false,
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.previous = None;
    }

    unsafe fn hide(&mut self) {
        if !self.hwnd.is_null() && !self.foreground.is_null() {
            ShowWindow(self.hwnd, SW_HIDE);
        }
        self.foreground = null_mut();
        self.invalidate();
    }

    unsafe fn create(&mut self) -> bool {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return false;
        }
        self.hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            w!("Tosba"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if self.hwnd.is_null() {
            UnregisterClassW(CLASS, instance);
            return false;
        }
        // Best effort: avoid duplicating the local indicator in screen shares.
        SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE);
        true
    }

    pub(super) unsafe fn update(&mut self, members: &[Member], me: Option<&str>, s: &Settings) {
        if !s.overlay
            || !members
                .iter()
                .any(|m| m.voice && Some(m.name.as_str()) == me)
        {
            self.hidden = false;
            self.held = false;
            self.hide();
            return;
        }
        let foreground = GetForegroundWindow();
        let down = (1..=254).contains(&s.overlay_key) && GetAsyncKeyState(s.overlay_key as i32) < 0;
        if foreground.is_null() || (s.overlay_games_only && !self.game.matches(foreground)) {
            self.held = down;
            self.hide();
            return;
        }
        if down && !self.held {
            self.hidden = !self.hidden;
        }
        self.held = down;
        let visible = members
            .iter()
            .filter(|m| m.voice && (!s.overlay_speakers || (m.speaking && !m.muted)))
            .take(10);
        let count = visible.clone().count() as i32;
        if self.hidden || count == 0 {
            self.hide();
            return;
        }

        let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let mut dpi = 96;
        let mut dpi_y = 96;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let layout = Layout::new(info.rcWork, dpi.clamp(96, 768) as i32, count, s);
        let mut hasher = DefaultHasher::new();
        (s.overlay_names, s.overlay_opacity).hash(&mut hasher);
        for m in visible.clone() {
            (&m.name, m.muted, m.speaking).hash(&mut hasher);
        }
        let key = (layout, hasher.finish());
        if self.previous != Some(key) {
            if self.hwnd.is_null() && !self.create() {
                return;
            }
            if !self.render(layout, visible, s) {
                self.hide();
                return;
            }
            self.previous = Some(key);
        }
        if self.foreground != foreground {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            self.foreground = foreground;
        }
    }

    unsafe fn render<'a>(
        &self,
        layout: Layout,
        members: impl Iterator<Item = &'a Member>,
        s: &Settings,
    ) -> bool {
        let Layout {
            x,
            y,
            dpi,
            size,
            width,
            height,
            right,
        } = layout;
        let extent = SIZE {
            cx: scaled(width, dpi),
            cy: scaled(height, dpi),
        };
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return false;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: extent.cx,
            biHeight: -extent.cy,
            biBitCount: 32,
            biPlanes: 1,
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return false;
        }
        let old = SelectObject(dc, bitmap);
        let saved = SaveDC(dc);
        canvas(dc, dpi);
        panel(dc, rect(0, 0, width, height), rgb(CLEAR), 0);
        let fonts = Fonts::new(dpi);
        let left = if right { width - size - 5 } else { 5 };
        for (index, m) in members.enumerate() {
            let top = 5 + index as i32 * (size + GAP);
            let talking = m.speaking && !m.muted;
            if s.overlay_names {
                let mut measure = rect(0, 0, 150, size);
                let name = wide(&m.name);
                SelectObject(dc, fonts.strong);
                DrawTextW(
                    dc,
                    name.as_ptr(),
                    -1,
                    &mut measure,
                    DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX,
                );
                let len = measure.right.min(140);
                let label = if right {
                    left - 10 - len
                } else {
                    left + size + 10
                };
                let bg_left = if right { label - 10 } else { left + size / 2 };
                let bg_width = size / 2 + 20 + len;
                let h = size.clamp(22, 30);
                panel(
                    dc,
                    rect(bg_left, top + (size - h) / 2, bg_width, h),
                    DEEP,
                    8,
                );
                draw(
                    dc,
                    fonts.strong,
                    if talking { TEXT } else { MUTED },
                    &m.name,
                    rect(label, top, len, size),
                    LINE_TEXT,
                );
            }
            panel(
                dc,
                rect(left - 3, top - 3, size + 6, size + 6),
                if talking { MINT } else { DEEP },
                size,
            );
            avatar(dc, &fonts, &m.name, left, top, size);
            if m.muted {
                let badge = if right { left - 4 } else { left + size - 14 };
                let bounds = rect(badge, top + size - 14, 18, 18);
                panel(dc, bounds, DANGER, 9);
                draw(
                    dc,
                    fonts.symbols,
                    RED,
                    "\u{e74f}",
                    bounds,
                    LINE_TEXT | DT_CENTER,
                );
            }
        }
        RestoreDC(dc, saved);
        GdiFlush();
        // GDI does not set the alpha byte. Convert the clear colour to fully
        // transparent BGRA and let the compositor apply the requested opacity.
        let pixels =
            std::slice::from_raw_parts_mut(bits.cast::<u32>(), (extent.cx * extent.cy) as usize);
        for p in pixels {
            *p = if *p & 0x00ff_ffff == CLEAR {
                0
            } else {
                *p | 0xff00_0000
            };
        }
        let alpha = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: ((s.overlay_opacity.clamp(20, 100) * 255 + 50) / 100) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            self.hwnd,
            null_mut(),
            &POINT { x, y },
            &extent,
            dc,
            &POINT::default(),
            0,
            &alpha,
            ULW_ALPHA,
        );
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ok != 0
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
                UnregisterClassW(CLASS, GetModuleHandleW(null()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_hidden_layer_with_voice_and_photo() {
        unsafe {
            let mut layer = Overlay::new();
            assert!(layer.create());
            let settings = Settings::default();
            let layout = Layout::new(rect(0, 0, 1280, 720), 120, 2, &settings);
            let members = [
                Member {
                    path: None,
                    name: "A".into(),
                    skin: Some(1),
                    watcher: None,
                    seat: (0, 0),
                    server_muted: false,
                    deafened: false,
                    protected: false,
                    voice_rights: Default::default(),
                    presence: Default::default(),
                    voice_since: 0,
                    voice: true,
                    voice_channel: 0,
                    muted: false,
                    sharing: false,
                    speaking: true,
                },
                Member {
                    path: None,
                    name: "B".into(),
                    skin: None,
                    watcher: None,
                    seat: (0, 0),
                    server_muted: false,
                    deafened: false,
                    protected: false,
                    voice_rights: Default::default(),
                    presence: Default::default(),
                    voice_since: 0,
                    voice: true,
                    voice_channel: 0,
                    muted: true,
                    sharing: false,
                    speaking: false,
                },
            ];
            photos::store(vec![("A".into(), "A".repeat(16384))]);
            assert!(layer.render(layout, members.iter(), &settings));
            assert_eq!(IsWindowVisible(layer.hwnd), 0);
            assert_eq!(
                SendMessageW(layer.hwnd, WM_NCHITTEST, 0, 0),
                HTTRANSPARENT as LRESULT
            );
            photos::clear();
        }
    }
    #[test]
    fn anchor_on_secondary_screen_at_different_scales() {
        for dpi in [96, 120, 144, 192] {
            for corner in 0..4 {
                let s = Settings {
                    overlay_corner: corner,
                    overlay_names: true,
                    overlay_size: 48,
                    ..Settings::default()
                };
                let b = rect(-1920, -200, 1920, 1040);
                let l = Layout::new(b, dpi, 10, &s);
                let right = l.x + scaled(l.width, dpi);
                let bottom = l.y + scaled(l.height, dpi);
                assert!(l.x >= b.left && l.y >= b.top && right <= b.right && bottom <= b.bottom);
                assert_eq!(
                    if corner & 1 == 0 {
                        l.x - b.left
                    } else {
                        b.right - right
                    },
                    scaled(MARGIN, dpi)
                );
                assert_eq!(
                    if corner & 2 == 0 {
                        l.y - b.top
                    } else {
                        b.bottom - bottom
                    },
                    scaled(MARGIN, dpi)
                );
            }
        }
    }
}
