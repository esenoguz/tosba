//! Shared native text fields. Disabled and read-only EDITs request STATIC colors.
use super::*;
use windows_sys::Win32::UI::Controls::{EM_SETMARGINS, EM_SETSEL};
pub(super) const FIELDS: [i32; 6] = [NAME, PASSWORD, CONFIRM, CHAT, SPACE_INPUT, READER];

pub(super) unsafe fn create(parent: HWND, id: i32) -> Result<()> {
    let (style, limit, hint) = match id {
        NAME => (ES_AUTOHSCROLL, 40, w!("Kullanıcı adı")),
        PASSWORD => (ES_AUTOHSCROLL | ES_PASSWORD, 512, w!("Parola")),
        CONFIRM => (ES_AUTOHSCROLL | ES_PASSWORD, 512, w!("Parolayı doğrula")),
        SPACE_INPUT => (ES_AUTOHSCROLL, 64, w!("")),
        CHAT => (ES_AUTOHSCROLL, 2000, w!("Mesaj gönder")),
        READER => (
            ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL,
            4000,
            w!(""),
        ),
        _ => unreachable!(),
    };
    let hwnd = CreateWindowExW(
        0,
        w!("EDIT"),
        w!(""),
        WS_CHILD | style as u32 | if id == READER { 0 } else { WS_TABSTOP },
        0,
        0,
        0,
        0,
        parent,
        id as HMENU,
        GetModuleHandleW(null()),
        null(),
    );
    ensure!(!hwnd.is_null(), "Metin alanı oluşturulamadı ({id})");
    SendMessageW(hwnd, EM_SETLIMITTEXT, limit, 0);
    if id != READER {
        SendMessageW(hwnd, EM_SETCUEBANNER, 1, hint as isize);
    }
    Ok(())
}
pub(super) unsafe fn font(hwnd: HWND, font: HFONT) {
    SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
    SendMessageW(hwnd, EM_SETMARGINS, 3, 0);
}
pub(super) unsafe fn color(dc: HDC, id: i32) -> LRESULT {
    let bg = if id == READER { BG } else { FIELD };
    SetBkColor(dc, bg);
    SetTextColor(dc, TEXT);
    SetDCBrushColor(dc, bg);
    GetStockObject(DC_BRUSH) as isize
}
pub(super) unsafe fn key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN || !FIELDS.contains(&GetDlgCtrlID(m.hwnd)) {
        return false;
    }
    if m.wParam as u16 == VK_A
        && GetKeyState(VK_CONTROL as i32) < 0
        && GetKeyState(VK_MENU as i32) >= 0
    {
        select_all(m.hwnd);
        return true;
    }
    false
}
pub(super) unsafe fn select_all(hwnd: HWND) {
    SendMessageW(hwnd, EM_SETSEL, 0, -1);
}
