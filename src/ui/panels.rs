use super::*;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Hover {
    #[default]
    None,
    Post(i64),
    Section(bool),
    Edge(bool),
}
impl State {
    pub(super) fn side(&self) -> i32 {
        SIDE - self.left_trim.clamp(0, 64)
    }
    pub(super) fn divider(&self, w: i32, x: i32) -> Option<bool> {
        if (x - self.side()).abs() <= 4 {
            Some(false)
        } else if self.end(w) < w && (x - self.end(w)).abs() <= 4 {
            Some(true)
        } else {
            None
        }
    }
    fn drag_to(&mut self, w: i32, x: i32, right: bool) {
        if right {
            self.right_trim = (x - chat_end(w)).clamp(0, w - chat_end(w) - 132);
        } else {
            self.left_trim = (SIDE - x).clamp(0, 64);
        }
    }
}
impl Ui {
    pub(super) unsafe fn frame_corners(&self) {
        if !self.region_fallback {
            return;
        }
        if IsZoomed(self.hwnd) != 0 {
            SetWindowRgn(self.hwnd, null_mut(), 1);
            return;
        }
        let mut bounds = RECT::default();
        GetWindowRect(self.hwnd, &mut bounds);
        let d = scaled(22, self.dpi.get());
        let region = CreateRoundRectRgn(
            0,
            0,
            bounds.right - bounds.left + 1,
            bounds.bottom - bounds.top + 1,
            d,
            d,
        );
        if !region.is_null() && SetWindowRgn(self.hwnd, region, 1) == 0 {
            DeleteObject(region);
        }
    }
    pub(super) unsafe fn panel_event(&self, msg: u32, lp: LPARAM) -> bool {
        const LEAVE: u32 = 0x02a3;
        if !matches!(
            msg,
            WM_MOUSEMOVE
                | WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_LBUTTONDBLCLK
                | WM_CAPTURECHANGED
                | LEAVE
                | WM_MOUSEWHEEL
        ) {
            return false;
        }
        if msg == WM_CAPTURECHANGED {
            self.divider.set(None);
            return false;
        }
        if msg == WM_LBUTTONUP && self.divider.take().is_some() {
            ReleaseCapture();
            return true;
        }
        if self.space_dialog.get().is_some()
            || self.picker.borrow().is_some()
            || self.prefs.borrow().is_some()
        {
            return false;
        }
        let mut s = self.state.borrow_mut();
        if s.me.is_none() {
            return false;
        }
        let dpi = self.dpi.get();
        let (w, h) = self.size();
        let x = lp as i16 as i32 * 96 / dpi;
        let y = (lp >> 16) as i16 as i32 * 96 / dpi;
        if let Some(right) = self.divider.get() {
            if msg == WM_MOUSEMOVE {
                s.drag_to(w, x, right);
                drop(s);
                SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                self.layout();
            }
            return true;
        }
        if msg == WM_LBUTTONUP {
            return false;
        }
        let edge = s.divider(w, x).filter(|_| y >= HEADER);
        let hover = if matches!(msg, LEAVE | WM_MOUSEWHEEL) {
            Hover::None
        } else if let Some(right) = edge {
            Hover::Edge(right)
        } else if x >= RAIL && x < s.side() {
            s.section_at(y, h).map_or(Hover::None, Hover::Section)
        } else if PtInRect(&s.viewport, POINT { x, y }) != 0 && s.mentions.is_empty() {
            s.hit_rows
                .iter()
                .find(|(_, r)| y >= r.top && y < r.bottom)
                .map_or(Hover::None, |(id, _)| Hover::Post(*id))
        } else {
            Hover::None
        };
        if hover != s.hovered {
            s.hovered = hover;
            InvalidateRect(self.hwnd, null(), 0);
            if hover != Hover::None {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
            }
        }
        if let Hover::Edge(right) = hover {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
            if msg == WM_LBUTTONDOWN {
                self.divider.set(Some(right));
                drop(s);
                SetCapture(self.hwnd);
            } else if msg == WM_LBUTTONDBLCLK {
                if right {
                    s.right_trim = 0
                } else {
                    s.left_trim = 0
                }
                drop(s);
                self.layout();
            }
            return true;
        }
        false
    }
}
#[test]
fn panels_have_independent_limits() {
    for w in [800, 1180] {
        let mut s = State::default();
        s.drag_to(w, 0, false);
        s.drag_to(w, w, true);
        assert_eq!(s.side(), RAIL + 168);
        assert_eq!(s.end(w), w - 132);
        assert_eq!(s.divider(w, s.side()), Some(false));
        assert_eq!(s.divider(w, s.end(w)), Some(true));
        s.collapsed = true;
        assert_eq!(s.end(w), w);
        assert_eq!(s.divider(w, w), None);
    }
}
