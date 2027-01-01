//! In-window menus use the same logical coordinates as the preferences pane.
use super::*;

const HEIGHTS: [u32; 5] = [360, 480, 540, 720, 1080];
const RATES: [u32; 6] = [5, 10, 15, 20, 24, 30];
const SIZES: [u32; 4] = [24, 32, 40, 48];
const PAD: i32 = 6;

pub(super) struct Dropdown {
    pub key: Key,
    labels: Vec<String>,
    selected: Option<usize>,
    pub focus: usize,
    first: usize,
    rows: usize,
    bounds: RECT,
    wheel_delta: i32,
}

impl Dropdown {
    pub fn open(key: Key, s: &Settings) -> Result<Self> {
        let nums = |values: &[u32], current, unit: &str| {
            let labels = values.iter().map(|v| format!("{v}{unit}")).collect();
            (labels, values.iter().position(|&v| v == current))
        };
        let (labels, selected) = match key {
            Input | Output => {
                let active = if key == Input { &s.input } else { &s.output };
                let mut items = vec!["Windows varsayılanı".to_owned()];
                items.extend(device::names(key == Input)?);
                let selected = if active.is_empty() {
                    Some(0)
                } else {
                    items.iter().position(|name| name == active)
                };
                (items, selected)
            }
            Resolution => nums(&HEIGHTS, s.resolution, "p"),
            Fps => nums(&RATES, s.fps, " FPS"),
            Corner => (
                CORNERS.map(String::from).to_vec(),
                Some(s.overlay_corner as usize),
            ),
            AvatarSize => nums(&SIZES, s.overlay_size, " px"),
            _ => unreachable!(),
        };
        Ok(Self::new(key, labels, selected))
    }

    fn new(key: Key, labels: Vec<String>, selected: Option<usize>) -> Self {
        Self {
            key,
            labels,
            selected,
            focus: selected.unwrap_or(0),
            first: 0,
            rows: 1,
            bounds: RECT::default(),
            wheel_delta: 0,
        }
    }

    pub fn apply(&self, data: &mut Settings) {
        let i = self.focus;
        match self.key {
            Input | Output => {
                let name = if i == 0 {
                    String::new()
                } else {
                    self.labels[i].clone()
                };
                if self.key == Input {
                    data.input = name;
                } else {
                    data.output = name;
                }
            }
            Resolution => data.resolution = HEIGHTS[i],
            Fps => data.fps = RATES[i],
            Corner => data.overlay_corner = i as u32,
            AvatarSize => data.overlay_size = SIZES[i],
            _ => unreachable!(),
        }
    }

    fn row_height(&self) -> i32 {
        if matches!(self.key, Input | Output) {
            46
        } else {
            36
        }
    }

    fn place(&mut self, anchor: RECT, w: i32, h: i32) {
        let above = anchor.top - 14;
        let below = h - anchor.bottom - 14;
        let height = self.row_height();
        let wanted = self.labels.len().min(7) as i32;
        let up = below < wanted * height + 2 * PAD && above > below;
        let space = if up { above } else { below };
        self.rows = ((space - 2 * PAD) / height).clamp(1, wanted) as usize;
        let mh = self.rows as i32 * height + 2 * PAD;
        let top = if up {
            anchor.top - 5 - mh
        } else {
            anchor.bottom + 5
        };
        let mut mw = anchor.right - anchor.left;
        if matches!(self.key, Input | Output) {
            // Device names often include the interface and driver. Allow two lines.
            mw = mw.max(420).min((w - 24).max(1));
        }
        let left = if anchor.left + mw <= w - 8 {
            anchor.left
        } else {
            anchor.right - mw
        };
        self.bounds = rect(left.max(8), top, mw, mh);
        self.reveal_focus();
    }

    fn reveal_focus(&mut self) {
        self.first = self
            .first
            .min(self.focus)
            .max((self.focus + 1).saturating_sub(self.rows))
            .min(self.labels.len() - self.rows);
    }

    pub fn navigate(&mut self, key: u16) {
        let end = self.labels.len() - 1;
        self.focus = match key {
            VK_HOME => 0,
            VK_END => end,
            VK_UP => self.focus.saturating_sub(1),
            VK_DOWN => (self.focus + 1).min(end),
            VK_PRIOR => self.focus.saturating_sub(self.rows),
            VK_NEXT => (self.focus + self.rows).min(end),
            _ => return,
        };
        self.reveal_focus();
    }

