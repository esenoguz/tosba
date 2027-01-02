use super::*;

const SHORT: [&str; 15] = [
    "Kask", "Zırh", "El", "Bacak", "Bot", "Silah", "Sol el", "Pelerin", "Kanat", "Kolye", "Yzk I",
    "Yzk II", "Küpe", "Tılsım", "Aura",
];
const LEFT: [usize; 6] = [0, 1, 2, 3, 4, 5];
const RIGHT: [usize; 6] = [8, 7, 9, 12, 13, 6];
const LOWER: [usize; 3] = [10, 14, 11];

impl Painter<'_> {
    pub(super) unsafe fn vault(
        &mut self,
        h: &Hero,
        items: &[Item],
        selected: &mut u64,
        admin: bool,
    ) {
        let Self {
            dc,
            f,
            x,
            w,
            h: height,
            ..
        } = *self;
        let pitch = ((w - 290) / 8).min((height - 164) / 5).clamp(39, 69);
        let col = 8 * pitch;
        let l = x + col + 20;
        let ww = w - col - 20;
        self.label(
            f.strong,
            TEXT,
            &format!("Ortak depo   ·   {} / 40", items.len()),
            rect(x, 75, col, 26),
        );
        let mut focus = None;
        if !items.iter().any(|it| it.id == *selected) {
            *selected = items.first().map_or(0, |it| it.id);
        }
        for i in 0..40 {
            let obj = items.get(i);
            let r = rect(
                x + i as i32 % 8 * pitch,
                112 + i as i32 / 8 * pitch,
                pitch - 5,
                pitch - 5,
            );
            let hot = self.hot == Some(self.hits.len());
            self.cell(h, i as u8, r, obj, None, *selected, None);
            if let Some(it) = obj {
                self.hits.last_mut().unwrap().1 = Hit::Pick(it.id);
                if hot {
                    focus = Some(it);
                }
            } else {
                self.hits.pop();
            }
        }
        if height >= 570 {
            self.label(
                f.small,
                MUTED,
                "Çantanda bir eşya seçip Lonca kasası düğmesiyle bağışlayabilirsin.",
                rect(x, 120 + 5 * pitch, col, 28),
            );
        }
        let bottom = height - 51;
        panel(dc, rect(l, 75, ww, bottom - 75), DEEP, 12);
        let Some(it) = focus.or_else(|| items.iter().find(|it| it.id == *selected)) else {
            draw(
                dc,
                f.symbols,
                MINT,
                "\u{e8b7}",
                rect(l, 186, ww, 40),
                LINE_TEXT | DT_CENTER,
            );
            draw(
                dc,
                f.strong,
                TEXT,
                "Kasa boş",
                rect(l, 234, ww, 32),
                LINE_TEXT | DT_CENTER,
            );
            return;
        };
        let tint = TINT[it.rarity.min(6) as usize];
        let size = (bottom - 276).min(207).min(ww - 24);
        crew::hero_portrait(
            dc,
            h,
            h.class,
            Some(it),
            l + (ww - size) / 2,
            89,
            size,
            0x1e1f22,
        );
        let top = 92 + size;
        for (n, (font, color, label)) in [
            (f.strong, tint, item_title(it)),
            (
                f.small,
                MUTED,
                format!(
                    "{}   ·   {}   ·   Güç {}",
                    RARITIES[it.rarity as usize],
                    SLOTS[it.slot as usize],
                    it.power()
                ),
            ),
            (f.small, TEXT, comparison(h, it)),
            (
                f.small,
                if h.qualifies(it) { MINT } else { RED },
                format!(
                    "Sv. {}   ·   {} {}/{}",
                    it.required_level(),
                    if it.needs_attack() {
                        "Saldırı"
                    } else {
                        "Savunma"
                    },
                    h.available_stat(it),
                    it.required_stat()
                ),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            draw(
                dc,
                font,
                color,
                &label,
                rect(l + 6, top + n as i32 * 26, ww - 12, 26),
                LINE_TEXT | DT_CENTER,
            );
        }
        if height >= 570 {
            draw(
                dc,
                f.small,
                MUTED,
                &format!("İlk sahibi  ·  {}", it.owner),
                rect(l + 6, top + 112, ww - 12, 26),
                LINE_TEXT | DT_CENTER,
            );
            if it.rarity == 6 {
                draw(
                    dc,
                    f.small,
                    GOLD,
                    EFFECTS[it.kind as usize % 8],
                    rect(l + 6, top + 142, ww - 12, 38),
                    WRAP | DT_CENTER,
                );
            }
        }
        let r = rect(l + 14, bottom - 51, ww - 28, 36);
        if admin && it.id == *selected {
            self.button(r, "Kasadan çek", Hit::Send(Cmd::Withdraw(it.id)), true);
        } else {
            draw(
                dc,
                f.small,
                MUTED,
                if admin {
                    "Seçmek için eşyaya tıkla"
                } else {
                    "Yalnız yöneticiler çekebilir"
                },
                r,
                LINE_TEXT | DT_CENTER,
            );
        }
    }
    unsafe fn cell(
        &mut self,
        h: &Hero,
        index: u8,
        r: RECT,
        it: Option<&Item>,
        slot: Option<usize>,
        selected: u64,
        target: Option<usize>,
    ) {
        let hot = self.hot == Some(self.hits.len());
        let focus = it.is_some_and(|x| x.id == selected) || slot.is_some() && slot == target;
        let tint = it.map_or(LINE, |o| TINT[o.rarity.min(6) as usize]);
        let bg = if focus {
            0x45496c
        } else if hot {
            0x3d4153
        } else {
            0x202227
        };
        panel(
            self.dc,
            r,
            if focus {
                MINT
            } else if hot {
                TEXT
            } else {
                tint
            },
            6,
        );
        let edge = if focus { 2 } else { 1 };
        let side = r.right - r.left;
        panel(
            self.dc,
            rect(
                r.left + edge,
                r.top + edge,
                side - edge * 2,
                side - edge * 2,
            ),
            rgb(bg),
            5,
        );
        if let Some(obj) = it {
            crew::item_icon(self.dc, h.class, obj, r.left + 4, r.top + 4, side - 8, bg);
            if obj.plus > 0 {
                let badge = rect(r.right - 31, r.bottom - 17, 30, 16);
                panel(self.dc, badge, DEEP, 4);
                draw(
                    self.dc,
                    self.f.small,
                    GOLD,
                    &format!("+{}", obj.plus),
                    badge,
                    LINE_TEXT | DT_CENTER,
                );
            }
            if !h.qualifies(obj) {
                let mark = rect(r.left + 2, r.top + 2, 15, 16);
                panel(self.dc, mark, rgb(0xa83c57), 7);
                draw(
                    self.dc,
                    self.f.small,
                    TEXT,
                    "!",
                    mark,
                    LINE_TEXT | DT_CENTER,
                );
            }
            if obj.locked {
                panel(self.dc, rect(r.right - 9, r.top + 3, 6, 6), GOLD, 3);
            }
        } else if let Some(i) = slot {
            draw(
                self.dc,
                self.f.small,
                MUTED,
                SHORT[i],
                r,
                LINE_TEXT | DT_CENTER,
            );
        }
        self.hits.push((
            r,
            if let Some(i) = slot {
                Hit::Slot(i as u8, it.map(|o| o.id))
            } else {
                Hit::Bag(index, it.map(|o| o.id))
            },
        ));
    }

    pub(super) unsafe fn inventory(&mut self, h: &Hero, selected: &mut u64, page: &mut usize) {
        let Self {
            dc,
            f,
            x,
            w,
            h: height,
            ..
        } = *self;
        let bottom = height - 49;
        let left = (w * 45 / 100).max(262);
        let right = x + left + 10;
        let width = w - left - 10;
        let side = ((bottom - 149) / 6).clamp(48, 60);
        let center = x + left / 2;
        let col = side - 6;
        let y = 111;
        let mut bag = [None; CAPACITY];
        for it in h.items.iter().filter(|o| !o.equipped) {
            if let Some(n) = it.cell
                && (n as usize) < CAPACITY
            {
                bag[n as usize] = Some(it);
            }
        }
        let pages = BAG_PAGES;
        *page = (*page).min(pages - 1);
        let chosen = h.items.iter().find(|o| o.id == *selected);
        if chosen.is_none() {
            *selected = 0;
        }
        let target = chosen.filter(|it| !it.equipped).map(|it| it.slot as usize);
        panel(dc, rect(x, 70, left, bottom - 70), DEEP, 11);
        self.label(
            f.strong,
            TEXT,
            &format!("{}   ·   Sv. {}", CLASSES[h.class as usize], h.level),
            rect(x + 13, 74, left - 22, 31),
        );
        self.button(
            rect(x + left - 101, 74, 91, 29),
            "Ayrıntılar",
            Hit::Tab(0),
            false,
        );
        let first = self.hits.len();
        for (i, slot) in LEFT.into_iter().chain(RIGHT).chain(LOWER).enumerate() {
            let (sx, sy) = if i < 12 {
                (
                    if i < 6 { x + 9 } else { x + left - col - 9 },
                    y + i as i32 % 6 * side,
                )
            } else {
                (
                    center - side * 3 / 2 + (i as i32 - 12) * side + 3,
                    y + 5 * side,
                )
            };
            let item = h
                .items
                .iter()
                .find(|o| o.equipped && o.slot as usize == slot);
            self.cell(
                h,
                0,
                rect(sx, sy, col, col),
                item,
                Some(slot),
                *selected,
                target,
            );
        }
        self.label(
            f.strong,
            TEXT,
            &format!("Çanta   {}/{CAPACITY}", h.items.len()),
            rect(right, 69, width - 144, 31),
        );
        for n in 0..pages {
            self.button(
                rect(right + width - 155 + n as i32 * 32, 70, 27, 28),
                &(n + 1).to_string(),
                Hit::Page(n),
                n == *page,
            );
        }
        let pitch = (width / 6).min((bottom - 273) / 4).clamp(40, 60);
        let size = pitch - 4;
        for i in 0..BAG_PAGE as i32 {
            let index = *page * BAG_PAGE + i as usize;
            self.cell(
                h,
                index as u8,
                rect(
                    right + i % 6 * (width - size) / 5,
                    105 + i / 6 * pitch,
                    size,
                    size,
                ),
                bag[index],
                None,
                *selected,
                target,
            );
        }
        let hover = self
            .hot
            .filter(|&idx| idx >= first)
            .and_then(|i| self.hits.get(i))
            .and_then(|(_, hit)| match hit {
                Hit::Slot(_, Some(id)) | Hit::Bag(_, Some(id)) => {
                    h.items.iter().find(|i| i.id == *id)
                }
                _ => None,
            });
        let preview = hover.filter(|o| !o.equipped);
        let portrait = (left - 2 * col - 24).min(5 * side - 36);
        let top = y + (5 * side - portrait - 24) / 2;
        crew::hero_portrait(
            dc,
            h,
            h.class,
            preview,
            center - portrait / 2,
            top,
            portrait,
            0x1e1f22,
        );
        let caption = if preview.is_some() {
            "Önizleme"
        } else {
            "Kuşanılan"
        };
        draw(
            dc,
            f.small,
            if preview.is_some() { GOLD } else { MUTED },
            caption,
            rect(center - 60, top + portrait, 120, 23),
            LINE_TEXT | DT_CENTER,
        );
        draw(
            dc,
            f.small,
            MINT,
            &format!(
                "Can {} · Saldırı {} · Savunma {}",
                h.max_hp(),
                h.attack(),
                h.defense()
            ),
            rect(x + 3, y + 6 * side, left - 6, 28),
            LINE_TEXT | DT_CENTER,
        );
        if height >= 600 {
            let y = bottom - 47;
            let next = h.next_xp().max(1);
            panel(dc, rect(x + 18, y, left - 36, 5), FIELD, 2);
            let fill = ((left - 36) as u64 * h.xp.min(next) as u64 / next as u64) as i32;
            if fill > 0 {
                panel(dc, rect(x + 18, y, fill, 5), MINT, 2);
            }
            draw(
                dc,
                f.small,
                MUTED,
                &format!("{} / {} XP", h.xp, next),
                rect(x, y + 9, left, 27),
                LINE_TEXT | DT_CENTER,
            );
        }
        let t = 105 + 4 * pitch + 3;
        panel(dc, rect(right, t, width, bottom - t), PANEL, 9);
        let l = right + 9;
        let inner = width - 18;
        let Some(it) = hover.or(chosen) else {
            self.label(f.strong, TEXT, "Ekipman", rect(l, t + 10, inner, 24));
            draw(
                dc,
                f.body,
                MUTED,
                "Eşyayı uygun yuvaya sürükle veya çift tıkla. Sayfa numarasına bırakarak taşı. Kırmızı ünlem, seviye veya statın yetersiz olduğunu gösterir.",
                rect(l, t + 44, inner, bottom - t - 48),
                WRAP,
            );
            return;
        };
        self.label(
            f.strong,
            TINT[it.rarity.min(6) as usize],
            &format!("{}  ·  {}", item_title(it), RARITIES[it.rarity as usize]),
            rect(l, t + 4, inner, 23),
        );
        self.label(
            f.small,
            TEXT,
            &format!(
                "{}  ·  Güç {}  ·  {}",
                SLOTS[it.slot as usize],
                it.power(),
                comparison(h, it).replace("Takılı eşyaya göre ", "Fark ")
            ),
            rect(l, t + 28, inner, 20),
        );
        let detail = if it.rarity == 6 {
            EFFECTS[it.kind as usize % 8].to_string()
        } else {
            format!("İlk sahibi {}  ·  {}", it.owner, found_date(it.found))
        };
        let ok = h.qualifies(it);
        self.label(
            f.small,
            if ok { MINT } else { RED },
            &format!(
                "Gerekli   Sv. {}   ·   {} {}/{}",
                it.required_level(),
                if it.needs_attack() {
                    "Saldırı"
                } else {
                    "Savunma"
                },
                h.available_stat(it),
                it.required_stat()
            ),
            rect(l, t + 49, inner, 19),
        );
        if height >= 600 {
            self.label(f.small, MUTED, &detail, rect(l, t + 177, inner, 22));
        }
        if chosen.is_none_or(|o| o.id != it.id) {
            self.label(
                f.small,
                MINT,
                "İşlemler için eşyaya tıkla.",
                rect(l, t + 73, inner, 25),
            );
            return;
        }
        let half = (inner - 6) / 2;
        if ok || it.equipped {
            self.button(
                rect(l, t + 70, half, 28),
                if it.equipped { "Çıkar" } else { "Kuşan" },
                Hit::Send(Cmd::Equip(it.id)),
                true,
            );
        } else {
            self.label(f.small, RED, "Koşullar eksik", rect(l, t + 70, half, 28));
        }
        self.button(
            rect(l + half + 6, t + 70, half, 28),
            if it.locked { "Kilidi aç" } else { "Kilitle" },
            Hit::Send(Cmd::Lock(it.id)),
            false,
        );
        if it.plus < 10 && !it.locked {
            self.button(
                rect(l, t + 103, inner, 28),
                &format!(
                    "Geliştir · {} altın · %{} · Hata +{}",
                    it.cost(),
                    it.chance(),
                    it.after_failure()
                ),
                Hit::Send(Cmd::Upgrade(it.id)),
                false,
            );
        }
        if !it.locked && !it.equipped {
            self.button(
                rect(l, t + 136, half, 28),
                "Lonca kasası",
                Hit::Ask(Cmd::Deposit(it.id)),
                false,
            );
            self.button(
                rect(l + half + 6, t + 136, half, 28),
                &format!("Sat · {}", it.price()),
                Hit::Ask(Cmd::Sell(it.id)),
                false,
            );
        }
    }
}
