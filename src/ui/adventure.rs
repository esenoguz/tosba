use super::*;
mod floating;
mod inventory;
use crate::game::*;

const GOLD: u32 = rgb(0xffce79);
const TINT: [u32; 7] = [
    TEXT,
    MINT,
    rgb(0x78baff),
    rgb(0xbc99ff),
    GOLD,
    rgb(0xff847d),
    rgb(0x67ede6),
];
const TABS: [&str; 13] = [
    "Kahraman",
    "Yetenekler",
    "Bölgeler",
    "Envanter",
    "Sandıklar",
    "Yoldaş",
    "Lonca",
    "Lonca kasası",
    "Takas",
    "Sıralama",
    "Başarımlar",
    "Yaratıklar",
    "Masaüstü",
];
const ROLES: [&str; 4] = [
    "Ön safta hasarı üstlenir ve takımı korur.",
    "Zehir ve kritik vuruşlarla işi bitirir.",
    "Ateş ve buzla düşmanı yavaşlatır.",
    "Dostlarını iyileştirir ve diriltir.",
];
#[derive(Clone)]
enum Hit {
    Roster,
    Look(u8),
    Bag(Option<u64>),
    Slot(u8, Option<u64>),
    Desktop(usize),
    Scale(u16),
    Loot(i64),
    Close,
    Tab(usize),
    Page(usize),
    Pick(u64),
    Send(Cmd),
    Ask(Cmd),
    Back,
}
#[derive(Default)]
pub(super) struct View {
    pub(super) open: bool,
    data: Option<Profile>,
    tab: usize,
    creating: bool,
    look: u8,
    drag: Option<u64>,
    binding: bool,
    warning: String,
    page: usize,
    item: u64,
    loot: Option<i64>,
    ask: Option<Cmd>,
    hits: Vec<(RECT, Hit)>,
    hot: Option<usize>,
}

impl View {
    pub(super) fn ground(&self) -> &[GroundLoot] {
        self.data.as_ref().map_or(&[], |p| p.ground.as_slice())
    }
    pub(super) fn update(&mut self, p: Profile) {
        if p.hero.level == 0 && self.data.as_ref().is_none_or(|old| old.hero.level > 0) {
            self.open = true;
        }
        if self.data.as_ref().is_none_or(|a| {
            a.space != p.space
                || a.hero.level == 0 && p.hero.level > 0
                || a.hero.level > 0 && p.hero.level == 0
                || a.hero.incarnation != p.hero.incarnation
                || a.hero.class != p.hero.class
        }) {
            self.reset(0);
        }
        if let Some(Cmd::Confirm(rev)) = self.ask.as_ref()
            && p.trade.as_ref().is_none_or(|t| t.revision != *rev)
        {
            self.ask = None;
            self.hits.clear();
        }
        self.data = Some(p);
    }
    fn reset(&mut self, tab: usize) {
        self.binding = false;
        self.warning.clear();
        self.tab = tab;
        self.creating = false;
        self.drag = None;
        self.look = 0;
        self.loot = None;
        self.item = 0;
        self.page = 0;
        self.ask = None;
        self.hot = None;
        self.hits.clear();
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.hits
            .iter()
            .position(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
    }
}
impl Ui {
    pub(super) unsafe fn adventure_binding(&self, key: u32) -> bool {
        let mut v = self.adventure.borrow_mut();
        if !v.binding {
            return false;
        }
        v.binding = false;
        if key != VK_ESCAPE as u32 {
            let mut cfg = (*settings::get()).clone();
            cfg.crew_key = key;
            if !(1..=254).contains(&key)
                || matches!(key,16..=18|91|92|160..=165)
                || preferences::conflict(&mut cfg)
            {
                v.warning = "Bu tuş kullanılamıyor. Başka bir tuş seç.".into();
            } else if let Err(e) = settings::save(cfg, &self.session_password.borrow()) {
                v.warning = e.to_string();
            }
        }
        InvalidateRect(self.hwnd, null(), 0);
        true
    }
    pub(super) unsafe fn open_loot(&self, id: i64) {
        if self.prefs.borrow().is_some() || self.state.borrow().me.is_none() {
            return;
        }
        self.restore();
        self.open_adventure();
        let mut v = self.adventure.borrow_mut();
        v.reset(4);
        v.loot = Some(id);
    }
    pub(super) unsafe fn open_adventure(&self) {
        {
            let mut v = self.adventure.borrow_mut();
            v.open = true;
            v.reset(0);
        }
        self.presence_menu.set(false);
        self.layout();
        SetFocus(self.hwnd);
        let _ = self.bridge.actions.send(Action::Game(Cmd::Sync));
        InvalidateRect(self.hwnd, null(), 0);
    }
    pub(super) unsafe fn close_adventure(&self) {
        if self.adventure.borrow_mut().drag.take().is_some() {
            ReleaseCapture();
        }
        self.adventure.borrow_mut().open = false;
        self.layout();
        SetFocus(self.child(CHAT));
        InvalidateRect(self.hwnd, null(), 0);
    }
    pub(super) unsafe fn adventure_event(&self, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        self.rpg_input(self.hwnd, false, msg, wp, lp)
    }
    unsafe fn rpg_input(&self, hwnd: HWND, quick: bool, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        let view = if quick { &self.bag } else { &self.adventure };
        if !view.borrow().open
            || !matches!(
                msg,
                WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_MOUSEMOVE
                    | WM_RBUTTONDOWN
                    | WM_RBUTTONUP
                    | WM_MOUSEWHEEL
                    | WM_LBUTTONDBLCLK
            )
        {
            return false;
        }
        let mut v = view.borrow_mut();
        let dpi = if quick {
            self.bag_dpi.get()
        } else {
            self.dpi.get()
        };
        let x = lp as i16 as i32 * 96 / dpi;
        let y =
            (lp >> 16) as i16 as i32 * 96 / dpi - if quick { 0 } else { self.chrome.get().inset() };
        if msg == WM_LBUTTONUP
            && let Some(id) = v.drag.take()
        {
            let drop_target = v.hit(x, y).map(|i| v.hits[i].1.clone());
            if let Some(it) = v
                .data
                .as_ref()
                .and_then(|p| p.hero.items.iter().find(|it| it.id == id))
            {
                match drop_target {
                    Some(Hit::Slot(slot, _)) if !it.equipped && it.slot == slot => {
                        let _ = self.bridge.actions.send(Action::Game(Cmd::Equip(id)));
                    }
                    Some(Hit::Bag(_)) if it.equipped => {
                        let _ = self.bridge.actions.send(Action::Game(Cmd::Equip(id)));
                    }
                    Some(Hit::Slot(slot, _)) if slot != it.slot => {
                        v.warning = "Bu eşya o yuvaya takılamaz.".into()
                    }
                    _ => {}
                }
            }
            drop(v);
            ReleaseCapture();
            InvalidateRect(hwnd, null(), 0);
            return true;
        }
        if v.tab == 3
            && v.ask.is_none()
            && matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK)
            && let Some(i) = v.hit(x, y)
        {
            let target = v.hits[i].1.clone();
            match target {
                Hit::Slot(_, Some(id)) | Hit::Bag(Some(id)) => {
                    v.item = id;
                    v.warning.clear();
                    if msg == WM_LBUTTONDBLCLK {
                        let _ = self.bridge.actions.send(Action::Game(Cmd::Equip(id)));
                    } else {
                        v.drag = Some(id);
                        SetCapture(hwnd);
                    }
                    InvalidateRect(hwnd, null(), 0);
                    return true;
                }
                Hit::Slot(slot, None) => {
                    if let Some(o) = v.data.as_ref().and_then(|p| {
                        p.hero
                            .items
                            .iter()
                            .find(|o| o.id == v.item && o.slot == slot && !o.equipped)
                    }) {
                        let _ = self.bridge.actions.send(Action::Game(Cmd::Equip(o.id)));
                    } else {
                        v.warning = format!("{} · Boş yuva", SLOTS[slot as usize]);
                    }
                    InvalidateRect(hwnd, null(), 0);
                    return true;
                }
                _ => {}
            }
        }
        let hit = if msg == WM_MOUSEWHEEL {
            let forward = ((wp >> 16) as i16) < 0;
            v.hits.iter().find_map(|(_, hit)| match hit {
                Hit::Page(n) if (*n > v.page) == forward => Some(hit.clone()),
                _ => None,
            })
        } else {
            let index = v.hit(x, y);
            if index.is_some() {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            }
            if v.hot != index {
                v.hot = index;
                InvalidateRect(hwnd, null(), 0);
            }
            if msg != WM_LBUTTONDOWN {
                return true;
            }
            index.map(|i| v.hits[i].1.clone())
        };
        if let Some(hit) = hit {
            v.hits.clear();
            v.hot = None;
            v.ask = None;
            v.binding = false;
            v.warning.clear();
            match hit {
                Hit::Roster => {
                    v.reset(0);
                    v.creating = true;
                }
                Hit::Look(look) => v.look = look,
                Hit::Slot(..) | Hit::Bag(_) => v.item = 0,
                Hit::Loot(id) => {
                    v.reset(4);
                    v.loot = Some(id);
                }
                Hit::Scale(value) => {
                    let mut cfg = (*settings::get()).clone();
                    cfg.sprite_scale = value;
                    if let Err(e) = settings::save(cfg, &self.session_password.borrow()) {
                        v.warning = e.to_string();
                    }
                }
                Hit::Desktop(index) => {
                    let mut cfg = (*settings::get()).clone();
                    match index {
                        0 => cfg.crew = !cfg.crew,
                        1 => cfg.rpg = !cfg.rpg,
                        2 => cfg.crew_names = !cfg.crew_names,
                        3 => cfg.crew_chat = !cfg.crew_chat,
                        4 => cfg.crew_fullscreen = !cfg.crew_fullscreen,
                        5 => v.binding = true,
                        _ => self.crew.borrow_mut().locate(),
                    }
                    if index < 5 {
                        let enabled = cfg.rpg;
                        if let Err(e) = settings::save(cfg, &self.session_password.borrow()) {
                            v.warning = e.to_string();
                        } else if index == 1 {
                            let _ = self
                                .bridge
                                .actions
                                .send(Action::Game(Cmd::Desktop(enabled)));
                        }
                    }
                }
                Hit::Close => {
                    drop(v);
                    if quick {
                        self.close_inventory();
                    } else {
                        self.close_adventure();
                    }
                    return true;
                }
                Hit::Tab(t) => v.reset(t),
                Hit::Page(n) => {
                    v.page = n;
                    if v.tab != 8 {
                        v.item = 0;
                    }
                }
                Hit::Pick(id) => {
                    v.item = id;
                    if v.tab == 8 {
                        v.page = 0;
                    }
                }
                Hit::Ask(c) => v.ask = Some(c),
                Hit::Back => {}
                Hit::Send(c) => {
                    let _ = self.bridge.actions.send(Action::Game(c));
                }
            }
            InvalidateRect(hwnd, null(), 0);
        }
        true
    }
}