    pub fn scroll(&mut self, delta: i32) {
        self.wheel_delta += delta;
        let step = self.wheel_delta / 120;
        self.wheel_delta %= 120;
        let offset = self.focus - self.first;
        self.first = (self.first as i32 - step * 2).clamp(0, (self.labels.len() - self.rows) as i32)
            as usize;
        self.focus = self.first + offset;
    }

    pub fn point(&mut self, x: i32, y: i32) -> bool {
        let r = self.bounds;
        if x < r.left + PAD || x >= r.right - PAD || y < r.top + PAD || y >= r.bottom - PAD {
            return false;
        }
        self.focus = self.first + ((y - r.top - PAD) / self.row_height()) as usize;
        true
    }

    pub unsafe fn paint(&mut self, dc: HDC, f: &Fonts, anchor: RECT, w: i32, h: i32) {
        self.place(anchor, w, h);
        let r = self.bounds;
        let width = r.right - r.left;
        let height = r.bottom - r.top;
        let row = self.row_height();
        panel(
            dc,
            rect(r.left + 1, r.top + 4, width, height),
            rgb(0x16171a),
            9,
        );
        panel(dc, r, rgb(0x50515b), 8);
        panel(
            dc,
            rect(r.left + 1, r.top + 1, width - 2, height - 2),
            DEEP,
            7,
        );
        let scroll = self.rows < self.labels.len();
        let rw = width - 2 * PAD - if scroll { 6 } else { 0 };
        for offset in 0..self.rows {
            let index = self.first + offset;
            let x = r.left + PAD;
            let y = r.top + PAD + offset as i32 * row;
            let checked = self.selected == Some(index);
            let hot = self.focus == index;
            if hot || checked {
                panel(
                    dc,
                    rect(x, y + 1, rw, row - 2),
                    if hot { rgb(0x41434a) } else { rgb(0x30334a) },
                    5,
                );
            }
            let label = &self.labels[index];
            let mut area = rect(x + 10, y, rw - 46, row);
            let color = if hot || checked { TEXT } else { MUTED };
            if row > 36 {
                // Keep short device labels centered and wrap longer ones to two lines.
                let lines = draw(dc, f.small, color, label, area, DT_WORDBREAK | DT_CALCRECT);
                let used = lines.min(row - 6);
                area.top += (row - used) / 2;
                area.bottom = area.top + used;
                draw(
                    dc,
                    f.small,
                    color,
                    label,
                    area,
                    DT_WORDBREAK | DT_END_ELLIPSIS,
                );
            } else {
                draw(dc, f.strong, color, label, area, LINE_TEXT);
            }
            if checked {
                draw(
                    dc,
                    f.symbols,
                    rgb(0xa8b2ff),
                    "\u{e73e}",
                    rect(x + rw - 32, y, 27, row),
                    LINE_TEXT | DT_CENTER,
                );
            }
        }
        if scroll {
            let track = height - PAD * 2;
            let size = (track * self.rows as i32 / self.labels.len() as i32).max(18);
            let offset =
                (track - size) * self.first as i32 / (self.labels.len() - self.rows) as i32;
            panel(
                dc,
                rect(r.right - 8, r.top + PAD + offset, 4, size),
                rgb(0x71737f),
                2,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflowing_device_menu_reveals_focus_and_bounds_scroll() {
        let options = (0..16).map(|i| format!("Mikrofon {i}")).collect();
        let mut d = Dropdown::new(Output, options, Some(15));
        d.place(rect(502, 390, 234, 36), 800, 514);
        assert!(d.bounds.left >= 0 && d.bounds.right <= 800 && d.bounds.bottom < 390);
        assert_eq!(d.first + d.rows, 16);
        d.navigate(VK_HOME);
        d.scroll(-60);
        assert_eq!(d.first, 0);
        d.scroll(-60);
        assert_eq!(d.first, 2);
        d.navigate(VK_END);
        let mut data = Settings::default();
        d.apply(&mut data);
        assert_eq!(data.output, "Mikrofon 15");
        d.navigate(VK_HOME);
        d.apply(&mut data);
        assert!(data.output.is_empty());
    }
}
