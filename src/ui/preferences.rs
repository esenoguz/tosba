mod dropdown;
use super::*;
use crate::{client, device, live};
use dropdown::Dropdown;
use settings::Settings;
use std::time::Instant;
const CORNERS: [&str; 4] = ["Sol üst", "Sağ üst", "Sol alt", "Sağ alt"];
const COLLECTIONS: [&str; 7] = [
    "Maskotlar",
    "Low Poly",
    "Piksel",
    "Siber",
    "Low Poly 2",
    "Anime 1",
    "Anime 2",
];
const RANGES: [std::ops::Range<usize>; COLLECTIONS.len()] = [
    0..25,
    25..50,
    50..75,
    75..100,
    100..130,
    130..155,
    155..super::photos::COUNT,
];
const GALLERY: usize = 6;
const SECTIONS: [(&str, &str); 7] = [
    ("Hesabım", "\u{e77b}"),
    ("Ses ve mikrofon", "\u{e720}"),
    ("Ekran paylaşımı", "\u{e7f4}"),
    ("Bağlantı", "\u{e701}"),
    ("Oyun içi katman", "\u{e7fc}"),
    ("Profil fotoğrafı", "\u{e722}"),
    ("Avatarlar", "\u{e91b}"),
];
#[derive(Copy, Clone, PartialEq, Eq)]
enum Key {
    Tab(usize),
    Exit,
    Save,
    Remember,
    Startup,
    Tray,
    Input,
    Output,
    InVol,
    OutVol,
    Test,
    Noise,
    Echo,
    Auto,
    Sense,
    Ptt,
    Bind,
    Resolution,
    Fps,
    Quality,
    Server,
    Overlay,
    SpeakersOnly,
    ShowNames,
    Corner,
    AvatarSize,
    Opacity,
    OverlayBind,
    PickPhoto,
    RemovePhoto,
    Collection(usize),
    Gamer(usize),
}
use Key::*;
impl Key {
    fn range(self) -> Option<(u32, u32)> {
        match self {
            InVol | OutVol => Some((0, 200)),
            Sense => Some((0, 100)),
            Quality => Some((35, 90)),
            Opacity => Some((20, 100)),
            _ => None,
        }
    }
}
pub(super) struct Prefs {
    pub tab: usize,
    pub test: Option<live::MicTest>,
    data: Settings,
    hits: Vec<(Key, RECT)>,
    hot: Option<Key>,
    drag: Option<Key>,
    capture: Option<Key>,
    dropdown: Option<Dropdown>,
    profile: Option<String>,
    photo: Option<String>,
    collection: usize,
    thumbnails: Vec<String>,
    selected_avatar: Option<usize>,
    original: String,
    error: String,
    last: Instant,
}
fn metrics(w: i32, h: i32) -> (i32, i32, i32, i32) {
    let side = 216 + ((w - 1000) / 2).max(0);
    let x = side + 32;
    (side, x, ((h - 516) / 5).clamp(0, 42), (w - x - 64).min(660))
}
pub(super) fn name_rect(w: i32, h: i32) -> RECT {
    let (_, x, y, b) = metrics(w, h);
    rect(x + 12, y + 108, b - 24, 23)
}
fn key_name(key: u32) -> String {
    let mut name = [0u16; 64];
    unsafe {
        let scan = MapVirtualKeyW(key, MAPVK_VK_TO_VSC_EX);
        let n = GetKeyNameTextW(
            (((scan & 255) << 16) | if scan > 255 { 1 << 24 } else { 0 }) as i32,
            name.as_mut_ptr(),
            64,
        );
        if n > 0 {
            return String::from_utf16_lossy(&name[..n as usize]);
        }
    }
    format!("Tuş {key}")
}
impl Prefs {
    fn sections(&self) -> usize {
        if self.profile.is_some() {
            SECTIONS.len()
        } else {
            5
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Key> {
        self.hits
            .iter()
            .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map(|p| p.0)
    }
    fn slide(&mut self, k: Key, x: i32) {
        if let Some((lo, hi)) = k.range() {
            let Some((_, r)) = self.hits.iter().find(|p| p.0 == k) else {
                return;
            };
            let width = (r.right - r.left - 12).max(1);
            let n = lo
                + (((x - r.left - 6).clamp(0, width) * (hi - lo) as i32 + width / 2) / width)
                    as u32;
            match k {
                InVol => self.data.input_volume = n,
                OutVol => self.data.output_volume = n,
                Sense => self.data.sensitivity = n,
                Quality => self.data.quality = n,
                Opacity => self.data.overlay_opacity = n,
                _ => {}
            }
        }
    }
    pub(super) unsafe fn paint(&mut self, dc: HDC, f: &Fonts, w: i32, h: i32) {
        self.hits.clear();
        // Keep images for the visible collection only. Mouse hover repaints
        // the preferences pane frequently, even while a call is active.
        if self.tab == GALLERY && self.thumbnails.is_empty() {
            let range = RANGES[self.collection].clone();
            self.thumbnails.extend(range.map(super::photos::gamer));
        }
        let (side, x, y, b) = metrics(w, h);
        let l = side - 202;
        let half = (b - 20) / 2;
        let right = x + half + 20;
        let s = &self.data;
        let txt = |font, color, text: &str, x, y, w, h| {
            draw(dc, font, color, text, rect(x, y, w, h), LINE_TEXT);
        };
        let sections = &SECTIONS[..self.sections()];
        panel(dc, rect(0, 0, side, h), PANEL, 0);
        txt(
            f.small,
            MUTED,
            "KULLANICI AYARLARI",
            l + 10,
            y + 20,
            185,
            26,
        );
        for (i, &(label, symbol)) in sections.iter().enumerate() {
            let yy = y + 54 + i as i32 * 41;
            let r = rect(l, yy, 188, 36);
            self.hits.push((Tab(i), r));
            if i == self.tab || self.hot == Some(Tab(i)) {
                panel(dc, r, if self.tab == i { LINE } else { FIELD }, 6);
            }
            let color = if i == self.tab { TEXT } else { MUTED };
            txt(f.symbols, color, symbol, l + 12, yy, 24, 36);
            txt(f.strong, color, label, l + 40, yy, 145, 36);
        }
        let rule_y = y + 68 + 41 * sections.len() as i32;
        panel(dc, rect(l + 8, rule_y, 170, 1), LINE, 0);
        txt(
            f.small,
            MUTED,
            concat!("Tosba   •   ", env!("CARGO_PKG_VERSION")),
            l + 10,
            rule_y + 9,
            166,
            28,
        );
        txt(
            f.small,
            MUTED,
            &crate::upgrade::status(),
            l + 10,
            rule_y + 34,
            172,
            26,
        );
        txt(f.heading, TEXT, sections[self.tab].0, x, y + 16, b - 48, 36);
        let close = rect(x + b - 34, y + 16, 34, 34);
        self.hits.push((Exit, close));
        panel(dc, close, MUTED, 17);
        panel(
            dc,
            rect(close.left + 2, close.top + 2, 30, 30),
            if self.hot == Some(Exit) { LINE } else { BG },
            15,
        );
        draw(
            dc,
            f.symbols,
            TEXT,
            "\u{e8bb}",
            close,
            LINE_TEXT | DT_CENTER,
        );
        txt(f.small, MUTED, "ESC", close.left + 5, close.bottom, 34, 20);
        let hot = self.hot;
        let expanded = self.dropdown.as_ref().map(|d| d.key);
        let hits = std::cell::RefCell::new(&mut self.hits);
        let toggle = |k, title: &str, x, yy, width, active: bool| {
            let yy = y + yy;
            hits.borrow_mut().push((k, rect(x, yy, width, 38)));
            txt(
                f.strong,
                if hot == Some(k) { TEXT } else { rgb(0xdbdee1) },
                title,
                x,
                yy,
                width - 50,
                38,
            );
            let tx = x + width - 40;
            panel(
                dc,
                rect(tx, yy + 8, 40, 22),
                if active { rgb(0x248b56) } else { rgb(0x666b75) },
                12,
            );
            panel(
                dc,
                rect(tx + if active { 21 } else { 3 }, yy + 11, 16, 16),
                TEXT,
                8,
            );
        };
        let select = |k, label: &str, value: &str, x, yy, width| {
            let yy = y + yy;
            txt(f.small, MUTED, label, x, yy, width, 20);
            let r = rect(x, yy + 24, width, 36);
            hits.borrow_mut().push((k, r));
            let open = expanded == Some(k) || self.capture == Some(k);
            if open {
                panel(dc, rect(x - 2, yy + 22, width + 4, 40), BRAND, 7);
            }
            panel(dc, r, if hot == Some(k) && !open { FIELD } else { DEEP }, 5);
            txt(f.strong, TEXT, value, x + 10, yy + 24, width - 40, 36);
            txt(
                f.symbols,
                if open { TEXT } else { MUTED },
                if matches!(k, Bind | OverlayBind) {
                    "\u{e765}"
                } else if open {
                    "\u{e70e}"
                } else {
                    "\u{e70d}"
                },
                x + width - 26,
                yy + 24,
                24,
                36,
            );
        };
        let slider = |k: Key, title: &str, value: u32, x, yy, width| {
            let yy = y + yy;
            let (min, max) = k.range().unwrap();
            let z = x + 6 + (width - 12) * (value - min) as i32 / (max - min) as i32;
            txt(f.small, MUTED, title, x, yy, width - 52, 20);
            draw(
                dc,
                f.small,
                TEXT,
                &format!("%{value}"),
                rect(x + width - 52, yy, 52, 20),
                LINE_TEXT | DT_RIGHT,
            );
            hits.borrow_mut().push((k, rect(x, yy + 20, width, 26)));
            panel(dc, rect(x + 4, yy + 31, width - 8, 5), rgb(0x50535b), 2);
            panel(dc, rect(x + 4, yy + 31, z - x - 3, 5), BRAND, 2);
            panel(dc, rect(z - 5, yy + 24, 10, 19), TEXT, 3);
        };
        let hint = |text: &str, yy| {
            draw(
                dc,
                f.small,
                MUTED,
                text,
                rect(x, y + yy, b, 40),
                WRAP | DT_END_ELLIPSIS,
            );
        };
        match self.tab {
            0 => {
                txt(f.small, MUTED, "KULLANICI ADI", x, y + 72, b, 22);
                panel(dc, rect(x, y + 99, b, 42), FIELD, 6);
                hint(
                    "Adını değiştirdiğinde yeniden bağlanırsın ve açık yayın durur.",
                    151,
                );
                toggle(Remember, "Beni hatırla", x, 199, b, s.remember);
                hint(
                    "Parolanı bu bilgisayarda Windows hesabınla şifreleyerek saklar.",
                    239,
                );
                toggle(
                    Startup,
                    "Windows açıldığında Tosba’yı başlat",
                    x,
                    288,
                    b,
                    s.startup,
                );
                toggle(Tray, "Sistem tepsisine küçült", x, 345, b, s.tray);
                hint(
                    "Küçültünce sesli görüşmen sürer. Pencereyi × ile kapatırsan Tosba kapanır.",
                    387,
                );
            }
            1 => {
                select(
                    Input,
                    "GİRİŞ AYGITI",
                    if s.input.is_empty() {
                        "Windows varsayılanı"
                    } else {
                        &s.input
                    },
                    x,
                    66,
                    half,
                );
                select(
                    Output,
                    "ÇIKIŞ AYGITI",
                    if s.output.is_empty() {
                        "Windows varsayılanı"
                    } else {
                        &s.output
                    },
                    right,
                    66,
                    half,
                );
                slider(InVol, "Mikrofon", s.input_volume, x, 139, half);
                slider(OutVol, "Kulaklık", s.output_volume, right, 139, half);
                let r = rect(x, y + 199, 146, 34);
                hits.borrow_mut().push((Test, r));
                panel(
                    dc,
                    r,
                    if self.test.is_some() {
                        DANGER
                    } else if hot == Some(Test) {
                        rgb(0x7480ff)
                    } else {
                        BRAND
                    },
                    5,
                );
                draw(
                    dc,
                    f.strong,
                    TEXT,
                    if self.test.is_some() {
                        "Testi durdur"
                    } else {
                        "Mikrofonu dene"
                    },
                    r,
                    LINE_TEXT | DT_CENTER,
                );
                let level = self.test.as_ref().map_or(0, |t| t.level());
                txt(
                    f.small,
                    MUTED,
                    self.test
                        .as_ref()
                        .map_or("2 sn konuş, sonra kendini dinle", |t| {
                            if t.playing() {
                                "Dinle • yalnızca bu cihazda"
                            } else {
                                "Konuş • yalnızca bu cihazda"
                            }
                        }),
                    x + 164,
                    y + 194,
                    b - 164,
                    24,
                );
                let part = (b - 164) / 24;
                for i in 0..24 {
                    panel(
                        dc,
                        rect(x + 164 + i * part, y + 220, part - 3, 9),
                        if i * 100 < (level * 24) as i32 {
                            MINT
                        } else {
                            LINE
                        },
                        2,
                    );
                }
                panel(dc, rect(x, y + 247, b, 1), LINE, 0);
                toggle(Noise, "Gürültü engelleme", x, 259, half, s.noise);
                toggle(Echo, "Yankı engelleme", right, 259, half, s.echo);
                toggle(Ptt, "Bas konuş", x, 311, half, s.ptt);
                if s.ptt {
                    let binding = key_name(s.ptt_key);
                    select(
                        Bind,
                        "KONUŞMA TUŞU",
                        if self.capture == Some(Bind) {
                            "Bir tuşa bas…"
                        } else {
                            &binding
                        },
                        right,
                        310,
                        half,
                    );
                    hint(
                        "Tuşa basılı tuttuğunda sesin iletilir. Başka bir uygulamadayken de çalışır.",
                        384,
                    );
                } else {
                    txt(f.strong, MINT, "Ses aktivasyonu", right, y + 311, half, 38);
                    toggle(
                        Auto,
                        "Otomatik hassasiyet",
                        x,
                        371,
                        half,
                        s.auto_sensitivity,
                    );
                    if !s.auto_sensitivity {
                        slider(Sense, "Hassasiyet", s.sensitivity, right, 366, half);
                    }
                }
            }
            2 => {
                select(
                    Resolution,
                    "ÇÖZÜNÜRLÜK",
                    &format!("{}p", s.resolution),
                    x,
                    80,
                    half,
                );
                select(Fps, "KARE HIZI", &format!("{} FPS", s.fps), right, 80, half);
                slider(Quality, "Görüntü kalitesi", s.quality, x, 179, b);
                panel(dc, rect(x, y + 264, b, 108), PANEL, 8);
                txt(
                    f.strong,
                    TEXT,
                    "Uyarlanabilir yayın",
                    x + 16,
                    y + 276,
                    b - 32,
                    26,
                );
                draw(
                    dc,
                    f.body,
                    MUTED,
                    "Seçtiğin değerler üst sınırdır. Yükleme hızını korumak için kare hızı ve kalite gerektiğinde düşer.",
                    rect(x + 16, y + 308, b - 32, 57),
                    WRAP,
                );
            }
            3 => {
                toggle(
                    Server,
                    "Yalnızca sunucu üzerinden bağlan",
                    x,
                    72,
                    b,
                    s.server_only,
                );
                hint(
                    if s.server_only {
                        "Ses ve görüntü WSS ile sunucudan geçer. Değişiklik yayını durdurur."
                    } else {
                        "Otomatik • Önce P2P denenir, gerekirse TURN veya WSS kullanılır. Mod değişirse yayın durur."
                    },
                    118,
                );
                for (i, (label, value)) in client::stats().iter().enumerate() {
                    let yy = y + 176 + i as i32 * 39;
                    txt(f.strong, MUTED, label, x, yy, half, 38);
                    draw(
                        dc,
                        f.strong,
                        TEXT,
                        value,
                        rect(x + half, yy, b - half, 38),
                        LINE_TEXT | DT_RIGHT,
                    );
                    panel(dc, rect(x, yy + 38, b, 1), LINE, 0);
                }
            }
            4 => {
                toggle(Overlay, "Oyun içi katmanı etkinleştir", x, 74, b, s.overlay);
                toggle(
                    SpeakersOnly,
                    "Yalnızca konuşanlar",
                    x,
                    121,
                    half,
                    s.overlay_speakers,
                );
                toggle(
                    ShowNames,
                    "Kullanıcı adları",
                    right,
                    121,
                    half,
                    s.overlay_names,
                );
                panel(dc, rect(x, y + 174, b, 1), LINE, 0);
                select(
                    Corner,
                    "KONUM",
                    CORNERS[s.overlay_corner as usize],
                    x,
                    193,
                    half,
                );
                select(
                    AvatarSize,
                    "FOTOĞRAF BOYUTU",
                    &format!("{} px", s.overlay_size),
                    right,
                    193,
                    half,
                );
                let key = key_name(s.overlay_key);
                select(
                    OverlayBind,
                    "GÖSTER / GİZLE",
                    if self.capture == Some(OverlayBind) {
                        "Bir tuşa bas…"
                    } else {
                        &key
                    },
                    x,
                    274,
                    half,
                );
                slider(Opacity, "Opaklık", s.overlay_opacity, right, 281, half);
                hint(
                    "Ses kanalındayken arkadaşlarını oyunun üzerinde görebilirsin. Kısayolu değiştirmek için tuş alanına tıkla.",
                    360,
                );
            }
            5 => {
                let name = self.profile.as_deref().unwrap_or_default();
                let cx = x + b / 2;
                panel(dc, rect(x, y + 75, b, 195), PANEL, 10);
                let top = y + 99;
                let size = 104;
                let left = cx - size / 2;
                panel(
                    dc,
                    rect(left - 4, top - 4, size + 8, size + 8),
                    DEEP,
                    size / 2 + 4,
                );
                match self.photo.as_deref() {
                    None => avatar(dc, f, name, left, top, size),
                    Some("") => {
                        let r = rect(left, top, size, size);
                        panel(dc, r, BRAND, size / 2);
                        let initial = name
                            .chars()
                            .next()
                            .unwrap_or('?')
                            .to_uppercase()
                            .to_string();
                        draw(dc, f.display, TEXT, &initial, r, LINE_TEXT | DT_CENTER);
                    }
                    Some(photo) => super::photos::preview(dc, photo, left, top, size),
                }
                draw(
                    dc,
                    f.heading,
                    TEXT,
                    name,
                    rect(x + 12, y + 215, b - 24, 35),
                    LINE_TEXT | DT_CENTER,
                );
                for (key, caption, left, bg, fg) in [
                    (PickPhoto, "Fotoğraf seç", x, BRAND, TEXT),
                    (RemovePhoto, "Fotoğrafı kaldır", right, FIELD, RED),
                ] {
                    let r = rect(left, y + 290, half, 40);
                    hits.borrow_mut().push((key, r));
                    panel(
                        dc,
                        r,
                        if hot == Some(key) {
                            if key == PickPhoto {
                                rgb(0x6976ff)
                            } else {
                                DANGER
                            }
                        } else {
                            bg
                        },
                        6,
                    );
                    draw(dc, f.strong, fg, caption, r, LINE_TEXT | DT_CENTER);
                }
                hint(
                    match self.photo.as_deref() {
                        Some("") => {
                            "Kaydettiğinde fotoğrafın kaldırılır ve adının ilk harfi görünür."
                        }
                        Some(_) => "Yeni fotoğrafını arkadaşlarınla paylaşmak için Kaydet’e tıkla.",
                        None => "Fotoğrafın sohbetlerde ve ses kanalında adının yanında görünür.",
                    },
                    355,
                );
            }
            GALLERY => {
                let count = rect(x + 101, y + 23, 42, 23);
                panel(dc, count, LINE, 11);
                draw(
                    dc,
                    f.small,
                    TEXT,
                    &super::photos::COUNT.to_string(),
                    count,
                    LINE_TEXT | DT_CENTER,
                );
                let header = y + 72;
                panel(dc, rect(x, header, b, 40), DEEP, 8);
                for (index, label) in COLLECTIONS.iter().enumerate() {
                    let key = Collection(index);
                    let section = (b - 6) / COLLECTIONS.len() as i32;
                    let r = rect(x + 3 + index as i32 * section, header + 3, section, 34);
                    let active = self.collection == index;
                    hits.borrow_mut().push((key, r));
                    if active || hot == Some(key) {
                        panel(dc, r, if active { BRAND } else { FIELD }, 6);
                    }
                    let color = if active || hot == Some(key) {
                        TEXT
                    } else {
                        MUTED
                    };
                    let label = if section < 94 {
                        match index {
                            0 => "Maskot",
                            1 => "Poly 1",
                            4 => "Poly 2",
                            _ => *label,
                        }
                    } else {
                        *label
                    };
                    let font = if section < 94 { f.small } else { f.strong };
                    draw(dc, font, color, label, r, LINE_TEXT | DT_CENTER);
                    if !active
                        && self
                            .selected_avatar
                            .is_some_and(|id| RANGES[index].contains(&id))
                    {
                        panel(
                            dc,
                            rect(r.left + section / 2 - 6, r.bottom - 5, 12, 3),
                            MINT,
                            3,
                        );
                    }
                }
                let top = header + 52;
                let row = ((h - top - 76) / 5).min(98);
                let columns = self.thumbnails.len().div_ceil(5) as i32;
                let column = b / columns;
                let size = (row - 16).min(column - 16).clamp(24, 76);
                for (offset, photo) in self.thumbnails.iter().enumerate() {
                    let index = RANGES[self.collection].start + offset;
                    let key = Gamer(index);
                    let active = self.selected_avatar == Some(index);
                    let cx = x + (offset as i32 % columns) * column + column / 2;
                    let cy = top + (offset as i32 / columns) * row + row / 2;
                    let tile = rect(cx - column / 2 + 3, cy - row / 2 + 2, column - 6, row - 4);
                    hits.borrow_mut().push((key, tile));
                    let bg = if active {
                        rgb(0x393d62)
                    } else if hot == Some(key) {
                        LINE
                    } else {
                        PANEL
                    };
                    panel(dc, tile, bg, 8);
                    let left = cx - size / 2;
                    let upper = cy - size / 2;
                    if active || hot == Some(key) {
                        let ring = rect(left - 4, upper - 4, size + 8, size + 8);
                        panel(
                            dc,
                            ring,
                            if active { rgb(0x939dff) } else { MUTED },
                            size / 2 + 4,
                        );
                        panel(
                            dc,
                            rect(left - 2, upper - 2, size + 4, size + 4),
                            DEEP,
                            size / 2 + 2,
                        );
                    }
                    super::photos::preview(dc, photo, left, upper, size);
                    if active {
                        let check = rect(left + size - 14, upper + size - 15, 19, 19);
                        panel(dc, check, BRAND, 10);
                        draw(
                            dc,
                            f.symbols,
                            TEXT,
                            "\u{e73e}",
                            check,
                            LINE_TEXT | DT_CENTER,
                        );
                    }
                }
            }
            _ => unreachable!(),
        }
        let save = rect(x + b - 134, h - 61, 134, 38);
        hits.borrow_mut().push((Save, save));
        panel(
            dc,
            save,
            if hot == Some(Save) {
                rgb(0x6976ff)
            } else {
                BRAND
            },
            6,
        );
        draw(dc, f.strong, TEXT, "Kaydet", save, LINE_TEXT | DT_CENTER);
        let mut hint = "Esc ile kaydetmeden çık".to_owned();
        if self.tab == GALLERY {
            hint = if let Some(id) = self.selected_avatar {
                let page = RANGES.iter().position(|r| r.contains(&id)).unwrap();
                format!(
                    "Seçimin   •   {} {:02}",
                    COLLECTIONS[page],
                    id - RANGES[page].start + 1
                )
            } else {
                "Bir avatar seçip Kaydet’e tıkla.".into()
            };
        }
        draw(
            dc,
            f.small,
            if self.error.is_empty() { MUTED } else { RED },
            if self.error.is_empty() {
                &hint
            } else {
                &self.error
            },
            rect(x, h - 60, b - 148, 46),
            WRAP | DT_END_ELLIPSIS,
        );
        if let Some(d) = self.dropdown.as_mut() {
            if let Some((_, anchor)) = hits.borrow().iter().find(|(k, _)| *k == d.key) {
                d.paint(dc, f, *anchor, w, h);
            }
        }
    }
}

impl Ui {
    pub(super) unsafe fn open_preferences(&self) {
        if self.prefs.borrow().is_some() || self.state.borrow().waiting {
            return;
        }
        let original = text_of(self.child(NAME));
        let mut data = (*settings::get()).clone();
        data.name = self
            .state
            .borrow()
            .me
            .clone()
            .unwrap_or_else(|| original.clone());
        SetWindowTextW(self.child(NAME), wide(&data.name).as_ptr());
        *self.prefs.borrow_mut() = Some(Prefs {
            data,
            tab: 0,
            test: None,
            hits: vec![],
            hot: None,
            drag: None,
            capture: None,
            dropdown: None,
            profile: self.state.borrow().me.clone(),
            photo: None,
            collection: 0,
            thumbnails: Vec::new(),
            selected_avatar: None,
            original,
            error: String::new(),
            last: Instant::now(),
        });
        self.layout();
        SetFocus(self.hwnd);
    }
    unsafe fn finish_preferences(&self, save: bool) {
        let Some(mut p) = self.prefs.take() else {
            return;
        };
        p.test = None;
        let current = self.state.borrow().me.clone();
        let mut name = p.original.clone();
        if save {
            name = text_of(self.child(NAME)).trim().to_owned();
            p.data.name = name.clone();
            if (name.is_empty() && current.is_some())
                || name.chars().count() > 20
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
            {
                p.error = "Adında 1–20 harf, rakam, _ veya - kullan.".into();
                p.tab = 0;
                self.prefs.replace(Some(p));
                self.layout();
                SetFocus(self.child(NAME));
                return;
            }
            let reconnect = current.as_ref().is_some_and(|old| {
                old != &name || p.data.server_only != settings::get().server_only
            });
            if p.data.overlay && p.data.ptt && p.data.overlay_key == p.data.ptt_key {
                p.error = "Bas konuş ve katman için farklı tuşlar seç.".into();
                p.tab = 4;
                self.prefs.replace(Some(p));
                self.layout();
                return;
            }
            if p.photo.is_some() && (current.is_none() || p.profile != current) {
                self.status("Fotoğrafı değiştirmek için yeniden giriş yap.");
                self.layout();
                return;
            }
            if let Err(e) = settings::save(p.data.clone(), &self.session_password.borrow()) {
                p.error = e.to_string();
                self.prefs.replace(Some(p));
                InvalidateRect(self.hwnd, null(), 0);
                return;
            }
            if let Some(photo) = p.photo {
                if self.bridge.actions.send(Action::Photo(photo)).is_err() {
                    self.status("Fotoğraf gönderilemedi. Bağlantı kapandı.");
                }
            }
            if reconnect {
                let _ = self.bridge.actions.send(Action::Reconnect(name.clone()));
            }
        }
        SetWindowTextW(self.child(NAME), wide(&name).as_ptr());
        self.layout();
        SetFocus(self.child(if current.is_some() {
            CHAT
        } else if name.is_empty() {
            NAME
        } else {
            PASSWORD
        }));
    }
    unsafe fn activate(&self, k: Key, x: i32) {
        if matches!(k, Exit | Save) {
            self.finish_preferences(k == Save);
            return;
        }
        SetFocus(self.hwnd);
        let choice = if k == PickPhoto {
            // Common dialogs pump window messages, so open before borrowing preferences.
            super::photos::pick(self.hwnd)
        } else {
            Ok(None)
        };
        let mut guard = self.prefs.borrow_mut();
        let Some(p) = guard.as_mut() else { return };
        let testing = p.test.take().is_some();
        p.error.clear();
        p.capture = None;
        p.dropdown = None;
        let selected = match choice {
            Ok(c) => c,
            Err(e) => {
                p.error = e.to_string();
                None
            }
        };
        let s = &mut p.data;
        match k {
            Tab(t) => {
                p.tab = t;
                p.hits.clear();
                p.hot = None;
                if t != GALLERY {
                    p.thumbnails.clear();
                }
            }
            Test if !testing => match live::test(s) {
                Ok(t) => p.test = Some(t),
                Err(e) => p.error = format!("{e:#}"),
            },
            Input | Output | Resolution | Fps | Corner | AvatarSize => match Dropdown::open(k, s) {
                Ok(menu) => p.dropdown = Some(menu),
                Err(e) => p.error = e.to_string(),
            },
            Noise => s.noise = !s.noise,
            Echo => s.echo = !s.echo,
            Auto => s.auto_sensitivity = !s.auto_sensitivity,
            Remember => s.remember = !s.remember,
            Startup => s.startup = !s.startup,
            Tray => s.tray = !s.tray,
            Server => s.server_only = !s.server_only,
            Ptt => s.ptt = !s.ptt,
            Overlay => s.overlay = !s.overlay,
            SpeakersOnly => s.overlay_speakers = !s.overlay_speakers,
            ShowNames => s.overlay_names = !s.overlay_names,
            PickPhoto => {
                if selected.is_some() {
                    p.photo = selected;
                    p.selected_avatar = None;
                }
            }
            RemovePhoto => {
                p.photo = Some(String::new());
                p.selected_avatar = None;
            }
            Collection(index) if index != p.collection => {
                p.collection = index;
                p.thumbnails.clear();
                p.hits.clear();
                p.hot = None;
            }
            Gamer(index) => {
                p.photo = Some(super::photos::gamer(index));
                p.selected_avatar = Some(index);
            }
            Bind | OverlayBind => p.capture = Some(k),
            _ if k.range().is_some() => {
                p.slide(k, x);
                p.drag = Some(k);
            }
            _ => {}
        }
        drop(guard);
        if k.range().is_some() {
            SetCapture(self.hwnd);
        }
        if matches!(k, Tab(_)) {
            self.layout();
        }
        InvalidateRect(self.hwnd, null(), 0);
    }
    pub(super) unsafe fn preference_event(&self, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        if matches!(msg, WM_KILLFOCUS | WM_NCLBUTTONDOWN | WM_CANCELMODE) {
            if let Ok(mut guard) = self.prefs.try_borrow_mut() {
                if guard.as_mut().and_then(|p| p.dropdown.take()).is_some() {
                    InvalidateRect(self.hwnd, null(), 0);
                }
            }
            return false;
        }
        if !matches!(
            msg,
            WM_MOUSEMOVE
                | WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_CAPTURECHANGED
                | WM_MOUSEWHEEL
                | WM_LBUTTONDBLCLK
        ) {
            return false;
        }
        let Ok(mut guard) = self.prefs.try_borrow_mut() else {
            return false;
        };
        let Some(p) = guard.as_mut() else {
            return false;
        };
        let dpi = self.dpi.get();
        let x = (lp as i16 as i32) * 96 / dpi;
        let y = ((lp >> 16) as i16 as i32) * 96 / dpi - TITLE;
        let key = p.hit(x, y);
        if let Some(menu) = p.dropdown.as_mut() {
            match msg {
                WM_LBUTTONDOWN => {
                    if menu.point(x, y) {
                        menu.apply(&mut p.data);
                    }
                    p.dropdown = None;
                    p.hot = None;
                }
                WM_MOUSEMOVE => {
                    let old = menu.focus;
                    if menu.point(x, y) {
                        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                    }
                    if old == menu.focus {
                        return true;
                    }
                }
                WM_MOUSEWHEEL => menu.scroll((wp >> 16) as i16 as i32),
                _ => return true,
            }
            InvalidateRect(self.hwnd, null(), 0);
            return true;
        }
        match msg {
            WM_LBUTTONDOWN => {
                drop(guard);
                if let Some(k) = key {
                    self.activate(k, x);
                }
            }
            WM_MOUSEMOVE => {
                if let Some(k) = p.drag {
                    p.slide(k, x);
                }
                if key.is_some() {
                    SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                }
                if p.hot != key || p.drag.is_some() {
                    p.hot = key;
                    InvalidateRect(self.hwnd, null(), 0);
                }
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if p.drag.take().is_some() && msg == WM_LBUTTONUP {
                    drop(guard);
                    ReleaseCapture();
                }
            }
            _ => {}
        }
        true
    }
    pub(super) unsafe fn preference_key(&self, message: &MSG) -> bool {
        if message.message != WM_KEYDOWN {
            return false;
        }
        let key = message.wParam as u16;
        let mut guard = self.prefs.borrow_mut();
        let Some(p) = guard.as_mut() else {
            if key == VK_OEM_COMMA && GetKeyState(VK_CONTROL as i32) < 0 {
                drop(guard);
                self.open_preferences();
                return true;
            }
            return false;
        };
        if let Some(menu) = p.dropdown.as_mut() {
            match key {
                VK_RETURN | VK_SPACE => {
                    menu.apply(&mut p.data);
                    p.dropdown = None;
                }
                VK_ESCAPE | VK_TAB => p.dropdown = None,
                _ => menu.navigate(key),
            }
            InvalidateRect(self.hwnd, null(), 0);
            if key != VK_TAB {
                return true;
            }
        }
        if let Some(binding) = p.capture.take() {
            if key != VK_ESCAPE {
                if binding == OverlayBind {
                    p.data.overlay_key = key as u32;
                } else {
                    p.data.ptt_key = key as u32;
                }
            }
            InvalidateRect(self.hwnd, null(), 0);
            return true;
        }
        if key == VK_ESCAPE || key == VK_RETURN {
            if message.lParam & (1 << 30) != 0 {
                return true;
            }
            drop(guard);
            self.finish_preferences(key == VK_RETURN);
            return true;
        }
        if key == VK_TAB {
            let count = p.sections();
            let step = if GetKeyState(VK_SHIFT as i32) < 0 {
                count - 1
            } else {
                1
            };
            let next = (p.tab + step) % count;
            drop(guard);
            self.activate(Tab(next), 0);
            return true;
        }
        false
    }
    pub(super) unsafe fn preference_tick(&self) {
        let mut guard = self.prefs.borrow_mut();
        let Some(p) = guard.as_mut() else { return };
        if p.test.is_some() || (p.tab == 3 && p.last.elapsed().as_millis() >= 1000) {
            if let Some(e) = p.test.as_ref().and_then(|t| t.error()) {
                p.error = e;
                p.test = None;
            }
            p.last = Instant::now();
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
}
#[cfg(test)]
impl Ui {
    pub(super) unsafe fn check_prefs(&self) -> Result<()> {
        self.submit(SWITCH_AUTH);
        ensure!(
            self.state.borrow().register && text_of(self.child(JOIN)) == "Kayıt ol",
            "registration toggle"
        );
        SetWindowTextW(self.child(NAME), w!("SesFormTest"));
        SetWindowTextW(self.child(PASSWORD), w!("form-test-01234"));
        SetWindowTextW(self.child(CONFIRM), w!("form-test-55555"));
        self.submit(JOIN);
        ensure!(
            !self.state.borrow().waiting && self.state.borrow().status.contains("eşleşmiyor"),
            "mismatch"
        );
        self.submit(SWITCH_AUTH);
        ensure!(
            !self.state.borrow().register && text_of(self.child(CONFIRM)).is_empty(),
            "login toggle"
        );
        self.submit(GEAR);
        {
            let mut guard = self.prefs.borrow_mut();
            let p = guard.as_mut().unwrap();
            ensure!(p.sections() == 5, "no profile before login");
            p.profile = Some("SesFormTest".to_string());
        }
        for (w, h) in [(800, 514), (1160, 708)] {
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
            ensure!(!bits.is_null(), "GDI buffer");
            let old = SelectObject(dc, img);
            canvas(dc, 96);
            for i in 0..SECTIONS.len() {
                self.activate(Tab(i), 0);
                if i == GALLERY {
                    self.activate(Collection(5), 0);
                    self.activate(Gamer(130), 0);
                }
                let mut guard = self.prefs.borrow_mut();
                let p = guard.as_mut().unwrap();
                p.data = Settings::default();
                if i == 4 {
                    p.data.overlay = true;
                }
                panel(dc, rect(0, 0, w, h), BG, 0);
                p.paint(dc, &Fonts::new(96), w, h);
                for (key, r) in &p.hits {
                    ensure!(
                        r.top >= 0 && r.left >= 0 && r.right <= w && r.bottom <= h,
                        "bounds"
                    );
                    ensure!(
                        p.hit((r.left + r.right) / 2, (r.top + r.bottom) / 2) == Some(*key),
                        "target"
                    );
                }
                GdiFlush();
                std::fs::write(
                    format!("target/ses-settings-{w}-{i}.raw"),
                    std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
                )?;
                if i == 2 {
                    let mut menu = Dropdown::open(Resolution, &p.data)?;
                    menu.navigate(VK_DOWN);
                    p.dropdown = Some(menu);
                    p.paint(dc, &Fonts::new(96), w, h);
                    GdiFlush();
                    std::fs::write(
                        format!("target/ses-settings-{w}-7.raw"),
                        std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
                    )?;
                    p.dropdown.take().unwrap().apply(&mut p.data);
                    ensure!(p.data.resolution == 1080, "dropdown keyboard navigation");
                }
                if i == 4 {
                    p.slide(Opacity, 0);
                    ensure!(p.data.overlay_opacity == 20, "opacity minimum");
                    p.slide(Opacity, w);
                    ensure!(p.data.overlay_opacity == 100, "opacity maximum");
                }
                if i == 5 {
                    // A synthetic black thumbnail exercises the draft before upload.
                    p.photo = Some("A".repeat(16384));
                    p.paint(dc, &Fonts::new(96), w, h);
                    drop(guard);
                    self.activate(RemovePhoto, 0);
                    let mut guard = self.prefs.borrow_mut();
                    let p = guard.as_mut().unwrap();
                    ensure!(p.photo.as_deref() == Some(""), "photo removal");
                    p.paint(dc, &Fonts::new(96), w, h);
                    p.photo = None;
                } else if i == GALLERY {
                    drop(guard);
                    for page in 0..COLLECTIONS.len() {
                        self.activate(Collection(page), 0);
                        let mut guard = self.prefs.borrow_mut();
                        let p = guard.as_mut().unwrap();
                        p.paint(dc, &Fonts::new(96), w, h);
                        ensure!(p.thumbnails.len() == RANGES[page].len(), "avatar count");
                        for index in RANGES[page].clone() {
                            let (_, r) = p
                                .hits
                                .iter()
                                .find(|(key, _)| *key == Gamer(index))
                                .context("missing gallery tile")?;
                            ensure!(r.bottom < h - 61 && r.right <= w, "gallery bounds");
                            ensure!(
                                p.hit((r.left + r.right) / 2, (r.top + r.bottom) / 2)
                                    == Some(Gamer(index)),
                                "gallery hit"
                            );
                        }
                        drop(guard);
                        let index = RANGES[page].end - 1;
                        self.activate(Gamer(index), 0);
                        let guard = self.prefs.borrow();
                        let p = guard.as_ref().unwrap();
                        ensure!(p.selected_avatar == Some(index), "gallery selection");
                        ensure!(
                            p.photo == Some(super::photos::gamer(index)),
                            "gallery photo draft"
                        );
                    }
                }
            }
            SelectObject(dc, old);
            DeleteObject(img);
            DeleteDC(dc);
        }
        self.activate(Tray, 0);
        self.finish_preferences(false);
        ensure!(self.prefs.borrow().is_none(), "cancel");
        self.check_spaces()?;
        Ok(())
    }
}
