use super::*;
use windows_sys::Win32::UI::Shell::*;

const CALLBACK: u32 = WM_APP + 32;
const OPEN_SES: i32 = 401;
const EXIT_SES: i32 = 402;
const WIDTH: i32 = 194;
const BAG_MENU: i32 = 403;
const RPG_MENU: i32 = 404;
const HEIGHT: i32 = 192;
const ROW: i32 = 37;

// Keep the native dialog message loop, keyboard traversal and accessible
// button names. This template has no resource menu, custom class or title.
#[repr(C, align(4))]
struct MenuTemplate {
    header: DLGTEMPLATE,
    menu: u16,
    class: u16,
    title: u16,
}

struct TrayMenu {
    bounds: RECT,
    dpi: i32,
    fonts: Fonts,
}

fn placement(anchor: POINT, work: RECT, dpi: i32) -> RECT {
    let w = scaled(WIDTH, dpi);
    let h = scaled(HEIGHT, dpi);
    let gap = scaled(6, dpi);
    let x = (anchor.x - w / 2).clamp(work.left, (work.right - w).max(work.left));
    let above = anchor.y - h - gap;
    let y = if above >= work.top {
        above
    } else {
        anchor.y + gap
    };
    rect(x, y.clamp(work.top, (work.bottom - h).max(work.top)), w, h)
}

unsafe fn show_menu(owner: HWND, anchor: POINT) -> isize {
    let monitor = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return -1;
    }
    let (mut x, mut y) = (0, 0);
    let dpi = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) == 0 {
        x as i32
    } else {
        GetDpiForWindow(owner).max(96) as i32
    };
    let menu = TrayMenu {
        bounds: placement(anchor, info.rcWork, dpi),
        dpi,
        fonts: Fonts::new(dpi),
    };
    let template = MenuTemplate {
        header: DLGTEMPLATE {
            style: WS_POPUP | WS_CLIPCHILDREN | (DS_SETFOREGROUND | DS_NOIDLEMSG) as u32,
            dwExtendedStyle: WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cx: 1,
            cy: 1,
            ..Default::default()
        },
        menu: 0,
        class: 0,
        title: 0,
    };
    // DialogBox is synchronous. Both the template and menu remain alive until
    // the HWND and its children have been destroyed.
    DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        &template.header,
        owner,
        Some(menu_proc),
        std::ptr::from_ref(&menu) as LPARAM,
    )
}

unsafe fn finish_menu(hwnd: HWND, choice: isize) {
    // EndDialog can send WM_ACTIVATE synchronously while hiding the popup.
    // Detach first so that deactivation cannot replace a selected command.
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    EndDialog(hwnd, choice);
}