struct Painter<'a> {
    dc: HDC,
    f: &'a Fonts,
    hits: &'a mut Vec<(RECT, Hit)>,
    hot: Option<usize>,
    x: i32,
    w: i32,
    h: i32,
}
impl Painter<'_> {
    unsafe fn label(&self, font: HFONT, color: u32, text: &str, r: RECT) {
        draw(self.dc, font, color, text, r, LINE_TEXT);
    }
    unsafe fn button(&mut self, r: RECT, t: &str, hit: Hit, active: bool) {
        let over = self.hot == Some(self.hits.len());
        panel(
            self.dc,
            r,
            if over {
                rgb(0x525c77)
            } else if active {
                BRAND
            } else {
                LINE
            },
            7,
        );
        draw(self.dc, self.f.small, TEXT, t, r, LINE_TEXT | DT_CENTER);
        self.hits.push((r, hit));
    }
    unsafe fn row(
        &mut self,
        i: usize,
        n: usize,
        title: &str,
        sub: &str,
        color: u32,
        action: Option<(Hit, &str)>,
        active: bool,
    ) {
        let Self { dc, f, x, w, h, .. } = *self;
        let step = ((h - 156) / n as i32).min(74);
        let y = 111 + i as i32 * step;
        panel(
            dc,
            rect(x, y, w, step - 4),
            if active { rgb(0x373f56) } else { PANEL },
            8,
        );
        panel(dc, rect(x + 8, y + 6, 3, step - 16), color, 1);
        let m = (step - 4) / 2;
        let text_width = if action.is_some() { w - 155 } else { w - 38 };
        self.label(
            f.strong,
            color,
            title,
            rect(x + 22, y + m - 19, text_width, 20),
        );
        self.label(f.small, MUTED, sub, rect(x + 22, y + m + 1, text_width, 18));
        if let Some((hit, label)) = action {
            self.button(rect(x + w - 119, y + m - 15, 108, 30), label, hit, active);
        }
    }
    unsafe fn pages(&mut self, page: &mut usize, len: usize, count: usize) -> usize {
        let total = len.div_ceil(count).max(1);
        *page = (*page).min(total - 1);
        if total > 1 {
            let x = self.x + self.w - 146;
            if *page > 0 {
                self.button(rect(x, 72, 36, 28), "‹", Hit::Page(*page - 1), false);
            }
            draw(
                self.dc,
                self.f.small,
                MUTED,
                &format!("{} / {}", *page + 1, total),
                rect(x + 36, 72, 74, 28),
                LINE_TEXT | DT_CENTER,
            );
            if *page + 1 < total {
                self.button(rect(x + 110, 72, 36, 28), "›", Hit::Page(*page + 1), false);
            }
        }
        *page * count
    }
    unsafe fn hint(&self, t: &str) {
        self.label(self.f.small, MUTED, t, rect(self.x, 72, self.w - 153, 28));
    }
}

