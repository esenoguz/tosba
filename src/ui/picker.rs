//! In-room source chooser. DWM owns window previews; only explicit confirmation
//! starts a stream. Desktop thumbnails are small, in-memory snapshots.
use super::*;
use crate::screen::{self, Monitor};
use std::time::Instant;
const PAGE: usize = 6;
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Close,
    Windows,
    Displays,
    Prev,
    Next,
    Refresh,
    Tile(usize),
    Settings,
    Cancel,
    Start,
}
use Hit::*;
fn within(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn shrink(r: RECT, n: i32) -> RECT {
    rect(
        r.left + n,
        r.top + n,
        r.right - r.left - n * 2,
        r.bottom - r.top - n * 2,
    )
}
fn fit(r: RECT, w: i32, h: i32) -> RECT {
    let (rw, rh) = (r.right - r.left, r.bottom - r.top);
    let scale = (rw as f64 / w.max(1) as f64).min(rh as f64 / h.max(1) as f64);
    let (a, b) = (
        (w as f64 * scale).round() as i32,
        (h as f64 * scale).round() as i32,
    );
    rect(r.left + (rw - a) / 2, r.top + (rh - b) / 2, a, b)
}
struct Layout {
    card: RECT,
    foot: i32,
    grid: RECT,
}
impl Layout {
    fn new(w: i32, h: i32) -> Self {
        let (cw, ch) = ((w - 48).clamp(450, 716), (h - 32).clamp(422, 558));
        let card = rect((w - cw) / 2, (h - ch) / 2, cw, ch);
        let foot = card.bottom - 76;
        let grid = rect(card.left + 24, card.top + 123, cw - 48, ch - 213);
        Self { card, foot, grid }
    }
    fn tile(&self, i: usize, n: usize) -> RECT {
        let g = self.grid;
        let cols = n.clamp(1, 3) as i32;
        let rows = if n > 3 { 2 } else { 1 };
        let tw = ((g.right - g.left + 12) / cols - 12).min(434);
        let th = ((g.bottom - g.top + 12) / rows - 12).min(tw * 9 / 16 + 48);
        let x = (g.left + g.right - (tw + 12) * cols + 12) / 2;
        let y = (g.top + g.bottom - (th + 12) * rows + 12) / 2;
        rect(
            x + i as i32 % cols * (tw + 12),
            y + i as i32 / cols * (th + 12),
            tw,
            th,
        )
    }
    fn target(&self, hit: Hit) -> RECT {
        let (x, y, r) = (self.card.left, self.card.top, self.card.right);
        match hit {
            Close => rect(r - 54, y + 15, 36, 36),
            Displays => rect(x + 24, y + 70, 134, 36),
            Windows => rect(x + 170, y + 70, 154, 36),
            Refresh => rect(r - 60, y + 70, 36, 36),
            Prev => rect(r - 196, y + 70, 34, 36),
            Next => rect(r - 104, y + 70, 34, 36),
            Settings => rect(x + 24, self.foot + 18, 177, 40),
            Cancel => rect(r - 239, self.foot + 17, 85, 42),
            Start => rect(r - 148, self.foot + 17, 124, 42),
            Tile(_) => unreachable!(),
        }
    }
}
struct Thumb(isize);
impl Drop for Thumb {
    fn drop(&mut self) {
        unsafe {
            DwmUnregisterThumbnail(self.0);
        }
    }
}
impl Thumb {
    unsafe fn register(owner: HWND, window: isize) -> Option<Self> {
        let mut raw = 0;
        if DwmRegisterThumbnail(owner, window as HWND, &mut raw) != 0 {
            return None;
        }
        Some(Self(raw))
    }
    unsafe fn show(&self, r: RECT, dpi: i32) -> bool {
        let mut size = SIZE::default();
        if DwmQueryThumbnailSourceSize(self.0, &mut size) != 0 || size.cx <= 0 || size.cy <= 0 {
            return false;
        }
        let p = fit(r, size.cx, size.cy);
        let dest = RECT {
            left: scaled(p.left, dpi),
            top: scaled(p.top + MODAL_INSET, dpi),
            right: scaled(p.right, dpi),
            bottom: scaled(p.bottom + MODAL_INSET, dpi),
        };
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY,
            rcDestination: dest,
            opacity: 255,
            fVisible: 1,
            ..Default::default()
        };
        DwmUpdateThumbnailProperties(self.0, &props) == 0
    }
}
struct Snapshot {
    image: HBITMAP,
    w: i32,
    h: i32,
}
impl Drop for Snapshot {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.image);
        }
    }
}
impl Snapshot {
    unsafe fn small(m: &Monitor) -> Option<Self> {
        let area = fit(rect(0, 0, 480, 270), m.width, m.height);
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(screen);
        let image = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, image);
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        let done = StretchBlt(dc, 0, 0, w, h, screen, m.x, m.y, m.width, m.height, SRCCOPY);
        SelectObject(dc, old);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        let snap = Self { image, w, h };
        (done != 0).then_some(snap)
    }
    unsafe fn paint(&self, dc: HDC, r: RECT) {
        let out = fit(r, self.w, self.h);
        let src = CreateCompatibleDC(dc);
        let old = SelectObject(src, self.image);
        let state = SaveDC(dc);
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchBlt(
            dc,
            out.left,
            out.top,
            out.right - out.left,
            out.bottom - out.top,
            src,
            0,
            0,
            self.w,
            self.h,
            SRCCOPY,
        );
        RestoreDC(dc, state);
        SelectObject(src, old);
        DeleteDC(src);
    }
}
pub(super) struct Picker {
    windows: Vec<(isize, String)>,
    displays: Vec<Monitor>,
    desktop: bool,
    page: usize,
    selected: Option<usize>,
    hover: Option<Hit>,
    thumbs: Vec<Option<Thumb>>,
    snapshots: Vec<Option<Snapshot>>,
    last: Instant,
    status: String,
}
impl Picker {
    fn count(&self) -> usize {
        if self.desktop {
            self.displays.len()
        } else {
            self.windows.len()
        }
    }
    fn pages(&self) -> usize {
        self.count().div_ceil(PAGE).max(1)
    }
    fn visible(&self) -> usize {
        self.count().saturating_sub(self.page * PAGE).min(PAGE)
    }
    fn change(&mut self, desktop: bool, page: usize) {
        self.desktop = desktop;
        self.page = page.min(self.pages() - 1);
        self.thumbs.clear();
        self.snapshots.clear();
        self.hover = None;
        self.selected = None;
        self.status.clear();
    }
    fn hit(&self, l: &Layout, x: i32, y: i32) -> Option<Hit> {
        if !within(l.card, x, y) {
            return Some(Cancel);
        }
        for hit in [
            Close, Windows, Displays, Refresh, Settings, Cancel, Start, Prev, Next,
        ] {
            if (hit == Prev && self.page == 0)
                || (hit == Next && self.page + 1 >= self.pages())
                || (hit == Start && self.selected.is_none())
            {
                continue;
            }
            if within(l.target(hit), x, y) {
                return Some(hit);
            }
        }
        let n = self.visible();
        (0..n)
            .find(|i| within(l.tile(*i, n), x, y))
            .map(|i| Tile(i + self.page * PAGE))
    }
    unsafe fn previews(&mut self, owner: HWND) {
        let first = self.page * PAGE;
        if self.desktop && self.snapshots.is_empty() {
            self.snapshots = self
                .displays
                .iter()
                .skip(first)
                .take(PAGE)
                .map(|m| Snapshot::small(m))
                .collect();
        } else if !self.desktop && self.thumbs.is_empty() {
            self.thumbs = self
                .windows
                .iter()
                .skip(first)
                .take(PAGE)
                .map(|(id, _)| Thumb::register(owner, *id))
                .collect();
        }
    }
    unsafe fn dim(dc: HDC, w: i32, h: i32) {
        let ink = CreateCompatibleDC(dc);
        let pixel = CreateCompatibleBitmap(dc, 1, 1);
        let old = SelectObject(ink, pixel);
        SetPixel(ink, 0, 0, rgb(0x08090c));
        AlphaBlend(
            dc,
            0,
            0,
            w + 1,
            h + 1,
            ink,
            0,
            0,
            1,
            1,
            BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 184,
                ..Default::default()
            },
        );
        SelectObject(ink, old);
        DeleteObject(pixel);
        DeleteDC(ink);
    }
    pub(super) unsafe fn paint(
        &mut self,
        owner: HWND,
        dc: HDC,
        f: &Fonts,
        w: i32,
        h: i32,
        dpi: i32,
    ) {
        let l = Layout::new(w, h);
        let r = l.card;
        let (x, y) = (r.left, r.top);
        if !owner.is_null() {
            self.previews(owner);
        }
        Self::dim(dc, w, h);
        panel(
            dc,
            rect(x - 2, y + 3, r.right - x + 4, r.bottom - y + 3),
            rgb(0x0f1014),
            16,
        );
        panel(dc, r, rgb(0x494b52), 15);
        panel(dc, shrink(r, 1), BG, 14);
        let center = |font, color, text: &str, area| {
            draw(dc, font, color, text, area, LINE_TEXT | DT_CENTER);
        };
        let hot = |key| self.hover == Some(key);
        let ic = rect(x + 24, y + 18, 38, 38);
        panel(dc, ic, rgb(0x42476e), 12);
        center(f.symbols, rgb(0xc7ccff), "\u{e7f4}", ic);
        draw(
            dc,
            f.heading,
            TEXT,
            "Ekranını paylaş",
            rect(x + 76, y + 12, 370, 27),
            LINE_TEXT,
        );
        let hint = if !self.status.is_empty() {
            &self.status
        } else if self.desktop {
            "Ekranın tamamı ve bildirimler görünür."
        } else {
            "Yalnızca seçtiğin pencere görünür."
        };
        draw(
            dc,
            f.small,
            if self.status.is_empty() { MUTED } else { RED },
            hint,
            rect(x + 76, y + 38, r.right - x - 145, 21),
            LINE_TEXT,
        );
        for (key, symbol) in [
            (Close, "\u{e711}"),
            (Refresh, "\u{e72c}"),
            (Prev, "\u{e76b}"),
            (Next, "\u{e76c}"),
        ] {
            if matches!(key, Prev | Next) && self.pages() < 2 {
                continue;
            }
            let b = l.target(key);
            let disabled =
                (key == Prev && self.page == 0) || (key == Next && self.page + 1 == self.pages());
            if hot(key) {
                panel(dc, b, LINE, 7);
            }
            center(
                f.symbols,
                if disabled {
                    rgb(0x777b84)
                } else if hot(key) {
                    TEXT
                } else {
                    MUTED
                },
                symbol,
                b,
            );
        }
        if self.pages() > 1 {
            center(
                f.small,
                MUTED,
                &format!("{} / {}", self.page + 1, self.pages()),
                rect(r.right - 162, y + 70, 58, 36),
            );
        }
        panel(dc, rect(x + 24, y + 108, r.right - x - 48, 1), LINE, 0);
        for (key, title, num, symbol) in [
            (Displays, "Ekranlar", self.displays.len(), "\u{e7f4}"),
            (Windows, "Pencereler", self.windows.len(), "\u{e8a7}"),
        ] {
            let b = l.target(key);
            let active = (key == Displays) == self.desktop;
            if hot(key) {
                panel(dc, b, FIELD, 6);
            }
            let color = if active || hot(key) { TEXT } else { MUTED };
            center(f.symbols, color, symbol, rect(b.left, b.top, 28, 36));
            draw(
                dc,
                f.strong,
                color,
                title,
                rect(b.left + 32, b.top, b.right - b.left - 60, 36),
                LINE_TEXT,
            );
            let badge = rect(b.right - 26, b.top + 8, 24, 20);
            panel(dc, badge, if active { BRAND } else { LINE }, 9);
            center(f.small, TEXT, &num.to_string(), badge);
            if active {
                panel(
                    dc,
                    rect(b.left, y + 106, b.right - b.left, 3),
                    rgb(0x939bff),
                    1,
                );
            }
        }

        let n = self.visible();
        if n == 0 {
            let mid = (l.grid.top + l.grid.bottom) / 2;
            center(
                f.heading,
                TEXT,
                if self.desktop {
                    "Ekran bulunamadı"
                } else {
                    "Paylaşılabilecek açık pencere yok"
                },
                rect(x, mid - 36, r.right - x, 32),
            );
            center(
                f.body,
                MUTED,
                "Pencereyi açıp sağ üstteki yenile düğmesine bas.",
                rect(x, mid, r.right - x, 30),
            );
        }
        for i in 0..n {
            let idx = self.page * PAGE + i;
            let a = l.tile(i, n);
            let selected = self.selected == Some(idx);
            let hover = hot(Tile(idx));
            let border = if selected {
                rgb(0x919bff)
            } else if hover {
                rgb(0x81858f)
            } else {
                LINE
            };
            panel(dc, a, border, 10);
            panel(
                dc,
                shrink(a, 2),
                if selected {
                    rgb(0x3e4365)
                } else if hover {
                    LINE
                } else {
                    PANEL
                },
                9,
            );
            let pic = rect(
                a.left + 6,
                a.top + 6,
                a.right - a.left - 12,
                a.bottom - a.top - 42,
            );
            panel(dc, pic, rgb(0x17181c), 6);
            let inside = shrink(pic, 3);
            let title = if self.desktop {
                let m = &self.displays[idx];
                if let Some(Some(snapshot)) = self.snapshots.get(i) {
                    snapshot.paint(dc, inside);
                } else {
                    center(f.symbols, MUTED, "\u{e7f4}", inside);
                }
                format!(
                    "{}{}   •   {} × {}",
                    m.name,
                    if m.primary { " (Ana)" } else { "" },
                    m.width,
                    m.height
                )
            } else {
                let preview = self
                    .thumbs
                    .get(i)
                    .and_then(|p| p.as_ref())
                    .is_some_and(|t| t.show(inside, dpi));
                if !preview {
                    let midx = (inside.left + inside.right) / 2;
                    let midy = (inside.top + inside.bottom) / 2;
                    let swatches = [0x39446b, 0x3f365f, 0x2e5060, 0x53405a, 0x344b47];
                    let seed = self.windows[idx]
                        .1
                        .bytes()
                        .fold(0usize, |a, c| a.wrapping_mul(31).wrapping_add(c as usize));
                    let chip = rect(midx - 18, midy - 29, 36, 36);
                    panel(dc, chip, rgb(swatches[seed % swatches.len()]), 11);
                    let icon = if self.windows[idx].0 == 0 {
                        null_mut()
                    } else {
                        GetClassLongPtrW(self.windows[idx].0 as HWND, GCLP_HICON) as HICON
                    };
                    if icon.is_null()
                        || DrawIconEx(
                            dc,
                            midx - 12,
                            midy - 23,
                            icon,
                            24,
                            24,
                            0,
                            null_mut(),
                            DI_NORMAL,
                        ) == 0
                    {
                        let letter = self.windows[idx]
                            .1
                            .chars()
                            .next()
                            .unwrap_or('?')
                            .to_uppercase()
                            .to_string();
                        center(f.heading, TEXT, &letter, chip);
                    }
                    center(
                        f.small,
                        MUTED,
                        "Önizleme yok",
                        rect(inside.left, midy + 10, inside.right - inside.left, 21),
                    );
                }
                self.windows[idx].1.replace(['\t', '\r', '\n'], " ")
            };
            let symbol = if self.desktop { "\u{e7f4}" } else { "\u{e8a7}" };
            center(
                f.symbols,
                if selected { TEXT } else { MUTED },
                symbol,
                rect(a.left + 8, a.bottom - 36, 24, 33),
            );
            draw(
                dc,
                f.strong,
                TEXT,
                &title,
                rect(a.left + 38, a.bottom - 36, a.right - a.left - 74, 33),
                LINE_TEXT,
            );
            if selected {
                let check = rect(a.right - 29, a.bottom - 29, 21, 21);
                panel(dc, check, BRAND, 11);
                center(f.caption, TEXT, "\u{e73e}", check);
            }
        }
        panel(dc, rect(x + 1, l.foot, r.right - x - 2, 60), PANEL, 0);
        panel(dc, rect(x + 1, l.foot + 30, r.right - x - 2, 45), PANEL, 13);
        let cfg = settings::get();
        let sr = l.target(Settings);
        let summary = rect(
            sr.right + 16,
            l.foot + 15,
            l.target(Cancel).left - sr.right - 24,
            46,
        );
        if let Some(i) = self.selected {
            let title = if self.desktop {
                self.displays[i].name.clone()
            } else {
                self.windows[i].1.replace(char::is_control, " ")
            };
            draw(
                dc,
                f.small,
                MUTED,
                "SEÇİLEN KAYNAK",
                rect(summary.left, summary.top, summary.right - summary.left, 20),
                LINE_TEXT,
            );
            draw(
                dc,
                f.strong,
                TEXT,
                &title,
                rect(
                    summary.left,
                    summary.top + 20,
                    summary.right - summary.left,
                    24,
                ),
                LINE_TEXT,
            );
        } else {
            draw(
                dc,
                f.small,
                MUTED,
                "Paylaşmak için bir kaynak seç",
                summary,
                LINE_TEXT,
            );
        }

        panel(dc, sr, if hot(Settings) { LINE } else { FIELD }, 7);
        center(
            f.symbols,
            MUTED,
            "\u{e713}",
            rect(sr.left + 6, sr.top, 31, 40),
        );
        center(
            f.strong,
            TEXT,
            &format!("{}p   •   {} FPS", cfg.resolution, cfg.fps),
            rect(sr.left + 35, sr.top, 133, 40),
        );
        if hot(Cancel) {
            panel(dc, l.target(Cancel), FIELD, 7);
        }
        center(
            f.strong,
            if hot(Cancel) { TEXT } else { MUTED },
            "İptal",
            l.target(Cancel),
        );
        let enabled = self.selected.is_some();
        panel(
            dc,
            l.target(Start),
            if !enabled {
                rgb(0x404569)
            } else if hot(Start) {
                rgb(0x6976ff)
            } else {
                BRAND
            },
            7,
        );
        center(
            f.strong,
            if enabled { TEXT } else { rgb(0xb1b5d6) },
            "Paylaş",
            l.target(Start),
        );
    }
}

