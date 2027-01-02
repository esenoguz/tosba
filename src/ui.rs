//! Native Windows client. The window thread owns every control and GDI handle.
//! Network and media workers communicate only through the model channels.
#![allow(unsafe_op_in_unsafe_fn)]

mod adventure;
mod crew;
mod display;
mod handoff;
mod image_edit;
pub(crate) mod instance;
mod overlay;
mod panels;
mod photos;
mod picker;
mod posts;
mod presence;
use panels::Hover;
mod preferences;
mod social;
mod textbox;
use crate::wire::{Post, Role};
mod spaces;
mod tray;
use crate::model::{Action, Bridge, Event, Member, VoicePath};
use crate::settings;
use anyhow::{Context, Result, ensure};
use preferences::Prefs;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::sync::mpsc::TryRecvError;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{
            DRAWITEMSTRUCT, EM_SETCUEBANNER, EM_SETLIMITTEXT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
        },
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};
use windows_sys::core::w;

const NAME: i32 = 99;
const PASSWORD: i32 = 100;
const CONFIRM: i32 = 101;
const JOIN: i32 = 102;
const SWITCH_AUTH: i32 = 103;
const CHAT: i32 = 104;
const SEND: i32 = 105;
const VOICE: i32 = 106;
const MUTE: i32 = 107;
const SCREEN: i32 = 108;
const WIN_MIN: i32 = 109;
const WIN_MAX: i32 = 110;
const WIN_CLOSE: i32 = 111;
const GEAR: i32 = 112;
const SPACE_INPUT: i32 = 113;
const EYE: i32 = 114;
const EYE2: i32 = 115;
const CLIP: i32 = 116;
const READER: i32 = 117;
const DEAFEN: i32 = 118;
const MODAL_INSET: i32 = 26;
const CAPTION_WIDTH: i32 = 38;
const WINDOW_TOOLS: i32 = 8 + 3 * CAPTION_WIDTH + 10;
fn people_left(w: i32) -> i32 {
    w - WINDOW_TOOLS - 48
}
#[derive(Clone, Copy)]
enum Chrome {
    Login,
    Room { side: i32, dm: bool },
    Modal,
}
impl Chrome {
    fn inset(self) -> i32 {
        if matches!(self, Self::Modal) {
            MODAL_INSET
        } else {
            0
        }
    }
    fn bounds(self, w: i32, id: i32) -> RECT {
        let (y, height) = if matches!(self, Self::Modal) {
            (0, MODAL_INSET)
        } else {
            (9, 32)
        };
        rect(
            w - 8 - (WIN_CLOSE + 1 - id) * CAPTION_WIDTH,
            y,
            CAPTION_WIDTH,
            height,
        )
    }
    fn drag(self, x: i32, y: i32, w: i32) -> bool {
        match self {
            Self::Modal => y < MODAL_INSET && x < w - WINDOW_TOOLS,
            Self::Login => y < HEADER && x < w - WINDOW_TOOLS,
            Self::Room { side, dm } => {
                y < HEADER
                    && x >= side + 5
                    && x < if dm {
                        w - WINDOW_TOOLS
                    } else {
                        people_left(w) - 4
                    }
            }
        }
    }
}

const RAIL: i32 = 68;
const SIDE: i32 = RAIL + 232;
const HEADER: i32 = 50;
const AUTH_FIELDS: [(i32, &str); 3] = [
    (NAME, "Kullanıcı adı"),
    (PASSWORD, "Parola"),
    (CONFIRM, "Parolayı tekrar yaz"),
];
const AUTH_STEP: i32 = 72;
fn auth_card(width: i32, height: i32, register: bool) -> RECT {
    let h = if register { 408 + AUTH_STEP } else { 408 };
    rect((width - 392) / 2, (height - h) / 2, 392, h)
}
fn chat_end(width: i32) -> i32 {
    width - if width < 970 { 178 } else { 222 }
}

const fn rgb(hex: u32) -> COLORREF {
    ((hex & 255) << 16) | (hex & 0xff00) | (hex >> 16)
}

const BG: u32 = rgb(0x313338);
const PANEL: u32 = rgb(0x2b2d31);
const DEEP: u32 = rgb(0x1e1f22);
const DOCK: u32 = rgb(0x232428);
const FIELD: u32 = rgb(0x383a40);
const LINE: u32 = rgb(0x404249);
const TEXT: u32 = rgb(0xf2f3f5);
const MUTED: u32 = rgb(0xb5bac1);
const MINT: u32 = rgb(0x43cc88);
const BRAND: u32 = rgb(0x5865f2);
const RED: u32 = rgb(0xff7479);
const DANGER: u32 = rgb(0x512e35);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

fn scaled(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}

