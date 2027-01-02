use super::*;
use crate::wire::Presence;
const ITEMS: [Presence; 5] = [
    Presence::Online,
    Presence::Away,
    Presence::Busy,
    Presence::Gaming,
    Presence::Offline,
];
impl Presence {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Online => "Çevrimiçi",
            Self::Away => "Boşta",
            Self::Busy => "Meşgul",
            Self::Gaming => "Oyunda",
            Self::Offline => "Çevrimdışı",
        }
    }
    pub(super) fn color(self) -> u32 {
        match self {
            Self::Online => MINT,
            Self::Away => rgb(0xf0b232),
            Self::Busy => RED,
            Self::Gaming => rgb(0x9994ff),
            Self::Offline => rgb(0x888f9c),
        }
    }
}
fn row(s: &State, h: i32, i: usize) -> RECT {
    rect(RAIL + 10, h - 248 + 36 * i as i32, s.side() - RAIL - 20, 36)
}
impl Ui {
    pub(super) unsafe fn paint_presence(&self, dc: HDC, f: &Fonts, s: &State, h: i32) {
        panel(
            dc,
            rect(RAIL + 4, h - 280, s.side() - RAIL - 8, 219),
            DEEP,
            12,
        );
        draw(
            dc,
            f.small,
            MUTED,
            "DURUMUN",
            rect(RAIL + 20, h - 276, 135, 24),
            LINE_TEXT,
        );
        for (i, status) in ITEMS.into_iter().enumerate() {
            let r = row(s, h, i);
            let current = s.own().is_some_and(|m| m.presence == status);
            if current {
                panel(dc, r, FIELD, 7);
            }
            panel(dc, rect(r.left + 10, r.top + 12, 12, 12), status.color(), 6);
            draw(
                dc,
                f.body,
                TEXT,
                status.label(),
                rect(r.left + 30, r.top, r.right - r.left - 52, 36),
                LINE_TEXT,
            );
            if current {
                draw(
                    dc,
                    f.symbols,
                    MINT,
                    "\u{e73e}",
                    rect(r.right - 24, r.top, 22, 36),
                    LINE_TEXT,
                );
            }
        }
    }
    pub(super) unsafe fn presence_event(&self, msg: u32, lp: LPARAM) -> bool {
        if self.presence_menu.get() && matches!(msg, WM_CANCELMODE | WM_KILLFOCUS | WM_RBUTTONDOWN)
        {
            self.presence_menu.set(false);
            self.layout();
            return false;
        }
        if msg != WM_LBUTTONDOWN || !matches!(self.chrome.get(), Chrome::Room { .. }) {
            return false;
        }
        let (_, h) = self.size();
        let dpi = self.dpi.get();
        let pt = POINT {
            x: lp as i16 as i32 * 96 / dpi,
            y: (lp >> 16) as i16 as i32 * 96 / dpi,
        };
        let s = self.state.borrow();
        if self.presence_menu.replace(false) {
            for (i, value) in ITEMS.into_iter().enumerate() {
                if PtInRect(&row(&s, h, i), pt) != 0 {
                    let _ = self.bridge.actions.send(Action::SetPresence(value));
                }
            }
        } else if !s.switching && (RAIL..s.side() - 116).contains(&pt.x) && pt.y >= h - 55 {
            self.presence_menu.set(true);
        } else {
            return false;
        }
        drop(s);
        SetFocus(self.hwnd);
        self.layout();
        true
    }
}
