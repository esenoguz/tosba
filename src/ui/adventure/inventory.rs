use super::*;

const SHORT: [&str; 15] = [
    "Kask", "Zırh", "El", "Bacak", "Bot", "Silah", "Sol el", "Pelerin", "Kanat", "Kolye", "Yzk I",
    "Yzk II", "Küpe", "Tılsım", "Aura",
];
const LEFT: [usize; 6] = [0, 1, 2, 3, 4, 5];
const RIGHT: [usize; 6] = [8, 7, 9, 12, 13, 6];
const LOWER: [usize; 3] = [10, 14, 11];

impl Painter<'_> {
    unsafe fn cell(
        &mut self,
        class: u8,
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
            crew::item_icon(self.dc, class, obj, r.left + 4, r.top + 4, side - 8, bg);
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
            if obj.locked {
                panel(self.dc, rect(r.left + 3, r.top + 3, 6, 6), GOLD, 3);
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
                Hit::Bag(it.map(|o| o.id))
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
        let mut bag = h.items.iter().filter(|o| !o.equipped);
        let len = bag.clone().count();
        let pages = len.div_ceil(24).max(1);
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
                h.class,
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
            &format!("Çanta   {}/60", h.items.len()),
            rect(right, 69, width - 144, 31),
        );
        if *page > 0 {
            self.button(
                rect(right + width - 135, 70, 32, 28),
                "‹",
                Hit::Page(*page - 1),
                false,
            );
        }
        self.label(
            f.small,
            MUTED,
            &format!("{} / {}", *page + 1, pages),
            rect(right + width - 88, 70, 54, 28),
        );
        if *page + 1 < pages {
            self.button(
                rect(right + width - 32, 70, 32, 28),
                "›",
                Hit::Page(*page + 1),
                false,
            );
        }
        let pitch = (width / 6).min((bottom - 273) / 4).clamp(40, 60);
        let size = pitch - 4;
        for _ in 0..*page * 24 {
            bag.next();
        }
        for i in 0..24 {
            self.cell(
                h.class,
                rect(
                    right + i % 6 * (width - size) / 5,
                    105 + i / 6 * pitch,
                    size,
                    size,
                ),
                bag.next(),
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
                Hit::Slot(_, Some(id)) | Hit::Bag(Some(id)) => h.items.iter().find(|i| i.id == *id),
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
                "Eşyayı uygun yuvaya sürükle veya çift tıkla. Takılı eşyayı çıkarmak için çantaya sürükle.",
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
        self.label(f.small, MUTED, &detail, rect(l, t + 49, inner, 19));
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
        self.button(
            rect(l, t + 70, half, 28),
            if it.equipped { "Çıkar" } else { "Kuşan" },
            Hit::Send(Cmd::Equip(it.id)),
            true,
        );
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
