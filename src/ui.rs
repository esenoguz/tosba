//! Native Windows client. The window thread owns every control and GDI handle.
//! Network and media workers communicate only through the model channels.
#![allow(unsafe_op_in_unsafe_fn)]

mod overlay;
mod photos;
mod picker;
mod preferences;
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
const TITLE: i32 = 26;
const CAPTION_WIDTH: i32 = 34;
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
    name: String,
    body: String,
    height: i32,
}

#[derive(Default)]
struct State {
    spaces: Vec<crate::wire::Space>,
    active: i64,
    switching: bool,
    me: Option<String>,
    waiting: bool,
    register: bool,
    members: Vec<Member>,
    messages: VecDeque<Message>,
    layout_key: (i32, i32),
    watching: bool,
    status: String,
    scroll: i32,
    max_scroll: i32,
}

impl State {
    fn own(&self) -> Option<&Member> {
        self.members
            .iter()
            .find(|m| Some(&m.name) == self.me.as_ref())
    }

    fn other_screen(&self) -> Option<&Member> {
        self.members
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
            VOICE if own.is_some_and(|m| m.voice) => ("Sesten çık", "\u{e711}", DANGER, RED),
            VOICE => ("Sese katıl", "\u{e7f6}", PANEL, MUTED),
            MUTE if own.is_some_and(|m| m.muted) => ("Mik. aç", "\u{e720}", DANGER, RED),
            MUTE => ("Sessize al", "\u{e74f}", FIELD, TEXT),
            SCREEN if own.is_some_and(|m| m.sharing) => ("Yayını bitir", "\u{e71a}", DANGER, RED),
            SCREEN if self.watching => ("İzlemeyi bırak", "\u{e711}", FIELD, TEXT),
            SCREEN if self.other_screen().is_some() => ("Yayını izle", "\u{e768}", BRAND, TEXT),
            _ => ("Ekran paylaş", "\u{e7f4}", FIELD, TEXT),
        }
    }
}

struct Ui {
    picker: RefCell<Option<picker::Picker>>,
    overlay: RefCell<overlay::Overlay>,
    space_dialog: Cell<Option<spaces::Dialog>>,
    rail_hover: Cell<i64>,
    prefs: RefCell<Option<Prefs>>,
    session_password: RefCell<String>,
    taskbar_created: u32,
    in_tray: Cell<bool>,
    hwnd: HWND,
    bridge: Bridge,
    state: RefCell<State>,
    dpi: Cell<i32>,
    fonts: RefCell<Fonts>,
    hover: Cell<HWND>,
}

impl Ui {
    unsafe fn child(&self, id: i32) -> HWND {
        GetDlgItem(self.hwnd, id)
    }

