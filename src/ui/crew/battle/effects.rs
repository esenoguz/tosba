//! Timed, fixed-size pixel effects. The server defines the outcome and time;
//! the same event at the same age paints the same frame on every machine.
use super::*;

impl Arena {
    pub(in crate::ui::crew) fn social(
        &self,
        time: u64,
        a: &mut Actor,
        p: &mut Paint,
        area: RECT,
        free: bool,
        slot: usize,
        count: i32,
    ) {
        let l = &mut p.rpg;
        if !free || p.talk || p.act.id != 0 || (l.max > 0 && l.health == 0) {
            return;
        }
        let mid = (area.left + area.right) / 2;
        let radius = ((area.right - area.left) / 2 - 38).max(1);
        let approach = |origin: i32, target: i32, t: u8| {
            let weight = i32::from(t.min(16u8.saturating_sub(t)).min(4));
            origin + (target - origin) * weight / 4
        };
        if let Some((at, from, to)) = &self.delivery
            && time >= *at
            && (&a.name == from || &a.name == to)
        {
            let age = ((time - at) / 125) as u8;
            let sender = &a.name == from;
            // Keep both participants on the same side of the enemy.
            let anchor = mid - radius.min(161);
            let target = (anchor + if sender { -44 } else { 44 }).clamp(mid - radius, mid + radius);
            a.x = approach(a.x, target, age);
            p.left = !sender;
            p.dy = -6;
            l.transfer = Some((age, sender));
            return;
        }
        if let Some((at, name, r)) = &self.chest
            && time >= *at
        {
            let age = ((time - at) / 125) as u8;
            let owner = name == &a.name;
            let (index, n) = self
                .current
                .as_ref()
                .and_then(|b| {
                    let i = b.party.iter().position(|f| f.name == a.name)?;
                    let j = b.party.iter().position(|f| &f.name == name)?;
                    let n = b.party.len();
                    Some(((i + n - j) % n, n as i32))
                })
                .unwrap_or((slot, count));
            let step = (radius / (n / 2 + 1)).clamp(1, 75);
            let side = if index % 2 == 0 { -1 } else { 1 };
            a.x = approach(a.x, mid + side * step * (index as i32 / 2 + 1), age);
            p.left = side > 0;
            p.dy = if owner {
                -2
            } else {
                -12 - (index as i32 % 3) * 8
            };
            if !owner {
                l.gathering = Some((age, *r, (a.seed % 3) as u8));
            }
            return;
        }
        if !l.active {
            return;
        }
        if l.victory && (4..=12).contains(&l.tick) {
            // Run up to the drop, then settle back into formation.
            let progress = 4 - (8 - i32::from(l.tick)).abs();
            a.x += (mid - a.x).clamp(-24, 24) * progress / 4;
            p.dy -= i32::from(l.tick % 2) * 3;
        }
        // Neighbouring pets on each flank toss the same ball back and forth.
        if let Some(b) = &self.current
            && let Some(i) = b.party.iter().position(|f| f.name == a.name)
        {
            let play = (time / 125 % 96) as u8;
            if b.party.len() == 2 && play < 16 && b.party[1 - i].hp > 0 {
                l.play = Some((play, i == 0, true));
            }
            if play < 16 && b.party.get(i ^ 2).is_some_and(|f| f.hp > 0) {
                l.play = Some((play, i & 2 == 0, false));
            }
        }
    }
}