unsafe fn text_of(hwnd: HWND) -> String {
    let mut chars = vec![0; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
    let n = GetWindowTextW(hwnd, chars.as_mut_ptr(), chars.len() as i32);
    String::from_utf16_lossy(&chars[..n.max(0) as usize])
}

struct Fonts {
    display: HFONT,
    heading: HFONT,
    body: HFONT,
    strong: HFONT,
    small: HFONT,
    caption: HFONT,
    symbols: HFONT,
    edit: HFONT,
}

impl Fonts {
    unsafe fn new(dpi: i32) -> Self {
        let make = |size: i32, weight: u32, face| {
            CreateFontW(
                -size,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                face,
            )
        };
        let face = w!("Segoe UI");
        Self {
            display: make(26, FW_BOLD, face),
            heading: make(20, FW_SEMIBOLD, face),
            body: make(16, FW_NORMAL, face),
            strong: make(15, FW_SEMIBOLD, face),
            small: make(13, FW_SEMIBOLD, face),
            caption: make(11, FW_NORMAL, w!("Segoe MDL2 Assets")),
            symbols: make(16, FW_NORMAL, w!("Segoe MDL2 Assets")),
            edit: make(scaled(16, dpi), FW_NORMAL, face),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [
            self.display,
            self.heading,
            self.body,
            self.strong,
            self.small,
            self.caption,
            self.symbols,
            self.edit,
        ] {
            unsafe {
                DeleteObject(font);
            }
        }
    }
}

struct Message {
    post: Post,
    height: i32,
    grouped: bool,
}
impl Message {
    fn body(&self, mut r: RECT) -> RECT {
        if self.grouped {
            r.right -= 66;
        } else {
            r.top += 24;
        }
        r
    }
}
#[derive(Default)]
struct State {
    left_trim: i32,
    right_trim: i32,
    hovered: Hover,
    role: Role,
    admin: Vec<(String, Role)>,
    hit_rows: Vec<(i64, RECT)>,
    viewport: RECT,
    spaces: Vec<crate::wire::Space>,
    channels: Vec<crate::wire::Channel>,
    text_id: i64,
    dm: bool,
    peer: Option<String>,
    inbox: Vec<String>,
    unread: Vec<String>,
    tagged: Vec<i64>,
    side_scroll: i32,
    collapsed: bool,
    mentions: Vec<String>,
    choice: usize,

    active: i64,
    switching: bool,
    me: Option<String>,
    waiting: bool,
    register: bool,
    call: Option<(i64, String, Vec<Member>)>,
    members: Vec<Member>,
    messages: VecDeque<Message>,
    layout_key: (i32, i32),
    watching: bool,
    status: String,
    scroll: i32,
    max_scroll: i32,
}

impl State {
    fn online_count(&self) -> usize {
        self.members.iter().filter(|m| m.presence != crate::wire::Presence::Offline).count()
    }
    fn manages(&self) -> bool {
        matches!(self.role, Role::Owner | Role::Admin)
    }
    fn writable(&self) -> bool {
        !self.switching
            && if self.dm {
                self.peer.is_some()
            } else {
                self.role != Role::ReadOnly
            }
    }
    fn media(&self) -> &[Member] {
        self.call.as_ref().map_or(&self.members, |c| &c.2)
    }
    fn chat_own(&self) -> Option<&Member> {
        self.members
            .iter()
            .find(|m| Some(&m.name) == self.me.as_ref())
    }
    fn own(&self) -> Option<&Member> {
        self.media()
            .iter()
            .find(|m| Some(&m.name) == self.me.as_ref())
    }

    fn other_screen(&self) -> Option<&Member> {
        self.media()
            .iter()
            .find(|m| m.sharing && Some(&m.name) != self.me.as_ref())
    }

    fn button(&self, id: i32) -> (&'static str, &'static str, u32, u32) {
        let own = self.own();
        match id {
            JOIN if self.waiting => ("Bağlanıyor…", "", BRAND, TEXT),
            JOIN if self.register => ("Kayıt ol", "\u{e72a}", BRAND, TEXT),
            JOIN => ("Giriş yap", "\u{e72a}", BRAND, TEXT),
            SWITCH_AUTH if self.register => ("Hesabın var mı? Giriş yap", "", PANEL, rgb(0x9dbdff)),
            SWITCH_AUTH => ("Hesabın yok mu? Kayıt ol", "", PANEL, rgb(0x9dbdff)),
            SEND => ("Gönder", "\u{e724}", BRAND, TEXT),
            VOICE if own.is_some_and(|m| m.voice) => ("Sesten çık", "\u{e137}", DOCK, RED),
            VOICE => ("Sese katıl", "\u{e7f6}", PANEL, MUTED),
            DEAFEN if own.is_some_and(|m| m.deafened) => ("Kulaklığı aç", "\u{e7f6}", DANGER, RED),
            DEAFEN => ("Kulaklığı kapat", "\u{e7f6}", FIELD, TEXT),
            MUTE if own.is_some_and(|m| m.muted) => ("Mik. aç", "\u{e720}", DANGER, RED),
            MUTE => ("Sessize al", "\u{e74f}", FIELD, TEXT),
            SCREEN if own.is_some_and(|m| m.sharing) => ("Yayın menüsü", "\u{e70d}", DANGER, RED),
            SCREEN if self.watching => ("İzlemeyi bırak", "\u{e711}", FIELD, TEXT),
            SCREEN if self.other_screen().is_some() => ("Yayını izle", "\u{e768}", BRAND, TEXT),
            _ => ("Ekran paylaş", "\u{e7f4}", FIELD, TEXT),
        }
    }
}

struct Ui {
    chrome: Cell<Chrome>,
    divider: Cell<Option<bool>>,
    region_fallback: bool,
    adventure: RefCell<adventure::View>,
    bag:RefCell<adventure::View>,bag_hwnd:Cell<HWND>,bag_dpi:Cell<i32>,
    picker: RefCell<Option<picker::Picker>>,
    crew: RefCell<crew::Crew>,
    announcements: RefCell<crew::unique::Announcements>,
    overlay: RefCell<overlay::Overlay>,
    space_dialog: Cell<Option<spaces::Dialog>>,
    rail_hover: Cell<i64>,
    prefs: RefCell<Option<Prefs>>,
    session_password: RefCell<String>,
    taskbar_created: u32,
    in_tray: Cell<bool>,
    presence_menu: Cell<bool>,
    handoff: RefCell<Option<handoff::Bar>>,
    editor: RefCell<Option<image_edit::Editor>>,
    hwnd: HWND,
    bridge: Bridge,
    state: RefCell<State>,
    dpi: Cell<i32>,
    fonts: RefCell<Fonts>,
    voice_keys: Cell<[u32; 3]>,
    hover: Cell<HWND>,
}

impl Ui {
    unsafe fn child(&self, id: i32) -> HWND {
        GetDlgItem(self.hwnd, id)
    }

    unsafe fn create_controls(&self) -> Result<()> {
        for id in NAME..=DEAFEN {
            if textbox::FIELDS.contains(&id) {
                textbox::create(self.hwnd, id)?;
                continue;
            }
            let style = BS_OWNERDRAW;
            let class = w!("BUTTON");
            let hwnd = CreateWindowExW(
                0,
                class,
                match id {
                    CLIP => w!("Dosya gönder (20 MB)"),
                    EYE | EYE2 => w!("Parolayı göster"),
                    GEAR => w!("Kullanıcı ayarları"),
                    WIN_MIN => w!("Simge durumuna küçült"),
                    WIN_MAX => w!("Ekranı kapla"),
                    WIN_CLOSE => w!("Kapat"),
                    _ => w!(""),
                },
                WS_CHILD
                    | (if id < WIN_MIN || id == GEAR || id >= SPACE_INPUT {
                        WS_TABSTOP
                    } else {
                        0
                    })
                    | style as u32,
                0,
                0,
                0,
                0,
                self.hwnd,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            ensure!(!hwnd.is_null(), "Windows denetimi oluşturulamadı ({id})");
        }
        let options = settings::get();
        SetWindowTextW(self.child(NAME), wide(&options.name).as_ptr());
        if options.remember {
            SetWindowTextW(
                self.child(PASSWORD),
                wide(&settings::remembered_password()).as_ptr(),
            );
        }
        self.apply_font();
        self.refresh_buttons();
        self.layout();
        Ok(())
    }

    unsafe fn apply_font(&self) {
        let f = self.fonts.borrow();
        for id in textbox::FIELDS {
            textbox::font(self.child(id), if id == READER { f.body } else { f.edit });
        }
    }
    unsafe fn size(&self) -> (i32, i32) {
        let mut bounds = RECT::default();
        GetClientRect(self.hwnd, &mut bounds);
        let dpi = self.dpi.get();
        (
            (bounds.right * 96 + dpi / 2) / dpi,
            ((bounds.bottom - scaled(self.chrome.get().inset(), dpi)) * 96 + dpi / 2) / dpi,
        )
    }

    unsafe fn layout(&self) {
        self.hide_reader();
        let mode = if self.editor.borrow().is_some()
            || self.space_dialog.get().is_some()
            || self.picker.borrow().is_some()
            || self.adventure.borrow().open
            || self.prefs.borrow().is_some()
        {
            Chrome::Modal
        } else {
            let s = self.state.borrow();
            if s.me.is_some() {
                Chrome::Room {
                    side: s.side(),
                    dm: s.dm,
                }
            } else {
                Chrome::Login
            }
        };
        self.chrome.set(mode);
        let (width, height) = self.size();
        let dpi = self.dpi.get();
        let connected = self.state.borrow().me.is_some();
        let register = self.state.borrow().register;
        let card = auth_card(width, height, register);
        let (x, y) = (card.left, card.top);
        let side = self.state.borrow().side();
        let end = self.state.borrow().end(width);
        for id in WIN_MIN..=WIN_CLOSE {
            let child = self.child(id);
            let r = mode.bounds(width, id);
            MoveWindow(
                child,
                scaled(r.left, dpi),
                scaled(r.top, dpi),
                scaled(r.right, dpi) - scaled(r.left, dpi),
                scaled(r.bottom, dpi) - scaled(r.top, dpi),
                1,
            );
            ShowWindow(child, SW_SHOWNA);
            InvalidateRect(child, null(), 0);
        }
        let max = self.child(WIN_MAX);
        SetWindowTextW(
            max,
            if IsZoomed(self.hwnd) != 0 {
                w!("Önceki boyut")
            } else {
                w!("Ekranı kapla")
            },
        );
        InvalidateRect(max, null(), 0);
        let controls = [
            (NAME, rect(x + 46, y + 122, 300, 23)),
            (PASSWORD, rect(x + 46, y + 122 + AUTH_STEP, 264, 23)),
            (CONFIRM, rect(x + 46, y + 122 + 2 * AUTH_STEP, 264, 23)),
            (EYE, rect(x + 318, y + 118 + AUTH_STEP, 36, 32)),
            (EYE2, rect(x + 318, y + 118 + AUTH_STEP * 2, 36, 32)),
            (JOIN, rect(x + 32, card.bottom - 166, 328, 42)),
            (SWITCH_AUTH, rect(x + 32, card.bottom - 116, 328, 36)),
            (CLIP, rect(side + 22, height - 59, 34, 36)),
            (CHAT, rect(side + 62, height - 53, end - side - 129, 24)),
            (SEND, rect(end - 60, height - 59, 36, 36)),
            (VOICE, rect(side - 54, height - 127, 44, 29)),
            (MUTE, rect(side - 115, height - 46, 34, 36)),
            (DEAFEN, rect(side - 80, height - 46, 34, 36)),
            (SCREEN, rect(RAIL + 10, height - 96, side - RAIL - 20, 34)),
        ];
        let tab = self.prefs.borrow().as_ref().map(|p| p.tab);
        let dialog = self.space_dialog.get();
        let picking = self.adventure.borrow().open
            || self.picker.borrow().is_some()
            || self.editor.borrow().is_some();
        self.position_dialog(width, height, dpi);
        let gear = self.child(GEAR);
        let (gx, gy) = if connected {
            (side - 44, height - 46)
        } else {
            (x + 345, y + 11)
        };
        MoveWindow(
            gear,
            scaled(gx, dpi),
            scaled(mode.inset() + gy, dpi),
            scaled(36, dpi),
            scaled(36, dpi),
            1,
        );
        ShowWindow(
            gear,
            if !picking && dialog.is_none() && tab.is_none() {
                SW_SHOWNA
            } else {
                SW_HIDE
            },
        );
        for (id, mut r) in controls {
            if tab == Some(0) && id == NAME {
                r = preferences::name_rect(width, height);
            }
            let child = self.child(id);
            let visible = ((CHAT..=SCREEN).contains(&id) || matches!(id, CLIP | DEAFEN))
                == connected
                && (!matches!(id, CONFIRM | EYE2) || register)
                && (id != VOICE || self.state.borrow().own().is_some_and(|m| m.voice));
            if !(self.presence_menu.get() && matches!(id, VOICE | SCREEN))
                && !picking
                && dialog.is_none()
                && tab.map_or(visible, |t| t == 0 && id == NAME)
            {
                MoveWindow(
                    child,
                    scaled(r.left, dpi),
                    scaled(mode.inset(), dpi) + scaled(r.top, dpi),
                    scaled((r.right - r.left).max(1), dpi),
                    scaled(r.bottom - r.top, dpi),
                    1,
                );
                ShowWindow(child, SW_SHOWNA);
            } else {
                ShowWindow(child, SW_HIDE);
            }
        }
        InvalidateRect(self.hwnd, null(), 0);
    }

    unsafe fn refresh_buttons(&self) {
        let state = self.state.borrow();
        for id in [JOIN, SWITCH_AUTH, SEND, VOICE, MUTE, DEAFEN, SCREEN] {
            let hwnd = self.child(id);
            let label = state.button(id).0;
            if text_of(hwnd) != label {
                SetWindowTextW(hwnd, wide(label).as_ptr());
                InvalidateRect(hwnd, null(), 0);
            }
            let enabled = match id {
                JOIN | SWITCH_AUTH => !state.waiting,
                SEND => state.writable() && IsWindowEnabled(self.child(CHAT)) != 0,
                MUTE => state
                    .own()
                    .is_some_and(|m| m.voice && !m.deafened && !m.server_muted),
                DEAFEN => state.own().is_some_and(|m| m.voice),
                _ => true,
            };
            if (IsWindowEnabled(hwnd) != 0) != enabled {
                EnableWindow(hwnd, enabled as i32);
                InvalidateRect(hwnd, null(), 0);
            }
        }
    }

    unsafe fn status(&self, text: &str) {
        self.state.borrow_mut().status = text.to_owned();
        InvalidateRect(self.hwnd, null(), 0);
    }

    unsafe fn sync_voice_keys(&self) {
        let enabled =
            self.state.borrow().own().is_some_and(|m| m.voice) && self.prefs.borrow().is_none();
        let keys = if enabled {
            let cfg = settings::get();
            [cfg.mute_key, cfg.deafen_key, cfg.leave_key]
        } else {
            [0; 3]
        };
        if self.voice_keys.get() == keys {
            return;
        }
        for i in 0..3 {
            UnregisterHotKey(self.hwnd, 0x2a20 + i);
        }
        self.voice_keys.set(keys);
        for (i, k) in keys.into_iter().enumerate() {
            if k != 0
                && RegisterHotKey(
                    self.hwnd,
                    0x2a20 + i as i32,
                    MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                    k,
                ) == 0
            {
                self.status(&format!(
                    "Ctrl + Shift + {} başka bir uygulamada kullanılıyor.",
                    preferences::key_name(k)
                ));
            }
        }
    }
    unsafe fn submit(&self, id: i32) {
        if self.adventure.borrow().open
            || self.picker.borrow().is_some()
            || self.space_dialog.get().is_some()
            || self.state.borrow().switching
        {
            return;
        }
        if id == GEAR {
            self.open_preferences();
            return;
        }
        if self.prefs.borrow().is_some() {
            return;
        }
        let connected = self.state.borrow().me.is_some();
        if matches!(id, EYE | EYE2) && !connected {
            self.password_eye(id, false);
            return;
        }
        if id == CLIP && connected {
            self.pick_upload();
            return;
        }
        if connected != (id >= CHAT) || IsWindowEnabled(self.child(id)) == 0 {
            return;
        }
        let action = match id {
            SWITCH_AUTH => {
                self.mask_passwords();
                let register = !self.state.borrow().register;
                self.state.borrow_mut().register = register;
                self.status("");
                SetWindowTextW(self.child(CONFIRM), w!(""));
                let saved = if !register && settings::get().remember {
                    settings::remembered_password()
                } else {
                    String::new()
                };
                SetWindowTextW(self.child(PASSWORD), wide(&saved).as_ptr());
                self.refresh_buttons();
                self.layout();
                SetFocus(self.child(NAME));
                return;
            }
            JOIN => {
                let name = text_of(self.child(NAME)).trim().to_owned();
                let password = text_of(self.child(PASSWORD));
                let register = self.state.borrow().register;
                if name.is_empty()
                    || name.chars().count() > 20
                    || !name
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
                {
                    self.status("Adında 1–20 harf, rakam, _ veya - kullan.");
                    SetFocus(self.child(NAME));
                    return;
                }
                if password.chars().all(char::is_whitespace) {
                    self.status("Parolanı yaz. Yalnızca boşluk kullanamazsın.");
                    SetFocus(self.child(PASSWORD));
                    return;
                }
                let len = password.chars().count();
                if len > 128 || (register && len < 10) {
                    self.status("Parolan 10–128 karakter olmalı.");
                    SetFocus(self.child(PASSWORD));
                    return;
                }
                if register && text_of(self.child(CONFIRM)) != password {
                    self.status("Parolalar eşleşmiyor. Tekrar yaz.");
                    SetFocus(self.child(CONFIRM));
                    return;
                }
                *self.session_password.borrow_mut() = password.clone();
                Action::Login {
                    name,
                    password,
                    register,
                }
            }
            SEND => {
                let text = text_of(self.child(CHAT)).trim().to_owned();
                if text.is_empty() {
                    SetFocus(self.child(CHAT));
                    return;
                }
                if text.chars().count() > 1000 {
                    self.status("En fazla 1000 karakter gönderebilirsin.");
                    return;
                }
                {
                    let s = self.state.borrow();
                    if s.dm {
                        let Some(to) = s.peer.clone() else { return };
                        Action::Direct { to, text }
                    } else {
                        Action::Send(text)
                    }
                }
            }
            VOICE => Action::Voice(!self.state.borrow().own().is_some_and(|m| m.voice)),
            DEAFEN => Action::Deafen(!self.state.borrow().own().is_some_and(|m| m.deafened)),
            MUTE => Action::Mute(!self.state.borrow().own().is_some_and(|m| m.muted)),
            SCREEN => {
                let state = self.state.borrow();
                if state.own().is_some_and(|m| m.sharing) {
                    drop(state);
                    self.sharing_menu();
                    return;
                } else if state.watching || state.other_screen().is_some() {
                    Action::Watch(!state.watching)
                } else {
                    drop(state);
                    self.open_picker();
                    return;
                }
            }
            _ => return,
        };
        if self.bridge.actions.send(action).is_err() {
            if id == JOIN {
                self.session_password.borrow_mut().clear();
            }
            self.status("Bağlantı kesildi. Tosba’yı yeniden aç.");
            return;
        }
        if id == JOIN {
            self.state.borrow_mut().waiting = true;
            self.status("");
            self.refresh_buttons();
        } else if id == SEND {
            self.state.borrow_mut().scroll = 0;
            SetWindowTextW(self.child(CHAT), w!(""));
            SetFocus(self.child(CHAT));
            self.status("");
        }
    }

    unsafe fn updates(&self) {
        let mut changed = false;
        let mut buttons = false;
        let mut page = false;
        let mut creation = false;
        let mut changed_space = false;
        let mut space_reply = false;
        let mut context = false;
        let mut permissions = false;
        let mut posts_changed = false;
        let mut state = self.state.borrow_mut();
        for _ in 0..256 {
            let event = match self.bridge.events.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    KillTimer(self.hwnd, 1);
                    Event::Disconnected("Bağlantı kapandı. Tosba’yı yeniden aç.".into())
                }
            };
            // Battle frames are painted by Crew on its own clock.
            changed |= match &event {
                Event::Battle(_) => false,
                Event::Profile(_) => self.adventure.borrow().open,
                _ => true,
            };
            match event {
                Event::Admin { space, members } => {
                    if state.active == space {
                        state.admin = members;
                    }
                }
                Event::Role { space, role } => {
                    if state.active == space && state.role != role {
                        state.role = role;
                        if !state.manages() {
                            state.admin.clear();
                        }
                        permissions = true;
                        buttons = true;
                    }
                }
                Event::Deleted(id) => {
                    state.messages.retain(|m| m.post.id != id);
                    state.hit_rows.retain(|(mid, _)| *mid != id);
                    posts_changed = true;
                }
                Event::Membership(items) => state.spaces = items,
                Event::Channels { items, active } => {
                    state.channels = items;
                    if state.text_id != active {
                        state.text_id = active;
                        if !state.dm {
                            state.clear_chat();
                            context = true;
                        }
                    }
                }
                Event::Mention(id) => {
                    if !state.tagged.contains(&id) {
                        state.tagged.push(id);
                    }
                }
                Event::TextReady(active) => {
                    state.tagged.retain(|id| *id != active);
                    state.text_id = active;
                    if !state.dm {
                        state.clear_chat();
                        context = true;
                    }
                }
                Event::Inbox(names) => {
                    state.inbox = names;
                }
                Event::DmHistory { peer, items } => {
                    if state.dm && state.peer.as_ref() == Some(&peer) {
                        state.clear_chat();
                        posts_changed = true;
                        for post in items {
                            state.append_message(post);
                        }
                    }
                }
                Event::Whisper { from, to, at } => {
                    self.crew
                        .borrow_mut()
                        .shared_whisper(state.media(), &from, &to, at)
                }
                Event::Direct { peer, post } => {
                    if state.dm && state.peer.as_ref() == Some(&peer) {
                        state.append_message(post);
                        posts_changed = true;
                    } else if state.me.as_ref() != Some(&post.name) && !state.unread.contains(&peer)
                    {
                        state.unread.push(peer.clone());
                    }
                    state.inbox.retain(|n| n != &peer);
                    state.inbox.insert(0, peer);
                }
                Event::Spaces { active, items } => {
                    let switched = state.active != 0 && active != state.active;
                    if switched {
                        state.role = Role::Member;
                        state.admin.clear();
                        state.dm = false;
                        state.peer = None;
                        state.side_scroll = 0;
                        state.tagged.clear();
                        state.text_id = 0;
                        context = true;
                        state.messages.clear();
                        if state.call.is_none()
                            && (state.own().is_some_and(|m| m.voice || m.sharing) || state.watching)
                        {
                            let name = state
                                .own()
                                .map(|m| state.channel(m.voice_channel, true).to_owned())
                                .unwrap_or_default();
                            let old = std::mem::take(&mut state.members);
                            state.call = Some((state.active, name, old));
                        } else {
                            state.members.clear();
                        }
                        state.channels.clear();
                        state.scroll = 0;
                        state.max_scroll = 0;
                        state.status = String::new();
                        photos::clear();
                        self.overlay.borrow_mut().invalidate();
                        self.space_dialog.set(None);
                        changed_space = true;
                    }
                    if state.switching {
                        space_reply = true;
                    }
                    state.active = active;
                    state.spaces = items;
                    state.switching = false;
                }
                Event::Photos(items) => {
                    photos::store(items);
                    self.overlay.borrow_mut().invalidate();
                }
                Event::Connected { name } => {
                    self.crew.borrow_mut().reset();
                    self.space_dialog.set(None);
                    photos::clear();
                    *state = State {
                        me: Some(name),
                        switching: true,
                        ..State::default()
                    };
                    page = true;
                }
                Event::Disconnected(reason) => {
                    self.close_inventory();
                    self.announcements.replace(Default::default());
                    self.adventure.replace(Default::default());
                    self.crew.borrow_mut().reset();
                    self.space_dialog.set(None);
                    photos::clear();
                    let register = state.register;
                    *state = State {
                        status: reason,
                        register,
                        ..State::default()
                    };
                    page = true;
                    break;
                }
                Event::Status(status) => state.status = status,
                Event::Profile(profile) => {
                    self.inventory_profile(&profile);
                    let mut view = self.adventure.borrow_mut();
                    if let Some(old) = view.hero()
                        && old.incarnation == profile.hero.incarnation
                        && old.class == profile.hero.class
                        && old.opened < profile.hero.opened
                        && let Some(it) = profile.hero.items.iter().find(|it| !old.items.iter().any(|o| o.id == it.id))
                    {
                        self.crew.borrow_mut().show_reward(it.clone(), profile.hero.class);
                    }
                    self.crew.borrow_mut().loot_class = profile.hero.class;
                    let was_open = view.open;
                    view.update(profile);
                    if !self.bag_hwnd.get().is_null() || (!settings::get().crew && !settings::get().rpg) { view.open = false; }
                    creation |= !was_open && view.open;
                }
                Event::Battle(mut b) => if let Some(drop)=b.unique.take(){self.announcements.borrow_mut().push(&self.crew.borrow(),b.at,drop);}else{self.crew.borrow_mut().battle(b)},
                Event::Scene(scene) => self.crew.borrow_mut().cue(scene),
                Event::Expression { name, at, level } => {
                    self.crew.borrow_mut().expression(name, at, level)
                }
                Event::Clock(ms, when) => self.crew.borrow_mut().clock(ms, when),
                Event::Browsing {
                    space,
                    channel,
                    chat,
                    media,
                } => {
                    state.call = Some((space, channel, media));
                    state.members = chat;
                    buttons = true;
                }
                Event::Members(list) => {
                    state.call = None;
                    state.members = list;
                    buttons = true;
                }
                Event::Past(post) => {
                    if !state.dm {
                        state.append_message(post);
                        posts_changed = true;
                    }
                }
                Event::Message(post) => {
                    if state.dm {
                        continue;
                    }
                    if state.call.is_none() && !post.text.is_empty() {
                        self.crew.borrow_mut().message(
                            &state.members,
                            state.me.as_deref(),
                            &post.name,
                            &post.text,
                        );
                    }
                    state.append_message(post);
                    posts_changed = true;
                }
                Event::Watching(active) => {
                    state.watching = active;
                    buttons = true;
                }
            }
        }
        let connected = state.me.is_some();
        drop(state);
        if page || changed_space {
            self.editor.borrow_mut().take();
            self.presence_menu.set(false);
        }
        if self.picker.borrow().is_some()
            && (page || changed_space || self.state.borrow().media().iter().any(|m| m.sharing))
        {
            self.dismiss_picker();
        }
        if space_reply || page {
            self.chat_enabled();
            EnableWindow(self.child(SPACE_INPUT), 1);
        }
        if posts_changed {
            self.hide_reader();
        }
        if permissions {
            self.chat_enabled();
        }
        if context || page || changed_space {
            self.update_chat();
        }
        if changed_space {
            SetWindowTextW(self.child(CHAT), w!(""));
            SetWindowTextW(self.child(SPACE_INPUT), w!(""));
            self.layout();
            SetFocus(self.child(CHAT));
        }
        if page {
            self.mask_passwords();
            SetWindowTextW(self.child(CHAT), w!(""));
            if connected {
                let mut p = (*settings::get()).clone();
                let current = self.state.borrow().me.clone();
                if let Some(name) = current {
                    if name != p.name || p.remember {
                        p.name = name.clone();
                        if let Err(e) = settings::save(p, &self.session_password.borrow()) {
                            self.status(&format!("Ayarlar kaydedilemedi. {e}"));
                        }
                    }
                    if self.prefs.borrow().is_none() {
                        SetWindowTextW(self.child(NAME), wide(&name).as_ptr());
                    }
                }
                SetWindowTextW(self.child(PASSWORD), w!(""));
                SetWindowTextW(self.child(CONFIRM), w!(""));
            }
            if !connected {
                self.session_password.borrow_mut().clear();
                if !self.state.borrow().register
                    && settings::get().remember
                    && text_of(self.child(PASSWORD)).is_empty()
                {
                    SetWindowTextW(
                        self.child(PASSWORD),
                        wide(&settings::remembered_password()).as_ptr(),
                    );
                }
            }
            self.layout();
            if self.prefs.borrow().is_none() {
                SetFocus(self.child(if connected { CHAT } else { PASSWORD }));
            }
        }
        if creation && connected {
            self.presence_menu.set(false);
            self.layout();
            SetFocus(self.hwnd);
            changed = true;
        }
        if page || buttons {
            let visible = self.state.borrow().own().is_some_and(|m| m.voice);
            if visible != (IsWindowVisible(self.child(VOICE)) != 0)
                && self.prefs.borrow().is_none()
                && !self.adventure.borrow().open
                && self.space_dialog.get().is_none()
                && self.picker.borrow().is_none()
            {
                self.layout();
            }
            self.refresh_buttons();
        }
        if changed {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    unsafe fn scroll(&self, change: i32) {
        self.hide_reader();
        let mut state = self.state.borrow_mut();
        state.scroll = (state.scroll + change).clamp(0, state.max_scroll);
        drop(state);
        InvalidateRect(self.hwnd, null(), 0);
    }
}

unsafe fn canvas(dc: HDC, dpi: i32) {
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 96, 96, null_mut());
    SetViewportExtEx(dc, dpi, dpi, null_mut());
    SetBkMode(dc, TRANSPARENT as i32);
    SelectObject(dc, GetStockObject(NULL_PEN));
    SelectObject(dc, GetStockObject(DC_BRUSH));
}

unsafe fn panel(dc: HDC, r: RECT, color: u32, radius: i32) {
    SetDCBrushColor(dc, color);
    if radius == 0 {
        FillRect(dc, &r, GetStockObject(DC_BRUSH));
    } else {
        RoundRect(dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
    }
}

unsafe fn draw(dc: HDC, font: HFONT, color: u32, text: &str, mut r: RECT, flags: u32) -> i32 {
    if text.is_empty() {
        return 0;
    }
    SelectObject(dc, font);
    SetTextColor(dc, color);
    let chars = wide(text);
    DrawTextW(dc, chars.as_ptr(), -1, &mut r, flags | DT_NOPREFIX)
}

const LINE_TEXT: u32 = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
const WRAP: u32 = DT_WORDBREAK | DT_EDITCONTROL;

unsafe fn logo(dc: HDC, fonts: &Fonts, x: i32, y: i32) {
    DrawIconEx(
        dc,
        x,
        y,
        LoadIconW(GetModuleHandleW(null()), 1 as _),
        36,
        36,
        0,
        null_mut(),
        DI_NORMAL,
    );
    draw(
        dc,
        fonts.display,
        TEXT,
        "Tosba",
        rect(x + 47, y - 2, 105, 38),
        LINE_TEXT,
    );
}

unsafe fn avatar(dc: HDC, fonts: &Fonts, name: &str, x: i32, y: i32, size: i32) {
    if photos::draw_cached(dc, name, x, y, size) {
        return;
    }
    let backgrounds = [
        rgb(0x16866e),
        BRAND,
        rgb(0x337abc),
        rgb(0xb74972),
        rgb(0xb85b34),
    ];
    let seed = name
        .bytes()
        .fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    let initial = name
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let bounds = rect(x, y, size, size);
    panel(dc, bounds, backgrounds[seed % backgrounds.len()], size / 2);
    draw(
        dc,
        fonts.strong,
        TEXT,
        &initial,
        bounds,
        LINE_TEXT | DT_CENTER,
    );
}

unsafe fn input_frame(dc: HDC, r: RECT, focused: bool) {
    panel(dc, r, if focused { BRAND } else { LINE }, 12);
    panel(
        dc,
        rect(
            r.left + 1,
            r.top + 1,
            r.right - r.left - 2,
            r.bottom - r.top - 2,
        ),
        FIELD,
        11,
    );
}

impl Ui {
    unsafe fn login(&self, dc: HDC, fonts: &Fonts, state: &State, width: i32, height: i32) {
        let card = auth_card(width, height, state.register);
        let (x, y) = (card.left, card.top);
        panel(dc, rect(0, 0, width + 1, height + 1), BG, 0);
        panel(dc, card, LINE, 14);
        panel(dc, rect(x + 1, y + 1, 390, card.bottom - y - 2), PANEL, 13);
        logo(dc, fonts, x + 137, y + 17);
        let hint = if state.register {
            "Bir kullanıcı adı ve 10–128 karakterlik parola seç."
        } else {
            "İlk kez mi geliyorsun? Önce kayıt ol."
        };
        draw(
            dc,
            fonts.small,
            MUTED,
            hint,
            rect(x + 16, y + 58, 360, 23),
            LINE_TEXT | DT_CENTER,
        );
        for (index, (id, label)) in AUTH_FIELDS.into_iter().enumerate() {
            if id == CONFIRM && !state.register {
                continue;
            }
            let offset = 90 + index as i32 * AUTH_STEP;
            draw(
                dc,
                fonts.strong,
                TEXT,
                label,
                rect(x + 32, y + offset, 328, 22),
                LINE_TEXT,
            );
            input_frame(
                dc,
                rect(x + 32, y + offset + 24, 328, 40),
                GetFocus() == self.child(id),
            );
        }
        draw(
            dc,
            fonts.small,
            RED,
            &state.status,
            rect(x + 32, card.bottom - 70, 328, 58),
            WRAP | DT_END_ELLIPSIS,
        );
    }

    unsafe fn room(&self, dc: HDC, fonts: &Fonts, state: &mut State, width: i32, height: i32) {
        let side = state.side();
        let end = state.end(width);
        let own = state.own();
        let voice = own.is_some_and(|m| m.voice);
        let remote = state.call.as_ref().map(|(space, channel, _)| {
            let name = state
                .spaces
                .iter()
                .find(|s| s.id == *space)
                .map_or("Sunucu", |s| s.name.as_str());
            format!("{name} / {channel}")
        });
        let left = RAIL + 16;
        let dock = height - 129;
        panel(dc, rect(0, 0, RAIL, height), DEEP, 0);
        panel(
            dc,
            rect(RAIL, HEADER, side - RAIL, height - HEADER),
            PANEL,
            0,
        );
        panel(dc, rect(RAIL, HEADER - 1, width - RAIL, 1), DEEP, 0);
        self.rail(dc, fonts, state, height);
        self.sidebar(dc, fonts, state, height);
        // Persistent call controls and current user
        panel(dc, rect(RAIL, dock, side - RAIL, 129), DOCK, 0);
        let signal = if voice { MINT } else { MUTED };
        for i in 0..3 {
            panel(
                dc,
                rect(left + 5 * i, dock + 20 - 4 * i, 3, 4 + i * 4),
                signal,
                1,
            );
        }
        draw(
            dc,
            fonts.strong,
            signal,
            if let Some(label) = remote.as_deref() {
                label
            } else if voice {
                state.channel(own.unwrap().voice_channel, true)
            } else {
                "Ses kanalında değilsin"
            },
            rect(
                left + 22,
                dock,
                side - left - if voice { 72 } else { 26 },
                33,
            ),
            LINE_TEXT,
        );
        panel(dc, rect(RAIL, height - 56, side - RAIL, 1), DEEP, 0);
        if let Some(me) = &state.me {
            let presence = state.own().map(|m| m.presence).unwrap_or_default();
            avatar(dc, fonts, me, RAIL + 9, height - 44, 32);
            panel(dc, rect(RAIL + 30, height - 23, 13, 13), DOCK, 7);
            panel(dc, rect(RAIL + 32, height - 21, 9, 9), presence.color(), 5);
            draw(
                dc,
                fonts.strong,
                TEXT,
                me,
                rect(RAIL + 48, height - 48, (side - RAIL - 165).max(0), 22),
                LINE_TEXT,
            );
            draw(
                dc,
                fonts.small,
                MUTED,
                presence.label(),
                rect(RAIL + 48, height - 27, (side - RAIL - 165).max(0), 17),
                LINE_TEXT,
            );
        }
        let live = state.media().iter().find(|m| m.sharing);
        self.social_header(dc, fonts, state, width);
        let status = if self.hover.get() == self.child(CLIP) {
            "Dosya gönder · En fazla 20 MB"
        } else if self.hover.get() == self.child(VOICE) {
            "Sesten çık"
        } else if self.hover.get() == self.child(SCREEN)
            && !state.watching
            && !own.is_some_and(|m| m.sharing)
        {
            if live.is_some() {
                "Yayın ayrı bir pencerede açılır."
            } else {
                "Ekranını veya bir pencereyi seç."
            }
        } else {
            state.status.as_str()
        };
        let extra = if status.is_empty() { 0 } else { 42 };
        draw(
            dc,
            fonts.small,
            MUTED,
            status,
            rect(side + 18, height - 113, end - side - 36, 40),
            WRAP | DT_END_ELLIPSIS,
        );
        panel(
            dc,
            rect(side + 16, height - 65, end - side - 32, 48),
            FIELD,
            9,
        );
        self.history(
            dc,
            fonts,
            state,
            rect(
                side + 17,
                HEADER + 14,
                end - side - 36,
                height - HEADER - 90 - extra,
            ),
        );
        self.social_panels(dc, fonts, state, width, height);
        if self.presence_menu.get() {
            self.paint_presence(dc, fonts, state, height);
        }
    }

    unsafe fn history(&self, dc: HDC, fonts: &Fonts, state: &mut State, r: RECT) {
        state.hit_rows.clear();
        state.viewport = r;
        let width = r.right - r.left;
        let height = r.bottom - r.top;
        if height <= 0 || width <= 60 {
            return;
        }
        if state.messages.is_empty() {
            let y = r.bottom - 140;
            panel(dc, rect(r.left, y, 60, 60), LINE, 30);
            draw(
                dc,
                fonts.display,
                TEXT,
                if state.dm { "@" } else { "#" },
                rect(r.left, y, 60, 60),
                LINE_TEXT | DT_CENTER,
            );
            draw(
                dc,
                fonts.heading,
                TEXT,
                &state.greeting(),
                rect(r.left, y + 68, width, 32),
                LINE_TEXT,
            );
            draw(
                dc,
                fonts.body,
                MUTED,
                if state.dm && state.peer.is_none() {
                    "Soldan bir kişi seç."
                } else {
                    "İlk mesajı sen gönder."
                },
                rect(r.left, y + 103, width, 26),
                LINE_TEXT,
            );
            return;
        }
        let saved = SaveDC(dc);
        IntersectClipRect(dc, r.left, r.top, r.right + 15, r.bottom);
        let body_width = width - 48;
        // Voice activity repaints the room frequently. Remeasure only new
        // messages, or the whole history after a width or DPI change.
        let layout_key = (body_width, self.dpi.get());
        let resized = state.layout_key != layout_key;
        state.layout_key = layout_key;
        let mut total = 0;
        let mut previous = None;
        for message in &mut state.messages {
            let grouped = previous == Some(&message.post.name);
            previous = Some(&message.post.name);
            if !grouped && total > 0 {
                total += 12;
            }
            if resized || message.height == 0 || grouped != message.grouped {
                message.grouped = grouped;
                let body = message.body(rect(0, 0, body_width, height));
                let lines = draw(
                    dc,
                    fonts.body,
                    TEXT,
                    &message.post.text,
                    rect(0, 0, body.right, height),
                    WRAP | DT_CALCRECT,
                );
                let row = body.top
                    + 4
                    + if message.post.file.is_some() {
                        52
                    } else {
                        lines.max(20)
                    };
                if message.height == 0 && state.scroll > 0 {
                    state.scroll += row + if !grouped && total > 0 { 12 } else { 0 };
                }
                message.height = row;
            }
            total += message.height;
        }
        state.max_scroll = (total - height).max(0);
        state.scroll = state.scroll.min(state.max_scroll);
        let mut y = r.top - state.max_scroll + state.scroll;
        for (index, message) in state.messages.iter().enumerate() {
            if index > 0 && !message.grouped {
                y += 12;
            }
            let name = &message.post.name;
            let row = message.height;
            if y >= r.bottom {
                break;
            }
            if y + row > r.top {
                let bounds = rect(r.left + 48, y, body_width, row);
                state.hit_rows.push((message.post.id, bounds));
                if !state.dm
                    && state
                        .me
                        .as_ref()
                        .is_some_and(|me| social::mentions(&message.post.text, me))
                {
                    panel(dc, rect(r.left, y, width, row), rgb(0x39343c), 7);
                    panel(dc, rect(r.left, y, 3, row), rgb(0xf2bd58), 2);
                }
                if !message.grouped {
                    avatar(dc, fonts, name, r.left, y + 2, 38);
                    let color = if state.me.as_ref() == Some(name) {
                        rgb(0xb5baff)
                    } else {
                        TEXT
                    };
                    draw(
                        dc,
                        fonts.strong,
                        color,
                        name,
                        rect(r.left + 48, y, (body_width - 69).max(10), 21),
                        LINE_TEXT,
                    );
                }
                self.post_body(dc, fonts, state, message, bounds);
            }
            y += row;
        }
        if state.max_scroll > 0 {
            let thumb = (height * height / total).max(18);
            let offset = ((height - thumb) as i64 * (state.max_scroll - state.scroll) as i64
                / state.max_scroll as i64) as i32;
            panel(dc, rect(r.right + 10, r.top + offset, 4, thumb), LINE, 2);
        }
        RestoreDC(dc, saved);
    }

    unsafe fn caption_button(
        &self,
        dc: HDC,
        fonts: &Fonts,
        mode: Chrome,
        id: i32,
        r: RECT,
        hot: bool,
        pressed: bool,
    ) {
        let bg = match (id, hot, pressed) {
            (WIN_CLOSE, _, true) => rgb(0xc42b35),
            (WIN_CLOSE, true, _) => rgb(0xda373c),
            (_, _, true) => LINE,
            (_, true, _) => FIELD,
            _ => BG,
        };
        panel(dc, rect(0, 0, r.right + 1, r.bottom + 1), bg, 0);
        let icon = match id {
            WIN_MIN => "\u{e921}",
            WIN_MAX if IsZoomed(self.hwnd) != 0 => "\u{e923}",
            WIN_MAX => "\u{e922}",
            _ => "\u{e8bb}",
        };
        draw(
            dc,
            fonts.caption,
            if hot || matches!(mode, Chrome::Login) {
                TEXT
            } else {
                MUTED
            },
            icon,
            r,
            LINE_TEXT | DT_CENTER,
        );
    }
    unsafe fn button(&self, item: &DRAWITEMSTRUCT) {
        let id = item.CtlID as i32;
        let dc = item.hDC;
        let saved = SaveDC(dc);
        let dpi = self.dpi.get();
        canvas(dc, dpi);
        let r = rect(
            0,
            0,
            (item.rcItem.right * 96 + dpi / 2) / dpi,
            (item.rcItem.bottom * 96 + dpi / 2) / dpi,
        );
        if id == CLIP {
            panel(dc, r, FIELD, 0);
            let hot = self.hover.get() == item.hwndItem || item.itemState & ODS_FOCUS != 0;
            panel(dc, rect(5, 6, 24, 24), if hot { TEXT } else { MUTED }, 12);
            panel(dc, rect(10, 17, 14, 2), FIELD, 1);
            panel(dc, rect(16, 11, 2, 14), FIELD, 1);
            RestoreDC(dc, saved);
            return;
        }
        if matches!(id, GEAR | MUTE | DEAFEN) {
            let state = self.state.borrow();
            let hot = self.hover.get() == item.hwndItem || item.itemState & ODS_FOCUS != 0;
            let base = if state.me.is_some() { DOCK } else { PANEL };
            let muted = state
                .own()
                .is_some_and(|m| id == MUTE && m.muted || id == DEAFEN && m.deafened);
            panel(dc, r, base, 0);
            if hot {
                panel(dc, r, LINE, 6);
            }
            draw(
                dc,
                self.fonts.borrow().symbols,
                if muted {
                    RED
                } else if item.itemState & ODS_DISABLED != 0 {
                    MUTED
                } else {
                    TEXT
                },
                if id == GEAR {
                    "\u{e713}"
                } else if id == DEAFEN {
                    "\u{e7f6}"
                } else if muted {
                    "\u{e74f}"
                } else {
                    "\u{e720}"
                },
                r,
                LINE_TEXT | DT_CENTER,
            );
            if id == DEAFEN && muted {
                draw(
                    dc,
                    self.fonts.borrow().heading,
                    RED,
                    "╱",
                    r,
                    LINE_TEXT | DT_CENTER,
                );
            }
            RestoreDC(dc, saved);
            return;
        }
        if (WIN_MIN..=WIN_CLOSE).contains(&id) {
            let pressed = item.itemState & ODS_SELECTED != 0;
            let hot = self.hover.get() == item.hwndItem || pressed;
            self.caption_button(
                dc,
                &self.fonts.borrow(),
                self.chrome.get(),
                id,
                r,
                hot,
                pressed,
            );
            RestoreDC(dc, saved);
            return;
        }
        if id == VOICE {
            let hot = self.hover.get() == item.hwndItem
                || item.itemState & (ODS_SELECTED | ODS_FOCUS) != 0;
            panel(dc, r, DOCK, 0);
            let pressed = item.itemState & ODS_SELECTED != 0;
            let bg = if pressed { 0xbc293b } else if hot { 0xe03d50 } else { 0x4b2933 };
            panel(dc, rect(0, 1, r.right, r.bottom - 2), rgb(bg), 13);
            let fg = if hot { TEXT } else { rgb(0xff8996) };
            let (cx, cy) = (r.right / 2, r.bottom / 2 + i32::from(pressed));
            // Curved receiver with short, angled earpieces.
            let outline = [(-11,1),(-9,-2),(-5,-4),(0,-5),(5,-4),(9,-2),(11,1),(11,4),(7,6),(5,5),(5,1),(2,0),(-2,0),(-5,1),(-5,5),(-7,6),(-11,4)];
            let points = outline.map(|(x,y)| POINT { x: cx+x, y: cy+y });
            let brush = CreateSolidBrush(fg);
            let before = SelectObject(dc,brush);
            let pen = SelectObject(dc,GetStockObject(NULL_PEN));
            Polygon(dc,points.as_ptr(),points.len() as i32);
            SelectObject(dc,pen);
            SelectObject(dc,before);
            DeleteObject(brush);
            RestoreDC(dc, saved);
            return;
        }
        if matches!(id, EYE | EYE2) {
            self.draw_eye(dc, id, r);
            RestoreDC(dc, saved);
            return;
        }
        let (label, glyph, mut bg, mut fg) = self.state.borrow().button(id);
        let fonts = self.fonts.borrow();
        let base = match id {
            SEND => FIELD,
            SCREEN | MUTE | DEAFEN | VOICE => DOCK,
            _ => PANEL,
        };
        panel(dc, r, base, 0);
        if item.itemState & ODS_DISABLED != 0 {
            bg = FIELD;
            fg = rgb(0x8490a7);
        } else if item.itemState & ODS_SELECTED != 0 {
            bg = if bg == BRAND { rgb(0x4752c4) } else { LINE };
        } else if self.hover.get() == item.hwndItem {
            bg = if bg == BRAND {
                rgb(0x6771f4)
            } else if bg == DANGER {
                rgb(0x653240)
            } else {
                LINE
            };
        }
        if id == SEND {
            bg = FIELD;
            fg = if self.hover.get() == item.hwndItem {
                TEXT
            } else {
                rgb(0x9aa5ff)
            };
        }
        panel(dc, r, bg, 6);
        if item.itemState & ODS_FOCUS != 0 {
            panel(dc, rect(2, 2, r.right - 4, r.bottom - 4), fg, 8);
            panel(dc, rect(3, 3, r.right - 6, r.bottom - 6), bg, 7);
        }
        SelectObject(dc, fonts.strong);
        let mut extent = SIZE::default();
        let chars = wide(label);
        GetTextExtentPoint32W(dc, chars.as_ptr(), chars.len() as i32 - 1, &mut extent);
        let extra = if glyph.is_empty() { 0 } else { 24 };
        let x = match id {
            VOICE => 9,
            SEND => (r.right - 19) / 2,
            _ => ((r.right - extent.cx - extra) / 2).max(5),
        };
        draw(
            dc,
            fonts.symbols,
            fg,
            glyph,
            rect(x, 0, 19, r.bottom),
            LINE_TEXT | DT_CENTER,
        );
        draw(
            dc,
            fonts.strong,
            fg,
            if matches!(id, SEND | VOICE) {
                ""
            } else {
                label
            },
            rect(x + extra, 0, r.right - x - extra - 3, r.bottom),
            LINE_TEXT,
        );
        RestoreDC(dc, saved);
    }

    unsafe fn paint(&self) {
        let mut ps = PAINTSTRUCT::default();
        let window = BeginPaint(self.hwnd, &mut ps);
        let mut client = RECT::default();
        GetClientRect(self.hwnd, &mut client);
        let dc = CreateCompatibleDC(window);
        let image = CreateCompatibleBitmap(window, client.right, client.bottom);
        let old = SelectObject(dc, image);
        let saved = SaveDC(dc);
        canvas(dc, self.dpi.get());
        let (width, height) = self.size();
        let fonts = self.fonts.borrow();
        let mut state = self.state.borrow_mut();
        let inset = self.chrome.get().inset();
        if inset > 0 {
            panel(dc, rect(0, 0, width + 1, inset + 1), BG, 0);
            SetViewportOrgEx(dc, 0, scaled(inset, self.dpi.get()), null_mut());
        }
        panel(dc, rect(0, 0, width + 1, height + 1), BG, 0);
        if self.adventure.borrow().open {
            self.adventure
                .borrow_mut()
                .paint(dc, &fonts, &state, width, height);
        } else if let Some(e) = self.editor.borrow().as_ref() {
            e.paint(dc, &fonts, width, height)
        } else if let Some(dialog) = self.space_dialog.get() {
            self.paint_dialog(dc, &fonts, &state, width, height, dialog);
        } else if let Some(p) = self.prefs.borrow_mut().as_mut() {
            p.paint(dc, &fonts, width, height);
        } else if state.me.is_some() {
            self.room(dc, &fonts, &mut state, width, height);
            if let Some(picker) = self.picker.borrow_mut().as_mut() {
                picker.paint(self.hwnd, dc, &fonts, width, height, self.dpi.get());
            }
        } else {
            self.login(dc, &fonts, &state, width, height);
        }
        RestoreDC(dc, saved);
        BitBlt(window, 0, 0, client.right, client.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(image);
        DeleteDC(dc);
        EndPaint(self.hwnd, &ps);
    }
}

fn frame_hit(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    dpi: i32,
    maximized: bool,
    mode: Chrome,
) -> u32 {
    let edge = scaled(5, dpi);
    if !maximized {
        match (x < edge, x >= width - edge, y < edge, y >= height - edge) {
            (true, _, true, _) => return HTTOPLEFT,
            (_, true, true, _) => return HTTOPRIGHT,
            (true, _, _, true) => return HTBOTTOMLEFT,
            (_, true, _, true) => return HTBOTTOMRIGHT,
            (true, _, _, _) => return HTLEFT,
            (_, true, _, _) => return HTRIGHT,
            (_, _, true, _) => return HTTOP,
            (_, _, _, true) => return HTBOTTOM,
            _ => {}
        }
    }
    if mode.drag(x * 96 / dpi, y * 96 / dpi, (width * 96 + dpi / 2) / dpi) {
        HTCAPTION
    } else {
        HTCLIENT
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ui = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Ui;
    if ui.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    // The Box in run() outlives this association. All callbacks run on the UI thread.
    let ui = &*ui;
    if matches!(msg, WM_LBUTTONDOWN | WM_MOUSEWHEEL) {
        ui.hide_reader();
    }
    if ui.tray_event(msg, wp, lp) {
        return 0;
    }
    if ui.adventure_event(msg, wp, lp) {
        return 0;
    }
    if ui.editor_event(msg, wp, lp) || ui.presence_event(msg, lp) {
        return 0;
    }
    if ui.picker_event(msg, wp, lp) {
        return 0;
    }
    if ui.panel_event(msg, lp) {
        return 0;
    }
    if ui.space_event(msg, wp, lp) {
        return 0;
    }
    if ui.social_event(msg, wp, lp) {
        return 0;
    }
    if ui.post_event(msg, lp) {
        return 0;
    }
    if ui.preference_event(msg, wp, lp) {
        return 0;
    }
    match msg {
        WM_NCCALCSIZE if wp != 0 => {
            if IsZoomed(hwnd) != 0 {
                let r = &mut (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                let metric = |index| GetSystemMetricsForDpi(index, ui.dpi.get() as u32);
                let pad = metric(SM_CXPADDEDBORDER);
                InflateRect(
                    r,
                    -metric(SM_CXSIZEFRAME) - pad,
                    -metric(SM_CYSIZEFRAME) - pad,
                );
            }
            return 0;
        }
        WM_NCACTIVATE => return DefWindowProcW(hwnd, msg, wp, -1),
        WM_NCHITTEST => {
            let mut p = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut p);
            let mut bounds = RECT::default();
            GetClientRect(hwnd, &mut bounds);
            return frame_hit(
                p.x,
                p.y,
                bounds.right,
                bounds.bottom,
                ui.dpi.get(),
                IsZoomed(hwnd) != 0,
                ui.chrome.get(),
            ) as LRESULT;
        }
        WM_PAINT => ui.paint(),
        WM_ERASEBKGND => return 1,
        WM_SIZE if wp != SIZE_MINIMIZED as usize && !ui.child(WIN_CLOSE).is_null() => {
            ui.layout();
            ui.frame_corners();
        }
        WM_GETMINMAXINFO => {
            let limits = &mut *(lp as *mut MINMAXINFO);
            limits.ptMinTrackSize = POINT {
                x: scaled(800, ui.dpi.get()),
                y: scaled(540, ui.dpi.get()),
            };
        }
        WM_DPICHANGED => ui.match_display(Some((*(lp as *const RECT), (wp & 0xffff) as i32))),
        WM_EXITSIZEMOVE | WM_DISPLAYCHANGE | WM_SETTINGCHANGE if !ui.child(WIN_CLOSE).is_null() => ui.match_display(None),
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC
            if textbox::FIELDS.contains(&GetDlgCtrlID(lp as HWND)) =>
        {
            return textbox::color(wp as HDC, GetDlgCtrlID(lp as HWND));
        }
        WM_DRAWITEM if lp != 0 && wp != 0 => {
            ui.button(&*(lp as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_COMMAND => {
            let id = (wp & 0xffff) as i32;
            let event = (wp >> 16) as u32;
            if id == READER && event == EN_KILLFOCUS {
                ui.hide_reader();
            } else if id == CHAT && event == EN_CHANGE {
                ui.suggest();
            } else if event == BN_CLICKED && (WIN_MIN..=WIN_CLOSE).contains(&id) {
                let action = match id {
                    WIN_MIN => SC_MINIMIZE,
                    WIN_CLOSE if settings::get().minimize_on_close => SC_MINIMIZE,
                    WIN_MAX if IsZoomed(hwnd) != 0 => SC_RESTORE,
                    WIN_MAX => SC_MAXIMIZE,
                    _ => SC_CLOSE,
                };
                PostMessageW(hwnd, WM_SYSCOMMAND, action as usize, 0);
            } else if event == BN_CLICKED
                && matches!(
                    id,
                    JOIN | SWITCH_AUTH
                        | SEND
                        | VOICE
                        | MUTE
                        | DEAFEN
                        | SCREEN
                        | GEAR
                        | EYE
                        | EYE2
                        | CLIP
                )
            {
                ui.submit(id);
            } else if matches!(event, EN_SETFOCUS | EN_KILLFOCUS) {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_HOTKEY if (0x2a20..0x2a23).contains(&wp) => {
            let i = wp - 0x2a20;
            if ui.voice_keys.get()[i] == (lp >> 16) as u32
                && ui.state.borrow().own().is_some_and(|m| m.voice)
            {
                ui.submit([MUTE, DEAFEN, VOICE][i]);
            }
        }
        WM_HOTKEY if wp == handoff::HOTKEY as usize => ui.stop_handoff(),
        WM_TIMER if wp == 1 => {
            if crate::upgrade::restarting() {
                DestroyWindow(hwnd);
                return 0;
            }
            ui.handoff_tick();
            ui.preference_tick();
            ui.picker_tick();
            let hot = ui.hover.get();
            if !hot.is_null() && GetDlgCtrlID(hot) >= WIN_MIN {
                let mut point = POINT::default();
                if GetCursorPos(&mut point) != 0 && WindowFromPoint(point) != hot {
                    ui.hover.set(null_mut());
                    InvalidateRect(hot, null(), 0);
                }
            }
            ui.updates();
            ui.sync_voice_keys();
            let state = ui.state.borrow();
            let cfg = settings::get();
            ui.crew
                .borrow_mut()
                .update(hwnd, state.media(), state.me.as_deref(), &cfg);
            ui.announcements.borrow_mut().tick(hwnd,state.media().iter().any(|m|m.sharing && Some(m.name.as_str())==state.me.as_deref()));
            ui.crew.borrow_mut().draw_ground(ui.adventure.borrow().ground());
            ui.overlay
                .borrow_mut()
                .update(state.media(), state.me.as_deref(), &cfg);
        }
        WM_MOUSEWHEEL => ui.scroll((wp >> 16) as i16 as i32 * 58 / 120),
        WM_SETCURSOR => {
            let child = wp as HWND;
            let button = matches!(
                GetDlgCtrlID(child),
                JOIN | SWITCH_AUTH
                    | SEND
                    | VOICE
                    | MUTE
                    | DEAFEN
                    | SCREEN
                    | GEAR
                    | EYE
                    | EYE2
                    | CLIP
                    | WIN_MIN
                    | WIN_MAX
                    | WIN_CLOSE
            );
            let hot = if button { child } else { null_mut() };
            let old = ui.hover.replace(hot);
            if old != hot {
                if hot == ui.child(CLIP)
                    || old == ui.child(CLIP)
                    || hot == ui.child(SCREEN)
                    || old == ui.child(SCREEN)
                {
                    InvalidateRect(hwnd, null(), 0);
                }
                if !old.is_null() {
                    InvalidateRect(old, null(), 0);
                }
                if !hot.is_null() {
                    InvalidateRect(hot, null(), 0);
                }
            }
            if button {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_DESTROY => {
            ui.close_inventory();
            ui.stop_handoff();
            KillTimer(hwnd, 1);
            let _ = ui.bridge.actions.send(Action::Quit);
            PostQuitMessage(0);
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

unsafe fn dispatch(ui: &Ui, message: &MSG) -> bool {
    if ui.inventory_dispatch(message){return true;}
    if matches!(message.message,WM_LBUTTONDOWN|WM_LBUTTONDBLCLK){
        let open=ui.crew.borrow_mut().hero_click(message.hwnd,message.message,std::time::Instant::now());
        if open{ui.open_inventory(message.hwnd);return true;}
        let id=ui.crew.borrow().loot_click(message.hwnd);
        if let Some(id) = id {
            if message.message == WM_LBUTTONDOWN
                && let Some(cmd) = ui.crew.borrow_mut().choose_loot(id, message.lParam)
            {
                let _ = ui.bridge.actions.send(Action::Game(cmd));
            }
            return true;
        }
    }
    if message.message == WM_LBUTTONDOWN
        && ui
            .handoff
            .borrow()
            .as_ref()
            .is_some_and(|b| b.window == message.hwnd)
    {
        ui.stop_handoff();
        return true;
    }
    if ui.adventure.borrow().open && message.message == WM_KEYDOWN {
        if ui.adventure_binding(message.wParam as u32){return true;}
        if message.wParam as u16 == VK_ESCAPE {
            ui.close_adventure();
        }
        return true;
    }
    if ui.edit_key(message) {
        return true;
    }
    if textbox::key(message) {
        return true;
    }
    if ui.picker_key(message) {
        return true;
    }
    if ui.space_dialog.get().is_some() && message.message == WM_KEYDOWN {
        match message.wParam as u16 {
            VK_RETURN => {
                if message.lParam & (1 << 30) == 0 {
                    ui.confirm_space();
                }
                return true;
            }
            VK_ESCAPE => {
                ui.set_dialog(None);
                return true;
            }
            _ => return false,
        }
    }
    if ui.preference_key(message) {
        return true;
    }
    if message.message != WM_KEYDOWN {
        return false;
    }
    let id = GetDlgCtrlID(message.hwnd);
    if id == READER && message.wParam as u16 == VK_ESCAPE {
        ui.hide_reader();
        SetFocus(ui.child(CHAT));
        return true;
    }
    if id == CHAT && ui.mention_key(message.wParam as u16) {
        return true;
    }
    match message.wParam as u16 {
        VK_RETURN => match id {
            NAME => {
                SetFocus(ui.child(PASSWORD));
            }
            PASSWORD if ui.state.borrow().register => {
                SetFocus(ui.child(CONFIRM));
            }
            PASSWORD | CONFIRM if (message.lParam & (1 << 30)) == 0 => ui.submit(JOIN),
            CHAT => ui.submit(SEND),
            JOIN | SWITCH_AUTH | SEND | VOICE | MUTE | DEAFEN | SCREEN | GEAR | EYE | EYE2
            | CLIP
                if (message.lParam & (1 << 30)) == 0 =>
            {
                ui.submit(id)
            }
            _ => {}
        },
        VK_TAB => {
            let reverse = GetKeyState(VK_SHIFT as i32) < 0;
            let next = GetNextDlgTabItem(ui.hwnd, message.hwnd, reverse as i32);
            if !next.is_null() {
                SetFocus(next);
            }
        }
        VK_PRIOR => ui.scroll((ui.size().1 - 250).max(56)),
        VK_NEXT => ui.scroll(-(ui.size().1 - 250).max(56)),
        _ => return false,
    }
    true
}

pub fn run(bridge: Bridge) -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            hIcon: LoadIconW(instance, 1 as _),
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: instance::CLASS,
            ..Default::default()
        };
        ensure!(RegisterClassW(&class) != 0, "Tosba penceresi kaydedilemedi");
        let (work, dpi) = display::launch();
        let width = scaled(1190, dpi).min((work.right - work.left).max(scaled(800, dpi)));
        let height = scaled(780, dpi).min((work.bottom - work.top).max(scaled(540, dpi)));
        let hwnd = CreateWindowExW(
            0,
            class.lpszClassName,
            w!("Tosba"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        ensure!(!hwnd.is_null(), "Tosba penceresi açılamadı");
        let dark = 1i32;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        let rounded: i32 = 2;
        let region_fallback =
            DwmSetWindowAttribute(hwnd, 33, (&rounded as *const i32).cast(), 4) < 0;
        let ui = Box::new(Ui {
            chrome: Cell::new(Chrome::Login),
            region_fallback,
            divider: Cell::new(None),
            adventure: RefCell::default(),
            bag:RefCell::default(),bag_hwnd:Cell::new(null_mut()),bag_dpi:Cell::new(96),
            picker: RefCell::default(),
            crew: RefCell::default(),
            announcements: RefCell::default(),
            overlay: RefCell::new(overlay::Overlay::new()),
            space_dialog: Cell::new(None),
            rail_hover: Cell::new(-1),
            prefs: RefCell::new(None),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            session_password: RefCell::default(),
            in_tray: Cell::new(false),
            presence_menu: Cell::new(false),
            handoff: RefCell::default(),
            editor: RefCell::default(),
            hwnd,
            bridge,
            dpi: Cell::new(dpi),
            fonts: RefCell::new(Fonts::new(dpi)),
            state: RefCell::new(State::default()),
            voice_keys: Cell::new([0; 3]),
            hover: Cell::new(null_mut()),
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::from_ref(&*ui) as isize);
        let result = (|| -> Result<()> {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            ui.create_controls()?;
            ui.frame_corners();
            #[cfg(test)]
            if std::env::var_os("SES_RENDER_PREFS").is_some() {
                ui.check_prefs()?;
                ui.check_picker()?;
                return Ok(());
            }
            ensure!(
                SetTimer(hwnd, 1, 60, None) != 0,
                "Pencere zamanlayıcısı başlatılamadı"
            );
            ui.ensure_tray();
            ShowWindow(hwnd, SW_SHOWNORMAL);
            SetFocus(ui.child(NAME));
            let mut message = MSG::default();
            loop {
                match GetMessageW(&mut message, null_mut(), 0, 0) {
                    -1 => {
                        return Err(std::io::Error::last_os_error())
                            .context("Windows ileti hatası");
                    }
                    0 => break,
                    _ => {}
                }
                if !dispatch(&ui, &message) {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            Ok(())
        })();
        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
        UnregisterClassW(class.lpszClassName, instance);
        result
    }
}

#[test]
fn caption_and_resize_targets() {
    for dpi in [96, 120, 144, 192] {
        let w = scaled(1000, dpi);
        let h = scaled(700, dpi);
        let mode = Chrome::Room {
            side: SIDE,
            dm: false,
        };
        let hit = |x, y, max| frame_hit(x, y, w, h, dpi, max, mode);
        assert_eq!(hit(0, 0, false), HTTOPLEFT);
        assert_eq!(hit(w - 1, h - 1, false), HTBOTTOMRIGHT);
        let y = scaled(25, dpi);
        assert_eq!(hit(w / 2, y, false), HTCAPTION);
        assert_eq!(hit(w / 2, y, true), HTCAPTION);
        for x in [30, SIDE - 22, SIDE, people_left(1000) + 18, 1000 - 28] {
            assert_eq!(hit(scaled(x, dpi), y, false), HTCLIENT);
        }
        assert_eq!(hit(w / 2, scaled(HEADER, dpi), false), HTCLIENT);
        assert_eq!(mode.inset(), 0);
        assert!(mode.bounds(800, WIN_MIN).left > people_left(800) + 36);
        assert!(mode.bounds(800, WIN_CLOSE).bottom < HEADER);
        assert!(!Chrome::Modal.drag(400, MODAL_INSET, 800));
    }
}

#[test]
#[ignore = "Offscreen Win32 layout check, set SES_RENDER_PREFS=1"]
fn offscreen_preferences() -> Result<()> {
    ensure!(
        std::env::var_os("SES_RENDER_PREFS").is_some(),
        "Set SES_RENDER_PREFS"
    );
    let (actions, _) = std::sync::mpsc::channel();
    let (_sender, events) = std::sync::mpsc::channel();
    run(Bridge { actions, events })
}