unsafe extern "system" fn menu_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        let menu = &*(lp as *const TrayMenu);
        let s = |n| scaled(n, menu.dpi);
        let bounds = menu.bounds;
        SetWindowTextW(hwnd, w!("Tosba"));
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            bounds.left,
            bounds.top,
            s(WIDTH),
            s(HEIGHT),
            SWP_NOACTIVATE,
        );
        let region = CreateRoundRectRgn(0, 0, s(WIDTH) + 1, s(HEIGHT) + 1, s(20), s(20));
        if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
        }
        for (id, top, label) in [
            (OPEN_SES, 7, w!("Tosba’yı aç")),
            (BAG_MENU, 54, w!("Envanter")),
            (RPG_MENU, 101, w!("RPG")),
            (EXIT_SES, 148, w!("Çıkış")),
        ] {
            let button = CreateWindowExW(
                0,
                w!("BUTTON"),
                label,
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | BS_OWNERDRAW as u32
                    | if id == OPEN_SES { WS_GROUP } else { 0 },
                s(7),
                s(top),
                s(WIDTH - 14),
                s(ROW),
                hwnd,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            if button.is_null() {
                finish_menu(hwnd, -1);
                return 0;
            }
        }
        SetFocus(GetDlgItem(hwnd, OPEN_SES));
        return 0;
    }
    let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayMenu;
    if data.is_null() {
        return 0;
    }
    let menu = &*data;
    match msg {
        WM_ERASEBKGND => {}
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let saved = SaveDC(dc);
            canvas(dc, menu.dpi);
            panel(dc, rect(0, 0, WIDTH + 1, HEIGHT + 1), LINE, 0);
            panel(dc, rect(1, 1, WIDTH - 2, HEIGHT - 2), DEEP, 9);
            for y in [49, 143] {
                panel(dc, rect(13, y, WIDTH - 26, 1), LINE, 0);
            }
            RestoreDC(dc, saved);
            EndPaint(hwnd, &ps);
        }
        WM_DRAWITEM if lp != 0 => {
            let item = &*(lp as *const DRAWITEMSTRUCT);
            let exit = item.CtlID as i32 == EXIT_SES;
            let selected = item.itemState & (ODS_FOCUS | ODS_SELECTED) != 0;
            let dc = item.hDC;
            let saved = SaveDC(dc);
            canvas(dc, menu.dpi);
            panel(dc, rect(0, 0, WIDTH, ROW + 1), DEEP, 0);
            if selected {
                panel(
                    dc,
                    rect(0, 0, WIDTH - 14, ROW),
                    if exit { rgb(0xb82f39) } else { BRAND },
                    6,
                );
            }
            let color = if exit && !selected { RED } else { TEXT };
            let (label, icon) = if exit {
                ("Çıkış", "\u{e7e8}")
            } else {
                (
                    if item.CtlID as i32 == RPG_MENU {
                        if settings::get().rpg || settings::get().crew {
                            "RPG’yi kapat"
                        } else {
                            "RPG’yi aç"
                        }
                    } else if item.CtlID as i32 == BAG_MENU {
                        "Envanter"
                    } else {
                        "Tosba’yı aç"
                    },
                    match item.CtlID as i32 {
                        BAG_MENU => "\u{e7bf}",
                        RPG_MENU => "\u{e7e8}",
                        _ => "\u{e8a7}",
                    },
                )
            };
            draw(
                dc,
                menu.fonts.strong,
                color,
                label,
                rect(12, 0, 123, ROW),
                LINE_TEXT,
            );
            draw(
                dc,
                menu.fonts.symbols,
                color,
                icon,
                rect(WIDTH - 49, 0, 28, ROW),
                LINE_TEXT | DT_CENTER,
            );
            RestoreDC(dc, saved);
        }
        WM_SETCURSOR
            if matches!(
                GetDlgCtrlID(wp as HWND),
                OPEN_SES | BAG_MENU | RPG_MENU | EXIT_SES
            ) =>
        {
            let button = wp as HWND;
            if GetFocus() != button {
                SetFocus(button);
            }
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
        }
        WM_COMMAND if (wp >> 16) as u32 == BN_CLICKED => {
            let mut id = (wp & 0xffff) as i32;
            if id == IDOK {
                id = GetDlgCtrlID(GetFocus());
            }
            if matches!(id, OPEN_SES | BAG_MENU | RPG_MENU | EXIT_SES | IDCANCEL) {
                finish_menu(hwnd, id as isize);
            }
        }
        WM_ACTIVATE if wp as u16 as u32 == WA_INACTIVE => {
            finish_menu(hwnd, 0);
        }
        WM_CANCELMODE | WM_CLOSE => {
            finish_menu(hwnd, 0);
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return 0;
        }
        _ => return 0,
    }
    1
}