impl Layer {
    pub(super) fn draw_pet(&self, c: &mut Canvas, id: u8, evo: u8) {
        let t = i32::from(self.tick);
        let mut x = -35;
        let mut y = 48 - (t % 8 - 4).abs();
        if let Some((age, near, opposite)) = self.play {
            let k = i32::from(age) % 8;
            x = if near && !opposite {
                -37 - k.min(8 - k) * 2
            } else {
                36 + k.min(8 - k) * 2
            };
            y -= (4 - k).abs() * 2;
            if opposite {
                // Two fighters flank the same monster. Hand off at the edge
                // of each sprite window without allocating a shared surface.
                let progress = 8 - (8 - i32::from(age)).abs();
                if near == (progress < 4) {
                    let step = progress.min(8 - progress);
                    c.gem(39 + step * 13, 38 - step * (8 - step), 3, 0xf77275);
                }
            } else if near {
                let progress = 8 - (8 - i32::from(age)).abs();
                c.gem(
                    -38 - progress * 4,
                    40 - progress * (8 - progress),
                    3,
                    0xf77275,
                );
            }
        } else if self.effects & (1 << 9) != 0 && t < 8 {
            let k = 4 - (t - 4).abs();
            x += k * 18;
            y -= k * 4;
            c.star(x - 9, y + 6, 4, GOLD);
        }
        let color = [
            0x98df63, 0xaabdd5, 0xffb6b0, 0xff8536, 0x90fcff, 0x31bf94, 0xff94e0, 0xffcf38,
        ][id.min(7) as usize];
        let rows: &[&str] = match id {
            0 => &[
                ".#..#..", "#o##o#.", "#oooo#.", "#*o*o##", "#ooooo#", ".#++##.",
            ],
            1 => &[
                ".#...#.", "#o###o#", "#ooooo#", "#o#o#o#", "#-***-#", ".##x##.",
            ],
            2 => &[
                ".#...#.", "#o###o#", "#ooooo#", "*o#o#o*", "*ooxoo*", ".#####.",
            ],
            3 => &[
                "#.....#", "#o###o#", ".#ooo#.", ".#o#o#.", ".#***#.", "..###..",
            ],
            4 => &[
                "..###..", ".#ooo#.", "#ooooo#", "#o#o#o#", "#ooooo#", "#o#o#o#",
            ],
            5 => &[
                "....##.", "..##oo#", ".#--o##", "#-o-o+#", "#++++#.", ".#..#..",
            ],
            6 => &[
                "....+..", ".#o+##.", ".#oooo#", "#ooo*o#", "##o#oo#", ".#+.##.",
            ],
            _ => &[
                "..xx...", ".####..", "#oooo#.", "#o#o#+#", "#oooo#.", ".#++#..",
            ],
        };
        c.sprite(rows, x, y, 2, color);
        if evo > 0 {
            c.star(x - 8, y, 2 + i32::from(evo.min(4)), GOLD);
        }
        if evo >= 2 {
            c.sprite(&["+.+.+", "+++++"], x, y - 5, 1, GOLD);
        }
        if self.friend {
            c.sprite(&["xx.xx", "xxxxx", ".xxx.", "..x.."], x, y - 14, 2, 0);
        }
    }
    // Upgrade effects follow the main hand; armour slots keep their own glints.
    pub(super) fn enchant(&self, c: &mut Canvas) {
        let t = i32::from(self.tick);
        for (slot, item) in self.gear.iter().enumerate() {
            let Some((r, plus, _)) = *item else { continue };
            if slot != 5 {
                if (plus >= 4 || r >= 3) && (slot as i32 + t) % 5 == 0 {
                    c.star(
                        (slot as i32 * 17) % 44 - 22,
                        50 - (t * 3 + slot as i32 * 7) % 32,
                        2 + i32::from(plus.min(10) / 5),
                        rarity(r),
                    );
                }
                continue;
            }
            let color = rarity(r);
            match plus {
                0..=3 => (),
                4 => c.star(22, 27, 2 + t % 2, color),
                5 => {
                    for i in 0..7 {
                        c.rect(19 + i, 36 - 3 * i, 2, 3, color)
                    }
                }
                6 => c.star(19 + t % 8, 36 - t % 8 * 3, 5, color),
                7 => {
                    for i in 0..4 {
                        let h = (i * 7 + t * 3) % 12 + 4;
                        c.rect(18 + i * 3, 33 - h, 3, h, 0xff471d);
                        c.rect(18 + i * 3, 33 - h / 2, 3, h / 2, GOLD);
                    }
                }
                8 => {
                    for i in 0..9 {
                        let dx = ((i * 7 + t * 5) % 9) - 4;
                        c.rect(22 + dx, 34 - i * 3, 5, 3, 0x50a8ff);
                        c.rect(23 + dx, 34 - i * 3, 2, 3, WHITE);
                    }
                }
                _ => {
                    for i in 0..10 {
                        let phase = (i + t) % 10;
                        let k = if plus >= 10 {
                            [0xff613d, 0xd39eff, 0x559cff, MINT][self.class.min(3) as usize]
                        } else {
                            color
                        };
                        c.star(
                            if i % 2 == 0 { -28 } else { 28 },
                            54 - phase * 5,
                            2 + phase % 3,
                            k,
                        );
                        if plus >= 10 && i % 2 == 0 {
                            match self.class {
                                0 => c.star(20 + i + t % 3, 42 - phase * 4, 4, GOLD),
                                1 => c.rect(
                                    (20 + i) * if phase < 5 { -1 } else { 1 },
                                    12 + phase * 3,
                                    7,
                                    2,
                                    k,
                                ),
                                2 => c.gem(phase * 6 - 27, 5 + (phase - 5).abs(), 2, k),
                                _ => c.star(phase * 6 - 27, 8, 5, GOLD),
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn procs(&self, c: &mut Canvas) {
        let t = i32::from(self.tick);
        if t >= 8 {
            return;
        }
        for bit in 0..13 {
            if self.effects & (1 << bit) == 0 {
                continue;
            }
            match bit {
                0 => c.sprite(
                    &["xx.xx", "xxxxx", ".xxx.", "..x.."],
                    36 - t * 4,
                    36 - t * 3,
                    2,
                    0,
                ),
                1 => {
                    for i in 0..12 {
                        let x = 37 + i * 2 + ((i + t) * 5) % 7;
                        c.rect(x, 2 + i * 3, 7, 4, 0x43cfff);
                        c.rect(x + 1, 3 + i * 3, 5, 2, WHITE);
                    }
                }
                2 => c.sprite(&["+..+..+", "++*+*++", ".+++++."], 0, 1 - t, 2, GOLD),
                3 => {
                    for i in 0..4 {
                        c.star(23 + t * 5 - i * 4, 29 + (i + t) % 4, 6 - i, 0xff471d);
                        c.star(22 + t * 5 - i * 4, 29 + (i + t) % 4, 3, GOLD);
                    }
                }
                4 => {
                    for i in 0..2 {
                        c.sprite(
                            &[
                                "..ooo..", ".ooooo.", "oo*o*oo", ".ooooo.", "..ooo..", ".o...o.",
                            ],
                            -32 - i * 10 + t * 3,
                            22 - i * 3,
                            2,
                            0x7551bd,
                        );
                    }
                }
                5 => {
                    for i in 0..3 {
                        c.gem(-28 + i * 8, 42 - ((t + i) % 8) * 4, 3, GOLD);
                    }
                }
                6 => c.sprite(
                    &[
                        "o..o..o", ".o.o.o.", "..ooo..", "ooo*ooo", "..ooo..", ".o.o.o.", "o..o..o",
                    ],
                    35,
                    12 + t,
                    2,
                    0x75eaff,
                ),
                7 | 10 => c.sprite(
                    &[
                        "..ooo..", "oo***oo", "o**+**o", "o*+++*o", ".o*+*o.", "..ooo..", "...o...",
                    ],
                    28,
                    33 - t,
                    2,
                    if bit == 7 { MINT } else { 0x75eaff },
                ),
                8 => {
                    for i in 0..5 {
                        c.star(20 + t * 5 - i * 4, 42 - (t + i) % 4 * 3, 3, 0xff82cf);
                    }
                }
                11 => {
                    for i in 0..6 {
                        c.star(
                            -27 + i * 11,
                            53 - (i - 3).abs() * 2,
                            2 + (t + i) % 2,
                            if i < 3 { MINT } else { 0xff82cf },
                        );
                    }
                }
                12 => c.sprite(&[".oo.", "oooo", ".oo."], -22, 41 - t * 4, 2, MINT),
                _ => (),
            }
        }
        if self.bond > 0 && self.partner.is_some() && (self.effects & 0xd00) != 0 {
            for n in 0..i32::from(self.bond.min(5)) {
                c.gem(-14 + n * 7, 49, 2, 0xff82cf);
            }
        }
    }
    pub(super) fn rewards(&self, c: &mut Canvas) {
        if let Some((age, sender)) = self.transfer {
            let t = i32::from(age);
            let k = (t - 4).clamp(0, 8);
            if sender && t < 8 || !sender && t >= 8 {
                let x = if sender { 20 + 6 * k } else { 68 - 6 * k };
                let y = 35 - k * (8 - k) / 2;
                c.sprite(
                    &["xxx+xxx", "ooo+ooo", "+++++++", "ooo+ooo", "ooo+ooo"],
                    x,
                    y,
                    2,
                    0xb056e8,
                );
                if t >= 12 {
                    c.star(x, y - 6, 4, GOLD);
                }
            }
            return;
        }
        if let Some((age, r, role)) = self.gathering {
            let t = i32::from(age);
            if age < 6 || r < 6 {
                c.sprite(
                    &[".ooo.", "o...o", "...o.", "..o..", ".....", "..o.."],
                    -22,
                    6 - (t % 3),
                    2,
                    GOLD,
                );
            } else {
                match role {
                    0 => c.sprite(
                        &["ooo", "ooo", "ooo", ".o.", "...", ".o."],
                        0,
                        4 - t,
                        2,
                        GOLD,
                    ),
                    1 => {
                        for x in [-11, 11] {
                            c.sprite(&[".o.", "ooo", "ooo"], x, 22 + t % 3 * 3, 2, 0x40bdff);
                        }
                    }
                    _ => {
                        for dir in [-1, 1] {
                            c.sprite(
                                &[".+.+.", ".+++.", "+++++", "+++++", ".+++."],
                                dir * (9 + 4 * (t % 2)),
                                32,
                                2,
                                GOLD,
                            );
                            c.star(dir * 18, 26, 3, GOLD);
                        }
                    }
                }
            }
            return;
        }
        if let Some((r, age)) = self.chest {
            let t = i32::from(age);
            let x = 37 + if t < 5 { (t % 3 - 1) * 3 } else { 0 };
            c.sprite(&["++++*++++", "+ooo+ooo+", "+++++++++"], x, 52, 2, 0x934323);
            if t < 5 {
                c.sprite(&[".+++++++.", "+ooooooo+"], x, 48, 2, 0x934323);
            } else {
                c.sprite(&[".+++++++.", "+ooooooo+"], x - 5, 46, 2, 0x934323);
                let y = 43 - (t - 5).min(4) * 4;
                for i in -1..=1 {
                    c.rect(
                        x + i * 5,
                        y,
                        3,
                        49 - y,
                        if i == 0 { WHITE } else { rarity(r) },
                    );
                    c.star(x + 12 * i, y - ((t * 3 + i * 5) % 17), 3, GOLD);
                }
                c.gem(x, y, 7, rarity(r));
                if r == 6 {
                    for i in 0..7 {
                        c.star(x - 24 + i * 8, 14 - (i + t) % 7, 3, rarity(i as u8));
                    }
                }
            }
            return;
        }
        if self.victory && (4..=13).contains(&self.tick) {
            let k = i32::from(self.tick) - 4;
            let x = 39 - (k - 2).clamp(0, 6) * 5;
            let y = 49 - k * (9 - k);
            c.sprite(&[".++.", "+**+", "+*++", ".++."], x, y, 2, GOLD);
            if let Some(r) = self.loot {
                c.gem(x + 10, y - 9, 5, rarity(r));
            }
            if let Some(r) = self.earned {
                c.sprite(
                    &[".+++++.", "+ooooo+", "+++*+++", "+oo+oo+", "+++++++"],
                    x - 9,
                    y - 10,
                    2,
                    rarity(r),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Fighter;

    #[test]
    fn paired_effects_obey_shared_time_and_do_not_replace_combat() {
        let mut crew = Crew::default();
        let f = |n: &str| Fighter {
            name: n.into(),
            max_hp: 50,
            hp: 50,
            ..Default::default()
        };
        crew.battle(Battle {
            at: 1000,
            max_hp: 1,
            hp: 1,
            party: vec![f("Ada"), f("Emre")],
            ..Default::default()
        });
        crew.battle(Battle {
            at: 1250,
            delivery: Some(("Ada".into(), "Emre".into())),
            ..Default::default()
        });
        let area = RECT {
            right: 800,
            bottom: 600,
            ..Default::default()
        };
        let now = Instant::now();
        let pose = |arena: &Arena, time: u64, slot: usize, local: bool| {
            let mut actor = Actor::new(["Ada", "Emre"][slot], local, &[], now);
            let mut p = actor.pose(now, false, true, 160);
            arena.style(time, &mut actor, &mut p, area, true);
            arena.social(time, &mut actor, &mut p, area, true, slot, 2);
            (actor.x, p)
        };
        crew.arena.advance(1125);
        let before = pose(&crew.arena, 1125, 0, true).1.rpg;
        assert!(before.play.is_some() && before.transfer.is_none());
        crew.arena.advance(2250);
        let (x, p) = pose(&crew.arena, 2250, 0, true);
        let (y, q) = pose(&crew.arena, 2250, 1, false);
        assert_eq!(y - x, 88);
        assert_eq!(p.rpg.transfer, Some((8, true)));
        assert_eq!(q.rpg.transfer, Some((8, false)));
        assert_eq!((x, p.rpg), {
            let (z, r) = pose(&crew.arena, 2250, 0, false);
            (z, r.rpg)
        });
        crew.arena.advance(3250);
        assert!(crew.arena.delivery.is_none());
        crew.battle(Battle {
            at: 3250,
            chest: Some(("Ada".into(), 6)),
            ..Default::default()
        });
        crew.arena.advance(3375);
        assert_eq!(pose(&crew.arena, 3375, 0, true).1.rpg.chest, Some((6, 1)));
        assert_eq!(
            pose(&crew.arena, 3375, 1, true).1.rpg.gathering.unwrap().0,
            1
        );
        assert_eq!(crew.arena.current.as_ref().unwrap().at, 1000);
    }
    #[test]
    fn each_unique_proc_and_upgrade_has_distinct_pixels() {
        let mut bins = std::collections::HashSet::new();
        for i in 0..15 {
            let mut l = Layer {
                tick: 3,
                ..Default::default()
            };
            let mut pixels = vec![0u32; (W * H) as usize];
            let mut c = Canvas {
                bits: &mut pixels,
                base: H - 64,
                dir: 1,
            };
            if i < 8 {
                l.effects = 1 << i;
                l.procs(&mut c);
            } else {
                l.gear[5] = Some((4, i - 4, 0));
                l.enchant(&mut c);
            }
            assert!(pixels.iter().any(|p| *p != 0));
            assert!(bins.insert(pixels));
        }
    }
}
