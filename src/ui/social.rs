use super::*;
use windows_sys::Win32::UI::Controls::{
    EM_GETPASSWORDCHAR, EM_GETSEL, EM_REPLACESEL, EM_SETPASSWORDCHAR, EM_SETSEL,
};

const ROW: i32 = 34;
const TOP: i32 = HEADER + 8;
const FIRST_MEMBER: i32 = HEADER + 8;
#[derive(Clone, Copy)]
enum Row<'a> {
    Section(bool),
    Channel(i64, bool, &'a str),
    Speaker(&'a Member),
    Peer(&'a str),
}
impl State {
    pub(super) fn section_at(&self, y: i32, h: i32) -> Option<bool> {
        if self.dm || !(HEADER..h - 129).contains(&y) {
            return None;
        }
        let rows = self.rows();
        let max = (TOP + rows.len() as i32 * ROW - h + 135).max(0);
        let pos = y - TOP + self.side_scroll.min(max);
        if pos < 0 {
            return None;
        }
        match rows.get((pos / ROW) as usize) {
            Some(Row::Section(v)) => Some(*v),
            _ => None,
        }
    }
    fn rows(&self) -> Vec<Row<'_>> {
        let mut rows = Vec::new();
        if self.dm {
            for n in &self.inbox {
                rows.push(Row::Peer(n));
            }
            return rows;
        }
        for voice in [false, true] {
            rows.push(Row::Section(voice));
            for (id, name) in std::iter::once((0, "genel")).chain(
                self.channels
                    .iter()
                    .filter(|c| c.voice == voice)
                    .map(|c| (c.id, c.name.as_str())),
            ) {
                rows.push(Row::Channel(id, voice, name));
                if voice {
                    for m in self.members.iter().filter(|m| m.voice_channel == id) {
                        rows.push(Row::Speaker(m));
                    }
                }
            }
        }
        rows
    }
    pub(super) fn end(&self, w: i32) -> i32 {
        if self.collapsed || self.dm {
            w
        } else {
            (chat_end(w) + self.right_trim).min(w - 132)
        }
    }
    pub(super) fn channel(&self, id: i64, voice: bool) -> &str {
        self.channels
            .iter()
            .find(|c| c.voice == voice && c.id == id)
            .map_or("genel", |c| &c.name)
    }
    fn title(&self) -> &str {
        if self.dm {
            self.peer.as_deref().unwrap_or("Özel mesajlar")
        } else {
            self.channel(self.text_id, false)
        }
    }
    pub(super) fn greeting(&self) -> String {
        if self.dm {
            self.peer
                .as_ref()
                .map_or("Özel mesajlar".into(), |n| format!("@{n} ile sohbet"))
        } else {
            format!("#{} kanalına hoş geldin!", self.title())
        }
    }
    pub(super) fn clear_chat(&mut self) {
        self.messages.clear();
        self.hit_rows.clear();
        self.scroll = 0;
        self.max_scroll = 0;
        self.mentions.clear();
        self.status.clear();
    }
    pub(super) fn append_message(&mut self, post: Post) {
        if self.messages.len() >= 100 {
            self.messages.pop_front();
        }
        self.messages.push_back(Message {
            post,
            height: 0,
            grouped: false,
        });
    }
}
pub(super) use crate::wire::mentions;
use crate::wire::name_char;
fn query(text: &str, caret: usize) -> Option<(usize, String)> {
    let utf: Vec<u16> = text.encode_utf16().collect();
    let before = String::from_utf16(utf.get(..caret)?).ok()?;
    let (prefix, q) = before.rsplit_once('@')?;
    if prefix.chars().next_back().is_some_and(name_char) || !q.chars().all(name_char) {
        return None;
    }
    Some((prefix.encode_utf16().count(), q.to_lowercase()))
}
fn eye_field(id: i32) -> i32 {
    if id == EYE { PASSWORD } else { CONFIRM }
}
impl Ui {
    pub(super) unsafe fn password_eye(&self, id: i32, force_hide: bool) {
        let edit = self.child(eye_field(id));
        let hide = force_hide || SendMessageW(edit, EM_GETPASSWORDCHAR, 0, 0) == 0;
        SendMessageW(
            edit,
            EM_SETPASSWORDCHAR,
            if hide { '●' as usize } else { 0 },
            0,
        );
        SetWindowTextW(
            self.child(id),
            if hide {
                w!("Parolayı göster")
            } else {
                w!("Parolayı gizle")
            },
        );
        InvalidateRect(edit, null(), 1);
        InvalidateRect(self.child(id), null(), 0);
        if !force_hide {
            SetFocus(edit);
        }
    }
    pub(super) unsafe fn mask_passwords(&self) {
        self.password_eye(EYE, true);
        self.password_eye(EYE2, true);
    }
    pub(super) unsafe fn draw_eye(&self, dc: HDC, id: i32, r: RECT) {
        let show = SendMessageW(self.child(eye_field(id)), EM_GETPASSWORDCHAR, 0, 0) == 0;
        panel(dc, r, FIELD, 0);
        let color = if show {
            MINT
        } else if self.hover.get() == self.child(id) {
            TEXT
        } else {
            MUTED
        };
        for i in -10i32..=10 {
            let v = (6. - (i * i) as f32 * 0.055).round() as i32;
            for sign in [-1, 1] {
                panel(dc, rect(18 + i, 15 + sign * v, 2, 2), color, 0);
            }
        }
        panel(dc, rect(16, 13, 6, 6), color, 3);
        if show {
            for i in -9..=9 {
                panel(dc, rect(18 + i, 15 - i, 2, 2), color, 0);
            }
        }
    }
    pub(super) unsafe fn update_chat(&self) {
        self.hide_reader();
        let s = self.state.borrow();
        let hint = if s.dm {
            if let Some(n) = &s.peer {
                format!("@{n} kullanıcısına mesaj gönder")
            } else {
                "Sohbet başlatmak için bir kişi seç".into()
            }
        } else {
            format!("#{} kanalına mesaj gönder", s.title())
        };
        let enabled = s.writable();
        drop(s);
        let edit = self.child(CHAT);
        SetWindowTextW(edit, w!(""));
        SendMessageW(edit, EM_SETCUEBANNER, 1, wide(&hint).as_ptr() as isize);
        EnableWindow(edit, enabled as i32);
        EnableWindow(self.child(SEND), enabled as i32);
        EnableWindow(self.child(CLIP), enabled as i32);
    }
    pub(super) unsafe fn open_inbox(&self) {
        let mut s = self.state.borrow_mut();
        s.dm = true;
        s.peer = None;
        s.side_scroll = 0;
        s.clear_chat();
        drop(s);
        let _ = self.bridge.actions.send(Action::Inbox);
        self.update_chat();
        self.layout();
    }
    pub(super) unsafe fn leave_inbox(&self) {
        let mut s = self.state.borrow_mut();
        if !s.dm {
            return;
        }
        s.dm = false;
        s.peer = None;
        s.side_scroll = 0;
        s.clear_chat();
        let id = s.text_id;
        drop(s);
        let _ = self.bridge.actions.send(Action::OpenText(id));
        self.update_chat();
        self.layout();
    }
    unsafe fn open_dm(&self, n: String) {
        let mut s = self.state.borrow_mut();
        if s.me.as_ref() == Some(&n) {
            return;
        }
        if !s.dm {
            let _ = self.bridge.actions.send(Action::Inbox);
            s.side_scroll = 0;
        }
        s.dm = true;
        s.unread.retain(|v| v != &n);
        s.peer = Some(n.clone());
        s.clear_chat();
        drop(s);
        let _ = self.bridge.actions.send(Action::OpenDm(n));
        self.update_chat();
        self.layout();
        SetFocus(self.child(CHAT));
    }
    pub(super) unsafe fn suggest(&self) {
        let edit = self.child(CHAT);
        let q = query(
            &text_of(edit),
            SendMessageW(edit, EM_GETSEL, 0, 0) as usize & 65535,
        );
        let Ok(mut s) = self.state.try_borrow_mut() else {
            return;
        };
        s.mentions.clear();
        s.choice = 0;
        if let Some((_, q)) = q {
            s.mentions = if s.dm {
                s.peer.iter().cloned().collect()
            } else {
                s.members
                    .iter()
                    .filter(|m| Some(&m.name) != s.me.as_ref())
                    .map(|m| m.name.clone())
                    .collect()
            };
            s.mentions.retain(|n| n.to_lowercase().starts_with(&q));
            s.mentions.truncate(10);
        }
        drop(s);
        InvalidateRect(self.hwnd, null(), 0);
    }
    unsafe fn complete(&self, i: usize) {
        let e = self.child(CHAT);
        let pos = SendMessageW(e, EM_GETSEL, 0, 0) as usize & 65535;
        let Some((start, _)) = query(&text_of(e), pos) else {
            return;
        };
        let Some(name) = self.state.borrow().mentions.get(i).cloned() else {
            return;
        };
        SendMessageW(e, EM_SETSEL, start, pos as isize);
        SendMessageW(
            e,
            EM_REPLACESEL,
            1,
            wide(&format!("@{name} ")).as_ptr() as isize,
        );
        SetFocus(e);
        self.suggest();
    }
    pub(super) unsafe fn mention_key(&self, key: u16) -> bool {
        let mut s = self.state.borrow_mut();
        let n = s.mentions.len();
        if n == 0 {
            return false;
        }
        match key {
            VK_UP => s.choice = (s.choice + n - 1) % n,
            VK_DOWN => s.choice = (s.choice + 1) % n,
            VK_ESCAPE => s.mentions.clear(),
            VK_TAB | VK_RETURN => {
                let i = s.choice;
                drop(s);
                self.complete(i);
                return true;
            }
            _ => return false,
        }
        drop(s);
        InvalidateRect(self.hwnd, null(), 0);
        true
    }

    pub(super) unsafe fn sidebar(&self, dc: HDC, f: &Fonts, s: &State, h: i32) {
        let saved = SaveDC(dc);
        IntersectClipRect(dc, RAIL, HEADER, s.side(), h - 129);
        let x = RAIL + 16;
        let rows = s.rows();
        let max = (TOP + rows.len() as i32 * ROW - h + 135).max(0);
        let offset = s.side_scroll.min(max);
        for (i, row) in rows.into_iter().enumerate() {
            let y = TOP + i as i32 * ROW - offset;
            if y + ROW <= HEADER || y >= h - 129 {
                continue;
            }
            let slot = rect(RAIL + 8, y + 1, s.side() - RAIL - 16, ROW - 2);
            match row {
                Row::Section(voice) => {
                    draw(
                        dc,
                        f.small,
                        MUTED,
                        if voice {
                            "SES KANALLARI"
                        } else {
                            "METİN KANALLARI"
                        },
                        rect(x, y, s.side() - x - 42, ROW),
                        LINE_TEXT,
                    );
                    if s.manages() && s.hovered == Hover::Section(voice) {
                        draw(
                            dc,
                            f.heading,
                            TEXT,
                            "+",
                            rect(s.side() - 42, y, 32, ROW),
                            LINE_TEXT | DT_CENTER,
                        );
                    }
                }
                Row::Channel(id, voice, name) => {
                    if !voice && s.tagged.contains(&id) {
                        panel(dc, rect(RAIL + 2, y + 9, 4, 16), rgb(0xf2bd58), 2);
                    }
                    let selected = if voice {
                        s.chat_own().is_some_and(|m| m.voice_channel == id)
                    } else {
                        id == s.text_id
                    };
                    if selected {
                        panel(dc, slot, if voice { rgb(0x22423e) } else { LINE }, 7);
                    }
                    draw(
                        dc,
                        if voice { f.symbols } else { f.heading },
                        if voice && selected { MINT } else { MUTED },
                        if voice { "\u{e767}" } else { "#" },
                        rect(x, y, 21, ROW),
                        LINE_TEXT | DT_CENTER,
                    );
                    draw(
                        dc,
                        f.strong,
                        if selected { TEXT } else { MUTED },
                        name,
                        rect(x + 29, y, s.side() - x - 43, ROW),
                        LINE_TEXT,
                    );
                }
                Row::Speaker(m) => {
                    let ax = x + 22;
                    if m.speaking && !m.muted {
                        panel(dc, rect(ax - 2, y + 4, 26, 26), MINT, 13);
                    }
                    avatar(dc, f, &m.name, ax, y + 6, 22);
                    draw(
                        dc,
                        f.strong,
                        if m.speaking { TEXT } else { MUTED },
                        &m.name,
                        rect(
                            ax + 30,
                            y,
                            s.side() - ax - if m.sharing { 90 } else { 68 },
                            ROW,
                        ),
                        LINE_TEXT,
                    );
                    if m.sharing {
                        draw(
                            dc,
                            f.small,
                            RED,
                            "CANLI",
                            rect(s.side() - 58, y, 49, ROW),
                            LINE_TEXT,
                        );
                    } else if m.muted {
                        draw(
                            dc,
                            f.symbols,
                            if m.server_muted { RED } else { MUTED },
                            "\u{e74f}",
                            rect(s.side() - 36, y, 22, ROW),
                            LINE_TEXT,
                        );
                    }
                }
                Row::Peer(n) => {
                    let unread = s.unread.iter().any(|a| a == n);
                    if s.peer.as_deref() == Some(n) {
                        panel(dc, slot, LINE, 6);
                    }
                    avatar(dc, f, n, x, y + 4, 26);
                    draw(
                        dc,
                        f.strong,
                        if unread || s.peer.as_deref() == Some(n) {
                            TEXT
                        } else {
                            MUTED
                        },
                        n,
                        rect(x + 36, y, s.side() - x - 68, ROW),
                        LINE_TEXT,
                    );
                    if unread {
                        panel(dc, rect(s.side() - 29, y + 12, 10, 10), RED, 5);
                    }
                }
            }
        }
        if max > 0 {
            let len = (h - HEADER - 137).max(36);
            let thumb = (len * len / (len + max)).max(28);
            panel(
                dc,
                rect(s.side() - 6, TOP + offset * (len - thumb) / max, 3, thumb),
                MUTED,
                2,
            );
        }
        RestoreDC(dc, saved);
    }
    pub(super) unsafe fn social_header(&self, dc: HDC, f: &Fonts, s: &State, w: i32) {
        let x = people_left(w);
        let title_end = if s.dm {
            w - WINDOW_TOOLS - 12
        } else if s.collapsed {
            x - 12
        } else {
            x - 142
        };
        draw(
            dc,
            f.heading,
            MUTED,
            if s.dm { "@" } else { "#" },
            rect(s.side() + 18, 0, 25, HEADER),
            LINE_TEXT,
        );
        draw(
            dc,
            f.strong,
            TEXT,
            s.title(),
            rect(
                s.side() + 46,
                0,
                (title_end - s.side() - 46).max(40),
                HEADER,
            ),
            LINE_TEXT,
        );
        if s.dm {
            return;
        }

        draw(
            dc,
            f.symbols,
            if s.collapsed { MUTED } else { TEXT },
            "\u{e716}",
            rect(x, 8, 36, 34),
            LINE_TEXT | DT_CENTER,
        );
        if s.collapsed {
            return;
        }

        draw(
            dc,
            f.small,
            MUTED,
            &format!("ÇEVRİMİÇİ — {}", s.online_count()),
            rect(x - 134, 0, 120, HEADER),
            DT_RIGHT | LINE_TEXT,
        );
    }
    pub(super) unsafe fn social_panels(&self, dc: HDC, f: &Fonts, s: &State, w: i32, h: i32) {
        let end = s.end(w);
        if end < w {
            panel(dc, rect(end, HEADER, w - end + 1, h - HEADER + 1), PANEL, 0);
            let row = ((h - FIRST_MEMBER - 8) / s.members.len().max(1) as i32).clamp(36, 48);
            for (i, m) in s.members.iter().enumerate() {
                let y = FIRST_MEMBER + i as i32 * row;
                let x = end + 14;
                let top = y + (row - 32) / 2;
                if m.speaking && !m.muted {
                    panel(dc, rect(x - 2, top - 2, 36, 36), MINT, 18);
                }
                avatar(dc, f, &m.name, x, top, 32);
                panel(dc, rect(x + 20, top + 20, 14, 14), PANEL, 7);
                panel(dc, rect(x + 23, top + 23, 8, 8), m.presence.color(), 4);
                let detail = match m.path {
                    _ if m.presence==crate::wire::Presence::Offline=>m.presence.label(),
                    Some(VoicePath::Direct) => "P2P · Doğrudan",
                    Some(VoicePath::Turn) => "TURN · Sunucu",
                    Some(VoicePath::Server) => "WSS · Sunucu",
                    Some(VoicePath::Checking) => "Bağlanıyor…",
                    None if m.sharing => "Yayında",
                    None if m.voice_channel >= 0 => s.channel(m.voice_channel, true),
                    _ => m.presence.label(),
                };
                draw(
                    dc,
                    f.strong,
                    if m.speaking { TEXT } else { MUTED },
                    &m.name,
                    rect(
                        x + 43,
                        y - if detail.is_empty() { 0 } else { 9 },
                        w - x - 52,
                        row,
                    ),
                    LINE_TEXT,
                );
                draw(
                    dc,
                    f.small,
                    if m.path == Some(VoicePath::Direct) {
                        MINT
                    } else {
                        MUTED
                    },
                    detail,
                    rect(x + 43, y + 9, w - x - 52, row),
                    LINE_TEXT,
                );
            }
        }
        if !s.mentions.is_empty() {
            let x = s.side() + 16;
            let width = end - s.side() - 32;
            let top = h - 78 - s.mentions.len() as i32 * ROW;
            panel(dc, rect(x, top - 5, width, h - 73 - top + 5), DEEP, 10);
            for (i, n) in s.mentions.iter().enumerate() {
                let y = top + i as i32 * ROW;
                if s.choice == i {
                    panel(dc, rect(x + 5, y, width - 10, ROW), BRAND, 7);
                }
                avatar(dc, f, n, x + 13, y + 5, 24);
                draw(
                    dc,
                    f.strong,
                    TEXT,
                    &format!("@{n}"),
                    rect(x + 46, y, width - 52, ROW),
                    LINE_TEXT,
                );
            }
        }
    }
    pub(super) unsafe fn social_event(&self, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        if !matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONUP | WM_MOUSEWHEEL)
            || self.space_dialog.get().is_some()
            || self.prefs.borrow().is_some()
            || self.picker.borrow().is_some()
        {
            return false;
        }
        let mut s = self.state.borrow_mut();
        if s.me.is_none() || s.switching {
            return false;
        }
        let (w, h) = self.size();
        let dpi = self.dpi.get();
        let mut point = POINT {
            x: lp as i16 as i32,
            y: (lp >> 16) as i16 as i32,
        };
        if msg == WM_MOUSEWHEEL {
            ScreenToClient(self.hwnd, &mut point);
        }
        let (x, y) = (point.x * 96 / dpi, point.y * 96 / dpi);
        let end = s.end(w);
        if msg == WM_RBUTTONUP {
            use crate::wire::VoiceAdmin::*;
            if s.dm || self.editor.borrow().is_some() {
                return false;
            }
            let rows = s.rows();
            let pos = y - TOP
                + s.side_scroll
                    .min((TOP + rows.len() as i32 * ROW - h + 135).max(0));
            let member =
                if (RAIL..s.side()).contains(&x) && (HEADER..h - 129).contains(&y) && pos >= 0 {
                    match rows.get((pos / ROW) as usize) {
                        Some(Row::Speaker(m)) => Some(*m),
                        _ => None,
                    }
                } else if x >= end && y >= FIRST_MEMBER && !s.collapsed {
                    let row =
                        ((h - FIRST_MEMBER - 8) / s.members.len().max(1) as i32).clamp(36, 48);
                    s.members.get(((y - FIRST_MEMBER) / row) as usize)
                } else {
                    None
                };
            let (Some(m), Some(me)) = (member, s.chat_own()) else {
                return false;
            };
            if m.seat == me.seat || m.protected || m.voice_channel < 0 {
                return false;
            }
            let (id, session) = m.seat;
            let rights = me.voice_rights.mask(s.role);
            let mut items = Vec::new();
            if rights & 1 != 0 {
                items.push((
                    if m.server_muted {
                        "Susturmayı kaldır"
                    } else {
                        "Sunucuda sustur"
                    }
                    .to_owned(),
                    Mute(!m.server_muted),
                ))
            }
            if rights & 4 != 0 {
                for (to, n) in std::iter::once((0, "genel")).chain(
                    s.channels
                        .iter()
                        .filter(|c| c.voice)
                        .map(|c| (c.id, c.name.as_str())),
                ) {
                    if to != m.voice_channel {
                        items.push((format!("Taşı  ·  {}", n.replace('&', "&&")), Move(to)))
                    }
                }
            }
            if rights & 2 != 0 {
                items.push(("Ses kanalından çıkar".into(), Disconnect))
            }
            if items.is_empty() {
                return false;
            }
            drop(s);
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return false;
            }
            for (i, (label, _)) in items.iter().enumerate() {
                AppendMenuW(menu, MF_STRING, i + 1, wide(label).as_ptr());
            }
            ClientToScreen(self.hwnd, &mut point);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            if choice > 0 {
                if let Some((_, op)) = items.get(choice as usize - 1) {
                    let _ = self.bridge.actions.send(Action::Moderate(id, session, *op));
                }
            }
            return true;
        }
        if (RAIL..s.side()).contains(&x) && (HEADER..h - 129).contains(&y) {
            let rows = s.rows();
            let max = (TOP + rows.len() as i32 * ROW - h + 135).max(0);
            if msg == WM_MOUSEWHEEL {
                s.side_scroll = (s.side_scroll.min(max) - (wp >> 16) as i16 as i32 * ROW * 2 / 120)
                    .clamp(0, max);
                drop(s);
                InvalidateRect(self.hwnd, null(), 0);
                return true;
            }
            let pos = y - TOP + s.side_scroll.min(max);
            if pos < 0 {
                return false;
            }
            match rows.get((pos / ROW) as usize).copied() {
                Some(Row::Section(voice)) if s.manages() && x > s.side() - 47 => {
                    drop(s);
                    self.set_dialog(Some(if voice {
                        spaces::Dialog::Voice
                    } else {
                        spaces::Dialog::Text
                    }));
                }
                Some(Row::Channel(id, true, _)) => {
                    if s.role == Role::ReadOnly {
                        drop(s);
                        self.status("Ses kanalına katılma yetkin yok.");
                        return true;
                    }
                    if !s.chat_own().is_some_and(|m| m.voice_channel == id) {
                        let _ = self.bridge.actions.send(Action::VoiceChannel(id));
                    }
                }
                Some(Row::Channel(id, false, _)) => {
                    if s.text_id != id {
                        let _ = self.bridge.actions.send(Action::OpenText(id));
                        drop(s);
                        EnableWindow(self.child(CHAT), 0);
                        EnableWindow(self.child(SEND), 0);
                        EnableWindow(self.child(CLIP), 0);
                    }
                }
                Some(Row::Peer(n)) => {
                    let name = n.to_owned();
                    drop(s);
                    self.open_dm(name);
                }
                _ => {}
            }
            return true;
        }
        if msg != WM_LBUTTONDOWN {
            return false;
        }
        if !s.dm && (people_left(w)..people_left(w) + 36).contains(&x) && (8..42).contains(&y) {
            s.collapsed = !s.collapsed;
            drop(s);
            self.layout();
            return true;
        }
        if !s.mentions.is_empty() {
            let top = h - 78 - s.mentions.len() as i32 * ROW;
            if (s.side() + 16..end - 16).contains(&x) && (top..h - 78).contains(&y) {
                drop(s);
                self.complete(((y - top) / ROW) as usize);
                return true;
            }
            s.mentions.clear();
            InvalidateRect(self.hwnd, null(), 0);
        }
        if x >= end && y >= FIRST_MEMBER {
            let row = ((h - FIRST_MEMBER - 8) / s.members.len().max(1) as i32).clamp(36, 48);
            if let Some(m) = s.members.get(((y - FIRST_MEMBER) / row) as usize) {
                let name = m.name.clone();
                drop(s);
                self.open_dm(name);
            }
            return true;
        }
        false
    }
}
#[test]
fn tags_require_whole_names() {
    assert!(mentions("Selam @Ali!", "ali"));
    assert!(!mentions("a@ali.com @ali-2 @alican", "ali"));
    assert_eq!(query("🐢 @de", 6), Some((3, "de".into())));
    assert!(query("a@b", 3).is_none());
}
#[cfg(test)]
impl Ui {
    pub(super) unsafe fn check_social(&self) -> Result<()> {
        let (w, _) = self.size();
        let dpi = self.dpi.get();
        let toggle = (scaled(people_left(w) + 18, dpi) | (scaled(24, dpi) << 16)) as isize;
        for expected in [true, false] {
            ensure!(self.social_event(WM_LBUTTONDOWN, 0, toggle));
            ensure!(self.state.borrow().collapsed == expected);
            ensure!((self.state.borrow().end(w) == w) == expected);
        }
        self.open_inbox();
        let dc = GetDC(self.hwnd);
        let edit = self.child(CHAT);
        SendMessageW(self.hwnd, WM_CTLCOLORSTATIC, dc as usize, edit as isize);
        ensure!(GetBkColor(dc) == FIELD, "disabled chat background");
        ReleaseDC(self.hwnd, dc);
        ensure!(self.state.borrow().dm && IsWindowEnabled(self.child(CHAT)) == 0);
        self.open_dm("Ayşe".into());
        ensure!(IsWindowEnabled(self.child(CHAT)) != 0);
        SetWindowTextW(self.child(CHAT), w!("@ay"));
        SendMessageW(self.child(CHAT), EM_SETSEL, 3, 3);
        self.suggest();
        ensure!(self.mention_key(VK_RETURN));
        ensure!(text_of(self.child(CHAT)) == "@Ayşe ");
        for id in textbox::FIELDS {
            let hwnd = self.child(id);
            SetWindowTextW(hwnd, w!("Örnek metin"));
            textbox::select_all(hwnd);
            let sel = SendMessageW(hwnd, EM_GETSEL, 0, 0);
            ensure!(sel & 65535 == 0 && sel >> 16 == 11, "select all {id}");
            SetWindowTextW(hwnd, w!(""));
        }
        self.leave_inbox();
        ensure!(!self.state.borrow().dm && text_of(self.child(CHAT)).is_empty());
        Ok(())
    }
    pub(super) unsafe fn check_eye(&self) -> Result<()> {
        for id in [EYE, EYE2] {
            self.submit(id);
            ensure!(SendMessageW(self.child(eye_field(id)), EM_GETPASSWORDCHAR, 0, 0) == 0);
            self.submit(id);
            ensure!(SendMessageW(self.child(eye_field(id)), EM_GETPASSWORDCHAR, 0, 0) != 0);
        }
        Ok(())
    }
}
