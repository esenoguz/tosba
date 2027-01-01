use super::*;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Dialog {
    Create,
    Join,
    Invite,
}
use Dialog::*;
fn card(w: i32, h: i32) -> RECT {
    rect((w - 440) / 2, (h - 356) / 2, 440, 356)
}
fn inside(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn step(h: i32) -> i32 {
    ((h - 16) / 9).clamp(48, 58)
}
fn rail_target(s: &State, h: i32, x: i32, y: i32) -> i64 {
    if x >= RAIL && x < SIDE && y < HEADER && s.active > 1 {
        return -2;
    }
    if x < 5 || x >= RAIL - 4 || y < 8 {
        return -1;
    }
    let idx = ((y - 8) / step(h)) as usize;
    if idx == s.spaces.len() && idx < 8 {
        0
    } else {
        s.spaces.get(idx).map_or(-1, |g| g.id)
    }
}
unsafe fn copy_code(hwnd: HWND, value: &str) -> bool {
    let data = wide(value);
    if value.is_empty() || OpenClipboard(hwnd) == 0 {
        return false;
    }
    let buf = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
    let mut ok = false;
    if !buf.is_null() {
        let dst = GlobalLock(buf);
        if !dst.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst.cast(), data.len());
            GlobalUnlock(buf);
            ok = EmptyClipboard() != 0 && !SetClipboardData(13, buf).is_null();
        }
        if !ok {
            GlobalFree(buf);
        }
    }
    CloseClipboard();
    ok
}
impl Ui {
    #[cfg(test)]
    pub(super) unsafe fn check_spaces(&self) -> Result<()> {
        let mut state = self.state.borrow_mut();
        state.me = Some("Tosba".into());
        state.active = 1;
        state.spaces = vec![crate::wire::Space {
            id: 1,
            name: "Tosba".into(),
            invite: String::new(),
        }];
        drop(state);
        self.layout();
        let (_, h) = self.size();
        ensure!(
            rail_target(&self.state.borrow(), h, 32, 20 + step(h)) == 0,
            "add button"
        );
        self.set_dialog(Some(Create));
        self.confirm_space();
        ensure!(
            !self.state.borrow().switching && !self.state.borrow().status.is_empty(),
            "invalid name"
        );
        self.set_dialog(Some(Join));
        SetWindowTextW(self.child(SPACE_INPUT), w!("invalid"));
        self.confirm_space();
        ensure!(
            !self.state.borrow().switching && !self.state.borrow().status.is_empty(),
            "invalid invite"
        );
        self.set_dialog(None);
        ensure!(self.space_dialog.get().is_none(), "cancel");
        Ok(())
    }
    pub(super) unsafe fn rail(&self, dc: HDC, f: &Fonts, s: &State, h: i32) {
        let hot = self.rail_hover.get();
        let st = step(h);
        let sz = st - 10;
        let left = (RAIL - sz) / 2;
        let active = s.spaces.iter().find(|g| g.id == s.active);
        let mut label = active
            .filter(|g| g.id != 1)
            .map_or("Tosba", |g| g.name.as_str());
        for (i, g) in s.spaces.iter().enumerate() {
            let top = 13 + i as i32 * st;
            let chosen = g.id == s.active;
            if chosen || g.id == hot {
                let length = if chosen { sz - 8 } else { 18 };
                panel(dc, rect(0, top + (sz - length) / 2, 4, length), TEXT, 2);
            }
            if g.id == hot {
                label = if g.id == 1 { "Tosba" } else { &g.name };
            }
            if g.id == 1 {
                DrawIconEx(
                    dc,
                    left,
                    top,
                    LoadIconW(GetModuleHandleW(null()), 1 as _),
                    sz,
                    sz,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            } else {
                let r = rect(left, top, sz, sz);
                if chosen || hot == g.id {
                    panel(dc, r, BRAND, 14);
                } else {
                    panel(dc, r, BG, sz / 2);
                }
                let letters: String = g
                    .name
                    .split_whitespace()
                    .filter_map(|v| v.chars().next())
                    .take(2)
                    .collect();
                draw(
                    dc,
                    f.strong,
                    TEXT,
                    &letters.to_uppercase(),
                    r,
                    LINE_TEXT | DT_CENTER,
                );
            }
        }
        if s.spaces.len() < 8 {
            let r = rect(left, 13 + s.spaces.len() as i32 * st, sz, sz);
            panel(
                dc,
                r,
                if hot == 0 { rgb(0x248b56) } else { BG },
                if hot == 0 { 13 } else { sz / 2 },
            );
            draw(
                dc,
                f.heading,
                if hot == 0 { TEXT } else { MINT },
                "+",
                r,
                LINE_TEXT | DT_CENTER,
            );
            if hot == 0 {
                label = "Sunucu ekle";
            }
        }
        if hot == -2 {
            label = "Davet kodunu göster";
        }
        draw(
            dc,
            f.strong,
            TEXT,
            label,
            rect(RAIL + 16, 0, SIDE - RAIL - 62, HEADER),
            LINE_TEXT,
        );
        if s.active > 1 {
            draw(
                dc,
                f.symbols,
                MUTED,
                "\u{e8fa}",
                rect(SIDE - 43, 0, 34, HEADER),
                LINE_TEXT | DT_CENTER,
            );
        }
    }
    pub(super) unsafe fn position_dialog(&self, w: i32, h: i32, dpi: i32) {
        let r = card(w, h);
        let edit = self.child(SPACE_INPUT);
        MoveWindow(
            edit,
            scaled(r.left + 44, dpi),
            scaled(TITLE + r.top + 162, dpi),
            scaled(352, dpi),
            scaled(23, dpi),
            1,
        );
        ShowWindow(
            edit,
            if matches!(self.space_dialog.get(), Some(Create | Join)) {
                SW_SHOWNA
            } else {
                SW_HIDE
            },
        );
    }
    pub(super) unsafe fn set_dialog(&self, next: Option<Dialog>) {
        if self.state.borrow().switching {
            return;
        }
        self.space_dialog.set(next);
        self.rail_hover.set(-1);
        self.status("");
        let edit = self.child(SPACE_INPUT);
        SetWindowTextW(edit, w!(""));
        self.layout();
        SetFocus(if next == Some(Invite) {
            self.hwnd
        } else if next.is_some() {
            edit
        } else {
            self.child(CHAT)
        });
    }
    pub(super) unsafe fn paint_dialog(
        &self,
        dc: HDC,
        f: &Fonts,
        s: &State,
        w: i32,
        h: i32,
        d: Dialog,
    ) {
        panel(dc, rect(0, 0, w + 1, h + 1), DEEP, 0);
        let r = card(w, h);
        let (x, y) = (r.left, r.top);
        panel(dc, r, BG, 14);
        let centered = |font, color, text: &str, top, height| {
            draw(
                dc,
                font,
                color,
                text,
                rect(x + 28, y + top, 384, height),
                LINE_TEXT | DT_CENTER,
            );
        };
        centered(
            f.heading,
            TEXT,
            if d == Invite {
                "Arkadaşlarını davet et"
            } else {
                "Sunucu ekle"
            },
            19,
            38,
        );
        draw(
            dc,
            f.symbols,
            MUTED,
            "\u{e8bb}",
            rect(x + 392, y + 10, 38, 38),
            LINE_TEXT | DT_CENTER,
        );
        if d == Invite {
            if let Some(g) = s.spaces.iter().find(|g| g.id == s.active) {
                centered(f.body, MUTED, &g.name, 68, 28);
                centered(f.small, MUTED, "SUNUCU DAVET KODU", 120, 22);
                panel(dc, rect(x + 32, y + 150, 376, 46), DEEP, 6);
                centered(f.heading, TEXT, &g.invite, 150, 46);
                centered(
                    f.small,
                    MUTED,
                    "Bu kodu bilen herkes sunucuya katılabilir.",
                    206,
                    25,
                );
            }
        } else {
            for (i, (kind, name)) in [(Create, "Yeni sunucu oluştur"), (Join, "Sunucuya katıl")]
                .iter()
                .enumerate()
            {
                let tab = rect(x + 32 + i as i32 * 190, y + 70, 186, 38);
                panel(dc, tab, if d == *kind { LINE } else { PANEL }, 6);
                draw(
                    dc,
                    f.strong,
                    if d == *kind { TEXT } else { MUTED },
                    name,
                    tab,
                    LINE_TEXT | DT_CENTER,
                );
            }
            draw(
                dc,
                f.small,
                MUTED,
                if d == Create {
                    "SUNUCU ADI"
                } else {
                    "SUNUCU DAVET KODU"
                },
                rect(x + 32, y + 120, 376, 24),
                LINE_TEXT,
            );
            input_frame(
                dc,
                rect(x + 32, y + 150, 376, 46),
                GetFocus() == self.child(SPACE_INPUT),
            );
            centered(
                f.small,
                MUTED,
                if d == Create {
                    "Sunucu adına tıklayarak davet kodunu paylaşabilirsin."
                } else {
                    "Arkadaşının gönderdiği 24 karakterlik kodu gir."
                },
                205,
                24,
            );
        }
        panel(dc, rect(x + 32, y + 247, 376, 42), BRAND, 6);
        centered(
            f.strong,
            TEXT,
            if s.switching {
                "Bağlanıyor…"
            } else {
                match d {
                    Create => "Oluştur",
                    Join => "Katıl",
                    Invite => "Kodu kopyala",
                }
            },
            247,
            42,
        );
        draw(
            dc,
            f.small,
            if d == Invite { MINT } else { RED },
            &s.status,
            rect(x + 25, y + 298, 390, 49),
            WRAP | DT_CENTER,
        );
    }
    pub(super) unsafe fn confirm_space(&self) {
        if self.state.borrow().switching {
            return;
        }
        let value = text_of(self.child(SPACE_INPUT)).trim().to_owned();
        let action = match self.space_dialog.get() {
            Some(Create) => {
                if value.is_empty()
                    || value.chars().count() > 32
                    || value.chars().any(char::is_control)
                {
                    self.status("Sunucu adı 1–32 karakter olmalı.");
                    return;
                }
                Action::CreateSpace(value)
            }
            Some(Join) => {
                if value.len() != 24 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                    self.status("24 karakterlik davet kodunu kontrol et.");
                    return;
                }
                if let Some(id) = {
                    let s = self.state.borrow();
                    s.spaces
                        .iter()
                        .find(|g| g.invite.eq_ignore_ascii_case(&value))
                        .map(|g| g.id)
                } {
                    if id == self.state.borrow().active {
                        self.status("Zaten bu sunucudasın.");
                        return;
                    }
                }
                Action::JoinSpace(value.to_ascii_lowercase())
            }
            Some(Invite) => {
                let code = {
                    let s = self.state.borrow();
                    s.spaces
                        .iter()
                        .find(|g| g.id == s.active)
                        .map(|g| g.invite.clone())
                        .unwrap_or_default()
                };
                self.status(if copy_code(self.hwnd, &code) {
                    "Davet kodu kopyalandı."
                } else {
                    "Kopyalanamadı. Tekrar dene."
                });
                return;
            }
            None => return,
        };
        self.switch_space(action);
    }
    unsafe fn switch_space(&self, action: Action) {
        if self.bridge.actions.send(action).is_err() {
            self.status("Bağlantı kesildi.");
            return;
        }
        self.state.borrow_mut().switching = true;
        self.status("");
        EnableWindow(self.child(CHAT), 0);
        EnableWindow(self.child(SPACE_INPUT), 0);
    }
    pub(super) unsafe fn space_event(&self, msg: u32, lp: LPARAM) -> bool {
        if !matches!(msg, WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONDBLCLK) {
            return false;
        }
        if self.prefs.borrow().is_some() || self.state.borrow().me.is_none() {
            return false;
        }
        let dpi = self.dpi.get();
        let x = lp as i16 as i32 * 96 / dpi;
        let y = (lp >> 16) as i16 as i32 * 96 / dpi - TITLE;
        let (w, h) = self.size();
        if let Some(d) = self.space_dialog.get() {
            let r = card(w, h);
            let (u, v) = (x - r.left, y - r.top);
            let close = !inside(r, x, y) || inside(rect(392, 10, 38, 38), u, v);
            let confirm = inside(rect(32, 247, 376, 42), u, v);
            let tabs = d != Invite && inside(rect(32, 70, 376, 38), u, v);
            if close || confirm || tabs {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            }
            if msg == WM_LBUTTONDOWN {
                if close {
                    self.set_dialog(None);
                } else if confirm {
                    self.confirm_space();
                } else if tabs {
                    self.set_dialog(Some(if u < 220 { Create } else { Join }));
                }
            }
            return true;
        }
        let key = rail_target(&self.state.borrow(), h, x, y);
        if self.rail_hover.replace(key) != key {
            InvalidateRect(self.hwnd, null(), 0);
        }
        if key == -1 || self.state.borrow().switching {
            return false;
        }
        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
        if msg == WM_LBUTTONDOWN {
            let current = self.state.borrow().active;
            match key {
                -2 => self.set_dialog(Some(Invite)),
                0 => self.set_dialog(Some(Create)),
                id if id != current => self.switch_space(Action::SwitchSpace(id)),
                id if id > 1 => self.set_dialog(Some(Invite)),
                _ => {}
            }
        }
        true
    }
}
