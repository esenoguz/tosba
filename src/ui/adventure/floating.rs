//! Independent per-pixel alpha inventory. Never restores or repositions the chat window.
use super::*;
const WIDTH: i32 = 716;
const HEIGHT: i32 = 556;
const SURFACE: u32 = 0x151827;
const KEY: u32 = 0x010203;
const CLASS: *const u16 = w!("Tosba.Inventory");

fn placement(area: RECT, dpi: i32) -> (POINT, SIZE, i32) {
    let w = (area.right - area.left).max(1);
    let h = (area.bottom - area.top).max(1);
    let dpi = dpi
        .max(96)
        .min((w - 24) * 96 / WIDTH)
        .min((h - 24) * 96 / HEIGHT)
        .max(1);
    let size = SIZE {
        cx: scaled(WIDTH, dpi),
        cy: scaled(HEIGHT, dpi),
    };
    let point = POINT {
        x: area.left + scaled(20, dpi).min(((w - size.cx) / 2).max(0)),
        y: area.top + (h - size.cy) / 2,
    };
    (point, size, dpi)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        ShowWindow(hwnd, SW_HIDE);
        return 0;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl View {
    unsafe fn floating(&mut self, dc: HDC, f: &Fonts) {
        self.hits.clear();
        panel(dc, rect(0, 0, WIDTH, HEIGHT), rgb(SURFACE), 20);
        let x = 18;
        let w = WIDTH - 36;
        let mut p = Painter {
            dc,
            f,
            x,
            w,
            h: HEIGHT,
            hits: &mut self.hits,
            hot: self.hot,
        };
        p.label(f.heading, TEXT, "Envanter", rect(x + 3, 14, 180, 38));
        p.button(rect(WIDTH - 87, 16, 69, 32), "Kapat", Hit::Close, false);
        let Some(data) = &self.data else { return };
        let h = &data.hero;
        draw(
            dc,
            f.strong,
            GOLD,
            &format!("{} altın    ·    {} kristal", h.gold, h.gems),
            rect(x + 165, 15, w - 256, 36),
            LINE_TEXT | DT_RIGHT,
        );
        panel(dc, rect(x, 59, w, 1), LINE, 0);
        if h.level == 0 {
            p.label(
                f.strong,
                TEXT,
                "Önce Tosba RPG ekranından karakterini oluştur.",
                rect(x + 18, 110, w - 36, 52),
            );
            return;
        }
        p.inventory(h, &mut self.item, &mut self.page);
        let tip = if !self.warning.is_empty() {
            &self.warning
        } else if !data.log.is_empty() {
            &data.log
        } else {
            "Kuşanmak için çift tıkla veya eşyayı yuvaya sürükle."
        };
        p.label(
            f.small,
            if self.warning.is_empty() { MUTED } else { GOLD },
            tip,
            rect(x + 3, HEIGHT - 44, w - 6, 32),
        );
        if let Some(cmd) = &self.ask {
            p.hits.clear();
            let l = (WIDTH - 404) / 2;
            let y = (HEIGHT - 146) / 2;
            panel(dc, rect(l - 2, y - 2, 408, 150), LINE, 14);
            panel(dc, rect(l, y, 404, 146), DEEP, 12);
            draw(
                dc,
                f.strong,
                TEXT,
                if matches!(cmd, Cmd::Sell(_)) {
                    "Bu eşya kalıcı olarak satılsın mı?"
                } else {
                    "Bu eşya lonca kasasına aktarılsın mı?"
                },
                rect(l + 20, y + 18, 365, 55),
                WRAP,
            );
            p.button(rect(l + 20, y + 85, 175, 39), "Vazgeç", Hit::Back, false);
            p.button(
                rect(l + 210, y + 85, 175, 39),
                "Onayla",
                Hit::Send(cmd.clone()),
                true,
            );
        }
    }
}

fn alpha(pixel: u32) -> u32 {
    let v = pixel & 0xffffff;
    if v == KEY {
        return 0;
    }
    let a = match v {
        SURFACE => 180,
        0x1e1f22 | 0x2b2d31 => 218,
        0x202227 => 232,
        _ => 255,
    };
    if a == 255 {
        return v | 0xff000000;
    }
    (a << 24)
        | (((v >> 16) * a / 255) << 16)
        | ((((v >> 8) & 255) * a / 255) << 8)
        | ((v & 255) * a / 255)
}

impl Ui {
    pub(in crate::ui) unsafe fn close_inventory(&self) {
        let hwnd = self.bag_hwnd.replace(null_mut());
        if !hwnd.is_null() {
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            DestroyWindow(hwnd);
        }
        self.bag.replace(View::default());
    }
    pub(in crate::ui) unsafe fn open_inventory(&self, actor: HWND) {
        if self.state.borrow().me.is_none() {
            return;
        }
        let monitor = MonitorFromWindow(actor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let (point, size, dpi) = placement(info.rcWork, dx as i32);
        self.close_inventory();
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return;
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            w!("Tosba · Envanter"),
            WS_POPUP,
            point.x,
            point.y,
            size.cx,
            size.cy,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        self.bag_hwnd.set(hwnd);
        self.bag_dpi.set(dpi);
        self.bag.replace(View {
            open: true,
            tab: 3,
            data: self.adventure.borrow().data.clone(),
            ..Default::default()
        });
        if !self.paint_inventory() {
            self.close_inventory();
            return;
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let _ = self.bridge.actions.send(Action::Game(Cmd::Sync));
    }
    pub(in crate::ui) unsafe fn inventory_profile(&self, p: &Profile) {
        let hwnd = self.bag_hwnd.get();
        if hwnd.is_null() {
            return;
        }
        if p.hero.level == 0 || IsWindowVisible(hwnd) == 0 {
            self.close_inventory();
            return;
        }
        let mut v = self.bag.borrow_mut();
        v.update(p.clone());
        v.tab = 3;
        InvalidateRect(hwnd, null(), 0);
    }
    pub(in crate::ui) unsafe fn inventory_dispatch(&self, m: &MSG) -> bool {
        let hwnd = self.bag_hwnd.get();
        if hwnd.is_null() || m.hwnd != hwnd {
            return false;
        }
        match m.message {
            WM_PAINT => {
                ValidateRect(hwnd, null());
                self.paint_inventory();
                true
            }
            WM_KEYDOWN if m.wParam as u16 == VK_ESCAPE => {
                if self.bag.borrow_mut().ask.take().is_some() {
                    InvalidateRect(hwnd, null(), 0);
                } else {
                    self.close_inventory();
                }
                true
            }
            WM_KEYDOWN => true,
            _ => self.rpg_input(hwnd, true, m.message, m.wParam, m.lParam),
        }
    }
    pub(super) unsafe fn paint_inventory(&self) -> bool {
        let hwnd = self.bag_hwnd.get();
        let dpi = self.bag_dpi.get();
        let size = SIZE {
            cx: scaled(WIDTH, dpi),
            cy: scaled(HEIGHT, dpi),
        };
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return false;
        }
        let mut bits = null_mut();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: 40,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let image = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if image.is_null() {
            DeleteDC(dc);
            return false;
        }
        let old = SelectObject(dc, image);
        canvas(dc, dpi);
        let len = (size.cx * size.cy) as usize;
        std::slice::from_raw_parts_mut(bits as *mut u32, len).fill(KEY);
        let fonts = Fonts::new(dpi);
        self.bag.borrow_mut().floating(dc, &fonts);
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, len);
        for pixel in pixels.iter_mut() {
            *pixel = alpha(*pixel);
        }
        #[cfg(test)]
        if std::env::var_os("SES_RENDER_PREFS").is_some() && dpi == 96 {
            let _ = std::fs::write(
                "target/rpg-floating.raw",
                std::slice::from_raw_parts(bits as *const u8, len * 4),
            );
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            hwnd,
            null_mut(),
            null(),
            &size,
            dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        ) != 0;
        SelectObject(dc, old);
        DeleteObject(image);
        DeleteDC(dc);
        ok
    }
}

#[test]
fn inventory_anchors_left_center_on_each_monitor() {
    for (x, y, w, h, dpi) in [
        (0, 0, 1920, 1040, 96),
        (-1920, 200, 1920, 1080, 144),
        (2560, -200, 1366, 728, 192),
        (0, 0, 3840, 2110, 192),
    ] {
        let (p, s, _) = placement(rect(x, y, w, h), dpi);
        assert!(p.x >= x && p.x <= x + 42 && p.x + s.cx <= x + w);
        assert!(p.y >= y && p.y + s.cy <= y + h);
        assert!((2 * (p.y - y) + s.cy - h).abs() <= 1);
    }
    assert_eq!(alpha(KEY), 0);
    assert_eq!(alpha(SURFACE) >> 24, 180);
    assert_eq!(alpha(0xffffff) >> 24, 255);
}