    unsafe fn create_controls(&self) -> Result<()> {
        for id in NAME..=SPACE_INPUT {
            let edit = matches!(id, NAME | PASSWORD | CONFIRM | CHAT | SPACE_INPUT);
            let class = if edit { w!("EDIT") } else { w!("BUTTON") };
            let style = match id {
                PASSWORD | CONFIRM => ES_AUTOHSCROLL | ES_PASSWORD,
                NAME | CHAT | SPACE_INPUT => ES_AUTOHSCROLL,
                _ => BS_OWNERDRAW,
            };
            let hwnd = CreateWindowExW(
                0,
                class,
                match id {
                    GEAR => w!("Kullanıcı ayarları"),
                    WIN_MIN => w!("Simge durumuna küçült"),
                    WIN_MAX => w!("Ekranı kapla"),
                    WIN_CLOSE => w!("Kapat"),
                    _ => w!(""),
                },
                WS_CHILD
                    | (if id < WIN_MIN || id == GEAR || id == SPACE_INPUT {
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
            if edit {
                let (limit, hint) = match id {
                    SPACE_INPUT => (64, w!("")),
                    NAME => (40, w!("Kullanıcı adı")),
                    // Win32 limits UTF-16 code units. Validate the actual character
                    // count on submit instead of truncating a long pasted password.
                    PASSWORD => (512, w!("Parola")),
                    CONFIRM => (512, w!("Parolayı doğrula")),
                    _ => (2000, w!("#genel kanalına mesaj gönder")),
                };
                SendMessageW(hwnd, EM_SETLIMITTEXT, limit, 0);
                SendMessageW(hwnd, EM_SETCUEBANNER, 1, hint as isize);
            }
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
        let font = self.fonts.borrow().edit;
        for id in [NAME, PASSWORD, CONFIRM, CHAT, SPACE_INPUT] {
            SendMessageW(self.child(id), WM_SETFONT, font as usize, 1);
        }
    }

    unsafe fn size(&self) -> (i32, i32) {
        let mut bounds = RECT::default();
        GetClientRect(self.hwnd, &mut bounds);
        let dpi = self.dpi.get();
        (
            (bounds.right * 96 + dpi / 2) / dpi,
            ((bounds.bottom - scaled(TITLE, dpi)) * 96 + dpi / 2) / dpi,
        )
    }

    unsafe fn layout(&self) {
        let (width, height) = self.size();
        let dpi = self.dpi.get();
        let connected = self.state.borrow().me.is_some();
        let register = self.state.borrow().register;
        let card = auth_card(width, height, register);
        let (x, y) = (card.left, card.top);
        let end = chat_end(width);
        let mut bounds = RECT::default();
        GetClientRect(self.hwnd, &mut bounds);
        let bw = scaled(CAPTION_WIDTH, dpi);
        for id in WIN_MIN..=WIN_CLOSE {
            let child = self.child(id);
            MoveWindow(
                child,
                bounds.right - (WIN_CLOSE + 1 - id) * bw,
                0,
                bw,
                scaled(TITLE, dpi),
                1,
            );
            ShowWindow(child, SW_SHOWNA);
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
            (PASSWORD, rect(x + 46, y + 122 + AUTH_STEP, 300, 23)),
            (CONFIRM, rect(x + 46, y + 122 + 2 * AUTH_STEP, 300, 23)),
            (JOIN, rect(x + 32, card.bottom - 166, 328, 42)),
            (SWITCH_AUTH, rect(x + 32, card.bottom - 116, 328, 36)),
            (CHAT, rect(SIDE + 32, height - 53, end - SIDE - 99, 24)),
            (SEND, rect(end - 60, height - 59, 36, 36)),
            (VOICE, rect(RAIL + 8, 160, 216, 34)),
            (MUTE, rect(SIDE - 88, height - 46, 36, 36)),
            (SCREEN, rect(RAIL + 10, height - 96, 212, 34)),
        ];
        let tab = self.prefs.borrow().as_ref().map(|p| p.tab);
        let dialog = self.space_dialog.get();
        let picking = self.picker.borrow().is_some();
        self.position_dialog(width, height, dpi);
        let gear = self.child(GEAR);
        let (gx, gy) = if connected {
            (SIDE - 46, height - 46)
        } else {
            (x + 345, y + 11)
        };
        MoveWindow(
            gear,
            scaled(gx, dpi),
            scaled(TITLE + gy, dpi),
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
            let visible = (id >= CHAT) == connected && (id != CONFIRM || register);
            if !picking && dialog.is_none() && tab.map_or(visible, |t| t == 0 && id == NAME) {
                MoveWindow(
                    child,
                    scaled(r.left, dpi),
                    scaled(TITLE, dpi) + scaled(r.top, dpi),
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
        for id in [JOIN, SWITCH_AUTH, SEND, VOICE, MUTE, SCREEN] {
            let hwnd = self.child(id);
            let label = state.button(id).0;
            if text_of(hwnd) != label {
                SetWindowTextW(hwnd, wide(label).as_ptr());
                InvalidateRect(hwnd, null(), 0);
            }
            let enabled = match id {
                JOIN | SWITCH_AUTH => !state.waiting,
                MUTE => state.own().is_some_and(|m| m.voice),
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

    unsafe fn submit(&self, id: i32) {
        if self.picker.borrow().is_some()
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
        if connected != (id >= CHAT) || IsWindowEnabled(self.child(id)) == 0 {
            return;
        }
        let action = match id {
            SWITCH_AUTH => {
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
                Action::Send(text)
            }
            VOICE => Action::Voice(!self.state.borrow().own().is_some_and(|m| m.voice)),
            MUTE => Action::Mute(!self.state.borrow().own().is_some_and(|m| m.muted)),
            SCREEN => {
                let state = self.state.borrow();
                if state.own().is_some_and(|m| m.sharing) {
                    Action::Share(false)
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
        let mut changed_space = false;
        let mut space_reply = false;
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
            changed = true;
            match event {
                Event::Spaces { active, items } => {
                    let switched = state.active != 0 && active != state.active;
                    if switched {
                        state.messages.clear();
                        state.members.clear();
                        state.scroll = 0;
                        state.max_scroll = 0;
                        state.watching = false;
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
                Event::Connected(name) => {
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
                Event::Members(list) => {
                    state.members = list;
                    buttons = true;
                }
                Event::Message { name, text } => {
                    if state.messages.len() == 100 {
                        state.messages.pop_front();
                    }
                    state.messages.push_back(Message {
                        name,
                        body: text,
                        height: 0,
                    });
                }
                Event::Watching(active) => {
                    state.watching = active;
                    buttons = true;
                }
            }
        }
        let connected = state.me.is_some();
        drop(state);
        if self.picker.borrow().is_some()
            && (page || changed_space || self.state.borrow().members.iter().any(|m| m.sharing))
        {
            self.dismiss_picker();
        }
        if space_reply || page {
            EnableWindow(self.child(CHAT), 1);
            EnableWindow(self.child(SPACE_INPUT), 1);
        }
        if changed_space {
            SetWindowTextW(self.child(CHAT), w!(""));
            SetWindowTextW(self.child(SPACE_INPUT), w!(""));
            self.layout();
            SetFocus(self.child(CHAT));
        }
        if page {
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
        if page || buttons {
            self.refresh_buttons();
        }
        if changed {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    unsafe fn scroll(&self, change: i32) {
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
        panel(dc, rect(0, 0, width + 1, height + 1), BRAND, 0);
        for (i, level) in [16, 30, 54, 37, 74, 46, 24, 12, 33, 19]
            .into_iter()
            .cycle()
            .take((width / 23 + 1) as usize)
            .enumerate()
        {
            let h = level * height / 145;
            panel(
                dc,
                rect(i as i32 * 23, height / 2 - h / 2, 13, h),
                rgb(0x6874f5),
                7,
            );
        }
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
        let end = chat_end(width);
        let own = state.own();
        let voice = own.is_some_and(|m| m.voice);
        let members = &state.members;
        let n = members.iter().filter(|m| m.voice).count() as i32;
        let left = RAIL + 16;
        let dock = height - 129;
        // Server rail and channels
        panel(dc, rect(0, 0, RAIL, height), DEEP, 0);
        panel(dc, rect(RAIL, 0, SIDE - RAIL, height), PANEL, 0);
        panel(
            dc,
            rect(end, HEADER, width - end, height - HEADER),
            PANEL,
            0,
        );
        panel(dc, rect(RAIL, HEADER - 1, width - RAIL, 1), DEEP, 0);
        self.rail(dc, fonts, state, height);
        draw(
            dc,
            fonts.small,
            MUTED,
            "METİN KANALLARI",
            rect(left, 63, 200, 22),
            LINE_TEXT,
        );
        panel(dc, rect(RAIL + 8, 89, 216, 34), LINE, 6);
        draw(
            dc,
            fonts.heading,
            MUTED,
            "#",
            rect(left, 87, 24, 35),
            LINE_TEXT,
        );
        draw(
            dc,
            fonts.strong,
            TEXT,
            "genel",
            rect(left + 25, 89, 165, 34),
            LINE_TEXT,
        );
        draw(
            dc,
            fonts.small,
            MUTED,
            "SES KANALLARI",
            rect(left, 135, 190, 22),
            LINE_TEXT,
        );
        draw(
            dc,
            fonts.small,
            MUTED,
            &format!("{n}/10"),
            rect(SIDE - 60, 135, 44, 22),
            LINE_TEXT | DT_RIGHT,
        );
        let step = ((dock - 198) / n.max(1)).clamp(15, 34);
        let size = (step - 6).clamp(12, 24);
        for (i, m) in members.iter().filter(|m| m.voice).enumerate() {
            let y = 196 + i as i32 * step;
            let talking = m.speaking && !m.muted;
            let x = left + 17;
            if step >= 24 {
                let top = y + (step - size) / 2;
                if talking {
                    panel(dc, rect(x - 2, top - 2, size + 4, size + 4), MINT, size);
                }
                avatar(dc, fonts, &m.name, x, top, size);
            } else {
                panel(
                    dc,
                    rect(x + 6, y + step / 2 - 3, 6, 6),
                    if talking { MINT } else { MUTED },
                    3,
                );
            }
            draw(
                dc,
                if step < 22 { fonts.small } else { fonts.strong },
                if talking { TEXT } else { MUTED },
                &m.name,
                rect(x + 32, y, 113, step),
                LINE_TEXT,
            );
            if m.sharing {
                draw(
                    dc,
                    fonts.small,
                    RED,
                    "CANLI",
                    rect(SIDE - 62, y, 52, step),
                    LINE_TEXT | DT_RIGHT,
                );
            } else if m.muted {
                draw(
                    dc,
                    fonts.symbols,
                    MUTED,
                    "\u{e74f}",
                    rect(SIDE - 36, y, 24, step),
                    LINE_TEXT,
                );
            }
        }
        // Persistent call controls and current user
        panel(dc, rect(RAIL, dock, SIDE - RAIL, 129), DOCK, 0);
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
            if voice {
                "Ses kanalındasın"
            } else {
                "Ses kanalında değilsin"
            },
            rect(left + 22, dock, 189, 33),
            LINE_TEXT,
        );
        panel(dc, rect(RAIL, height - 56, SIDE - RAIL, 1), DEEP, 0);
        if let Some(me) = &state.me {
            avatar(dc, fonts, me, RAIL + 9, height - 44, 32);
            panel(dc, rect(RAIL + 30, height - 23, 13, 13), DOCK, 7);
            panel(dc, rect(RAIL + 32, height - 21, 9, 9), MINT, 5);
            draw(
                dc,
                fonts.strong,
                TEXT,
                me,
                rect(RAIL + 48, height - 48, 92, 22),
                LINE_TEXT,
            );
            draw(
                dc,
                fonts.small,
                MUTED,
                "Bağlı",
                rect(RAIL + 48, height - 27, 59, 17),
                LINE_TEXT,
            );
        }
        // Channel header and online members
        draw(
            dc,
            fonts.heading,
            MUTED,
            "#",
            rect(SIDE + 18, 0, 24, HEADER),
            LINE_TEXT,
        );
        draw(
            dc,
            fonts.strong,
            TEXT,
            "genel",
            rect(SIDE + 43, 0, 80, HEADER),
            LINE_TEXT,
        );
        let live = members.iter().find(|m| m.sharing);
        if let Some(m) = live {
            draw(
                dc,
                fonts.strong,
                RED,
                &format!("{} yayında", m.name),
                rect(SIDE + 120, 0, end - SIDE - 136, HEADER),
                LINE_TEXT | DT_RIGHT,
            );
        }
        draw(
            dc,
            fonts.symbols,
            MUTED,
            "\u{e716}",
            rect(end + 17, 0, 24, HEADER),
            LINE_TEXT,
        );
        draw(
            dc,
            fonts.small,
            MUTED,
            &format!("ÇEVRİMİÇİ — {}", members.len()),
            rect(end + 42, 0, width - end - 47, HEADER),
            LINE_TEXT,
        );
        let row = ((height - HEADER - 16) / members.len().max(1) as i32).clamp(38, 46);
        for (i, m) in members.iter().enumerate() {
            let y = HEADER + 8 + i as i32 * row;
            let x = end + 15;
            let top = y + (row - 32) / 2;
            if m.speaking && !m.muted {
                panel(dc, rect(x - 2, top - 2, 36, 36), MINT, 18);
            }
            avatar(dc, fonts, &m.name, x, top, 32);
            panel(dc, rect(x + 20, top + 20, 14, 14), PANEL, 7);
            panel(dc, rect(x + 23, top + 23, 8, 8), MINT, 4);
            let detail = match m.path {
                Some(VoicePath::Direct) => "P2P · Doğrudan",
                Some(VoicePath::Turn) => "TURN · Sunucu",
                Some(VoicePath::Server) => "WSS · Sunucu",
                Some(VoicePath::Checking) => "Bağlanıyor…",
                None if m.sharing => "Yayında",
                None if m.voice => "Ses kanalında",
                _ => "",
            };
            let w = width - x - 52;
            draw(
                dc,
                fonts.strong,
                if m.speaking { TEXT } else { MUTED },
                &m.name,
                rect(x + 43, y - if detail.is_empty() { 0 } else { 9 }, w, row),
                LINE_TEXT,
            );
            draw(
                dc,
                fonts.small,
                if m.path == Some(VoicePath::Direct) {
                    MINT
                } else {
                    MUTED
                },
                detail,
                rect(x + 43, y + 9, w, row),
                LINE_TEXT,
            );
        }
        let status = if self.hover.get() == self.child(SCREEN)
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
            rect(SIDE + 18, height - 113, end - SIDE - 36, 40),
            WRAP | DT_END_ELLIPSIS,
        );
        panel(
            dc,
            rect(SIDE + 16, height - 65, end - SIDE - 32, 48),
            FIELD,
            9,
        );
        self.history(
            dc,
            fonts,
            state,
            rect(
                SIDE + 17,
                HEADER + 14,
                end - SIDE - 36,
                height - HEADER - 90 - extra,
            ),
        );
    }

    unsafe fn history(&self, dc: HDC, fonts: &Fonts, state: &mut State, r: RECT) {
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
                "#",
                rect(r.left, y, 60, 60),
                LINE_TEXT | DT_CENTER,
            );
            draw(
                dc,
                fonts.heading,
                TEXT,
                "#genel kanalına hoş geldin!",
                rect(r.left, y + 68, width, 32),
                LINE_TEXT,
            );
            draw(
                dc,
                fonts.body,
                MUTED,
                "İlk mesajı sen gönder.",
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
        for message in &mut state.messages {
            if resized || message.height == 0 {
                let lines = draw(
                    dc,
                    fonts.body,
                    TEXT,
                    &message.body,
                    rect(0, 0, body_width, height),
                    WRAP | DT_CALCRECT,
                );
                let row = 24 + lines.max(20) + 20;
                if message.height == 0 && state.scroll > 0 {
                    state.scroll += row;
                }
                message.height = row;
            }
            total += message.height;
        }
        state.max_scroll = (total - height).max(0);
        state.scroll = state.scroll.min(state.max_scroll);
        let mut y = r.top - state.max_scroll + state.scroll;
        for message in &state.messages {
            let name = &message.name;
            let row = message.height;
            if y >= r.bottom {
                break;
            }
            if y + row > r.top {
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
                    rect(r.left + 48, y, body_width, 21),
                    LINE_TEXT,
                );
                draw(
                    dc,
                    fonts.body,
                    TEXT,
                    &message.body,
                    rect(r.left + 48, y + 24, body_width, row - 24),
                    WRAP,
                );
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
        if id == GEAR || id == MUTE {
            let state = self.state.borrow();
            let hot = self.hover.get() == item.hwndItem || item.itemState & ODS_FOCUS != 0;
            let base = if state.me.is_some() { DOCK } else { PANEL };
            let muted = id == MUTE && state.own().is_some_and(|m| m.muted);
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
                } else if muted {
                    "\u{e74f}"
                } else {
                    "\u{e720}"
                },
                r,
                LINE_TEXT | DT_CENTER,
            );
            RestoreDC(dc, saved);
            return;
        }
        if id >= WIN_MIN {
            let pressed = item.itemState & ODS_SELECTED != 0;
            let hot = self.hover.get() == item.hwndItem || pressed;
            let bg = match (id, hot, pressed) {
                (WIN_CLOSE, _, true) => rgb(0xc42b35),
                (WIN_CLOSE, true, _) => rgb(0xda373c),
                (_, _, true) => LINE,
                (_, true, _) => FIELD,
                _ => DEEP,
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
                self.fonts.borrow().caption,
                if hot { TEXT } else { MUTED },
                icon,
                r,
                LINE_TEXT | DT_CENTER,
            );
            RestoreDC(dc, saved);
            return;
        }
        let (label, glyph, mut bg, mut fg) = self.state.borrow().button(id);
        let fonts = self.fonts.borrow();
        let base = match id {
            SEND => FIELD,
            SCREEN | MUTE => DOCK,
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
            if id == SEND { "" } else { label },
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
        panel(dc, rect(0, 0, width + 1, TITLE + 1), DEEP, 0);
        DrawIconEx(
            dc,
            8,
            (TITLE - 20) / 2,
            LoadIconW(GetModuleHandleW(null()), 1 as _),
            20,
            20,
            0,
            null_mut(),
            DI_NORMAL,
        );
        draw(
            dc,
            fonts.small,
            MUTED,
            "Tosba",
            rect(34, 0, 74, TITLE),
            LINE_TEXT,
        );
        SetViewportOrgEx(dc, 0, scaled(TITLE, self.dpi.get()), null_mut());
        panel(dc, rect(0, 0, width + 1, height + 1), BG, 0);
        if let Some(dialog) = self.space_dialog.get() {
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

fn frame_hit(x: i32, y: i32, width: i32, height: i32, dpi: i32, maximized: bool) -> u32 {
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
    if y < scaled(TITLE, dpi) && x < width - 3 * scaled(CAPTION_WIDTH, dpi) {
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
    if ui.tray_event(msg, wp, lp) {
        return 0;
    }
    if ui.picker_event(msg, wp, lp) {
        return 0;
    }
    if ui.space_event(msg, lp) {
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
            ) as LRESULT;
        }
        WM_PAINT => ui.paint(),
        WM_ERASEBKGND => return 1,
        WM_SIZE if wp != SIZE_MINIMIZED as usize && !ui.child(WIN_CLOSE).is_null() => ui.layout(),
        WM_GETMINMAXINFO => {
            let limits = &mut *(lp as *mut MINMAXINFO);
            limits.ptMinTrackSize = POINT {
                x: scaled(800, ui.dpi.get()),
                y: scaled(540, ui.dpi.get()),
            };
        }
        WM_DPICHANGED => {
            let dpi = (wp & 0xffff) as i32;
            ui.dpi.set(dpi);
            let old = ui.fonts.replace(Fonts::new(dpi));
            ui.apply_font();
            drop(old);
            let r = &*(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            ui.layout();
        }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            SetBkColor(dc, FIELD);
            SetTextColor(dc, TEXT);
            SetDCBrushColor(dc, FIELD);
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_DRAWITEM if lp != 0 && wp != 0 => {
            ui.button(&*(lp as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_COMMAND => {
            let id = (wp & 0xffff) as i32;
            let event = (wp >> 16) as u32;
            if event == BN_CLICKED && (WIN_MIN..=WIN_CLOSE).contains(&id) {
                let action = match id {
                    WIN_MIN => SC_MINIMIZE,
                    WIN_MAX if IsZoomed(hwnd) != 0 => SC_RESTORE,
                    WIN_MAX => SC_MAXIMIZE,
                    _ => SC_CLOSE,
                };
                PostMessageW(hwnd, WM_SYSCOMMAND, action as usize, 0);
            } else if event == BN_CLICKED
                && matches!(id, JOIN | SWITCH_AUTH | SEND | VOICE | MUTE | SCREEN | GEAR)
            {
                ui.submit(id);
            } else if matches!(event, EN_SETFOCUS | EN_KILLFOCUS) {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_TIMER if wp == 1 => {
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
            let state = ui.state.borrow();
            ui.overlay
                .borrow_mut()
                .update(&state.members, state.me.as_deref(), &settings::get());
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
                    | SCREEN
                    | GEAR
                    | WIN_MIN
                    | WIN_MAX
                    | WIN_CLOSE
            );
            let hot = if button { child } else { null_mut() };
            let old = ui.hover.replace(hot);
            if old != hot {
                if hot == ui.child(SCREEN) || old == ui.child(SCREEN) {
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
            JOIN | SWITCH_AUTH | SEND | VOICE | MUTE | SCREEN | GEAR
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
            lpszClassName: w!("Tosba.MainWindow"),
            ..Default::default()
        };
        ensure!(RegisterClassW(&class) != 0, "Tosba penceresi kaydedilemedi");
        let dpi = GetDpiForSystem() as i32;
        let mut work = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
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
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let ui = Box::new(Ui {
            picker: RefCell::default(),
            overlay: RefCell::new(overlay::Overlay::new()),
            space_dialog: Cell::new(None),
            rail_hover: Cell::new(-1),
            prefs: RefCell::new(None),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            session_password: RefCell::default(),
            in_tray: Cell::new(false),
            hwnd,
            bridge,
            dpi: Cell::new(dpi),
            fonts: RefCell::new(Fonts::new(dpi)),
            state: RefCell::new(State::default()),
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
        let title = scaled(TITLE, dpi);
        let buttons = w - 3 * scaled(CAPTION_WIDTH, dpi);
        assert_eq!(frame_hit(0, 0, w, h, dpi, false), HTTOPLEFT);
        assert_eq!(frame_hit(w - 1, h - 1, w, h, dpi, false), HTBOTTOMRIGHT);
        assert_eq!(
            frame_hit(buttons - 1, title / 2, w, h, dpi, false),
            HTCAPTION
        );
        assert_eq!(frame_hit(buttons, title / 2, w, h, dpi, false), HTCLIENT);
        assert_eq!(frame_hit(w / 2, title, w, h, dpi, false), HTCLIENT);
        assert_eq!(frame_hit(0, 0, w, h, dpi, true), HTCAPTION);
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
