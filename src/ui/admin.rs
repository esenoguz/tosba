//! Server settings. Keep the draft local to the modal. Roles and membership
//! only change after the server sends back an authoritative list.
use super::*;

const ROLES: [Role; 3] = [Role::Admin, Role::Member, Role::ReadOnly];
const ROW: i32 = 51;

fn role_info(role: Role) -> (&'static str, u32, &'static str) {
    match role {
        Role::Owner => (
            "Sunucu sahibi",
            rgb(0xffcf72),
            "Sunucu adını ve üye rollerini değiştirebilir, üye ekleyebilir, kanal oluşturabilir ve mesaj silebilirsin.",
        ),
        Role::Admin => (
            "Yönetici",
            rgb(0xc7abff),
            "Üye ekleyebilir, kanal oluşturabilir ve kanallardaki mesajları silebilirsin.",
        ),
        Role::Member => (
            "Üye",
            rgb(0x8fe5c0),
            "Kanallara yazabilir, sesli sohbete katılabilir ve ekranını paylaşabilirsin.",
        ),
        Role::ReadOnly => (
            "Salt okunur",
            rgb(0xa9c9ff),
            "Kanalları okuyabilir ve özel mesaj gönderebilirsin. Sesli sohbet ve ekran paylaşımı kapalı.",
        ),
    }
}
fn server_name(s: &State) -> &str {
    s.spaces
        .iter()
        .find(|g| g.id == s.active)
        .map_or("Tosba", |g| &g.name)
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Hit {
    #[default]
    Empty,
    Close,
    Overview,
    Members,
    Add,
    Permission(usize, usize),
    Rename,
    Prev,
    Next,
    Edit(usize),
    Choose(Role),
    Apply,
}

// Identify the actual user, not an index that can shift on a roster refresh.
#[derive(Clone, Copy, PartialEq)]
struct Draft {
    name: [u16; 40],
    original: Role,
    selected: Role,
}
impl Draft {
    fn new(s: &State, i: usize) -> Option<Self> {
        let (name, role) = s.admin.get(i)?;
        if s.role != Role::Owner
            || *role == Role::Owner
            || s.me.as_ref() == Some(name)
            || name.encode_utf16().count() > 40
        {
            return None;
        }
        let mut text = [0; 40];
        for (dst, c) in text.iter_mut().zip(name.encode_utf16()) {
            *dst = c;
        }
        Some(Self {
            name: text,
            original: *role,
            selected: *role,
        })
    }
    fn user(self, s: &State) -> Option<&str> {
        if s.role != Role::Owner {
            return None;
        }
        let name = &self.name[..self.name.iter().position(|&v| v == 0).unwrap_or(40)];
        s.admin
            .iter()
            .find(|(user, role)| {
                *role == self.original && user.encode_utf16().eq(name.iter().copied())
            })
            .map(|(user, _)| user.as_str())
    }
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(in crate::ui) struct Panel {
    members: bool,
    first: usize,
    wheel: i32,
    hover: Hit,
    draft: Option<Draft>,
}

struct Layout {
    bounds: RECT,
    x: i32,
    y: i32,
    b: i32,
    rows: usize,
}
impl Layout {
    fn new(w: i32, h: i32) -> Self {
        let width = (w - 44).min(858);
        let height = (h - 32).min(652);
        let bounds = rect((w - width) / 2, (h - height) / 2, width, height);
        Self {
            x: bounds.left + 212,
            y: bounds.top,
            b: width - 240,
            rows: ((height - 169) / ROW).max(1) as usize,
            bounds,
        }
    }
    fn entry(&self) -> RECT {
        rect(self.x, self.y + 113, self.b - 138, 44)
    }
    fn role(&self, row: usize) -> RECT {
        rect(
            self.x + self.b - 174,
            self.y + 117 + row as i32 * ROW,
            150,
            32,
        )
    }
    fn control(&self, k: Hit) -> RECT {
        let (x, y, b, l, z) = (self.x, self.y, self.b, self.bounds.left, self.bounds.bottom);
        match k {
            Hit::Close => rect(self.bounds.right - 52, y + 16, 34, 34),
            Hit::Overview => rect(l + 14, y + 88, 158, 37),
            Hit::Members => rect(l + 14, y + 130, 158, 37),
            Hit::Add => rect(l + 14, y + 184, 158, 37),
            Hit::Permission(row, col) => {
                let cw = (b - 146) / 3;
                rect(
                    x + 146 + cw * col as i32,
                    y + 242 + row as i32 * 42,
                    cw - 6,
                    34,
                )
            }
            Hit::Rename => rect(x + b - 126, y + 113, 126, 44),
            Hit::Prev => rect(x + b - 74, y + 62, 34, 32),
            Hit::Next => rect(x + b - 34, y + 62, 34, 32),
            Hit::Apply => rect(x + b - 148, z - 107, 148, 38),
            Hit::Choose(role) => rect(
                x,
                y + 104 + ROLES.iter().position(|&r| r == role).unwrap() as i32 * 83,
                b,
                76,
            ),
            _ => RECT::default(),
        }
    }
}
impl Panel {
    fn first_row(self, s: &State, l: &Layout) -> usize {
        self.first.min(s.admin.len().saturating_sub(l.rows))
    }
    fn listing(self, s: &State) -> bool {
        self.members && manages(s)
    }
    fn hit(self, s: &State, l: &Layout, x: i32, y: i32) -> Hit {
        let check = |k| inside(l.control(k), x, y);
        if !inside(l.bounds, x, y) || check(Hit::Close) {
            return Hit::Close;
        }
        if check(Hit::Overview) {
            return Hit::Overview;
        }
        if manages(s) && check(Hit::Members) {
            return Hit::Members;
        }
        if allowed(s, AddMember) && check(Hit::Add) {
            return Hit::Add;
        }
        if !self.listing(s) {
            if s.role == Role::Owner {
                for row in 0..3 {
                    for col in 0..3 {
                        let k = Hit::Permission(row, col);
                        if check(k) {
                            return k;
                        }
                    }
                }
            }
            if s.role == Role::Owner && check(Hit::Rename) {
                return Hit::Rename;
            }
        } else if let Some(d) = self.draft {
            if d.user(s).is_some() {
                for r in ROLES {
                    if check(Hit::Choose(r)) {
                        return Hit::Choose(r);
                    }
                }
                if d.selected != d.original && check(Hit::Apply) {
                    return Hit::Apply;
                }
            }
        } else {
            let first = self.first_row(s, l);
            if first > 0 && check(Hit::Prev) {
                return Hit::Prev;
            }
            if first + l.rows < s.admin.len() && check(Hit::Next) {
                return Hit::Next;
            }
            for i in 0..l.rows {
                if inside(l.role(i), x, y) && Draft::new(s, first + i).is_some() {
                    return Hit::Edit(first + i);
                }
            }
        }
        Hit::Empty
    }

    pub(super) unsafe fn paint(self, dc: HDC, f: &Fonts, s: &State, w: i32, h: i32) {
        let l = Layout::new(w, h);
        let (x, y, b, left, bottom) = (l.x, l.y, l.b, l.bounds.left, l.bounds.bottom);
        let label = |font, fg, text: &str, r| {
            draw(dc, font, fg, text, r, LINE_TEXT);
        };
        let center = |font, fg, text: &str, r| {
            draw(dc, font, fg, text, r, LINE_TEXT | DT_CENTER);
        };
        let button = |k: Hit, caption: &str, active: bool| {
            let r = l.control(k);
            let bg = match (active, self.hover == k) {
                (true, true) => rgb(0x6b76ff),
                (true, false) => BRAND,
                _ => FIELD,
            };
            panel(dc, r, bg, 6);
            center(f.strong, if active { TEXT } else { MUTED }, caption, r);
        };
        panel(dc, l.bounds, BG, 14);
        panel(dc, rect(left, y, 186, bottom - y), PANEL, 14);
        panel(dc, rect(left + 165, y, 21, bottom - y), PANEL, 0);
        label(
            f.small,
            MUTED,
            "SUNUCU AYARLARI",
            rect(left + 23, y + 16, 154, 22),
        );
        label(
            f.strong,
            TEXT,
            server_name(s),
            rect(left + 23, y + 40, 148, 26),
        );
        let listing = self.listing(s);
        for (k, icon, name) in [
            (Hit::Overview, "\u{e713}", "Genel bakış"),
            (Hit::Members, "\u{e716}", "Üyeler"),
            (Hit::Add, "\u{e8fa}", "Üye ekle"),
        ] {
            if (k == Hit::Add && !allowed(s, AddMember)) || (k == Hit::Members && !manages(s)) {
                continue;
            }
            let r = l.control(k);
            let active = if listing {
                k == Hit::Members
            } else {
                k == Hit::Overview
            };
            if active || self.hover == k {
                panel(dc, r, if active { LINE } else { FIELD }, 6);
            }
            let fg = if k == Hit::Add {
                MINT
            } else if active || self.hover == k {
                TEXT
            } else {
                MUTED
            };
            label(f.symbols, fg, icon, rect(r.left + 11, r.top, 23, 37));
            label(f.strong, fg, name, rect(r.left + 38, r.top, 116, 37));
        }
        let (own, color, description) = role_info(s.role);
        panel(dc, rect(left + 19, bottom - 76, 148, 1), LINE, 0);
        label(
            f.small,
            MUTED,
            "ROLÜN",
            rect(left + 24, bottom - 65, 142, 20),
        );
        label(f.strong, color, own, rect(left + 24, bottom - 45, 142, 26));
        if self.hover == Hit::Close {
            panel(dc, l.control(Hit::Close), LINE, 17);
        }
        center(f.symbols, TEXT, "\u{e8bb}", l.control(Hit::Close));
        let title = if !listing {
            "Genel bakış"
        } else if self.draft.is_some() {
            "Üye rolü"
        } else {
            "Üyeler"
        };
        label(f.heading, TEXT, title, rect(x, y + 14, b - 50, 38));
        if !listing {
            label(f.small, MUTED, "SUNUCU ADI", rect(x, y + 82, b, 25));
            if s.role == Role::Owner {
                input_frame(dc, l.entry(), true);
                button(Hit::Rename, "Kaydet", true);
            } else {
                label(f.heading, TEXT, server_name(s), rect(x, y + 108, b, 44));
            }
            if s.role == Role::Owner {
                label(
                    f.small,
                    MUTED,
                    "SES KANALI YETKİLERİ",
                    rect(x, y + 174, b, 27),
                );
                for (col, title) in ["Sustur", "Çıkar", "Taşı"].iter().enumerate() {
                    let mut r = l.control(Hit::Permission(0, col));
                    r.top -= 37;
                    r.bottom -= 37;
                    center(f.strong, TEXT, title, r);
                }
                let rights = s.chat_own().map(|m| m.voice_rights).unwrap_or_default();
                for (row, role) in ROLES.iter().copied().enumerate() {
                    let (name, color, _) = role_info(role);
                    label(
                        f.strong,
                        color,
                        name,
                        rect(x, y + 242 + 42 * row as i32, 144, 34),
                    );
                    for col in 0..3 {
                        let on = rights.mask(role) & (1 << col) != 0;
                        let k = Hit::Permission(row, col);
                        let r = l.control(k);
                        panel(
                            dc,
                            r,
                            match (on, self.hover == k) {
                                (true, true) => rgb(0x268957),
                                (true, false) => rgb(0x216348),
                                (false, true) => LINE,
                                _ => FIELD,
                            },
                            7,
                        );
                        center(
                            f.strong,
                            if on { TEXT } else { MUTED },
                            if on { "Açık" } else { "Kapalı" },
                            r,
                        );
                    }
                }
                label(
                    f.small,
                    MUTED,
                    "Değişiklikler bu roldeki herkese anında uygulanır.",
                    rect(x, y + 376, b, 27),
                );
            } else {
                panel(dc, rect(x, y + 184, b, 133), PANEL, 9);
                label(f.strong, color, own, rect(x + 16, y + 194, b - 32, 28));
                draw(
                    dc,
                    f.body,
                    TEXT,
                    description,
                    rect(x + 16, y + 230, b - 32, 77),
                    WRAP,
                );
                label(
                    f.small,
                    MUTED,
                    if s.active == 1 {
                        "GENEL SUNUCU"
                    } else {
                        "ÖZEL SUNUCU"
                    },
                    rect(x, y + 346, b, 23),
                );
                let detail = if manages(s) {
                    format!("{} üye   •   {} çevrimiçi", s.admin.len(), s.online_count())
                } else {
                    format!("{} çevrimiçi", s.online_count())
                };
                label(f.strong, TEXT, &detail, rect(x, y + 369, b, 26));
            }
        } else if let Some(d) = self.draft {
            if let Some(user) = d.user(s) {
                avatar(dc, f, user, x, y + 59, 32);
                label(f.strong, TEXT, user, rect(x + 43, y + 59, b - 48, 32));
                for (role, help) in [
                    (
                        Role::Admin,
                        "Üye ekler, kanal oluşturur ve kanallardaki mesajları siler.",
                    ),
                    (
                        Role::Member,
                        "Mesaj gönderir, sesli sohbete katılır ve ekranını paylaşır.",
                    ),
                    (
                        Role::ReadOnly,
                        "Kanal mesajlarını okur ve özel mesaj gönderebilir.",
                    ),
                ] {
                    let k = Hit::Choose(role);
                    let r = l.control(k);
                    let (name, fg, _) = role_info(role);
                    let active = d.selected == role;
                    panel(
                        dc,
                        r,
                        if active {
                            rgb(0x383d59)
                        } else if self.hover == k {
                            LINE
                        } else {
                            PANEL
                        },
                        7,
                    );
                    panel(
                        dc,
                        rect(x + 15, r.top + 28, 19, 19),
                        if active { BRAND } else { MUTED },
                        10,
                    );
                    panel(dc, rect(x + 18, r.top + 31, 13, 13), BG, 7);
                    if active {
                        panel(dc, rect(x + 20, r.top + 33, 9, 9), TEXT, 5);
                    }
                    label(f.strong, fg, name, rect(x + 46, r.top + 8, b - 58, 24));
                    draw(
                        dc,
                        f.small,
                        MUTED,
                        help,
                        rect(x + 46, r.top + 34, b - 56, 39),
                        WRAP,
                    );
                }
                button(Hit::Apply, "Rolü kaydet", d.selected != d.original);
            } else {
                draw(
                    dc,
                    f.body,
                    MUTED,
                    "Üye listesi değişti. Üyeler bölümünden tekrar seçim yap.",
                    rect(x, y + 100, b, 72),
                    WRAP,
                );
            }
        } else {
            let first = self.first_row(s, &l);
            let total = s.admin.len();
            let count = if total == 0 {
                "Üye listesi bekleniyor…".into()
            } else {
                format!(
                    "{}–{} / {} üye",
                    first + 1,
                    (first + l.rows).min(total),
                    total
                )
            };
            label(f.strong, MUTED, &count, rect(x, y + 60, b - 84, 36));
            for (k, symbol, enabled) in [
                (Hit::Prev, "\u{e70e}", first > 0),
                (Hit::Next, "\u{e70d}", first + l.rows < total),
            ] {
                let r = l.control(k);
                panel(dc, r, if self.hover == k { LINE } else { PANEL }, 6);
                center(
                    f.symbols,
                    if enabled { TEXT } else { rgb(0x6d6f78) },
                    symbol,
                    r,
                );
            }
            for (i, (name, role)) in s.admin.iter().skip(first).take(l.rows).enumerate() {
                let top = y + 107 + i as i32 * ROW;
                let online = s.members.iter().any(|m| &m.name == name && m.presence != crate::wire::Presence::Offline);
                avatar(dc, f, name, x + 1, top + 8, 34);
                panel(dc, rect(x + 23, top + 30, 14, 14), BG, 7);
                panel(
                    dc,
                    rect(x + 26, top + 33, 8, 8),
                    if online { MINT } else { MUTED },
                    4,
                );
                label(f.strong, TEXT, name, rect(x + 47, top + 4, b - 226, 22));
                label(
                    f.small,
                    MUTED,
                    if online {
                        "Çevrimiçi"
                    } else {
                        "Çevrimdışı"
                    },
                    rect(x + 47, top + 25, b - 226, 20),
                );
                let (title, fg, _) = role_info(*role);
                let r = l.role(i);
                let edit = Draft::new(s, first + i).is_some();
                panel(
                    dc,
                    r,
                    if self.hover == Hit::Edit(first + i) {
                        LINE
                    } else {
                        PANEL
                    },
                    6,
                );
                label(f.small, fg, title, rect(r.left + 10, r.top, 117, 32));
                if edit {
                    center(
                        f.symbols,
                        MUTED,
                        "\u{e70d}",
                        rect(r.right - 28, r.top, 24, 32),
                    );
                }
                panel(dc, rect(x, top + ROW - 1, b - 16, 1), LINE, 0);
            }
            if total > l.rows {
                let track = l.rows as i32 * ROW;
                let thumb = (track * l.rows as i32 / total as i32).max(17);
                let offset = (track - thumb) * first as i32 / (total - l.rows) as i32;
                panel(dc, rect(x + b - 5, y + 107 + offset, 4, thumb), MUTED, 2);
            }
        }
        let tip = if listing && self.draft.is_some() {
            "Listeye dönmek için Üyeler’e tıkla."
        } else {
            "Esc ile kapat"
        };
        draw(
            dc,
            f.small,
            if s.status.is_empty() { MUTED } else { TEXT },
            if s.status.is_empty() { tip } else { &s.status },
            rect(x, bottom - 54, b, 49),
            WRAP | DT_END_ELLIPSIS,
        );
    }
}

impl Ui {
    pub(super) unsafe fn open_admin(&self, p: Panel) {
        let s = self.state.borrow();
        let name = server_name(&s).to_owned();
        let fetch = manages(&s);
        let owner = s.role == Role::Owner;
        drop(s);
        SetWindowTextW(self.child(SPACE_INPUT), wide(&name).as_ptr());
        self.layout();
        SetFocus(if owner && !p.members {
            self.child(SPACE_INPUT)
        } else {
            self.hwnd
        });
        if fetch && self.bridge.actions.send(Action::Admin).is_err() {
            self.status("Üye listesi alınamadı.");
        }
    }
    pub(super) unsafe fn position_admin(&self, p: Panel, w: i32, h: i32, dpi: i32) {
        let edit = self.child(SPACE_INPUT);
        if self.state.borrow().role != Role::Owner || p.members {
            ShowWindow(edit, SW_HIDE);
            return;
        }
        let r = Layout::new(w, h).entry();
        MoveWindow(
            edit,
            scaled(r.left + 12, dpi),
            scaled(MODAL_INSET + r.top + 11, dpi),
            scaled(r.right - r.left - 24, dpi),
            scaled(23, dpi),
            1,
        );
        ShowWindow(edit, SW_SHOWNA);
    }
    pub(super) unsafe fn confirm_admin(&self, mut p: Panel) {
        let s = self.state.borrow();
        if s.role != Role::Owner || s.dm || s.active <= 0 {
            return;
        }
        let action = if p.members {
            let Some(d) = p.draft else { return };
            let Some(user) = d.user(&s) else { return };
            if d.selected == d.original || !ROLES.contains(&d.selected) {
                return;
            }
            p.draft = None;
            Action::SetRole {
                name: user.to_owned(),
                role: d.selected,
            }
        } else {
            let value = text_of(self.child(SPACE_INPUT)).trim().to_owned();
            if value.is_empty() || value.chars().count() > 32 || value.chars().any(char::is_control)
            {
                drop(s);
                self.status("Sunucu adı 1–32 karakter olmalı.");
                return;
            }
            if value == server_name(&s) {
                return;
            }
            Action::RenameSpace(value)
        };
        drop(s);
        if self.bridge.actions.send(action).is_err() {
            self.status("Bağlantı kesildi.");
            return;
        }
        p.hover = Hit::Empty;
        self.space_dialog.set(Some(Admin(p)));
        self.status("Değişiklik gönderildi.");
    }
    pub(super) unsafe fn admin_event(&self, mut p: Panel, msg: u32, wp: WPARAM, x: i32, y: i32) {
        let (w, h) = self.size();
        let l = Layout::new(w, h);
        let s = self.state.borrow();
        let hit = if msg == WM_MOUSEWHEEL {
            Hit::Empty
        } else {
            p.hit(&s, &l, x, y)
        };
        if hit != Hit::Empty {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
        }
        let mut layout = false;
        p.hover = hit;
        if msg == WM_MOUSEWHEEL && p.listing(&s) && p.draft.is_none() {
            p.wheel += (wp >> 16) as i16 as i32;
            let rows = p.wheel / 120;
            p.wheel %= 120;
            p.first = (p.first_row(&s, &l) as i32 - rows * 3)
                .clamp(0, s.admin.len().saturating_sub(l.rows) as i32)
                as usize;
        } else if msg == WM_LBUTTONDOWN {
            match hit {
                Hit::Close => {
                    drop(s);
                    self.set_dialog(None);
                    return;
                }
                Hit::Overview | Hit::Members => {
                    p.members = hit == Hit::Members;
                    p.draft = None;
                    layout = true;
                }
                Hit::Add => {
                    drop(s);
                    self.set_dialog(Some(AddMember));
                    return;
                }
                Hit::Permission(row, col) => {
                    if let Some(m) = s.chat_own() {
                        let role = ROLES[row];
                        let bit = 1 << col;
                        let _ = self.bridge.actions.send(Action::SetVoiceRight(
                            s.active,
                            role,
                            bit,
                            m.voice_rights.mask(role) & bit == 0,
                        ));
                    }
                }
                Hit::Apply | Hit::Rename => {
                    drop(s);
                    self.confirm_admin(p);
                    return;
                }
                Hit::Edit(i) => p.draft = Draft::new(&s, i),
                Hit::Choose(role) => {
                    if let Some(d) = p.draft.as_mut() {
                        d.selected = role;
                    }
                }
                Hit::Prev => p.first = p.first_row(&s, &l).saturating_sub(l.rows),
                Hit::Next => {
                    p.first =
                        (p.first_row(&s, &l) + l.rows).min(s.admin.len().saturating_sub(l.rows))
                }
                Hit::Empty => {}
            }
        }
        let focus_edit = s.role == Role::Owner && !p.members;
        drop(s);
        if self.space_dialog.get() != Some(Admin(p)) {
            self.space_dialog.set(Some(Admin(p)));
            InvalidateRect(self.hwnd, null(), 0);
        }
        if layout {
            self.layout();
            SetFocus(if focus_edit {
                self.child(SPACE_INPUT)
            } else {
                self.hwnd
            });
        }
    }

    #[cfg(test)]
    pub(super) unsafe fn check_admin(&self) -> Result<()> {
        let mut state = State {
            role: Role::Owner,
            active: 2,
            me: Some("Tosba".into()),
            ..State::default()
        };
        state.spaces.push(crate::wire::Space {
            id: 2,
            name: "Takım".into(),
        });
        state.admin.push(("Tosba".into(), Role::Owner));
        for i in 1..29 {
            state.admin.push((format!("Oyuncu{i}"), ROLES[i % 3]));
        }
        for (w, h) in [(800, 514), (1160, 708)] {
            let l = Layout::new(w, h);
            let mut p = Panel {
                members: true,
                ..Panel::default()
            };
            let target = |panel: Panel, st: &State, r: RECT| {
                panel.hit(st, &l, (r.left + r.right) / 2, (r.top + r.bottom) / 2)
            };
            ensure!(
                target(p, &state, l.role(0)) == Hit::Empty,
                "owner has no role selector"
            );
            ensure!(target(p, &state, l.role(1)) == Hit::Edit(1), "assign role");
            ensure!(
                target(p, &state, l.control(Hit::Next)) == Hit::Next,
                "more users"
            );
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: 40,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let img = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            ensure!(!bits.is_null(), "server settings bitmap");
            let old = SelectObject(dc, img);
            canvas(dc, 96);
            let f = Fonts::new(96);
            let draw_page = |panel: Panel, slug: &str| -> Result<()> {
                panel.paint(dc, &f, &state, w, h);
                GdiFlush();
                std::fs::write(
                    format!("target/admin-{w}-{slug}.raw"),
                    std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
                )?;
                Ok(())
            };
            let overview = Panel::default();
            for row in 0..3 {
                for col in 0..3 {
                    let k = Hit::Permission(row, col);
                    ensure!(
                        target(overview, &state, l.control(k)) == k,
                        "permission target"
                    );
                }
            }
            draw_page(overview, "permissions")?;
            draw_page(p, "members")?;
            p.draft = Draft::new(&state, 1);
            draw_page(p, "role")?;
            ensure!(
                target(p, &state, l.control(Hit::Choose(Role::Admin))) == Hit::Choose(Role::Admin),
                "role picker"
            );
            ensure!(
                l.control(Hit::Choose(Role::ReadOnly)).bottom < l.control(Hit::Apply).top,
                "role bounds"
            );
            SelectObject(dc, old);
            DeleteObject(img);
            DeleteDC(dc);
            state.role = Role::Member;
            ensure!(
                !p.listing(&state) && p.draft.unwrap().user(&state).is_none(),
                "lost permission"
            );
            state.role = Role::Owner;
        }
        Ok(())
    }
}
