use super::*;
use crate::{control::valid_key, wire::Gesture};
use windows_sys::Win32::{Foundation::POINT, UI::Input::KeyboardAndMouse::*};
const BAR: i32 = 36;

pub(super) unsafe fn refresh(hwnd: HWND, state: &Mutex<ViewerState>) {
    unsafe {
        let mut s = state.lock().unwrap();
        if s.accepted && (GetForegroundWindow() != hwnd || IsIconic(hwnd) != 0 || !s.fresh()) {
            s.stop = true;
        }
        if (s.stop || !s.offered) && GetCapture() == hwnd {
            ReleaseCapture();
        }
        BANNER.with_borrow_mut(|label| {
            if s.stop || !s.offered {
                if label.is_empty() {
                    return;
                }
                label.clear();
            } else {
                let next = if s.accepted {
                    format!(
                        "{} • Fare ve klavye kontrolü sende     |     Esc ile bırak",
                        s.name
                    )
                } else {
                    format!(
                        "{} kontrolü sana vermek istiyor     |     F{}  Kabul et      Esc  Reddet",
                        s.name,
                        crate::settings::get().accept_key.saturating_sub(0x6f)
                    )
                };
                if *label == next {
                    return;
                }
                *label = next;
            }
            InvalidateRect(hwnd, null(), 0);
        });
    }
}
pub(super) unsafe fn banner(dc: HDC, mut r: RECT) -> i32 {
    BANNER.with_borrow(|label| unsafe {
        if label.is_empty() {
            return 0;
        }
        let text = label.encode_utf16().collect::<Vec<_>>();
        r.bottom = BAR;
        let b = CreateSolidBrush(0x70352a);
        FillRect(dc, &r, b);
        DeleteObject(b);
        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, 0xffffff);
        SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
        DrawTextW(
            dc,
            text.as_ptr(),
            text.len() as _,
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        BAR
    })
}
fn position(p: POINT, size: (i32, i32), bounds: (i32, i32)) -> Option<(u16, u16)> {
    let (w, h) = fit(size, (bounds.0, bounds.1 - BAR));
    let x = p.x - (bounds.0 - w) / 2;
    let y = p.y - BAR - (bounds.1 - BAR - h) / 2;
    if !(0..w).contains(&x) || !(0..h).contains(&y) {
        return None;
    }
    let scale = |x: i32, size: i32| (x as u64 * 65535 / (size - 1).max(1) as u64) as u16;
    Some((scale(x, w), scale(y, h)))
}
pub(super) unsafe fn event(msg: &MSG, state: &Mutex<ViewerState>) -> bool {
    unsafe {
        let mut s = state.lock().unwrap();
        if !s.offered || s.stop || GetForegroundWindow() != msg.hwnd {
            return false;
        }
        match msg.message {
            WM_KEYDOWN | WM_KEYUP => {
                let vk = msg.wParam as u16;
                if vk == VK_ESCAPE {
                    s.stop = true;
                    return true;
                }
                if vk as u32 == crate::settings::get().accept_key {
                    if !s.accepted
                        && msg.message == WM_KEYDOWN
                        && msg.lParam & (1 << 30) == 0
                        && s.fresh()
                        && BANNER.with_borrow(|b| !b.is_empty())
                    {
                        s.accepted = true;
                    }
                    return true;
                }
                if s.accepted && vk <= 255 && valid_key(vk as u8) {
                    s.push(Gesture::Key {
                        vk: vk as u8,
                        down: msg.message == WM_KEYDOWN,
                    });
                    return true;
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
            | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MOUSEWHEEL
                if s.accepted =>
            {
                let mut p = POINT {
                    x: msg.lParam as i16 as i32,
                    y: (msg.lParam >> 16) as i16 as i32,
                };
                let mut r = RECT::default();
                GetClientRect(msg.hwnd, &mut r);
                let wheel = if msg.message == WM_MOUSEWHEEL {
                    ScreenToClient(msg.hwnd, &mut p);
                    (msg.wParam >> 16) as i16
                } else {
                    0
                };
                let xy = IMAGE.with_borrow(|i| {
                    i.as_ref()
                        .and_then(|im| position(p, im.size, (r.right, r.bottom)))
                });
                if let Some((x, y)) = xy {
                    let buttons = (msg.wParam & 3 | (msg.wParam & 16) >> 2) as u8;
                    s.push(Gesture::Pointer {
                        x,
                        y,
                        buttons,
                        wheel,
                    });
                    drop(s);
                    if buttons != 0 {
                        SetCapture(msg.hwnd);
                    } else if GetCapture() == msg.hwnd {
                        ReleaseCapture();
                    }
                } else if matches!(msg.message, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) {
                    s.stop = true;
                }
                return true;
            }
            _ => {}
        }
        false
    }
}
#[test]
fn bar_and_letterbox_never_send_clicks() {
    let map = |x, y| position(POINT { x, y }, (1920, 1080), (1000, 1036));
    assert_eq!(map(10, 18), None);
    assert_eq!(map(10, 150), None);
    assert_eq!(map(0, 254), Some((0, 0)));
    assert_eq!(map(999, 816), Some((65535, 65535)));
}