impl View {
    pub(super) unsafe fn paint(&mut self, dc: HDC, f: &Fonts, s: &State, width: i32, height: i32) {
        self.hits.clear();
        let create = self
            .data
            .as_ref()
            .is_some_and(|d| d.space == s.active && (d.hero.level == 0 || self.creating));
        let x = if create {
            ((width - 816) / 2).max(20)
        } else {
            ((width - 1024) / 2).max(0) + 188
        };
        let w = (width - x - 20).min(816);
        let mut p = Painter {
            dc,
            f,
            hits: &mut self.hits,
            hot: self.hot,
            x,
            w,
            h: height,
        };
        if !create {
            panel(dc, rect(0, 0, x - 18, height), DOCK, 0);
            p.label(f.heading, GOLD, "Tosba RPG", rect(x - 166, 13, 144, 35));
        }
        p.button(
            rect(x + w - 64, 14, 64, 34),
            if self.creating { "Geri" } else { "Kapat" },
            if self.creating {
                Hit::Tab(0)
            } else {
                Hit::Close
            },
            false,
        );
        p.label(
            f.heading,
            TEXT,
            if create {
                if self.creating {
                    "Karakterlerim"
                } else if self.data.as_ref().is_some_and(|p| p.hero.incarnation != 0) {
                    "Yeni karakter oluştur"
                } else {
                    "İlk karakterini oluştur"
                }
            } else if self.loot.is_some() {
                "Ortak ganimet"
            } else {
                TABS[self.tab]
            },
            rect(x, 14, if create { w - 80 } else { 168 }, 34),
        );
        let Some(data) = self.data.as_ref().filter(|d| d.space == s.active) else {
            p.label(
                f.body,
                MUTED,
                "Kahraman bilgileri bekleniyor…",
                rect(x, 90, w, 40),
            );
            p.button(rect(x, 140, 150, 36), "Yenile", Hit::Send(Cmd::Sync), true);
            return;
        };
        let a = &data.hero;
        let g = &data.guild;
        let me = s.me.as_deref().unwrap_or("");
        let admin = matches!(s.role, Role::Owner | Role::Admin);
        if !create {
            for (i, t) in TABS.iter().enumerate() {
                let r = rect(x - 176, 56 + i as i32 * 31, 148, 30);
                if i == self.tab || p.hot == Some(p.hits.len()) {
                    panel(dc, r, if i == self.tab { rgb(0x414558) } else { FIELD }, 7);
                }
                p.label(
                    f.strong,
                    if i == self.tab { TEXT } else { MUTED },
                    t,
                    rect(r.left + 12, r.top, 120, 33),
                );
                if i == 8 && data.trade.is_some() {
                    panel(dc, rect(r.right - 18, r.top + 13, 7, 7), GOLD, 3);
                }
                p.hits.push((r, Hit::Tab(i)));
            }
            p.button(
                rect(x - 176, height - 43, 148, 30),
                "Yenile",
                Hit::Send(Cmd::Sync),
                false,
            );
        }
        if a.level > 0 && !create {
            p.label(
                f.strong,
                GOLD,
                &format!("{} altın    ·    {} kristal", a.gold, a.gems),
                rect(x + 153, 14, w - 364, 34),
            );
            p.button(
                rect(x + w - 203, 14, 130, 34),
                if !settings::get().rpg {
                    "Avı etkinleştir"
                } else if a.enabled {
                    "Avı durdur"
                } else {
                    "Avı başlat"
                },
                if !settings::get().rpg {
                    Hit::Desktop(1)
                } else {
                    Hit::Send(Cmd::Enable(!a.enabled))
                },
                !a.enabled,
            );
        }
        panel(dc, rect(x, 60, w, 1), LINE, 0);
        let tip = if !self.warning.is_empty() {
            self.warning.as_str()
        } else if !data.log.is_empty() {
            &data.log
        } else if !settings::get().rpg {
            "Bu cihazda otomatik av kapalı."
        } else if a.enabled {
            "Tek başına veya ses kanalında ekibinle avlanırsın. Canavarlar 3–4 dakikada bir gelir."
        } else {
            if a.level > 0 {
                "Av kapalı. Devam etmek için Avı başlat düğmesine bas."
            } else {
                "Bir sınıf seçerek ilk karakterini oluştur. Diğerlerini daha sonra açabilirsin."
            }
        };
        p.label(f.small, GOLD, tip, rect(x, height - 43, w, 38));
        if a.level == 0 && self.tab != 0 && self.tab != 11 && self.tab != 12 {
            p.hint("Önce Kahraman sekmesinden bir sınıf seç.");
            return;
        }
        let class = (a.class as usize).min(CLASSES.len() - 1);
        match self.tab {
            0 if !create => {
                let margin = 14;
                let art = (w * 40 / 100).min(height - 185);
                panel(dc, rect(x, 76, art, height - 191), DEEP, 12);
                let side = art.min(height - 201);
                crew::hero_portrait(
                    dc,
                    a,
                    a.class,
                    None,
                    x + (art - side) / 2,
                    76 + (height - 191 - side) / 2,
                    side,
                    0x1e1f22,
                );
                let l = x + art + margin;
                let ww = w - art - margin;
                p.label(f.heading, TEXT, me, rect(l, 79, ww, 32));
                p.label(
                    f.strong,
                    GOLD,
                    &format!("{}   ·   Seviye {}", CLASSES[class], a.level),
                    rect(l, 116, ww, 28),
                );
                p.label(
                    f.small,
                    MUTED,
                    &format!("{} / {} XP", a.xp, a.next_xp()),
                    rect(l, 151, ww, 22),
                );
                panel(dc, rect(l, 179, ww, 7), LINE, 3);
                let fill =
                    (ww as u64 * a.xp as u64 / a.next_xp().max(1) as u64).min(ww as u64) as i32;
                if fill > 0 {
                    panel(dc, rect(l, 179, fill, 7), MINT, 3);
                }
                for (i, (k, val)) in [
                    ("Can", format!("{}/{}", a.hp, a.max_hp())),
                    ("Saldırı", a.attack().to_string()),
                    ("Savunma", a.defense().to_string()),
                    ("Av", a.kills.to_string()),
                    (
                        "Bölge",
                        AREAS[((a.hunt_level() - 1) / 10) as usize].to_string(),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let y = 201 + i as i32 * 37;
                    p.label(f.body, MUTED, k, rect(l, y, 90, 32));
                    draw(
                        dc,
                        f.strong,
                        TEXT,
                        &val,
                        rect(l + 90, y, ww - 90, 32),
                        LINE_TEXT | DT_RIGHT,
                    );
                }
                let bw = (w - 16) / 3;
                p.button(rect(x, height - 99, bw, 39), "Envanter", Hit::Tab(3), true);
                p.button(
                    rect(x + bw + 8, height - 99, bw, 39),
                    "Karakterlerim",
                    Hit::Roster,
                    false,
                );
                p.button(
                    rect(x + 2 * bw + 16, height - 99, bw, 39),
                    "Karakteri sil",
                    Hit::Ask(Cmd::DeleteHero(a.class, a.incarnation)),
                    false,
                );
            }
            0 => {
                let look = self.look;
                let draft = Hero {
                    look,
                    ..Default::default()
                };
                p.label(f.strong, MUTED, "Görünüm", rect(x, 71, 90, 30));
                for (j, (title, val)) in [
                    ("Kadın", look & 2),
                    ("Erkek", (look & 2) | 1),
                    ("Stil I", look & 1),
                    ("Stil II", (look & 1) | 2),
                ]
                .into_iter()
                .enumerate()
                {
                    let bw = (w - 118) / 4;
                    p.button(
                        rect(x + 92 + (bw + 6) * j as i32, 70, bw, 31),
                        title,
                        Hit::Look(val),
                        if j < 2 {
                            look % 2 == j as u8
                        } else {
                            look / 2 == j as u8 - 2
                        },
                    );
                }
                panel(dc, rect(x, 110, w, 98), DEEP, 10);
                crew::hero_portrait(dc, &draft, 0, None, x + 8, 117, 82, 0x1e1f22);
                p.label(
                    f.heading,
                    TEXT,
                    "Yeni karakter",
                    rect(x + 105, 125, w - 120, 32),
                );
                p.label(
                    f.body,
                    MUTED,
                    "Sınıf, cinsiyet ve stil oluşturduktan sonra değişmez.",
                    rect(x + 105, 161, w - 120, 26),
                );
                let cw = (w - 10) / 2;
                let ch = ((height - 271) / 2).min(143);
                for (i, name) in CLASSES.iter().enumerate() {
                    let l = x + i as i32 % 2 * (cw + 10);
                    let t = 218 + i as i32 / 2 * (ch + 9);
                    let active = a.level > 0 && class == i;
                    let slot = data.slots[i];
                    let preview = Hero {
                        look: slot.map_or(look, |v| v.1),
                        ..Default::default()
                    };
                    panel(
                        dc,
                        rect(l, t, cw, ch),
                        if active { rgb(0x353e57) } else { PANEL },
                        10,
                    );
                    p.label(
                        f.heading,
                        [GOLD, MINT, TINT[3], TINT[2]][i],
                        name,
                        rect(l + 84, t + 10, cw - 172, 30),
                    );
                    draw(
                        dc,
                        f.body,
                        MUTED,
                        &slot.map_or_else(
                            || ROLES[i].to_owned(),
                            |(lv, _)| format!("Sv. {lv} · {}", ROLES[i]),
                        ),
                        rect(l + 84, t + 45, cw - 94, ch - 47),
                        WRAP,
                    );
                    crew::hero_portrait(
                        dc,
                        if active { a } else { &preview },
                        i as u8,
                        None,
                        l + 7,
                        t + (ch - 70) / 2,
                        70,
                        if active { 0x353e57 } else { 0x2b2d31 },
                    );
                    if active || (slot.is_some() && a.level == 0) {
                        p.label(
                            f.small,
                            MINT,
                            if active { "Seçili" } else { "Kayıtlı" },
                            rect(l + cw - 67, t + 10, 60, 30),
                        );
                    } else {
                        p.button(
                            rect(l + cw - 75, t + 10, 64, 30),
                            if slot.is_some() { "Geç" } else { "Oluştur" },
                            Hit::Send(if slot.is_some() {
                                Cmd::Class(i as u8)
                            } else {
                                Cmd::Create(i as u8, look)
                            }),
                            true,
                        );
                    }
                }
            }
            1 => {
                p.hint("Otomatik seçim en güçlü açık yeteneği kullanır.");
                p.button(
                    rect(x + w - 121, 72, 121, 28),
                    if a.skill == 255 {
                        "Otomatik ✓"
                    } else {
                        "Otomatik"
                    },
                    Hit::Send(Cmd::Skill(255)),
                    a.skill == 255,
                );
                for (i, lv) in LEVELS.iter().enumerate() {
                    let active = i == a.skill as usize;
                    p.row(
                        i,
                        6,
                        &format!("Sv. {}    {}", lv, SKILLS[class][i]),
                        DESCRIPTIONS[class][i],
                        if a.level >= *lv { GOLD } else { MUTED },
                        (a.level >= *lv).then_some((
                            Hit::Send(Cmd::Skill(i as u8)),
                            if active { "Seçili" } else { "Kullan" },
                        )),
                        active,
                    );
                }
            }
            2 => {
                p.hint("Av sırası kanalda döner. En fazla iki seviye geriye gidebilirsin.");
                let start = p.pages(&mut self.page, AREAS.len(), 6);
                for (i, name) in AREAS.iter().enumerate().skip(start).take(6) {
                    let lv = i as u32 * 10 + 1;
                    let active = ((a.hunt_level() - 1) / 10) as usize == i;
                    p.row(
                        i - start,
                        6,
                        name,
                        &format!("Seviye {} – {}", lv, lv + 9),
                        if a.can_hunt_in(i as u8) { TEXT } else { MUTED },
                        a.can_hunt_in(i as u8).then_some((
                            Hit::Send(Cmd::Area(i as u8)),
                            if active { "Seçili" } else { "Git" },
                        )),
                        active,
                    );
                }
            }

            3 => p.inventory(a, &mut self.item, &mut self.page),
            7 => {
                let list = &g.vault;
                if list.is_empty() {
                    p.hint("Kasa boş. Envanterinden eşya bağışlayabilirsin.");
                    return;
                }
                p.hint(&format!(
                    "{} eşya  ·  Yöneticiler kasadan eşya çekebilir.",
                    list.len()
                ));
                let start = p.pages(&mut self.page, list.len(), 7);
                let selected = list[start..]
                    .iter()
                    .take(7)
                    .find(|it| it.id == self.item)
                    .unwrap_or(&list[start]);
                self.item = selected.id;
                let m = x + w / 2;
                let mut it = selected;
                for (i, obj) in list.iter().skip(start).take(7).enumerate() {
                    let r = rect(x, 110 + i as i32 * 49, w / 2 - 8, 45);
                    let selected = self.item == obj.id;
                    if self.ask.is_none() && p.hot == Some(p.hits.len()) {
                        it = obj;
                    }
                    panel(
                        dc,
                        r,
                        if selected || p.hot == Some(p.hits.len()) {
                            rgb(0x43485c)
                        } else {
                            PANEL
                        },
                        7,
                    );
                    p.label(
                        f.strong,
                        TINT[obj.rarity.min(6) as usize],
                        &item_title(obj),
                        rect(x + 49, r.top + 2, w / 2 - 64, 22),
                    );
                    p.label(
                        f.small,
                        MUTED,
                        &format!(
                            "{}   {}   {}",
                            SLOTS[obj.slot.min(14) as usize],
                            if obj.equipped { "Takılı" } else { "" },
                            if obj.locked { "Kilitli" } else { "" }
                        ),
                        rect(x + 49, r.top + 23, w / 2 - 64, 19),
                    );
                    crew::item_icon(
                        dc,
                        a.class,
                        obj,
                        x + 9,
                        r.top + 6,
                        32,
                        if selected || p.hot == Some(p.hits.len()) {
                            0x43485c
                        } else {
                            0x2b2d31
                        },
                    );
                    p.hits.push((r, Hit::Pick(obj.id)));
                }
                let ww = w / 2 - 28;
                panel(dc, rect(m, 110, w / 2, 340), PANEL, 10);
                let l = m + 14;
                p.label(
                    f.heading,
                    TINT[it.rarity.min(6) as usize],
                    &item_title(it),
                    rect(l, 121, ww, 32),
                );
                p.label(
                    f.small,
                    TEXT,
                    &format!(
                        "{}   ·   {}   ·   Güç {}",
                        RARITIES[it.rarity.min(6) as usize],
                        SLOTS[it.slot.min(14) as usize],
                        it.power()
                    ),
                    rect(l, 155, ww, 23),
                );
                p.label(f.small, GOLD, &comparison(a, it), rect(l, 180, ww, 23));
                let id = it.id;
                p.label(
                    f.small,
                    MUTED,
                    &format!("İlk sahibi · {}", it.owner),
                    rect(l, 391, ww, 22),
                );
                p.label(
                    f.small,
                    MUTED,
                    &format!("Bulunuş · {}", found_date(it.found)),
                    rect(l, 414, ww, 22),
                );
                if it.rarity == 6 {
                    p.label(
                        f.small,
                        TINT[6],
                        EFFECTS[it.kind as usize % 8],
                        rect(l, 365, ww, 24),
                    );
                }
                // Only selected items have actionable buttons. Preview follows pointer.
                if it.id != self.item {
                    p.label(
                        f.strong,
                        MINT,
                        "İşlem yapmak için eşyaya tıkla.",
                        rect(l, 222, ww, 35),
                    );
                    p.label(
                        f.small,
                        TEXT,
                        &format!("Satış değeri · {} altın", it.price()),
                        rect(l, 254, ww, 25),
                    );
                    crew::hero_portrait(
                        dc,
                        a,
                        a.class,
                        Some(it),
                        l + (ww - 86) / 2,
                        278,
                        86,
                        0x2b2d31,
                    );
                    return;
                }
                if admin {
                    p.button(
                        rect(l, 222, ww, 36),
                        "Kasadan çek",
                        Hit::Send(Cmd::Withdraw(id)),
                        true,
                    );
                }
            }
            4 => {
                if let Some(id) = self.loot {
                    p.button(
                        rect(x + w - 125, 69, 125, 30),
                        "Sandıklara dön",
                        Hit::Tab(4),
                        false,
                    );
                    if let Some(b) = data.ground.iter().find(|b| b.id == id) {
                        p.label(
                            f.small,
                            MUTED,
                            "Ortak kutu · Her ödülü ilk alan kazanır.",
                            rect(x, 68, w - 135, 32),
                        );
                        for (i, v) in b.contents.iter().enumerate() {
                            let Some(prize) = v else {
                                p.row(
                                    i,
                                    5,
                                    "Alındı",
                                    "Bu ödül artık kutuda yok.",
                                    MUTED,
                                    None,
                                    false,
                                );
                                continue;
                            };
                            let (name, detail, tint) = match prize {
                                Loot::Gold(n) => (format!("{n} altın"), "Para".into(), GOLD),
                                Loot::Gems(n) => (format!("{n} kristal"), "Kristal".into(), MINT),
                                Loot::Chest(t) => (
                                    format!("{} sandık", CHESTS[*t as usize]),
                                    "Sandıklar sekmesine eklenir.".into(),
                                    TINT[*t as usize],
                                ),
                                Loot::Gear(it) => (
                                    format!("{} +{}", it.name(), it.plus),
                                    format!(
                                        "{} · Güç {}",
                                        RARITIES[it.rarity as usize],
                                        it.power()
                                    ),
                                    TINT[it.rarity as usize],
                                ),
                            };
                            p.row(
                                i,
                                5,
                                &name,
                                &detail,
                                tint,
                                Some((Hit::Send(Cmd::Collect(id, i as u8)), "Al")),
                                true,
                            );
                        }
                    } else {
                        p.hint("Bu kutu boşaldı.");
                    }
                    return;
                }
                if let Some(first) = data.ground.first() {
                    let total: u32 = data.ground.iter().map(|b| b.count).sum();
                    p.button(
                        rect(x + w - 187, 70, 187, 32),
                        &format!("Ganimet kutuları · {total}"),
                        Hit::Loot(first.id),
                        true,
                    );
                }
                p.hint(&format!("Açılan sandık   ·   {}", a.opened));
                for (i, name) in CHESTS.iter().enumerate() {
                    p.row(
                        i,
                        7,
                        &format!("{} sandık", name),
                        &format!(
                            "{} adet   ·   Eşya +{} – +{}",
                            a.chests[i],
                            i / 2,
                            i / 2 + 6
                        ),
                        TINT[i],
                        (a.chests[i] > 0).then_some((Hit::Send(Cmd::Open(i as u8)), "Aç")),
                        false,
                    );
                }
            }
            5 => {
                p.hint(&format!(
                    "Evrim {} / 3    ·    {} XP    ·    Eşikler 100 ve 500 XP",
                    a.evolution() + 1,
                    a.pet_xp
                ));
                let start = p.pages(&mut self.page, PETS.len(), 6);
                for (i, name) in PETS.iter().enumerate().skip(start).take(6) {
                    let active = i == a.pet as usize;
                    p.row(
                        i - start,
                        6,
                        &format!("{name} · Sv. {}", a.pet_level(i as u8)),
                        match i {
                            0 | 1 => "Saldırı +2",
                            5 => "Savunma +3",
                            _ => "Av yoldaşı",
                        },
                        GOLD,
                        Some((
                            Hit::Send(Cmd::Pet(i as u8)),
                            if active { "Seçili" } else { "Seç" },
                        )),
                        active,
                    );
                }
            }
            6 => {
                p.hint(if admin {
                    "Lonca yönetimi"
                } else {
                    "Kaleyi ve savaşları yöneticiler kontrol eder."
                });
                let name = s
                    .spaces
                    .iter()
                    .find(|space| space.id == data.space)
                    .map_or("Lonca", |space| space.name.as_str());
                p.row(
                    0,
                    5,
                    &format!("{}    ·    Seviye {}", name, g.level),
                    &format!(
                        "{} / {} XP    ·    {} zafer    ·    {} / 40 eşya",
                        g.xp,
                        100 * g.level.max(1),
                        g.wins,
                        g.vault.len()
                    ),
                    GOLD,
                    Some((Hit::Tab(7), "Kasa")),
                    false,
                );
                p.row(
                    1,
                    5,
                    &format!("Hazine    ·    {} altın", g.gold),
                    &format!("Toplam bağışın   {} altın", a.donated),
                    TEXT,
                    Some((Hit::Send(Cmd::Donate), "100 altın ver")),
                    false,
                );
                p.row(
                    2,
                    5,
                    &format!("Kale    ·    Sv. {}", g.castle),
                    &format!("Geliştirme bedeli   {} lonca altını", g.level.max(1) * 500),
                    TEXT,
                    admin.then_some((Hit::Ask(Cmd::Castle), "Geliştir")),
                    false,
                );
                p.row(
                    3,
                    5,
                    "Lonca savaşı",
                    "Sıradaki rakip loncayla eşleş.",
                    TEXT,
                    admin.then_some((
                        Hit::Ask(Cmd::War),
                        if g.war.starts_with("Sırada") {
                            "Sıradan çık"
                        } else {
                            "Sıraya gir"
                        },
                    )),
                    false,
                );
                p.row(4, 5, "Savaş günlüğü", &g.war, MINT, None, false);
            }
            8 => {
                if let Some(t) = &data.trade {
                    p.hint(if t.partner_confirmed {
                        "Diğer oyuncu onayladı. Onayladığında takas tamamlanacak."
                    } else if t.confirmed {
                        "Onayladın. Diğer oyuncunun onayı bekleniyor."
                    } else {
                        "Teklif değişirse iki tarafın da yeniden onaylaması gerekir."
                    });
                    p.h = height.min(514);
                    p.row(
                        0,
                        6,
                        &t.from,
                        &trade_description(a, &t.offer),
                        TINT[t.offer.rarity.min(6) as usize],
                        None,
                        false,
                    );
                    p.row(
                        1,
                        6,
                        &t.to,
                        &t.want
                            .as_ref()
                            .map(|it| trade_description(a, it))
                            .unwrap_or_else(|| "Karşılıksız hediye".into()),
                        t.want
                            .as_ref()
                            .map_or(MINT, |it| TINT[it.rarity.min(6) as usize]),
                        None,
                        false,
                    );
                    p.button(
                        rect(x, 238, 176, 32),
                        if t.confirmed {
                            "Onay bekleniyor"
                        } else {
                            "Takası onayla"
                        },
                        if t.confirmed {
                            Hit::Back
                        } else {
                            Hit::Ask(Cmd::Confirm(t.revision))
                        },
                        !t.confirmed,
                    );
                    p.button(
                        rect(x + 186, 238, 92, 32),
                        "İptal",
                        Hit::Send(Cmd::Cancel),
                        false,
                    );
                    if t.to == me && !t.confirmed {
                        if t.want.is_some() {
                            p.button(
                                rect(x + 288, 238, 158, 32),
                                "Karşılığı kaldır",
                                Hit::Send(Cmd::Counter(t.revision, None)),
                                false,
                            );
                        }
                        let items: Vec<_> = a
                            .items
                            .iter()
                            .filter(|i| !i.locked && !i.equipped)
                            .collect();
                        let start = p.pages(&mut self.page, items.len(), 4);
                        p.label(
                            f.small,
                            MUTED,
                            "Karşılık olarak bir eşya ekleyebilirsin.",
                            rect(x, 277, w, 25),
                        );
                        for (i, it) in items.iter().skip(start).take(4).enumerate() {
                            p.button(
                                rect(x, 306 + i as i32 * 39, w, 34),
                                &trade_description(a, it),
                                Hit::Send(Cmd::Counter(t.revision, Some(it.id))),
                                false,
                            );
                        }
                    }
                } else if let Some(it) = a
                    .items
                    .iter()
                    .find(|i| i.id == self.item && !i.locked && !i.equipped)
                {
                    p.hint(&format!(
                        "{}    ·    Kime teklif edeceksin?",
                        item_title(it)
                    ));
                    let others: Vec<_> = s.members.iter().filter(|m| m.name != me).collect();
                    let start = p.pages(&mut self.page, others.len(), 6);
                    for (i, m) in others.iter().skip(start).take(6).enumerate() {
                        p.button(
                            rect(x, 112 + i as i32 * 45, w, 38),
                            &m.name,
                            Hit::Send(Cmd::Offer(it.id, m.name.clone())),
                            false,
                        );
                    }
                    if others.is_empty() {
                        p.label(
                            f.body,
                            MUTED,
                            "Başka bir üye çevrimiçi olduğunda teklif gönderebilirsin.",
                            rect(x, 119, w, 36),
                        );
                    }
                    p.button(
                        rect(x, 397, 158, 36),
                        "Eşyayı değiştir",
                        Hit::Pick(0),
                        false,
                    );
                } else {
                    p.hint("Takas için takılı veya kilitli olmayan bir eşya seç.");
                    let items: Vec<_> = a
                        .items
                        .iter()
                        .filter(|i| !i.locked && !i.equipped)
                        .collect();
                    let start = p.pages(&mut self.page, items.len(), 7);
                    for (i, it) in items.iter().skip(start).take(7).enumerate() {
                        p.row(
                            i,
                            7,
                            &item_title(it),
                            &format!(
                                "{}   ·   Güç {}   ·   {}",
                                RARITIES[it.rarity.min(6) as usize],
                                it.power(),
                                comparison(a, it)
                            ),
                            TINT[it.rarity.min(6) as usize],
                            Some((Hit::Pick(it.id), "Seç")),
                            false,
                        );
                    }
                    if items.is_empty() {
                        p.label(
                            f.body,
                            MUTED,
                            "Takas edilebilir eşyan yok.",
                            rect(x, 120, w, 36),
                        );
                    }
                }
            }
            9 => {
                p.hint("Lonca sıralaması");
                let start = p.pages(&mut self.page, data.ranks.len(), 7);
                for (i, (name, level, kills)) in data.ranks.iter().enumerate().skip(start).take(7) {
                    p.row(
                        i - start,
                        7,
                        &format!("{}.    {}", i + 1, name),
                        &format!("Seviye {}    ·    {} av", level, kills),
                        if i < 3 { GOLD } else { TEXT },
                        None,
                        name == me,
                    );
                }
            }
            12 => {
                let cfg = settings::get();
                for (i, (name, on)) in [
                    ("Sosyal animasyonlar", cfg.crew),
                    ("Otomatik avı bu cihazda etkinleştir", cfg.rpg),
                    ("Diğer oyuncuların adlarını göster", cfg.crew_names),
                    ("Sohbet mesajlarını 3 saniye balonda göster", cfg.crew_chat),
                    ("Tam ekran oyunlarda otomatik göster", !cfg.crew_fullscreen),
                ]
                .into_iter()
                .enumerate()
                {
                    let y = 69 + i as i32 * 43;
                    panel(dc, rect(x, y, w, 40), PANEL, 8);
                    p.label(f.strong, TEXT, name, rect(x + 14, y, w - 126, 44));
                    p.button(
                        rect(x + w - 100, y + 6, 90, 32),
                        if on { "Açık" } else { "Kapalı" },
                        Hit::Desktop(i),
                        on,
                    );
                }
                let key = preferences::key_name(cfg.crew_key);
                p.label(
                    f.strong,
                    TEXT,
                    "Göster / gizle kısayolu",
                    rect(x + 14, 284, w - 200, 42),
                );
                p.button(
                    rect(x + w - 170, 288, 160, 34),
                    if self.binding {
                        "Bir tuşa bas…"
                    } else {
                        &key
                    },
                    Hit::Desktop(5),
                    self.binding,
                );
                p.label(
                    f.small,
                    MUTED,
                    "Karakter boyutu · Otomatik seçim monitörün Windows ölçeğini izler.",
                    rect(x, 328, w, 24),
                );
                let bw = (w - 30) / 7;
                for (i, v) in [0u16, 100, 125, 150, 175, 200, 250].into_iter().enumerate() {
                    let label = if v == 0 {
                        "Otomatik".into()
                    } else {
                        format!("%{v}")
                    };
                    p.button(
                        rect(x + (bw + 5) * i as i32, 355, bw, 32),
                        &label,
                        Hit::Scale(v),
                        v == cfg.sprite_scale,
                    );
                }
                if cfg.crew || cfg.rpg {
                    p.button(
                        rect(x, 399, 187, 36),
                        "Karakterimi göster",
                        Hit::Desktop(6),
                        true,
                    );
                }
                p.label(
                    f.small,
                    MUTED,
                    "İki seçeneği de kapatırsan karakterler masaüstünde görünmez.",
                    rect(x, 437, w, 26),
                );
            }
            11 => {
                p.hint(&format!(
                    "{} yaratık   ·   {} bölge",
                    MOBS.len(),
                    AREAS.len()
                ));
                let start = p.pages(&mut self.page, MOBS.len(), 8);
                let cw = (w - 10) / 2;
                let ch = ((height - 166) / 4).min(104);
                static ORDER: std::sync::OnceLock<[usize; MOBS.len()]> = std::sync::OnceLock::new();
                let order = ORDER.get_or_init(|| {
                    let mut ids = std::array::from_fn(|i| i);
                    ids.sort_unstable_by_key(|&i| (MOBS[i].5, i));
                    ids
                });
                for (j, (id, m)) in order
                    .iter()
                    .map(|&id| (id, &MOBS[id]))
                    .skip(start)
                    .take(8)
                    .enumerate()
                {
                    let left = x + (j % 2) as i32 * (cw + 10);
                    let top = 110 + (j / 2) as i32 * (ch + 3);
                    panel(dc, rect(left, top, cw, ch), PANEL, 8);
                    crew::monster_portrait(
                        dc,
                        crew::mob_tile(id as u8),
                        left + 8,
                        top + (ch - 64) / 2,
                        64,
                        0x2b2d31,
                    );
                    p.label(
                        f.strong,
                        if m.3 { GOLD } else { TEXT },
                        m.0,
                        rect(left + 82, top + ch / 2 - 27, cw - 90, 26),
                    );
                    p.label(
                        f.small,
                        MUTED,
                        &format!(
                            "Sv. {} · {}{}",
                            m.5,
                            if m.3 { "Özel · " } else { "" },
                            AREAS[m.2 as usize]
                        ),
                        rect(left + 82, top + ch / 2, cw - 90, 23),
                    );
                }
            }
            _ => {
                p.hint(&format!("{} av    ·    {} yenilgi", a.kills, a.deaths));
                for (i, (name, n, goal)) in [
                    ("İlk av", a.kills, 1),
                    ("Usta avcı", a.kills, 100),
                    ("Dev avcısı", a.bosses, 10),
                    ("Hazine peşinde", a.opened, 25),
                    ("Lonca dostu", a.donated, 1000),
                    ("Efsane", a.level, 75),
                ]
                .iter()
                .enumerate()
                {
                    p.row(
                        i,
                        6,
                        name,
                        &if n >= goal {
                            "Tamamlandı".into()
                        } else {
                            format!("{} / {}", n, goal)
                        },
                        if n >= goal { MINT } else { MUTED },
                        None,
                        false,
                    );
                }
            }
        }
        if let Some(cmd) = &self.ask {
            p.hits.clear();
            let l = x + (w - 394) / 2;
            let t = (height - 154) / 2;
            panel(dc, rect(l, t, 394, 154), DEEP, 13);
            let question = match cmd {
                Cmd::DeleteHero(..) => {
                    "Karakter ve ilerlemesi silinsin mi? Eşyalar, para ve sandıklar korunur."
                }
                Cmd::War if g.war.starts_with("Sırada") => {
                    "Lonca savaşı sırasından çıkmak istiyor musun?"
                }
                Cmd::War => "Lonca savaşı sırasına katılmak istiyor musun?",
                Cmd::Castle => "Lonca altınıyla kale geliştirilsin mi?",
                Cmd::Confirm(_)
                    if data
                        .trade
                        .as_ref()
                        .is_some_and(|t| t.want.is_none() && t.from == me) =>
                {
                    "Eşyayı karşılıksız vermeyi onaylıyor musun?"
                }
                Cmd::Confirm(_) => "Bu takası onaylıyor musun?",
                Cmd::Sell(_) => "Bu eşya kalıcı olarak satılsın mı?",
                _ => "Bu eşya lonca kasasına aktarılsın mı?",
            };
            draw(
                dc,
                f.strong,
                TEXT,
                question,
                rect(l + 18, t + 16, 360, 70),
                WRAP,
            );
            p.button(rect(l + 18, t + 91, 172, 39), "Vazgeç", Hit::Back, false);
            p.button(
                rect(l + 204, t + 91, 172, 39),
                "Onayla",
                Hit::Send(cmd.clone()),
                true,
            );
        }
    }
}

fn item_title(it: &Item) -> String {
    format!("{} +{}", it.name(), it.plus)
}
fn comparison(hero: &Hero, item: &Item) -> String {
    match hero
        .items
        .iter()
        .find(|it| it.slot == item.slot && it.equipped)
    {
        Some(it) if it.id == item.id => "Şu anda takılı".into(),
        Some(it) => format!(
            "Takılı eşyaya göre {:+} güç",
            item.power() as i32 - it.power() as i32
        ),
        None => format!("Boş yuva · +{} güç", item.power()),
    }
}
fn trade_description(hero: &Hero, item: &Item) -> String {
    format!(
        "{} · {} · {} · Güç {} · {}",
        item_title(item),
        SLOTS[item.slot.min(14) as usize],
        RARITIES[item.rarity.min(6) as usize],
        item.power(),
        comparison(hero, item)
    )
}

fn found_date(epoch: u64) -> String {
    if epoch == 0 || epoch > 253_402_300_799 {
        return "Bilinmiyor".into();
    }
    let mut days = epoch / 86_400;
    let leap = |year: u64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let mut year = 1970;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let months = [
        31,
        28 + u64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    for (m, count) in months.into_iter().enumerate() {
        if days < count {
            return format!(
                "{:02}.{:02}.{year}  {:02}:{:02} UTC",
                days + 1,
                m + 1,
                epoch / 3600 % 24,
                epoch / 60 % 60
            );
        }
        days -= count;
    }
    unreachable!()
}

#[cfg(test)]
#[test]
fn creation_opens_once_on_login_and_again_after_deletion() {
    let mut view = View::default();
    view.update(Profile::default());
    assert!(view.open && view.tab == 0);
    view.open = false;
    view.look = 3;
    view.update(Profile::default());
    assert!(!view.open && view.look == 3);
    view.update(Profile {
        hero: Hero::new(0),
        ..Default::default()
    });
    assert!(!view.open);
    view.update(Profile {
        hero: Hero {
            incarnation: 123,
            ..Default::default()
        },
        ..Default::default()
    });
    assert!(view.open && view.look == 0 && view.tab == 0);
}
#[cfg(test)]
#[test]
fn item_origin_and_power_comparison() {
    assert_eq!(found_date(951_782_400), "29.02.2000  00:00 UTC");
    assert_eq!(found_date(1_709_164_800), "29.02.2024  00:00 UTC");
    assert_eq!(found_date(0), "Bilinmiyor");
    let mut hero = Hero::new(0);
    hero.items.push(Item {
        id: 1,
        slot: 5,
        equipped: true,
        plus: 4,
        ..Default::default()
    });
    let mut offer = Item {
        id: 2,
        slot: 5,
        plus: 7,
        ..Default::default()
    };
    assert!(comparison(&hero, &offer).contains("+6"));
    offer.plus = 1;
    assert!(comparison(&hero, &offer).contains("-6"));
    offer.slot = 1;
    assert!(comparison(&hero, &offer).contains("Boş yuva"));
}

#[cfg(test)]
impl Ui {
    pub(super) unsafe fn check_adventure(&self) -> Result<()> {
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: 40,
            biWidth: 800,
            biHeight: -514,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let image = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ensure!(!bits.is_null(), "GDI buffer");
        let old = SelectObject(dc, image);
        canvas(dc, 96);
        let mut v = View::default();
        let state = self.state.borrow();
        let mut data = Profile {
            space: state.active,
            ..Default::default()
        };
        v.update(data.clone());
        panel(dc, rect(0, 0, 800, 514), BG, 0);
        v.paint(dc, &self.fonts.borrow(), &state, 800, 514);
        GdiFlush();
        std::fs::write(
            "target/tosba-classes.raw",
            std::slice::from_raw_parts(bits as *const u8, 800 * 514 * 4),
        )?;
        let choose = v
            .hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::Send(Cmd::Create(3, 0))));
        data.hero = Hero::new(0);
        data.hero.items = (1..=60)
            .map(|id| Item {
                id,
                slot: (id % 15) as u8,
                equipped: id <= 15,
                plus: (id % 11) as u8,
                rarity: (id % 7) as u8,
                ..Default::default()
            })
            .collect();
        data.guild.vault = data.hero.items.clone();
        v.update(data);
        self.bag.replace(View {
            open: true,
            tab: 3,
            data: v.data.clone(),
            item: 16,
            ..Default::default()
        });
        let popup = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            -30000,
            -30000,
            716,
            556,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        self.bag_hwnd.set(popup);
        self.bag_dpi.set(96);
        let mut valid = self.paint_inventory();
        self.close_inventory();
        for i in 0..TABS.len() {
            v.reset(i);
            panel(dc, rect(0, 0, 800, 514), BG, 0);
            v.paint(dc, &self.fonts.borrow(), &state, 800, 514);
            if i == 3 || i == 0 {
                if i == 0 {
                    valid &= !v.hits.iter().any(|(_, hit)| {
                        matches!(
                            hit,
                            Hit::Look(_) | Hit::Send(Cmd::Class(_) | Cmd::Create(..))
                        )
                    });
                    valid &= v
                        .hits
                        .iter()
                        .any(|(_, hit)| matches!(hit, Hit::Ask(Cmd::DeleteHero(..))));
                }
                if i == 3 {
                    valid &= v
                        .hits
                        .iter()
                        .filter(|(_, hit)| matches!(hit, Hit::Slot(..)))
                        .count()
                        == 15;
                    valid &= v
                        .hits
                        .iter()
                        .filter(|(_, hit)| matches!(hit, Hit::Bag(..)))
                        .count()
                        == 24;
                    v.item = 16;
                    v.paint(dc, &self.fonts.borrow(), &state, 800, 514);
                }
                GdiFlush();
                std::fs::write(
                    format!("target/rpg-tab{i}.raw"),
                    std::slice::from_raw_parts(bits as *const u8, 800 * 514 * 4),
                )?;
            }
            if i == 12 {
                for n in 0..6 {
                    valid &= v
                        .hits
                        .iter()
                        .any(|(_, h)| matches!(h,Hit::Desktop(id) if *id==n));
                }
                GdiFlush();
                std::fs::write(
                    "target/rpg-settings.raw",
                    std::slice::from_raw_parts(bits as *const u8, 800 * 514 * 4),
                )?;
            }
            if i == 11 {
                GdiFlush();
                std::fs::write(
                    "target/bestiary.raw",
                    std::slice::from_raw_parts(bits as *const u8, 800 * 514 * 4),
                )?;
            }
            valid &= v
                .hits
                .iter()
                .all(|(r, _)| r.left >= 0 && r.right <= 800 && r.top >= 0 && r.bottom <= 514);
        }
        v.reset(4);
        v.loot = Some(42);
        v.data.as_mut().unwrap().ground.push(GroundLoot {
            id: 42,
            position: 500,
            count: 1,
            contents: vec![
                Some(Loot::Gold(45)),
                None,
                Some(Loot::Chest(3)),
                Some(Loot::Gear(Item {
                    plus: 4,
                    rarity: 3,
                    slot: 5,
                    ..Default::default()
                })),
            ],
        });
        panel(dc, rect(0, 0, 800, 514), BG, 0);
        v.paint(dc, &self.fonts.borrow(), &state, 800, 514);
        GdiFlush();
        std::fs::write(
            "target/rpg-loot.raw",
            std::slice::from_raw_parts(bits as *const u8, 800 * 514 * 4),
        )?;
        valid &= v
            .hits
            .iter()
            .filter(|(_, h)| matches!(h, Hit::Send(Cmd::Collect(42, _))))
            .count()
            == 3;
        SelectObject(dc, old);
        DeleteObject(image);
        DeleteDC(dc);
        ensure!(choose && valid, "RPG controls");
        Ok(())
    }
}
