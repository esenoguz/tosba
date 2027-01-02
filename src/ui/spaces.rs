use super::*;
#[path = "admin.rs"]
mod admin;
use crate::wire::Role;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Dialog {
    Create,
    AddMember,
    Text,
    Voice,
    Admin(admin::Panel),
}
use Dialog::*;

// Load the embedded icon at the rail's physical pixel size instead of
// magnifying the system's small default icon. Reuse it until a DPI/size change.
struct HomeIcon(i32, HICON);
impl Drop for HomeIcon {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.1);
        }
    }
}
thread_local! {static HOME_ICON:RefCell<Option<HomeIcon>>=const{RefCell::new(None)};}
unsafe fn home_icon(dc: HDC, r: RECT) {
    let size = r.right - r.left;
    let mut p = [
        POINT {
            x: r.left,
            y: r.top,
        },
        POINT {
            x: r.right,
            y: r.bottom,
        },
    ];
    LPtoDP(dc, p.as_mut_ptr(), 2);
    let pixels = (p[1].x - p[0].x).max(1);
    HOME_ICON.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|icon| icon.0 != pixels) {
            let icon = LoadImageW(
                GetModuleHandleW(null()),
                1 as _,
                IMAGE_ICON,
                pixels,
                pixels,
                0,
            ) as HICON;
            if !icon.is_null() {
                *slot = Some(HomeIcon(pixels, icon));
            }
        }
        let icon = slot
            .as_ref()
            .map_or_else(|| LoadIconW(GetModuleHandleW(null()), 1 as _), |i| i.1);
        DrawIconEx(
            dc,
            r.left,
            r.top,
            icon,
            size,
            size,
            0,
            null_mut(),
            DI_NORMAL,
        );
    });
}
const INBOX: i64 = -3;
const ADVENTURE: i64 = -4;
const SETTINGS: i64 = -2;
const NONE: i64 = -1;
const NEW: i64 = 0;
const MAX_SPACES: usize = 8;
fn card(w: i32, h: i32) -> RECT {
    rect((w - 440) / 2, (h - 356) / 2, 440, 356)
}
fn inside(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn server_gear(s: &State) -> RECT {
    rect(s.side() - 47, (HEADER - 36) / 2, 38, 36)
}
fn manages(s: &State) -> bool {
    matches!(s.role, Role::Owner | Role::Admin)
}
fn allowed(s: &State, dialog: Dialog) -> bool {
    match dialog {
        Create => true,
        Admin(_) => !s.dm && s.active > 0,
        AddMember => !s.dm && s.active > 1 && manages(s),
        Text | Voice => !s.dm && s.active > 0 && manages(s),
    }
}
fn step(h: i32) -> i32 {
    // Inbox, spaces (or create), adventure.
    ((h - 24) / 10).clamp(44, 58)
}
fn icon_bounds(h: i32, index: usize) -> RECT {
    let row = step(h);
    let size = row - 10;
    let top = 10 + index as i32 * row + if index == 0 { 0 } else { 10 };
    rect((RAIL - size) / 2, top, size, size)
}
fn adventure_bounds(s: &State, h: i32) -> RECT {
    icon_bounds(h, 1 + (s.spaces.len() + 1).min(MAX_SPACES))
}
fn rail_target(s: &State, h: i32, x: i32, y: i32) -> i64 {
    if x >= RAIL {
        return if inside(server_gear(s), x, y) && !s.dm && s.active > 0 {
            SETTINGS
        } else {
            NONE
        };
    }
    if inside(icon_bounds(h, 0), x, y) {
        return INBOX;
    }
    if inside(adventure_bounds(s, h), x, y) {
        return ADVENTURE;
    }
    for (i, g) in s.spaces.iter().enumerate() {
        if inside(icon_bounds(h, i + 1), x, y) {
            return g.id;
        }
    }
    if s.spaces.len() < MAX_SPACES && inside(icon_bounds(h, s.spaces.len() + 1), x, y) {
        return NEW;
    }
    NONE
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
        }];
        let h = 514;
        let target = |s: &State, i| rail_target(s, h, RAIL / 2, icon_bounds(h, i).top + 12);
        ensure!(
            target(&state, 0) == INBOX && target(&state, 1) == 1 && target(&state, 2) == NEW,
            "rail targets"
        );
        ensure!(
            rail_target(&state, h, SIDE - 23, 15) == SETTINGS,
            "public space"
        );
        state.spaces.push(crate::wire::Space {
            id: 2,
            name: "Takım".into(),
        });
        state.active = 2;
        ensure!(
            rail_target(&state, h, SIDE - 23, 15) == SETTINGS,
            "private space"
        );
        ensure!(
            rail_target(&state, h, RAIL + 25, HEADER + 1) == NONE,
            "channel sidebar"
        );
        ensure!(icon_bounds(h, MAX_SPACES + 1).bottom <= h, "rail height");
        ensure!(target(&state, 4) == ADVENTURE, "adventure entry");
        state.dm = true;
        ensure!(
            rail_target(&state, h, SIDE - 23, 15) == NONE,
            "inbox header"
        );
        state.dm = false;
        state.role = Role::Member;
        ensure!(
            !allowed(&state, Text) && !allowed(&state, Voice) && !allowed(&state, AddMember),
            "member permissions"
        );
        state.role = Role::Owner;
        drop(state);
        self.layout();
        for (dialog, value) in [
            (Create, ""),
            (AddMember, "boş luk"),
            (Text, "   "),
            (Voice, "123456789012345678901234567890123"),
        ] {
            self.set_dialog(Some(dialog));
            SetWindowTextW(self.child(SPACE_INPUT), wide(value).as_ptr());
            self.confirm_space();
            let s = self.state.borrow();
            ensure!(
                !s.switching && !s.status.is_empty() && self.space_dialog.get() == Some(dialog),
                "invalid space or channel name"
            );
        }
        self.set_dialog(None);
        ensure!(self.space_dialog.get().is_none(), "cancel");
        self.check_adventure()?;
        self.check_admin()?;
        Ok(())
    }

    pub(super) unsafe fn rail(&self, dc: HDC, f: &Fonts, s: &State, h: i32) {
        let hot = self.rail_hover.get();
        let indicator = |r: RECT, active: bool, hovered: bool| {
            if active || hovered {
                let length = if active { r.bottom - r.top - 8 } else { 18 };
                panel(
                    dc,
                    rect(0, (r.top + r.bottom - length) / 2, 4, length),
                    TEXT,
                    2,
                );
            }
        };
        let home = icon_bounds(h, 0);
        let size = home.right - home.left;
        indicator(home, s.dm, hot == INBOX);
        home_icon(dc, home);
        if !s.unread.is_empty() {
            let count = s.unread.len();
            let badge = if count > 99 {
                "99+".to_owned()
            } else {
                count.to_string()
            };
            let width = if count > 99 {
                30
            } else if count >= 10 {
                24
            } else {
                19
            };
            let left = home.right + 3 - width;
            let top = home.bottom - 16;
            panel(dc, rect(left - 3, top - 3, width + 6, 25), DEEP, 13);
            let r = rect(left, top, width, 19);
            panel(dc, r, rgb(0xda373c), 10);
            draw(dc, f.small, TEXT, &badge, r, LINE_TEXT | DT_CENTER);
        }
        panel(dc, rect(RAIL / 2 - 15, home.bottom + 9, 30, 2), LINE, 1);
        for (i, g) in s.spaces.iter().enumerate() {
            let r = icon_bounds(h, i + 1);
            let active = !s.dm && g.id == s.active;
            let hover = hot == g.id;
            indicator(r, active, hover);
            if active || hover {
                panel(dc, r, FIELD, 14);
            } else {
                panel(dc, r, BG, size / 2);
            }
            let letters: String = g
                .name
                .split_whitespace()
                .filter_map(|word| word.chars().next())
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
        if s.spaces.len() < MAX_SPACES {
            let r = icon_bounds(h, s.spaces.len() + 1);
            panel(
                dc,
                r,
                if hot == NEW { rgb(0x248b56) } else { BG },
                if hot == NEW { 13 } else { size / 2 },
            );
            draw(
                dc,
                f.heading,
                if hot == NEW { TEXT } else { MINT },
                "+",
                r,
                LINE_TEXT | DT_CENTER,
            );
        }
        let r = adventure_bounds(s, h);
        indicator(r, false, hot == ADVENTURE);
        let gold = rgb(0xffce79);
        panel(
            dc,
            r,
            if hot == ADVENTURE {
                gold
            } else {
                rgb(0x433731)
            },
            13,
        );
        draw(
            dc,
            f.small,
            if hot == ADVENTURE { DEEP } else { gold },
            "RPG",
            r,
            LINE_TEXT | DT_CENTER,
        );
        let active = s.spaces.iter().find(|g| g.id == s.active);
        let label = match hot {
            ADVENTURE => "Macera",
            INBOX => "Özel mesajlar",
            NEW => "Sunucu oluştur",
            SETTINGS => "Sunucu ayarları",
            id if id > 0 => s
                .spaces
                .iter()
                .find(|g| g.id == id)
                .map_or("Tosba", |g| g.name.as_str()),
            _ if s.dm => "Özel mesajlar",
            _ => active.map_or("Tosba", |g| g.name.as_str()),
        };
        let gear = !s.dm && s.active > 0;
        draw(
            dc,
            f.strong,
            TEXT,
            label,
            rect(
                RAIL + 16,
                0,
                s.side() - RAIL - if gear { 69 } else { 32 },
                HEADER,
            ),
            LINE_TEXT,
        );
        if gear {
            let r = server_gear(s);
            if hot == SETTINGS {
                panel(dc, r, BRAND, 8);
            }
            draw(dc, f.symbols, TEXT, "\u{e713}", r, LINE_TEXT | DT_CENTER);
        }
    }
    pub(super) unsafe fn position_dialog(&self, w: i32, h: i32, dpi: i32) {
        if let Some(Admin(p)) = self.space_dialog.get() {
            self.position_admin(p, w, h, dpi);
            return;
        }
        let r = card(w, h);
        let edit = self.child(SPACE_INPUT);
        MoveWindow(
            edit,
            scaled(r.left + 44, dpi),
            scaled(MODAL_INSET + r.top + 162, dpi),
            scaled(352, dpi),
            scaled(23, dpi),
            1,
        );
        ShowWindow(
            edit,
            if self.space_dialog.get().is_some() {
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
        if next.is_some_and(|d| !allowed(&self.state.borrow(), d)) {
            self.status("Bu işlem için yetkin yok.");
            return;
        }
        self.space_dialog.set(next);
        self.rail_hover.set(NONE);
        self.status("");
        let edit = self.child(SPACE_INPUT);
        if let Some(Admin(p)) = next {
            self.open_admin(p);
            return;
        }
        SetWindowTextW(edit, w!(""));
        self.layout();
        SetFocus(if next.is_some() {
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
        let (symbol, title, description, field, button) = match d {
            Admin(p) => return p.paint(dc, f, s, w, h),
            Create => (
                "\u{e710}",
                "Sunucu oluştur",
                "Arkadaşlarınla sohbet edeceğin sunucuya bir ad ver.",
                "SUNUCU ADI",
                "Sunucu oluştur",
            ),
            AddMember => (
                "\u{e8fa}",
                "Üye ekle",
                "Arkadaşının Tosba kullanıcı adını yaz.",
                "KULLANICI ADI",
                "Üye ekle",
            ),
            Text => (
                "\u{e8bd}",
                "Metin kanalı oluştur",
                "Mesajlaşacağınız kanala bir ad ver.",
                "METİN KANALI ADI",
                "Kanal oluştur",
            ),
            Voice => (
                "\u{e7f6}",
                "Ses kanalı oluştur",
                "Sesli sohbet edeceğiniz kanala bir ad ver.",
                "SES KANALI ADI",
                "Kanal oluştur",
            ),
        };
        let icon = rect(x + 32, y + 29, 38, 38);
        panel(dc, icon, BRAND, 12);
        draw(dc, f.symbols, TEXT, symbol, icon, LINE_TEXT | DT_CENTER);
        draw(
            dc,
            f.heading,
            TEXT,
            title,
            rect(x + 82, y + 29, 300, 38),
            LINE_TEXT,
        );
        draw(
            dc,
            f.symbols,
            MUTED,
            "\u{e8bb}",
            rect(x + 392, y + 10, 38, 38),
            LINE_TEXT | DT_CENTER,
        );
        draw(
            dc,
            f.strong,
            MUTED,
            description,
            rect(x + 32, y + 79, 376, 40),
            WRAP,
        );
        draw(
            dc,
            f.small,
            TEXT,
            field,
            rect(x + 32, y + 120, 376, 24),
            LINE_TEXT,
        );
        input_frame(
            dc,
            rect(x + 32, y + 150, 376, 46),
            GetFocus() == self.child(SPACE_INPUT),
        );
        let hint = match d {
            Create => "Sunucuyu oluşturduktan sonra adına tıklayarak üye ekleyebilirsin.",
            AddMember => "1–20 karakter kullan. Kullanıcı adında boşluk olamaz.",
            _ => "Kanal adı 1–32 karakter olmalı.",
        };
        draw(
            dc,
            f.small,
            MUTED,
            hint,
            rect(x + 32, y + 204, 376, 39),
            WRAP,
        );
        let submit = rect(x + 32, y + 247, 376, 42);
        panel(dc, submit, if s.switching { FIELD } else { BRAND }, 6);
        draw(
            dc,
            f.strong,
            TEXT,
            if s.switching {
                "Bağlanıyor…"
            } else {
                button
            },
            submit,
            LINE_TEXT | DT_CENTER,
        );
        draw(
            dc,
            f.small,
            RED,
            &s.status,
            rect(x + 25, y + 298, 390, 49),
            WRAP | DT_CENTER,
        );
    }

    pub(super) unsafe fn confirm_space(&self) {
        if self.state.borrow().switching {
            return;
        }
        let Some(dialog) = self.space_dialog.get() else {
            return;
        };
        if !allowed(&self.state.borrow(), dialog) {
            self.status("Bu işlem için yetkin yok.");
            return;
        }
        if let Admin(p) = dialog {
            self.confirm_admin(p);
            return;
        }
        let value = text_of(self.child(SPACE_INPUT)).trim().to_owned();
        if dialog == AddMember {
            if self.state.borrow().active <= 1 || self.state.borrow().dm {
                self.status("Yalnızca özel sunuculara üye ekleyebilirsin.");
                return;
            }
            if value.is_empty()
                || value.chars().count() > 20
                || !value
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            {
                self.status("1–20 harf, rakam, _ veya - kullan.");
                return;
            }
        } else if value.is_empty()
            || value.chars().count() > 32
            || value.chars().any(char::is_control)
        {
            self.status(if dialog == Create {
                "Sunucu adı 1–32 karakter olmalı."
            } else {
                "Kanal adı 1–32 karakter olmalı."
            });
            return;
        }
        let action = match dialog {
            Create => {
                self.switch_space(Action::CreateSpace(value));
                return;
            }
            AddMember => Action::AddMember(value),
            Admin(_) => unreachable!(),
            Text | Voice => Action::CreateChannel {
                name: value,
                voice: dialog == Voice,
            },
        };
        if self.bridge.actions.send(action).is_err() {
            self.status("Bağlantı kesildi.");
        } else {
            self.set_dialog(None);
        }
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
    pub(super) unsafe fn space_event(&self, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        if !matches!(
            msg,
            WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONDBLCLK | WM_MOUSEWHEEL
        ) || self.prefs.borrow().is_some()
            || self.state.borrow().me.is_none()
        {
            return false;
        }
        let dpi = self.dpi.get();
        let x = lp as i16 as i32 * 96 / dpi;
        let y = (lp >> 16) as i16 as i32 * 96 / dpi - self.chrome.get().inset();
        let (w, h) = self.size();
        if let Some(Admin(p)) = self.space_dialog.get() {
            self.admin_event(p, msg, wp, x, y);
            return true;
        }
        if msg == WM_MOUSEWHEEL {
            return self.space_dialog.get().is_some();
        }
        if self.space_dialog.get().is_some() {
            let r = card(w, h);
            let (u, v) = (x - r.left, y - r.top);
            let close = !inside(r, x, y) || inside(rect(392, 10, 38, 38), u, v);
            let confirm = inside(rect(32, 247, 376, 42), u, v);
            if close || confirm {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            }
            if msg == WM_LBUTTONDOWN {
                if close {
                    self.set_dialog(None);
                } else if confirm {
                    self.confirm_space();
                }
            }
            return true;
        }
        let key = rail_target(&self.state.borrow(), h, x, y);
        if self.rail_hover.replace(key) != key {
            InvalidateRect(self.hwnd, null(), 0);
        }
        if key == NONE || self.state.borrow().switching {
            return false;
        }
        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
        if msg == WM_LBUTTONDOWN {
            let current = self.state.borrow().active;
            match key {
                ADVENTURE => self.open_adventure(),
                INBOX => self.open_inbox(),
                SETTINGS => self.set_dialog(Some(Admin(admin::Panel::default()))),
                NEW => self.set_dialog(Some(Create)),
                id if id == current => self.leave_inbox(),
                id => self.switch_space(Action::SwitchSpace(id)),
            }
        }
        true
    }
}