impl Picker {
    fn new(windows: Vec<(isize, String)>, displays: Vec<Monitor>) -> Self {
        let desktop = true;
        Self {
            windows,
            displays,
            desktop,
            page: 0,
            selected: None,
            hover: None,
            thumbs: vec![],
            snapshots: vec![],
            last: Instant::now(),
            status: String::new(),
        }
    }
    fn source(&self) -> Option<Action> {
        let idx = self.selected?;
        if self.desktop {
            let m = self.displays.get(idx)?;
            m.check().ok()?;
            Some(Action::ShareMonitor(m.clone()))
        } else {
            let id = self.windows.get(idx)?.0;
            screen::window_is_ready(id).then_some(Action::ShareWindow(id))
        }
    }
    fn step(&mut self, amount: i32) {
        if self.count() == 0 {
            return;
        }
        let i = if let Some(i) = self.selected {
            (i as i32 + amount).clamp(0, self.count() as i32 - 1) as usize
        } else {
            self.page * PAGE
        };
        if self.page != i / PAGE {
            self.change(self.desktop, i / PAGE);
        }
        self.selected = Some(i);
        self.status.clear();
    }
}
impl Ui {
    pub(super) unsafe fn open_picker(&self) {
        let picker = Picker::new(screen::windows(), screen::monitors());
        self.picker.replace(Some(picker));
        SetFocus(self.hwnd);
        self.layout();
    }
    pub(super) unsafe fn dismiss_picker(&self) {
        self.picker.take();
        self.layout();
        if self.state.borrow().me.is_some() {
            SetFocus(self.child(CHAT));
        }
    }
    unsafe fn picker_click(&self, hit: Hit) {
        if matches!(hit, Cancel | Close | Settings) {
            self.dismiss_picker();
            if hit == Settings {
                self.open_preferences();
                if let Some(p) = self.prefs.borrow_mut().as_mut() {
                    p.tab = 2;
                }
                self.layout();
            }
            return;
        }
        let mut guard = self.picker.borrow_mut();
        let Some(p) = guard.as_mut() else { return };
        match hit {
            Refresh => {
                let desktop = p.desktop;
                *p = Picker::new(screen::windows(), screen::monitors());
                p.desktop = desktop;
            }
            Windows | Displays => {
                if p.desktop != (hit == Displays) {
                    p.change(hit == Displays, 0);
                }
            }
            Next | Prev => {
                let page = if hit == Next {
                    (p.page + 1).min(p.pages() - 1)
                } else {
                    p.page.saturating_sub(1)
                };
                if page != p.page {
                    p.change(p.desktop, page);
                }
            }
            Tile(i) => {
                p.selected = Some(i);
                p.status.clear();
            }
            Start if p.selected.is_some() => {
                if let Some(action) = p.source() {
                    drop(guard);
                    self.dismiss_picker();
                    let state = self.state.borrow();
                    let can_share = state.me.is_some()
                        && !state.switching
                        && !state.watching
                        && !state.media().iter().any(|m| m.sharing);
                    drop(state);
                    if can_share && self.bridge.actions.send(action).is_err() {
                        self.status("Bağlantı kesildi.");
                    }
                    return;
                }
                p.selected = None;
                p.status = "Kaynak artık kullanılabilir değil. Listeyi yenile.".into();
            }
            _ => {}
        }
        InvalidateRect(self.hwnd, null(), 0);
    }
    pub(super) unsafe fn picker_tick(&self) {
        let Ok(mut guard) = self.picker.try_borrow_mut() else {
            return;
        };
        let Some(p) = guard.as_mut() else { return };
        if p.last.elapsed().as_secs() < 1 || IsIconic(self.hwnd) != 0 {
            return;
        }
        p.last = Instant::now();
        if p.selected.is_some() && p.source().is_none() {
            p.selected = None;
            p.status = "Seçilen kaynak kapandı veya gizlendi. Listeyi yenile.".into();
        }
        if !p.desktop || !p.status.is_empty() {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    pub(super) unsafe fn picker_event(&self, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        if !matches!(
            msg,
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEWHEEL | WM_DISPLAYCHANGE
        ) {
            return false;
        }
        let Ok(mut guard) = self.picker.try_borrow_mut() else {
            return false;
        };
        let Some(p) = guard.as_mut() else {
            return false;
        };
        if msg == WM_DISPLAYCHANGE {
            drop(guard);
            self.picker_click(Refresh);
            return false;
        }
        if msg == WM_MOUSEWHEEL {
            drop(guard);
            self.picker_click(if (wp >> 16) as i16 > 0 { Prev } else { Next });
            return true;
        }
        let (w, h) = self.size();
        let dpi = self.dpi.get();
        let x = lp as i16 as i32 * 96 / dpi;
        let y = (lp >> 16) as i16 as i32 * 96 / dpi - MODAL_INSET;
        let l = Layout::new(w, h);
        let target = p.hit(&l, x, y);
        if msg == WM_MOUSEMOVE {
            if target.is_some() && within(l.card, x, y) {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            }
            let hover = if within(l.card, x, y) { target } else { None };
            if p.hover != hover {
                p.hover = hover;
                InvalidateRect(self.hwnd, null(), 0);
            }
        } else if msg == WM_LBUTTONDOWN {
            drop(guard);
            if let Some(t) = target {
                self.picker_click(t);
            }
        }
        true
    }
    pub(super) unsafe fn picker_key(&self, m: &MSG) -> bool {
        if m.message != WM_KEYDOWN {
            return false;
        }
        let mut guard = self.picker.borrow_mut();
        let Some(p) = guard.as_mut() else {
            return false;
        };
        let code = m.wParam as u16;
        let action = match code {
            VK_ESCAPE => Cancel,
            VK_RETURN => Start,
            v if v as u32 == crate::settings::get().refresh_key => Refresh,
            VK_TAB => {
                if p.desktop {
                    Windows
                } else {
                    Displays
                }
            }
            VK_NEXT => Next,
            VK_PRIOR => Prev,
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                p.step(match code {
                    VK_LEFT => -1,
                    VK_RIGHT => 1,
                    VK_UP => -3,
                    _ => 3,
                });
                InvalidateRect(self.hwnd, null(), 0);
                return true;
            }
            _ => return true,
        };
        drop(guard);
        if m.lParam & (1 << 30) == 0 {
            self.picker_click(action);
        }
        true
    }
}
#[cfg(test)]
impl Ui {
    pub(super) unsafe fn check_picker(&self) -> Result<()> {
        // Only exercise our own hidden test HWNDs, never the desktop.
        let sample = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("Tosba preview test"),
            WS_POPUP,
            0,
            0,
            320,
            180,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        ensure!(!sample.is_null(), "test preview window");
        let linked = Thumb::register(self.hwnd, sample as isize);
        let ready = linked
            .as_ref()
            .is_some_and(|t| t.show(rect(20, 20, 160, 90), 96));
        drop(linked);
        DestroyWindow(sample);
        eprintln!("DWM test preview available: {ready}");
        let mut p = Picker::new(
            [
                "Oyun",
                "Arkadaşlar",
                "Tarayıcı",
                "Notlar",
                "Müzik",
                "Çizim",
                "Proje",
            ]
            .into_iter()
            .map(|t| (0, t.into()))
            .collect(),
            vec![],
        );
        ensure!(
            p.desktop && p.selected.is_none(),
            "default screen tab without selection"
        );
        p.change(false, 0);
        for (w, h) in [(800, 514), (1160, 708)] {
            let l = Layout::new(w, h);
            ensure!(
                l.target(Displays).right < l.target(Windows).left,
                "screen tab first"
            );
            for i in 0..6 {
                let r = l.tile(i, 6);
                ensure!(
                    r.bottom < l.foot
                        && r.top > l.card.top + 108
                        && r.left >= l.card.left
                        && r.right <= l.card.right,
                    "tile bounds"
                );
                ensure!(
                    p.hit(&l, (r.left + r.right) / 2, (r.top + r.bottom) / 2) == Some(Tile(i)),
                    "tile"
                );
            }
            let dc = CreateCompatibleDC(null_mut());
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: 40,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits = null_mut();
            let img = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            ensure!(!bits.is_null(), "buffer");
            let old = SelectObject(dc, img);
            canvas(dc, 96);
            panel(dc, rect(0, 0, w, h), BG, 0);
            p.selected = Some(1);
            p.paint(null_mut(), dc, &self.fonts.borrow(), w, h, 96);
            GdiFlush();
            std::fs::write(
                format!("target/ses-settings-{w}-picker.raw"),
                std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
            )?;
            SelectObject(dc, old);
            DeleteObject(img);
            DeleteDC(dc);
        }
        p.selected = Some(5);
        p.step(1);
        ensure!(p.page == 1 && p.selected == Some(6), "keyboard paging");
        p.change(true, 0);
        ensure!(p.selected.is_none() && p.source().is_none(), "reset");
        Ok(())
    }
}
