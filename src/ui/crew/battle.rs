//! One shared encounter clock. A single extra click-through window reuses the crew DIB.
//! No timer, texture cache, RNG, or allocations in the per-frame animation path.
use super::*;
use crate::game::Battle;
mod effects;

#[derive(Default)]
pub(super) struct Arena {
    next: Option<Battle>,
    current: Option<Battle>,
    chest: Option<(u64, String, u8)>,
    delivery: Option<(u64, String, String)>,
    revived: u16,
    enemy: Option<Actor>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Layer {
    enemy: bool,
    world: bool,
    look: u8,
    active: bool,
    tick: u8,
    class: u8,
    skill: u8,
    crit: bool,
    revived: bool,
    health: u32,
    max: u32,
    damage: u32,
    heal: u32,
    loot: Option<u8>,
    chest: Option<(u8, u8)>,
    gear: [Option<(u8, u8, u8)>; 15],
    pet: Option<(u8, u8)>,
    friend: bool,
    effects: u16,
    bond: u8,
    partner: Option<u8>,
    gathering: Option<(u8, u8, u8)>,
    transfer: Option<(u8, bool)>,
    victory: bool,
    earned: Option<u8>,
    play: Option<(u8, bool, bool)>,
}

impl Crew {
    pub(in crate::ui) fn battle(&mut self, mut b: Battle) {
        if self.clock.is_none() && b.at >= 60000 {
            self.clock(b.at.saturating_sub(150), Instant::now());
        }
        let arena = &mut self.arena;
        if let Some((from, to)) = b.delivery.take() {
            arena.delivery = Some((b.at, from, to));
            if b.party.is_empty() {
                return;
            }
        }
        // A chest in a combat packet was earned, not opened.
        if b.party.is_empty()
            && let Some((name, r)) = b.chest.take()
        {
            arena.chest = Some((b.at, name, r));
            return;
        }
        if arena
            .next
            .as_ref()
            .or(arena.current.as_ref())
            .is_none_or(|last| last.at < b.at)
        {
            arena.next = Some(b);
        }
    }
}

impl Arena {
    pub(super) fn advance(&mut self, time: u64) {
        if self
            .delivery
            .as_ref()
            .is_some_and(|d| time.saturating_sub(d.0) >= 2000)
        {
            self.delivery = None;
        }
        if self.next.as_ref().is_some_and(|b| b.at <= time) {
            let next = self.next.take().unwrap();
            self.revived = 0;
            if let Some(old) = &self.current {
                for (i, f) in next.party.iter().take(10).enumerate() {
                    if f.hp > 0 && old.party.iter().any(|a| a.name == f.name && a.hp == 0) {
                        self.revived |= 1 << i;
                    }
                }
            }
            self.current = Some(next);
        }
        if self
            .current
            .as_ref()
            .is_some_and(|b| time.saturating_sub(b.at) > 2500)
        {
            self.current = None;
        }
        if self
            .chest
            .as_ref()
            .is_some_and(|c| time.saturating_sub(c.0) > 2000)
        {
            self.chest = None;
        }
    }
    pub(super) fn hide(&mut self) {
        self.enemy = None;
    }
    pub(super) unsafe fn draw_enemy(
        &mut self,
        time: u64,
        actors: &[Actor],
        area: RECT,
        sharing: bool,
        resized: bool,
        surface: &mut Surface,
    ) {
        let Some(b) = self.current.as_ref().filter(|b| {
            b.max_hp > 0
                && actors
                    .iter()
                    .any(|a| a.departure.is_none() && b.party.iter().any(|f| f.name == a.name))
        }) else {
            self.hide();
            return;
        };
        let now = Instant::now();
        let enemy = self
            .enemy
            .get_or_insert_with(|| Actor::new("", true, &[], now));
        let old = enemy.x;
        let step = (time.saturating_sub(b.at) / 125).min(8) as i32;
        let center = (area.left + area.right) / 2;
        enemy.x = center
            + if b.entrance {
                (area.right - center - 38).max(0) * (3 - step).max(0).pow(2) / 9
            } else {
                0
            };
        let mut p = enemy.pose(now, false, false, W);
        p.opacity = 255;
        p.dy = -20;
        p.rpg = Layer {
            enemy: true,
            active: true,
            health: b.hp,
            max: b.max_hp,
            crit: b.boss,
            world: b.world_boss,
            class: b.area,
            skill: b.monster,
            tick: (time.saturating_sub(b.at) / 125) as u8,
            damage: b
                .party
                .iter()
                .fold(0u32, |sum, f| sum.saturating_add(f.damage)),
            ..Default::default()
        };
        surface.present(enemy, p, old, resized, sharing, area.bottom);
    }
    pub(super) fn style(&self, time: u64, a: &mut Actor, p: &mut Paint, area: RECT, free: bool) {
        if let Some((at, name, r)) = &self.chest
            && name == &a.name
            && time >= *at
        {
            p.rpg.chest = Some((*r, ((time - *at) / 125) as u8));
        }
        let Some(b) = &self.current else {
            return;
        };
        let Some((i, f)) = b
            .party
            .iter()
            .take(10)
            .enumerate()
            .find(|(_, f)| f.name == a.name)
        else {
            return;
        };
        let tick = (time.saturating_sub(b.at) / 125) as u8;
        let active = b.max_hp > 0 && free && !p.talk && p.act.id == 0;
        p.rpg = Layer {
            active,
            tick,
            class: f.class,
            look: f.look,
            skill: f.skill,
            crit: f.crit,
            health: f.hp,
            max: f.max_hp,
            damage: f.damage,
            heal: f.heal,
            friend: f.friend,
            effects: f.effects,
            bond: f.bond,
            partner: f.partner,
            victory: b.max_hp > 0 && b.hp == 0,
            earned: b
                .chest
                .as_ref()
                .filter(|(name, _)| *name == a.name)
                .map(|x| x.1),
            pet: Some((f.pet, f.evolution)),
            gear: f.gear,
            revived: self.revived & (1 << i) != 0,
            loot: b.drops.iter().find(|d| d.0 == a.name).map(|d| d.1),
            ..p.rpg
        };
        if !active {
            return;
        }
        // Project alternating ranks onto the two diagonals of a 2:1 diamond.
        // Formation slots come exclusively from the server's ordered party.
        let side = if i % 2 == 0 { -1 } else { 1 };
        let rank = i as i32 / 2;
        let reach = ((area.right - area.left) / 2 - 43).max(1);
        let spacing = (reach / (b.party.len().min(10).div_ceil(2) as i32)).clamp(1, 104);
        let back = rank % 2 == 0;
        let lunge = if f.hp == 0 {
            0
        } else {
            match tick {
                1 => -3,
                2 => 14,
                3 => 10,
                4 => 5,
                _ => 0,
            }
        };
        let distance = ((rank + 1) * spacing - lunge).clamp(1, reach);
        a.x = (area.left + area.right) / 2 + side * distance;
        p.left = side > 0;
        p.dy = if back {
            -44 + lunge / 2
        } else {
            -4 - lunge / 2
        };
        p.fx = Fx::None;
        p.frame = match (f.hp, tick) {
            (0, _) => 10,
            (_, 0..=3) if p.rpg.revived => 8,
            (_, 0..=1) => 7,
            (_, 2..=4) if f.class >= 2 => 6,
            (_, 2..=4) => 9,
            (_, 5..=9) if b.hp == 0 => 14,
            _ => 0,
        };
    }
}

const INK: u32 = 0x1d142e;
const GOLD: u32 = 0xffc34d;
const WHITE: u32 = 0xfff8dd;
const MINT: u32 = 0x53ffb8;
fn rarity(r: u8) -> u32 {
    [
        0xc4cbd9, 0x6cea87, 0x54caff, 0xbe78ff, 0xffad40, 0xff576b, 0xff8ad2,
    ][r.min(6) as usize]
}
struct Canvas<'a> {
    bits: &'a mut [u32],
    base: i32,
    dir: i32,
}
impl Canvas<'_> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let x = W / 2 + if self.dir > 0 { x } else { 1 - x - w };
        let y = self.base + y;
        if w <= 0 || h <= 0 {
            return;
        }
        for j in y.max(0)..(y + h).min(H) {
            let row = j * W;
            self.bits[(row + x.clamp(0, W)) as usize..(row + (x + w).clamp(0, W)) as usize]
                .fill(0xff000000 | c);
        }
    }
    fn star(&mut self, x: i32, y: i32, r: i32, c: u32) {
        self.rect(x - 1, y - r, 2, r * 2, c);
        self.rect(x - r, y - 1, r * 2, 2, c);
        self.rect(x - 1, y - 1, 2, 2, WHITE);
    }
    fn gem(&mut self, x: i32, y: i32, r: i32, c: u32) {
        for k in -r..=r {
            let d = r - k.abs();
            self.rect(x - d - 1, y + k, 2 * d + 3, 1, INK);
            self.rect(x - d, y + k, 2 * d + 1, 1, c);
        }
        self.rect(x - 1, y - 2, 2, 2, WHITE);
    }
    fn bar(&mut self, x: i32, y: i32, w: i32, n: u32, max: u32, c: u32) {
        let fill = (w as u64 * n.min(max) as u64 / max.max(1) as u64) as i32;
        self.rect(x - 1, y - 1, w + 2, 6, INK);
        self.rect(x, y, w, 4, 0x51304d);
        self.rect(x, y, fill, 4, c);
        self.rect(x, y, fill, 1, WHITE);
    }
    fn number(&mut self, x: i32, y: i32, n: u32, c: u32) {
        if n == 0 {
            return;
        }
        const DIGITS: [u16; 10] = [
            0x7b6f, 0x2c97, 0x73e7, 0x73cf, 0x5bc9, 0x79cf, 0x79ef, 0x7249, 0x7bef, 0x7bcf,
        ];
        let dir = self.dir;
        self.dir = 1;
        let mut n = n.min(999999);
        let mut x = x * dir + 4 * n.ilog10() as i32 - 3;
        while n > 0 {
            let digit = DIGITS[(n % 10) as usize];
            self.rect(x - 1, y - 1, 8, 12, INK);
            for k in 0..15 {
                if digit & (1 << (14 - k)) != 0 {
                    self.rect(x + k % 3 * 2, y + k / 3 * 2, 2, 2, c);
                }
            }
            x -= 8;
            n /= 10;
        }
        self.dir = dir;
    }
    fn sprite(&mut self, rows: &[&str], x: i32, y: i32, s: i32, c: u32) {
        let shadow = (c & 0xfefefe) >> 1;
        for (i, row) in rows.iter().enumerate() {
            let x = x - (row.len() as i32 * s) / 2;
            for (j, b) in row.bytes().enumerate() {
                let color = match b {
                    b'#' => INK,
                    b'o' => c,
                    b'*' => WHITE,
                    b'+' => GOLD,
                    b'-' => shadow,
                    b'x' => 0xff4069,
                    _ => continue,
                };
                self.rect(x + j as i32 * s, y + i as i32 * s, s, s, color);
            }
        }
    }
}

