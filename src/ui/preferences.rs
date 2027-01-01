mod dropdown;
use super::*;
use crate::{client, device, live};
use dropdown::Dropdown;
use settings::Settings;
use std::time::Instant;
const CORNERS: [&str; 4] = ["Sol üst", "Sağ üst", "Sol alt", "Sağ alt"];
pub(super) const SKINS: [&str; 10] = [
    "Neon",
    "Buz",
    "Poyraz",
    "Gölge",
    "Misket",
    "Ayaz",
    "Kıvılcım",
    "Yonca",
    "Çark",
    "Lila",
];
const CHARACTER_TAB: usize = 5;
const SECTIONS: [(&str, &str); 8] = [
    ("Hesabım", "\u{e77b}"),
    ("Ses ve mikrofon", "\u{e720}"),
    ("Ekran paylaşımı", "\u{e7f4}"),
    ("Bağlantı", "\u{e701}"),
    ("Oyun içi katman", "\u{e7fc}"),
    ("Karakterim", "\u{e8d4}"),
    ("Masaüstü ekibi", "\u{e716}"),
    ("Kısayollar", "\u{e765}"),
];
#[derive(Copy, Clone, PartialEq, Eq)]
enum Key {
    Tab(usize),
    Shortcut(usize),
    ResetKeys,
    Exit,
    Save,
    Remember,
    Startup,
    Tray,
    CloseMinimize,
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
    Crew,
    CrewChat,
    LocateCrew,
    Personality(u8),
    Character(u8),
    CrewNames,
    CrewFullscreen,
    CrewBind,
    Overlay,
    GamesOnly,
    SpeakersOnly,
    ShowNames,
    Corner,
    AvatarSize,
    Opacity,
    OverlayBind,
    PickPhoto,
    RemovePhoto,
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
    initial_skin: Option<u8>,
    skin: Option<u8>,
    step: usize,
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
    rect(x + 148, y + 108, b - 178, 23)
}
const COMMANDS: [(&str, &str, Key); 10] = [
    ("Mikrofonu aç / kapat", "Ctrl + Shift + ", Shortcut(0)),
    ("Kulaklığı aç / kapat", "Ctrl + Shift + ", Shortcut(1)),
    ("Ses kanalından ayrıl", "Ctrl + Shift + ", Shortcut(2)),
    ("Bas konuş", "", Bind),
    ("Masaüstü ekibini göster / gizle", "", CrewBind),
    ("Oyun içi katmanı göster / gizle", "", OverlayBind),
    ("Ayarları aç", "Ctrl + ", Shortcut(6)),
    ("Paylaşım listesini yenile", "", Shortcut(9)),
    ("Kontrolü kabul et", "", Shortcut(7)),
    ("Kontrolü geri al", "Ctrl + Shift + ", Shortcut(8)),
];
fn binding(s: &mut Settings, k: Key) -> &mut u32 {
    match k {
        Bind => &mut s.ptt_key,
        CrewBind => &mut s.crew_key,
        OverlayBind => &mut s.overlay_key,
        Shortcut(0) => &mut s.mute_key,
        Shortcut(1) => &mut s.deafen_key,
        Shortcut(2) => &mut s.leave_key,
        Shortcut(6) => &mut s.preferences_key,
        Shortcut(7) => &mut s.accept_key,
        Shortcut(8) => &mut s.revoke_key,
        Shortcut(9) => &mut s.refresh_key,
        _ => unreachable!(),
    }
}
fn conflict(s: &mut Settings) -> bool {
    let mut used = Vec::new();
    for (_, prefix, k) in COMMANDS {
        let pair = (prefix, *binding(s, k));
        if used.contains(&pair) {
            return true;
        }
        used.push(pair);
    }
    false
}
#[test]
fn shortcuts_are_unique_and_persisted() {
    let mut d = Settings::default();
    assert!(!conflict(&mut d));
    d.deafen_key = d.mute_key;
    assert!(conflict(&mut d));
    d.deafen_key = 0x50;
    let mut saved: Settings = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(saved.deafen_key, 0x50);
    assert!(!conflict(&mut saved));
}
pub(super) fn key_name(key: u32) -> String {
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
    fn changed_skin(&self) -> Option<u8> {
        self.skin.filter(|&id| Some(id) != self.initial_skin)
    }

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
        if k == Sense && self.data.auto_sensitivity {
            return;
        }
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
                if matches!(k, Bind | OverlayBind | CrewBind) {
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
            let disabled = k == Sense && s.auto_sensitivity;
            let dim = rgb(0x94979f);
            txt(
                f.small,
                if disabled { dim } else { MUTED },
                title,
                x,
                yy,
                width - 52,
                20,
            );
            draw(
                dc,
                f.small,
                if disabled { dim } else { TEXT },
                &format!("%{value}"),
                rect(x + width - 52, yy, 52, 20),
                LINE_TEXT | DT_RIGHT,
            );
            if !disabled {
                hits.borrow_mut().push((k, rect(x, yy + 20, width, 26)));
            }
            panel(dc, rect(x + 4, yy + 31, width - 8, 5), rgb(0x50535b), 2);
            panel(
                dc,
                rect(x + 4, yy + 31, z - x - 3, 5),
                if disabled { rgb(0x686b73) } else { BRAND },
                2,
            );
            panel(
                dc,
                rect(z - 5, yy + 24, 10, 19),
                if disabled { dim } else { TEXT },
                3,
            );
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
                panel(dc, rect(x, y + 62, b, 146), DEEP, 14);
                let (left, top, size) = (x + 21, y + 88, 92);
                panel(
                    dc,
                    rect(left - 4, top - 4, size + 8, size + 8),
                    rgb(0x43465c),
                    50,
                );
                let name = self.profile.as_deref().unwrap_or(&s.name);
                let photo = match self.photo.as_deref() {
                    Some("") => false,
                    Some(data) => {
                        super::photos::preview(dc, data, left, top, size);
                        true
                    }
                    None => {
                        self.profile.is_some()
                            && super::photos::draw_cached(dc, name, left, top, size)
                    }
                };
                if !photo {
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
                let col = x + 136;
                txt(f.small, MUTED, "KULLANICI ADI", col, y + 74, b - 154, 20);
                panel(dc, rect(col, y + 99, b - 154, 41), FIELD, 7);
                if self.profile.is_some() {
                    hits.borrow_mut()
                        .push((PickPhoto, rect(left, top, size, size)));
                    let badge = rect(left + 64, top + 63, 32, 32);
                    panel(dc, rect(left + 61, top + 60, 38, 38), DEEP, 19);
                    panel(
                        dc,
                        badge,
                        if hot == Some(PickPhoto) { BRAND } else { FIELD },
                        16,
                    );
                    draw(
                        dc,
                        f.symbols,
                        TEXT,
                        "\u{e722}",
                        badge,
                        LINE_TEXT | DT_CENTER,
                    );
                    let choose = rect(col, y + 152, 174, 36);
                    hits.borrow_mut().push((PickPhoto, choose));
                    panel(
                        dc,
                        choose,
                        if hot == Some(PickPhoto) {
                            rgb(0x6976ff)
                        } else {
                            BRAND
                        },
                        7,
                    );
                    draw(
                        dc,
                        f.strong,
                        TEXT,
                        if photo {
                            "Fotoğrafı değiştir"
                        } else {
                            "Fotoğraf ekle"
                        },
                        choose,
                        LINE_TEXT | DT_CENTER,
                    );
                    if photo {
                        let remove = rect(col + 186, y + 152, 100, 36);
                        hits.borrow_mut().push((RemovePhoto, remove));
                        if hot == Some(RemovePhoto) {
                            panel(dc, remove, DANGER, 7);
                        }
                        draw(dc, f.strong, RED, "Kaldır", remove, LINE_TEXT | DT_CENTER);
                    } else {
                        txt(
                            f.small,
                            MUTED,
                            "PNG, JPG, BMP",
                            col + 188,
                            y + 152,
                            b - 336,
                            36,
                        );
                    }
                } else {
                    txt(
                        f.small,
                        MUTED,
                        "Fotoğraf eklemek için giriş yap.",
                        col,
                        y + 151,
                        b - 154,
                        36,
                    );
                }
                hint(
                    "Adını değiştirirsen yeniden bağlanırsın ve açık yayın durur.",
                    219,
                );
                toggle(Remember, "Beni hatırla", x, 251, b, s.remember);
                panel(dc, rect(x, y + 294, b, 1), LINE, 0);
                toggle(
                    Startup,
                    "Windows açıldığında Tosba’yı başlat",
                    x,
                    300,
                    b,
                    s.startup,
                );
                toggle(Tray, "Sistem tepsisine küçült", x, 343, b, s.tray);
                toggle(
                    CloseMinimize,
                    "× düğmesiyle küçült",
                    x,
                    386,
                    b,
                    s.minimize_on_close,
                );
                hint(
                    if s.minimize_on_close {
                        "Tamamen çıkmak için Alt+F4 veya tepsi menüsünden Çıkış."
                    } else {
                        "× düğmesi Tosba’yı kapatır ve görüşmeyi sonlandırır."
                    },
                    425,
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
                    slider(Sense, "Hassasiyet", s.sensitivity, right, 366, half);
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
                toggle(Overlay, "Oyun içi katmanı etkinleştir", x, 58, b, s.overlay);
                toggle(
                    GamesOnly,
                    "Sadece oyun içinde etkinleştir",
                    x,
                    99,
                    b,
                    s.overlay_games_only,
                );
                toggle(
                    SpeakersOnly,
                    "Yalnızca konuşanlar",
                    x,
                    144,
                    half,
                    s.overlay_speakers,
                );
                toggle(
                    ShowNames,
                    "Kullanıcı adları",
                    right,
                    144,
                    half,
                    s.overlay_names,
                );
                panel(dc, rect(x, y + 190, b, 1), LINE, 0);
                select(
                    Corner,
                    "KONUM",
                    CORNERS[s.overlay_corner as usize],
                    x,
                    204,
                    half,
                );
                select(
                    AvatarSize,
                    "FOTOĞRAF BOYUTU",
                    &format!("{} px", s.overlay_size),
                    right,
                    204,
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
                    282,
                    half,
                );
                slider(Opacity, "Opaklık", s.overlay_opacity, right, 289, half);
                if self.profile.is_some() {
                    let link = rect(x, y + 366, b, 42);
                    hits.borrow_mut().push((Tab(6), link));
                    panel(dc, link, if hot == Some(Tab(6)) { FIELD } else { PANEL }, 7);
                    txt(
                        f.strong,
                        TEXT,
                        "Oyun içi karakter ayarları",
                        x + 12,
                        link.top,
                        b - 155,
                        42,
                    );
                    let key = key_name(s.crew_key);
                    draw(
                        dc,
                        f.small,
                        MUTED,
                        if s.crew { &key } else { "Kapalı" },
                        rect(link.right - 140, link.top, 100, 42),
                        LINE_TEXT | DT_RIGHT,
                    );
                    draw(
                        dc,
                        f.symbols,
                        MUTED,
                        "\u{e76c}",
                        rect(link.right - 32, link.top, 28, 42),
                        LINE_TEXT | DT_CENTER,
                    );
                }
            }
            6 => {
                panel(dc, rect(x, y + 72, b, 96), rgb(0x1e1f22), 10);
                for (column, (id, pose)) in [(0, 1), (1, 4), (3, 0), (6, 2), (8, 4)]
                    .into_iter()
                    .enumerate()
                {
                    let cx = x + (2 * column as i32 + 1) * b / 10;
                    super::crew::portrait(dc, id, pose, cx - 32, y + 87, 64, 0x1e1f22);
                }
                panel(dc, rect(x + 12, y + 151, b - 24, 2), LINE, 0);
                toggle(Crew, "Karakterleri etkinleştir", x, 181, b, s.crew);
                if !s.crew {
                    hint(
                        "Karakterler masaüstünde ve oyunlarda kapalı. Kısayol ve önizleme devre dışı.",
                        233,
                    );
                } else {
                    toggle(
                        CrewNames,
                        "Kullanıcı adlarını göster",
                        x,
                        226,
                        b,
                        s.crew_names,
                    );
                    toggle(
                        CrewChat,
                        "Mesajları 3 saniye balonda göster",
                        x,
                        271,
                        b,
                        s.crew_chat,
                    );
                    toggle(
                        CrewFullscreen,
                        "Tam ekran oyunlarda otomatik göster",
                        x,
                        316,
                        b,
                        !s.crew_fullscreen,
                    );
                    let key = key_name(s.crew_key);
                    select(
                        CrewBind,
                        "OYUNDA VE MASAÜSTÜNDE AÇ / KAPAT",
                        if self.capture == Some(CrewBind) {
                            "Bir tuşa bas…"
                        } else {
                            &key
                        },
                        x,
                        360,
                        b - 186,
                    );
                    let locate = rect(x + b - 174, y + 384, 174, 36);
                    hits.borrow_mut().push((LocateCrew, locate));
                    panel(
                        dc,
                        locate,
                        if hot == Some(LocateCrew) {
                            BRAND
                        } else {
                            FIELD
                        },
                        7,
                    );
                    draw(
                        dc,
                        f.strong,
                        TEXT,
                        "Karakterimi göster",
                        locate,
                        LINE_TEXT | DT_CENTER,
                    );
                }
            }
            7 => {
                let mut draft = s.clone();
                let reset = rect(x + b - 158, y + 63, 158, 30);
                hits.borrow_mut().push((ResetKeys, reset));
                panel(
                    dc,
                    reset,
                    if hot == Some(ResetKeys) { LINE } else { FIELD },
                    6,
                );
                draw(
                    dc,
                    f.strong,
                    TEXT,
                    "Varsayılana dön",
                    reset,
                    LINE_TEXT | DT_CENTER,
                );
                txt(f.small, MUTED, "EYLEM", x, y + 65, b - 168, 26);
                let step = ((h - 72 - y - 101) / COMMANDS.len() as i32).clamp(32, 48);
                for (i, (title, prefix, k)) in COMMANDS.iter().copied().enumerate() {
                    let top = y + 101 + i as i32 * step;
                    let r = rect(x + b - 182, top + 2, 182, step - 5);
                    hits.borrow_mut().push((k, r));
                    txt(f.body, TEXT, title, x, top, b - 188, step);
                    let capture = self.capture == Some(k);
                    panel(
                        dc,
                        r,
                        if capture {
                            BRAND
                        } else if hot == Some(k) {
                            LINE
                        } else {
                            FIELD
                        },
                        6,
                    );
                    let caption = if capture {
                        "Bir tuşa bas…".into()
                    } else {
                        format!("{prefix}{}", key_name(*binding(&mut draft, k)))
                    };
                    draw(dc, f.strong, TEXT, &caption, r, LINE_TEXT | DT_CENTER);
                }
            }
            CHARACTER_TAB => {
                let top = y + 74;
                panel(dc, rect(x, top, b, 92), DEEP, 10);
                let preview = rect(x + b - 166, top + 27, 150, 38);
                if s.crew {
                    hits.borrow_mut().push((LocateCrew, preview));
                    panel(
                        dc,
                        preview,
                        if hot == Some(LocateCrew) { LINE } else { FIELD },
                        6,
                    );
                    draw(
                        dc,
                        f.strong,
                        TEXT,
                        "Masaüstünde dene",
                        preview,
                        LINE_TEXT | DT_CENTER,
                    );
                }
                if let Some(id) = self.skin {
                    let pose = [0, 1, 2, 3][self.step % 4];
                    super::crew::portrait(dc, id as usize, pose, x + 10, top + 6, 80, 0x1e1f22);
                    let caption = if Some(id) != self.initial_skin {
                        "YENİ SEÇİM"
                    } else {
                        "KARAKTERİN"
                    };
                    txt(f.small, MUTED, caption, x + 102, top + 19, b - 278, 22);
                    txt(
                        f.heading,
                        TEXT,
                        SKINS[id as usize],
                        x + 102,
                        top + 40,
                        b - 278,
                        30,
                    );
                } else {
                    txt(
                        f.heading,
                        TEXT,
                        "Karakterini seç",
                        x + 18,
                        top + 18,
                        b - 192,
                        29,
                    );
                    txt(
                        f.small,
                        MUTED,
                        "Şu anda otomatik seçiliyor.",
                        x + 18,
                        top + 48,
                        b - 192,
                        24,
                    );
                }
                const TYPES: [&str; 10] = [
                    "Sinirli",
                    "Uykucu",
                    "Şakacı",
                    "Utangaç",
                    "Meraklı",
                    "Havalı",
                    "Sevecen",
                    "Savaşçı",
                    "Obur",
                    "Lider",
                ];
                let grid = top + 100;
                let foot = h - 146;
                txt(f.small, MUTED, "KİŞİLİK", x, foot, b, 18);
                for (i, title) in TYPES.iter().enumerate() {
                    let k = Personality(i as u8);
                    let cw = (b + 4) / 5;
                    let r = rect(
                        x + i as i32 % 5 * cw,
                        foot + 20 + i as i32 / 5 * 28,
                        cw - 4,
                        25,
                    );
                    hits.borrow_mut().push((k, r));
                    panel(
                        dc,
                        r,
                        if s.personality == i as u8 {
                            BRAND
                        } else if hot == Some(k) {
                            LINE
                        } else {
                            FIELD
                        },
                        5,
                    );
                    draw(dc, f.small, TEXT, title, r, LINE_TEXT | DT_CENTER);
                }
                let col = (b + 8) / 5;
                let row = ((foot - grid) / 2).min(164);
                let size = (col - 14).min(row - 36).clamp(32, 112);
                for (idx, name) in SKINS.iter().enumerate() {
                    let key = Character(idx as u8);
                    let active = self.skin == Some(idx as u8);
                    let hover = hot == Some(key);
                    let left = x + idx as i32 % 5 * col;
                    let upper = grid + idx as i32 / 5 * row;
                    let tile = rect(left, upper, col - 8, row - 8);
                    hits.borrow_mut().push((key, tile));
                    let bg = if active {
                        0x353857
                    } else if hover {
                        0x404249
                    } else {
                        0x26272c
                    };
                    if active || hover {
                        panel(dc, tile, if active { rgb(0x909bff) } else { MUTED }, 9);
                        panel(
                            dc,
                            rect(left + 2, upper + 2, col - 12, row - 12),
                            rgb(bg),
                            7,
                        );
                    } else {
                        panel(dc, tile, rgb(bg), 9);
                    }
                    let px = (tile.left + tile.right - size) / 2;
                    let py = (tile.top + tile.bottom - 26 - size) / 2;
                    let pose = if hover { self.step % 4 } else { 0 };
                    super::crew::portrait(dc, idx, pose, px, py, size, bg);
                    draw(
                        dc,
                        f.strong,
                        if active || hover { TEXT } else { MUTED },
                        name,
                        rect(left + 3, tile.bottom - 30, col - 14, 25),
                        LINE_TEXT | DT_CENTER,
                    );
                    if active {
                        let check = rect(tile.right - 25, upper + 5, 20, 20);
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
        let hint = if self.tab == 7 {
            "Değiştirmek için bir tuşa tıkla."
        } else if self.tab == 0 && self.photo.is_some() {
            if self.photo.as_deref() == Some("") {
                "Kaydettiğinde profil fotoğrafın kaldırılır."
            } else {
                "Yeni fotoğrafın kaydedilmeye hazır."
            }
        } else if self.tab == CHARACTER_TAB {
            "Kaydettiğinde arkadaşların da bu karakteri görür."
        } else {
            "Esc ile kaydetmeden çık"
        };
        draw(
            dc,
            f.small,
            if self.error.is_empty() { MUTED } else { RED },
            if self.error.is_empty() {
                hint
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
        let skin = self
            .state
            .borrow()
            .own()
            .and_then(|m| m.skin)
            .filter(|&id| (id as usize) < SKINS.len());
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
            skin,
            initial_skin: skin,
            step: 0,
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
            if conflict(&mut p.data) {
                p.error = "Aynı kısayolu iki işlemde kullanamazsın.".into();
                p.tab = if p.profile.is_some() { 7 } else { 4 };
                self.prefs.replace(Some(p));
                self.layout();
                return;
            }
            let skin = p.changed_skin();
            if (p.photo.is_some() || skin.is_some()) && (current.is_none() || p.profile != current)
            {
                self.status("Profilini değiştirmek için yeniden giriş yap.");
                self.layout();
                return;
            }
            if let Err(e) = settings::save(p.data.clone(), &self.session_password.borrow()) {
                p.error = e.to_string();
                self.prefs.replace(Some(p));
                InvalidateRect(self.hwnd, null(), 0);
                return;
            }
            if current.is_some() {
                let _ = self
                    .bridge
                    .actions
                    .send(Action::Personality(p.data.personality));
            }
            if let Some(photo) = p.photo {
                if self.bridge.actions.send(Action::Photo(photo)).is_err() {
                    self.status("Fotoğraf gönderilemedi. Bağlantı kapandı.");
                }
            }
            if let Some(id) = skin {
                if self.bridge.actions.send(Action::Skin(id)).is_err() {
                    self.status("Karakter kaydedilemedi. Bağlantı kapandı.");
                }
            }
            if reconnect {
                let _ = self.bridge.actions.send(Action::Reconnect(name.clone()));
            }
        }
        self.crew.borrow_mut().cancel_trial();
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
            CloseMinimize => s.minimize_on_close = !s.minimize_on_close,
            Server => s.server_only = !s.server_only,
            Ptt => s.ptt = !s.ptt,
            LocateCrew => {
                let mut crew = self.crew.borrow_mut();
                if let Some(id) = p.skin {
                    crew.try_skin(id);
                } else {
                    crew.locate();
                }
            }
            Personality(id) => s.personality = id,
            Character(id) => {
                p.skin = Some(id);
                p.step = 0;
            }
            Crew => s.crew = !s.crew,
            CrewNames => s.crew_names = !s.crew_names,
            CrewChat => s.crew_chat = !s.crew_chat,
            CrewFullscreen => s.crew_fullscreen = !s.crew_fullscreen,
            Overlay => s.overlay = !s.overlay,
            GamesOnly => s.overlay_games_only = !s.overlay_games_only,
            SpeakersOnly => s.overlay_speakers = !s.overlay_speakers,
            ShowNames => s.overlay_names = !s.overlay_names,
            PickPhoto => {
                if selected.is_some() {
                    p.photo = selected;
                }
            }
            RemovePhoto => {
                p.photo = Some(String::new());
            }
            ResetKeys => {
                let mut d = Settings::default();
                for (_, _, key) in COMMANDS {
                    *binding(s, key) = *binding(&mut d, key);
                }
            }
            Shortcut(_) | Bind | OverlayBind | CrewBind => p.capture = Some(k),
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
        let y = ((lp >> 16) as i16 as i32) * 96 / dpi - MODAL_INSET;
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
            if GetKeyState(VK_CONTROL as i32) < 0
                && GetKeyState(VK_SHIFT as i32) >= 0
                && key as u32 == settings::get().preferences_key
            {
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
        if let Some(k) = p.capture.take() {
            if matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) {
                p.capture = Some(k);
                return true;
            }
            if key != VK_ESCAPE {
                if matches!(key, VK_TAB | VK_RETURN | VK_BACK)
                    || (matches!(k, Shortcut(7 | 9)) && !(VK_F1..=VK_F12).contains(&key))
                    || (k == Shortcut(6) && matches!(key, VK_A | VK_C | VK_V | VK_X | VK_Z | VK_Y))
                {
                    p.error = if matches!(k, Shortcut(7 | 9)) {
                        "F1–F12 arasında bir tuş seç."
                    } else {
                        "Bu tuş başka bir işlem için ayrıldı."
                    }
                    .into();
                } else {
                    *binding(&mut p.data, k) = key as u32;
                    p.error = if conflict(&mut p.data) {
                        "Bu kısayol zaten kullanılıyor.".into()
                    } else {
                        String::new()
                    };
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
        if p.tab == CHARACTER_TAB
            && matches!(p.hot, Some(Character(_)))
            && p.last.elapsed().as_millis() >= 145
        {
            p.step = (p.step + 1) % 4;
            p.last = Instant::now();
            InvalidateRect(self.hwnd, null(), 0);
        }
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
        self.check_eye()?;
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
            p.profile = Some("Deniz".to_string());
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
                let mut guard = self.prefs.borrow_mut();
                let p = guard.as_mut().unwrap();
                p.data = Settings::default();
                if i == 4 {
                    p.data.overlay = true;
                }
                if i == CHARACTER_TAB {
                    p.initial_skin = Some(6);
                    p.skin = Some(6);
                    ensure!(p.changed_skin().is_none(), "unchanged character");
                }
                panel(dc, rect(0, 0, w, h), BG, 0);
                p.paint(dc, &Fonts::new(96), w, h);
                if i == 0 {
                    let f = Fonts::new(96);
                    draw(
                        dc,
                        f.body,
                        TEXT,
                        p.profile.as_deref().unwrap(),
                        name_rect(w, h),
                        LINE_TEXT,
                    );
                }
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
                if i == 1 {
                    ensure!(
                        p.data.auto_sensitivity && !p.hits.iter().any(|(key, _)| *key == Sense)
                    );
                    let prior = p.data.sensitivity;
                    p.slide(Sense, w);
                    ensure!(p.data.sensitivity == prior);
                    p.data.auto_sensitivity = false;
                    p.paint(dc, &Fonts::new(96), w, h);
                    ensure!(p.hits.iter().any(|(key, _)| *key == Sense));
                    p.slide(Sense, w);
                    ensure!(p.data.sensitivity == 100);
                }
                if i == 2 {
                    let mut menu = Dropdown::open(Resolution, &p.data)?;
                    menu.navigate(VK_DOWN);
                    p.dropdown = Some(menu);
                    p.paint(dc, &Fonts::new(96), w, h);
                    GdiFlush();
                    std::fs::write(
                        format!("target/ses-settings-{w}-dropdown.raw"),
                        std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
                    )?;
                    p.dropdown.take().unwrap().apply(&mut p.data);
                    ensure!(p.data.resolution == 1080, "dropdown keyboard navigation");
                }
                if i == 4 {
                    ensure!(
                        p.data.overlay_games_only
                            && p.hits.iter().any(|(key, _)| *key == GamesOnly)
                    );
                    p.slide(Opacity, 0);
                    ensure!(p.data.overlay_opacity == 20, "opacity minimum");
                    p.slide(Opacity, w);
                    ensure!(p.data.overlay_opacity == 100, "opacity maximum");
                }
                if i == 0 {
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
                } else if i == 6 {
                    ensure!(
                        p.hits
                            .iter()
                            .any(|(k, r)| *k == CrewBind && r.bottom < h - 61)
                    );
                    p.data.crew = false;
                    p.paint(dc, &Fonts::new(96), w, h);
                    ensure!(
                        !p.hits
                            .iter()
                            .any(|(k, _)| matches!(k, CrewBind | LocateCrew | CrewFullscreen))
                    );
                    p.data.crew = true;
                    p.paint(dc, &Fonts::new(96), w, h);
                    ensure!(
                        p.hits.iter().any(|(k, _)| *k == LocateCrew),
                        "missing desktop preview"
                    );
                } else if i == CHARACTER_TAB {
                    ensure!(
                        p.hits.iter().any(|(k, _)| *k == LocateCrew),
                        "missing character trial"
                    );
                    for id in 0..SKINS.len() as u8 {
                        let (_, r) = p
                            .hits
                            .iter()
                            .find(|(key, _)| *key == Character(id))
                            .context("missing character")?;
                        ensure!(r.bottom < h - 61, "character overlaps save area");
                    }
                    drop(guard);
                    self.activate(Character(9), 0);
                    ensure!(
                        self.prefs.borrow().as_ref().unwrap().changed_skin() == Some(9),
                        "character draft"
                    );
                    self.activate(Character(6), 0);
                    ensure!(
                        self.prefs
                            .borrow()
                            .as_ref()
                            .unwrap()
                            .changed_skin()
                            .is_none(),
                        "character reverted"
                    );
                }
            }
            let mut first = State {
                me: Some("Deniz".into()),
                welcome: Some(Default::default()),
                active: 1,
                ..State::default()
            };
            first.members.push(Member {
                name: "Deniz".into(),
                voice: false,
                voice_channel: -1,
                watcher: None,
                seat: (0, 0),
                server_muted: false,
                deafened: false,
                protected: false,
                voice_rights: Default::default(),
                presence: Default::default(),
                voice_since: 0,
                muted: false,
                speaking: false,
                sharing: false,
                skin: None,
                path: None,
            });
            first.spaces.push(crate::wire::Space {
                id: 1,
                name: "Tosba".into(),
            });
            panel(dc, rect(0, 0, w, h), BG, 0);
            let fonts = Fonts::new(96);
            self.room(dc, &fonts, &mut first, w, h);
            let mode = Chrome::Room {
                side: first.side(),
                dm: false,
            };
            for id in WIN_MIN..=WIN_CLOSE {
                let saved = SaveDC(dc);
                let b = mode.bounds(w, id);
                SetViewportOrgEx(dc, b.left, b.top, null_mut());
                self.caption_button(
                    dc,
                    &fonts,
                    mode,
                    id,
                    rect(0, 0, b.right - b.left, b.bottom - b.top),
                    false,
                    false,
                );
                RestoreDC(dc, saved);
            }
            GdiFlush();
            std::fs::write(
                format!("target/welcome-{w}.raw"),
                std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
            )?;
            first.welcome = None;
            for (id, name, text) in [
                (1, "Deniz", "deneme"),
                (2, "Deniz", "selam"),
                (3, "Ada", "Merhaba!"),
                (4, "Deniz", "Nasılsın?"),
            ] {
                first.append_message(Post {
                    id,
                    name: name.into(),
                    text: text.into(),
                    file: None,
                });
            }
            first.hovered = Hover::Post(2);
            panel(dc, rect(0, 0, w, h), BG, 0);
            self.room(dc, &fonts, &mut first, w, h);
            ensure!(
                first
                    .messages
                    .iter()
                    .map(|m| m.grouped)
                    .eq([false, true, false, false])
            );
            ensure!(
                first.hit_rows.len() == 4 && first.hit_rows[0].1.bottom == first.hit_rows[1].1.top
            );
            GdiFlush();
            std::fs::write(
                format!("target/chat-{w}.raw"),
                std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
            )?;
            self.paint_presence(dc, &fonts, &first, h);
            GdiFlush();
            std::fs::write(
                format!("target/status-{w}.raw"),
                std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
            )?;
            panel(dc, rect(0, 0, w, h), BG, 0);
            super::image_edit::test_view(dc, &fonts, &first, w, h);
            GdiFlush();
            std::fs::write(
                format!("target/edit-{w}.raw"),
                std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize),
            )?;
            first.messages.remove(2);
            first.dm = true;
            self.history(dc, &fonts, &mut first, rect(0, 0, w, h));
            ensure!(first.messages[2].grouped);
            first.messages.pop_front();
            self.history(dc, &fonts, &mut first, rect(0, 0, w, h));
            ensure!(!first.messages[0].grouped);
            SelectObject(dc, old);
            DeleteObject(img);
            DeleteDC(dc);
        }
        self.activate(Tray, 0);
        self.activate(CloseMinimize, 0);
        self.finish_preferences(false);
        ensure!(self.prefs.borrow().is_none(), "cancel");
        self.check_spaces()?;
        self.check_social()?;
        Ok(())
    }
}
