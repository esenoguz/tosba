//! First registration only. The chat remains usable while choosing a companion.
use super::*;
use preferences::SKINS;
#[derive(Default)]
pub(super) struct Welcome {
    hot: Option<u8>,
}

struct Grid {
    bounds: RECT,
    col: i32,
    row: i32,
}
impl Grid {
    fn new(side: i32, end: i32, h: i32) -> Self {
        let available = end - side;
        let width = (available - if available < 360 { 10 } else { 36 }).min(720);
        let col = (width - 16) / 5;
        let row = (col + 26).min(124).min((h - 260) / 2).max(58);
        Self {
            bounds: rect(
                side + (end - side - width) / 2,
                HEADER + 14,
                width,
                row * 2 + 86,
            ),
            col,
            row,
        }
    }
    fn tile(&self, id: u8) -> RECT {
        let r = self.bounds;
        rect(
            r.left + 10 + (id % 5) as i32 * self.col,
            r.top + 72 + (id / 5) as i32 * self.row,
            self.col - 4,
            self.row - 5,
        )
    }
    fn hit(&self, x: i32, y: i32) -> Option<u8> {
        (0..10).find(|&id| {
            let r = self.tile(id);
            x >= r.left && x < r.right && y >= r.top && y < r.bottom
        })
    }
}
impl Welcome {
    pub(super) unsafe fn paint(&self, dc: HDC, f: &Fonts, side: i32, end: i32, h: i32) -> i32 {
        let grid = Grid::new(side, end, h);
        let r = grid.bounds;
        let width = r.right - r.left;
        panel(dc, r, DEEP, 12);
        draw(
            dc,
            f.heading,
            TEXT,
            "Karakterini seç",
            rect(r.left + 14, r.top + 7, width - 28, 32),
            LINE_TEXT,
        );
        draw(
            dc,
            f.small,
            MUTED,
            if width < 520 {
                "Seçmek için bir karaktere tıkla."
            } else {
                "Bir karaktere tıkla. Seçimini daha sonra ayarlardan değiştirebilirsin."
            },
            rect(r.left + 14, r.top + 38, width - 28, 30),
            WRAP | DT_END_ELLIPSIS,
        );
        for (i, name) in SKINS.iter().enumerate() {
            let tile = grid.tile(i as u8);
            let hover = self.hot == Some(i as u8);
            let bg = if hover { 0x434976 } else { 0x2b2d31 };
            panel(dc, tile, rgb(bg), 7);
            let size = (grid.col - 8).min(grid.row - 31).min(84);
            let x = (tile.left + tile.right - size) / 2;
            let y = (tile.top + tile.bottom - size - 20) / 2;
            crew::portrait(dc, i, if hover { 5 } else { 0 }, x, y, size, bg);
            draw(
                dc,
                f.small,
                if hover { TEXT } else { rgb(0xd7d9e3) },
                name,
                rect(
                    tile.left - 2,
                    tile.bottom - 23,
                    tile.right - tile.left + 4,
                    20,
                ),
                LINE_TEXT | DT_CENTER,
            );
        }
        r.bottom - r.top + 10
    }
}
impl Ui {
    pub(super) unsafe fn welcome_event(&self, msg: u32, lp: LPARAM) -> bool {
        if !matches!(msg, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK)
            || self.prefs.borrow().is_some()
            || self.space_dialog.get().is_some()
            || self.picker.borrow().is_some()
        {
            return false;
        }
        let mut state = self.state.borrow_mut();
        let (w, h) = self.size();
        let grid = Grid::new(state.side(), state.end(w), h);
        let Some(card) = state.welcome.as_mut() else {
            return false;
        };

        let dpi = self.dpi.get();
        let hit = grid.hit(
            lp as i16 as i32 * 96 / dpi,
            (lp >> 16) as i16 as i32 * 96 / dpi,
        );
        if card.hot != hit {
            card.hot = hit;
            InvalidateRect(self.hwnd, null(), 0);
        }
        let Some(id) = hit else { return false };
        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
        if msg == WM_LBUTTONDOWN {
            // Wait for the roster acknowledgment before dismissing the card.
            if self.bridge.actions.send(Action::Skin(id)).is_err() {
                state.status = "Karakter kaydedilemedi. Bağlantıyı kontrol et.".into();
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
        true
    }
}
#[test]
fn welcome_targets_fit_chat() {
    for (w, h) in [(800, 514), (970, 514), (1160, 708), (1920, 1000)] {
        let g = Grid::new(SIDE, chat_end(w), h);
        assert!(g.bounds.bottom < h - 116);
        for i in 0..10 {
            let t = g.tile(i);
            assert!(t.left > SIDE && t.right < chat_end(w));
            assert_eq!(
                g.hit((t.left + t.right) / 2, (t.top + t.bottom) / 2),
                Some(i)
            );
        }
    }
}