impl Layer {
    pub(super) fn in_formation(&self) -> bool {
        self.active
    }
    pub(super) fn dress(&self, bits: &mut [u32], left: bool, base: i32) -> bool {
        if !self.active {
            return false;
        }
        if self.health == 0 {
            return true;
        }
        let mut pixels = [0; equipment::WIDTH * equipment::HEIGHT];
        equipment::compose(&mut pixels, self.class, self.look, &self.gear, self.tick);
        for (y, row) in pixels.chunks_exact(equipment::WIDTH).enumerate() {
            let top = base + y as i32;
            if !(0..H).contains(&top) {
                continue;
            }
            let start = (top * W + W / 2) as usize - equipment::WIDTH / 2;
            for (i, &pixel) in row.iter().enumerate() {
                if pixel != 0 {
                    bits[start + if left { row.len() - 1 - i } else { i }] = pixel
                }
            }
        }
        true
    }
    pub(super) fn world_boss(&self) -> bool {
        self.world
    }
    pub(super) fn enemy_name(&self) -> Option<&'static str> {
        if !self.enemy {
            return None;
        }
        crate::game::MOBS.get(self.skill as usize).map(|m| m.0)
    }
    fn monster(&self, c: &mut Canvas) {
        let t = self.tick as i32;
        let color = [
            0x88de55, 0x39d2aa, 0xf59846, 0xbc87ec, 0x6ce7ff, 0xff6439, 0xf84c62, 0xa9bafa,
            0xcd5afa, 0xffd453,
        ][self.class.min(9) as usize];
        let tile = mob_tile(self.skill);
        let hit = self.damage > 0 && (3..=4).contains(&t);
        if self.health != 0 || t < 5 {
            let size = if self.world {
                98
            } else if self.crit {
                78
            } else {
                64
            };
            let y = 64 - size - (4 - t % 8).abs() / 2;
            let img = art(tile, 0);
            // Tiny environmental accents on the outside corners of the isometric tile.
            for side in [-1, 1] {
                let x = side * (size / 2 + 3);
                match self.class {
                    0 | 1 => {
                        c.rect(x, 54, 2, 8, 0x449947);
                        c.gem(x, 53, 3, color);
                    }
                    2 | 4 | 7 => {
                        c.gem(x, 56, 5, color);
                        c.gem(x + 4, 59, 3, WHITE);
                    }
                    3 => {
                        c.rect(x - 2, 53, 5, 10, 0x827a91);
                        c.rect(x - 4, 55, 9, 2, 0xdac5de);
                    }
                    5 | 6 => {
                        c.rect(x - 4, 58, 8, 4, 0x852622);
                        c.star(x, 56 - (t % 3), 4, GOLD);
                    }
                    _ => {
                        c.star(x, 52 + t % 4, 4, color);
                        c.star(x - 4, 60, 2, WHITE);
                    }
                }
            }
            let x0 = W / 2 - size / 2
                + if hit {
                    4
                } else if t == 6 {
                    -5
                } else {
                    0
                };
            for row in 0..size {
                let top = c.base + y + row;
                if !(0..H).contains(&top) {
                    continue;
                }
                for x in 0..size {
                    let i = (((row * 64 / size) * 64 + x * 64 / size) * 4) as usize;
                    let [b, g, r, a]: [u8; 4] = img[i..i + 4].try_into().unwrap();
                    if a == 0 {
                        continue;
                    }
                    let mut rgb = u32::from_le_bytes([b, g, r, 255]);
                    if hit {
                        rgb = ((rgb & 0xfefefe) >> 1) + 0xff706060;
                    }
                    c.bits[(top * W + x0 + x) as usize] = rgb;
                }
            }
            c.bar(
                -30,
                y - 10,
                60,
                self.health,
                self.max,
                if self.crit { 0xff375e } else { 0xff8244 },
            );
            if self.crit {
                c.gem(-32, y - 9, 5, GOLD);
                c.gem(32, y - 9, 5, GOLD);
            }
            if hit {
                for i in 0..14 {
                    c.rect(-24 + 4 * i, 54 - i * 3, 6, 3, WHITE);
                }
                c.star(-9, 44, 8, GOLD);
            }
        } else if t < 14 {
            for i in -3..=3 {
                c.star(i * (t - 3), 35 - (t - 6) * (5 - i.abs()), 4, color);
            }
        }
        if (3..10).contains(&t) {
            c.number(46, -5 - t * 2, self.damage, GOLD);
        }
    }
    pub(super) fn behind(&self, bits: &mut [u32], left: bool, base: i32) -> bool {
        let mut c = Canvas {
            bits,
            base,
            dir: if left { -1 } else { 1 },
        };
        if self.enemy {
            self.monster(&mut c);
            return true;
        }
        if self.active {
            return false;
        }
        let t = self.tick as i32;
        if let Some((r, _, _)) = self.gear[14] {
            for i in 0..6 {
                c.star(
                    30 * (i % 2 * 2 - 1),
                    59 - (i * 13 + t * 4) % 50,
                    3,
                    rarity(r),
                );
            }
        }
        if let Some((r, _, _)) = self.gear[7] {
            for i in 0..12 {
                c.rect(-14 - i, 32 + i * 2, 21, 2, rarity(r));
            }
        }
        if let Some((r, plus, _)) = self.gear[8] {
            // Two fans of five feathers. Tips follow the common 8 Hz beat.
            let lift = [0, 2, 5, 8, 9, 7, 4, 2][self.tick as usize % 8];
            for _ in 0..2 {
                for feather in (0..5).rev() {
                    let length = 14 + i32::from(plus.min(10)) / 2 - 2 * feather;
                    for j in 0..length {
                        let x = 10 + j * 2;
                        let y = 27 + feather * 4 - j * (17 + lift - feather * 3) / length;
                        let h = 2 + (length - j).min(5);
                        c.rect(x - 1, y - 1, 4, h + 2, INK);
                        c.rect(x, y, 3, h, rarity(r));
                        c.rect(x, y, 3, 2, WHITE);
                    }
                }
                c.gem(17, 30, 3, rarity(r));
                c.dir *= -1;
            }
        }
        false
    }
    pub(super) fn front(&self, bits: &mut [u32], left: bool, base: i32, frame: usize) {
        let mut c = Canvas {
            bits,
            base,
            dir: if left { -1 } else { 1 },
        };
        let t = self.tick as i32;
        if let Some((id, evo)) = self.pet {
            self.draw_pet(&mut c, id, evo);
            if !self.active && !matches!(frame, 4 | 7 | 10 | 11 | 13) {
                for (index, (x, y, w, h)) in [
                    (0, 9, 20, 3),
                    (0, 38, 16, 7),
                    (12, 43, 5, 5),
                    (0, 49, 13, 4),
                    (6, 56, 8, 5),
                    (0, 0, 0, 0),
                    (-14, 41, 8, 11),
                    (0, 0, 0, 0),
                    (0, 0, 0, 0),
                    (0, 36, 4, 4),
                    (-12, 46, 3, 3),
                    (12, 46, 3, 3),
                    (-16, 28, 3, 5),
                    (-7, 47, 4, 5),
                ]
                .into_iter()
                .enumerate()
                {
                    if w > 0
                        && let Some((r, plus, _)) = self.gear[index]
                    {
                        c.rect(x - w / 2 - 1, y - 1, w + 2, h + 2, INK);
                        c.rect(x - w / 2, y, w, h, rarity(r));
                        c.rect(x - w / 2, y, w, 1, WHITE);
                        if plus >= 5 {
                            c.star(x, y, 3, GOLD);
                        }
                    }
                }
            }
            if self.active {
                if self.health > 0 {
                    self.enchant(&mut c);
                    self.procs(&mut c);
                }
            } else if let Some((r, plus, kind)) = self.gear[5] {
                let x = 20
                    + if self.active && (2..5).contains(&t) {
                        6
                    } else {
                        0
                    };
                let len = 10 + plus.min(10) as i32 + kind as i32 % 5;
                c.rect(x - 2, 40, 4, 12, INK);
                c.rect(x - 6, 39, 12, 3, GOLD);
                if self.class >= 2 {
                    c.rect(x - 2, 39 - len, 4, len, rarity(r));
                    c.gem(x, 39 - len, 6, rarity(r));
                } else {
                    for i in 0..len {
                        c.rect(x + i / 2 - 2, 38 - i, 6, 1, INK);
                        c.rect(x + i / 2 - 1, 38 - i, 4, 1, rarity(r));
                        c.rect(x + i / 2 - 1, 38 - i, 1, 1, WHITE);
                    }
                }
                if plus > 0 {
                    c.star(x, 39 - len + (t * 3) % len, 3, WHITE);
                }
            }
        }
        if self.active {
            c.bar(-16, 59, 32, self.health, self.max, MINT);
            if self.health == 0 {
                c.sprite(
                    &[
                        "..####..", ".#oooo#.", "#oo++oo#", "#o++++o#", "#oo++oo#", "#oo++oo#",
                        "#oo--oo#", "#------#", "########",
                    ],
                    0,
                    36,
                    2,
                    0xaea7c9,
                );
            } else if self.revived {
                for i in -2..=2 {
                    c.star(i * 11, 57 - t * 7 - i.abs() * 4, 5, GOLD);
                }
            } else if (1..6).contains(&t) {
                let k = self.skill.min(5) as i32;
                let color = if self.skill == 255 {
                    WHITE
                } else {
                    [GOLD, 0xfa5872, 0x67cbff, MINT, 0xb784fa, 0xff932b][k as usize]
                };
                match (self.class, self.skill) {
                    // Taunts and barriers unfold in front of the fighter.
                    (0, 1 | 2 | 5) | (3, 2) => {
                        for i in -6i32..=6 {
                            c.rect(33 - i.abs(), 31 + i * 3, 4, 3, color);
                            if self.skill == 5 {
                                c.rect(-31 + i.abs(), 31 + i * 3, 4, 3, GOLD);
                            }
                        }
                        c.gem(33, 31, 3 + t, WHITE);
                    }
                    (0, 4) => {
                        for i in 0..6 {
                            let h = 4 + ((i + t) % 4) * 4;
                            c.rect(18 + i * 6, 58 - h, 4, h, color);
                            c.rect(18 + i * 6, 56 - h, 4, 2, WHITE);
                        }
                    }
                    (0, _) => {
                        for i in -7..=7 {
                            c.rect(32 + t * 2 - i * i / 4, 32 + 3 * i, 5, 3, color);
                        }
                    }
                    (1, 2 | 3) => {
                        for i in 0..7 {
                            c.gem(
                                20 + ((i * 17) % 26),
                                50 - (i * 7 + t * 6) % 46,
                                2 + i % 3,
                                if self.skill == 2 { 0x94f447 } else { 0xc0c4de },
                            );
                        }
                    }
                    (1, _) => {
                        for i in -5..=5 {
                            for j in [-1, 1] {
                                c.rect(34 + i * 3, 34 + i * 3 * j, 5, 2, color);
                            }
                        }
                    }
                    (2, 3) => {
                        for i in 0..18 {
                            c.rect(29 + i + (i + t) % 5 * 2, 5 + i * 3, 5, 4, 0x82caff);
                            c.rect(30 + i + (i + t) % 5 * 2, 5 + i * 3, 2, 4, WHITE);
                        }
                    }
                    (2, 4) => {
                        for i in 0..4 {
                            c.gem(19 + i * 8, 49 - t * 5 - (i % 2) * 6, 5, 0x57dfff);
                        }
                    }
                    (2, 5) => {
                        for i in 0..6 {
                            c.star(43 - t * 2 + i * 2, t * 10 - i * 5, 4, 0xff5931);
                        }
                        c.gem(43 - t * 2, t * 10, 9, GOLD);
                    }
                    (2, _) => {
                        for i in 0..4 {
                            c.star(19 + t * 6 - 4 * i, 25 + i * 2, 3, color);
                        }
                        c.gem(22 + t * 6, 24, 6, color);
                    }
                    (3, 1 | 3 | 5) => {
                        for i in -1i32..=1 {
                            c.star(i * 28, 46 - t * 6 - i.abs() * 10, 6 + t, GOLD);
                            c.star(i * 28, 46 - t * 6 - i.abs() * 10, 4, MINT);
                        }
                    }
                    _ => {
                        c.star(30, 41 - t * 4, 10, color);
                        c.star(30, 41 - t * 4, 6, WHITE);
                    }
                }
            }
            if (3..8).contains(&t) {
                if self.heal > 0 {
                    c.number(-38, 6 - t * 4, self.heal, MINT);
                }
                c.number(
                    38,
                    6 - t * 4,
                    self.damage,
                    if self.crit { GOLD } else { WHITE },
                );
            }
        }
        self.rewards(&mut c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Fighter;
    fn sample(at: u64) -> Battle {
        Battle {
            at,
            area: 5,
            monster: 15,
            boss: true,
            hp: 440,
            max_hp: 1600,
            party: (0..4u8)
                .map(|class| {
                    let mut gear = [None; 15];
                    gear[5] = Some((2 + class, 6, class));
                    gear[1] = Some((2 + class, 2, class));
                    gear[8] = Some((2 + class, 4, class));
                    Fighter {
                        look: [1, 0, 2, 3][class as usize],
                        name: ["Arda", "Ada", "Emre", "Ece"][class as usize].into(),
                        class,
                        hp: 80,
                        max_hp: 100,
                        skill: class,
                        damage: 34 + class as u32,
                        pet: class * 2,
                        gear,
                        ..Default::default()
                    }
                })
                .collect(),
            ..Default::default()
        }
    }
    #[test]
    fn all_ten_slots_follow_server_time_at_different_resolutions() {
        let mut b = sample(10000);
        let team = b.party.clone();
        b.party = (0..10)
            .map(|i| Fighter {
                name: format!("P{i}"),
                ..team[i % 4].clone()
            })
            .collect();
        let mut arena = Arena {
            next: Some(b),
            ..Default::default()
        };
        arena.advance(10375);
        let now = Instant::now();
        for i in 0..10 {
            let pose = |width: i32, local: bool| {
                let mut a = Actor::new(&format!("P{i}"), local, &[], now);
                let mut p = a.pose(now + Duration::from_secs(1), false, true, 120);
                arena.style(
                    10375,
                    &mut a,
                    &mut p,
                    RECT {
                        right: width,
                        ..Default::default()
                    },
                    true,
                );
                assert!((32..=width - 32).contains(&a.x));
                (p.left, p.dy, p.frame, p.rpg)
            };
            assert_eq!(pose(800, false), pose(1920, true));
        }
    }
    #[test]
    fn all_bestiary_and_hero_tiles_render() {
        let mut unique = std::collections::HashSet::new();
        for (id, m) in crate::game::MOBS.iter().enumerate() {
            assert!(unique.insert((m.1, m.4)));
            for t in 0..8 {
                let tile = mob_tile(id as u8);
                assert!((74..134).contains(&tile));
                assert!(art(tile, 0).chunks_exact(4).filter(|p| p[3] != 0).count() > 180);
                let mut buf = [0u32; (W * H) as usize];
                assert!(
                    Layer {
                        enemy: true,
                        skill: id as u8,
                        tick: t,
                        crit: m.3,
                        health: 1,
                        max: 10,
                        ..Default::default()
                    }
                    .behind(&mut buf, false, H - 64)
                );
            }
        }
        for look in 0..4 {
            for class in 0..4 {
                let mut pixels = [0; (W * H) as usize];
                assert!(
                    Layer {
                        active: true,
                        health: 1,
                        look,
                        class,
                        ..Default::default()
                    }
                    .dress(&mut pixels, false, H - 64)
                );
                assert!(pixels.iter().any(|&x| x != 0));
            }
        }
    }
    #[test]
    fn scheduled_snapshots_survive_chests_and_expire() {
        let mut crew = Crew::default();
        let mut b = sample(1000);
        b.party[0].hp = 0;
        crew.battle(b);
        crew.arena.advance(999);
        assert!(crew.arena.current.is_none());
        crew.arena.advance(1000);
        crew.battle(sample(2000));
        crew.battle(Battle {
            at: 1950,
            chest: Some(("Ada".into(), 4)),
            ..Default::default()
        });
        crew.arena.advance(1999);
        assert_eq!(crew.arena.current.as_ref().unwrap().at, 1000);
        crew.arena.advance(2000);
        assert_eq!(crew.arena.revived, 1);
        assert!(crew.arena.chest.is_some());
        crew.arena.advance(4501);
        assert!(crew.arena.chest.is_none() && crew.arena.current.is_none());
    }
    #[test]
    #[ignore = "Offscreen 10-player render benchmark"]
    fn ten_player_battle_cost() {
        let now = Instant::now();
        let mut b = sample(1000);
        let mut actors = Vec::new();
        let party = b.party.clone();
        b.party = (0..10)
            .map(|i| {
                let mut f = party[i % 4].clone();
                f.name = format!("Hero{i}");
                actors.push(Actor::new(&f.name, false, &[], now));
                f
            })
            .collect();
        let mut arena = Arena {
            next: Some(b),
            ..Default::default()
        };
        arena.advance(1000);
        unsafe {
            let mut surface = Surface::new().unwrap();
            let area = RECT {
                right: 1920,
                bottom: 1080,
                ..Default::default()
            };
            let start = Instant::now();
            for frame in 0..240 {
                for a in &mut actors {
                    let mut p = a.pose(now + Duration::from_millis(frame * 125), false, true, 160);
                    arena.style(1000 + frame % 8 * 125, a, &mut p, area, true);
                    surface.paint(a, p);
                }
            }
            println!("10 fighters per frame {:?}", start.elapsed() / 240);
        }
    }
    #[test]
    fn render_battle_offscreen() {
        let mut arena = Arena {
            next: Some(sample(1000)),
            ..Default::default()
        };
        arena.advance(1375);
        let now = Instant::now();
        let area = RECT {
            right: 600,
            bottom: H,
            ..Default::default()
        };
        let mut image = vec![0xff232435u32; 600 * H as usize];
        unsafe {
            let mut surface = Surface::new().unwrap();
            for (i, name) in ["Arda", "Ada", "Emre", "Ece", ""].iter().enumerate() {
                let mut a = Actor::new(name, false, &[], now);
                a.skin = i;
                let mut p = a.pose(now + Duration::from_secs(1), false, true, 100);
                if i == 4 {
                    p.names = false;
                    p.rpg = Layer {
                        enemy: true,
                        crit: true,
                        class: 7,
                        skill: 47,
                        tick: 0,
                        health: 440,
                        max: 1600,
                        ..Default::default()
                    };
                    a.x = 300;
                    p.dy = -20;
                } else {
                    arena.style(1375, &mut a, &mut p, area, true);
                    assert_eq!(p.rpg.tick, 3);
                    assert_eq!(p.left, i % 2 == 1);
                }
                surface.paint(&a, p);
                let pixels = std::slice::from_raw_parts(surface.bits, (W * H) as usize);
                assert!(pixels.iter().filter(|&&v| v != 0).count() > 200);
                for (k, &px) in pixels.iter().enumerate() {
                    let x = a.x - W / 2 + k as i32 % W;
                    if px != 0 && (0..600).contains(&x) {
                        image[k / W as usize * 600 + x as usize] = px;
                    }
                }
            }
        }
        if std::env::var_os("TOSBA_BATTLE_DEMO").is_some() {
            std::fs::write(
                "target/battle.bgra",
                image
                    .iter()
                    .flat_map(|p| p.to_le_bytes())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        }
    }
}