impl Ui {
    unsafe fn tray_icon(&self, command: u32) -> bool {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: CALLBACK,
            hIcon: LoadIconW(GetModuleHandleW(null()), 1 as _),
            ..Default::default()
        };
        let tip = wide("Tosba • Açmak için tıkla");
        data.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(command, &data) != 0
    }
    pub(super) unsafe fn ensure_tray(&self) -> bool {
        if !self.in_tray.get() {
            self.in_tray.set(self.tray_icon(NIM_ADD));
        }
        self.in_tray.get()
    }
    pub(super) unsafe fn restore(&self) {
        if IsIconic(self.hwnd) != 0 {
            ShowWindow(self.hwnd, SW_RESTORE);
        } else if IsWindowVisible(self.hwnd) == 0 {
            ShowWindow(self.hwnd, SW_SHOW);
        }
        SetForegroundWindow(self.hwnd);
    }
    pub(super) unsafe fn tray_event(&self, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        match msg {
            instance::ACTIVATE => {
                self.restore();
                return true;
            }
            WM_SIZE if wp == SIZE_MINIMIZED as usize && settings::get().tray => {
                if self.ensure_tray() {
                    if let Some(p) = self.prefs.borrow_mut().as_mut() {
                        p.test = None;
                    }
                    ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            WM_DESTROY if self.in_tray.get() => {
                self.tray_icon(NIM_DELETE);
            }
            CALLBACK => {
                match lp as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => self.restore(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        let mut pos = POINT::default();
                        GetCursorPos(&mut pos);
                        if lp as u32 == WM_CONTEXTMENU {
                            let icon = NOTIFYICONIDENTIFIER {
                                cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                                hWnd: self.hwnd,
                                uID: 1,
                                ..Default::default()
                            };
                            let mut r = RECT::default();
                            if Shell_NotifyIconGetRect(&icon, &mut r) == 0 {
                                pos = POINT {
                                    x: (r.left + r.right) / 2,
                                    y: (r.top + r.bottom) / 2,
                                };
                            }
                        }
                        match show_menu(self.hwnd, pos) as i32 {
                            OPEN_SES | -1 => self.restore(),
                            BAG_MENU => self.open_inventory(self.hwnd),
                            RPG_MENU => {
                                let mut cfg = (*settings::get()).clone();
                                if cfg.rpg || cfg.crew {
                                    cfg.rpg_resume = Some((cfg.rpg, cfg.crew));
                                    cfg.rpg = false;
                                    cfg.crew = false;
                                } else {
                                    (cfg.rpg, cfg.crew) =
                                        cfg.rpg_resume.take().unwrap_or((true, true));
                                }
                                let enabled = cfg.rpg;
                                let off = !cfg.crew && !enabled;
                                if settings::save(cfg, &self.session_password.borrow()).is_ok() {
                                    let _ = self
                                        .bridge
                                        .actions
                                        .send(Action::Game(crate::game::Cmd::Desktop(enabled)));
                                    if off {
                                        if self.adventure.borrow().open {
                                            self.close_adventure();
                                        }
                                        self.close_inventory();
                                        self.crew.borrow_mut().reset();
                                    }
                                    InvalidateRect(self.hwnd, null(), 0);
                                }
                            }
                            EXIT_SES => {
                                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                            }
                            IDCANCEL => {
                                self.tray_icon(NIM_SETFOCUS);
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                return true;
            }
            _ if msg == self.taskbar_created && msg != 0 => {
                self.in_tray.set(false);
                if !self.ensure_tray() && IsWindowVisible(self.hwnd) == 0 {
                    self.restore();
                }
            }
            _ => {}
        }
        false
    }
}

#[test]
fn tray_menu_stays_in_monitor_work_area() {
    let work = rect(-1920, -80, 1920, 1040);
    for dpi in [96, 120, 144, 192] {
        let low = placement(POINT { x: -4, y: 990 }, work, dpi);
        assert_eq!((low.right, low.bottom), (work.right, work.bottom));
        let high = placement(POINT { x: -1919, y: -110 }, work, dpi);
        assert_eq!((high.left, high.top), (work.left, work.top));
        assert_eq!(high.right - high.left, scaled(WIDTH, dpi));
        assert_eq!(high.bottom - high.top, scaled(HEIGHT, dpi));
    }
}
