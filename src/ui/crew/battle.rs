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
    supporting: bool,
    world: bool,
    look: u8,
    active: bool,
    pub(super) costume: bool,
    pub(super) walking: bool,
    talking: bool,
    action: (u8, u8, u8),
    pose: usize,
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

fn anchor(b: &Battle, area: RECT) -> i32 {
    let fraction = if b.position == 0 {
        500
    } else {
        b.position.clamp(135, 865)
    };
    area.left + (area.right - area.left) * i32::from(fraction) / 1000
}
fn roam(seed: u32, time: u64, area: RECT) -> (i32, bool, bool) {
    let time = time + u64::from(seed % 12000);
    let waypoint = |n: u64| {
        let mut z = seed.wrapping_add((n as u32).wrapping_mul(0x9e3779b9));
        z = (z ^ (z >> 16)).wrapping_mul(0x7feb352d);
        let k = (z ^ (z >> 15)) % 1001;
        area.left + 48 + (area.right - area.left - 96).max(0) * k as i32 / 1000
    };
    let from = waypoint(time / 16000);
    let to = waypoint(time / 16000 + 1);
    let phase = (time % 16000) as i32;
    (
        from + (to - from) * phase.min(13000) / 13000,
        to < from,
        phase < 13000 && (from - to).abs() > 40,
    )
}
impl Arena {
    pub(super) fn context(&mut self, voice: bool, enabled: bool) -> bool {
        if self.current.as_ref().is_some_and(|b| b.solo == voice) {
            self.current = None;
        }
        if let Some(b) = self.current.as_mut() {
            if !enabled {
                b.max_hp = 0;
            }
            return b.solo;
        }
        false
    }
    pub(super) fn fighting(&self) -> bool {
        self.current.as_ref().is_some_and(|b| b.max_hp > 0)
    }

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
            .is_some_and(|b| time.saturating_sub(b.at) > if b.max_hp == 0 { 12500 } else { 2500 })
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
        enemy.x = anchor(b, area);
        let mut p = enemy.pose(now, false, false, W);
        p.opacity = 255;
        p.dy = 0;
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
        p.rpg.preview(a.skin);
        p.rpg.talking = p.talk;
        p.rpg.action = (p.act.id, p.act.role, p.act.tick);
        p.rpg.pose = p.frame;
        p.rpg.tick = (time / 125 % 8) as u8;
        if free && p.act.id == 0 && !p.talk {
            let (x, left, walking) = roam(a.seed, time, area);
            a.x = x;
            p.left = left;
            p.rpg.walking = walking;
            p.dy = 0;
        }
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
            .chain(b.spectators.iter())
            .take(10)
            .enumerate()
            .find(|(_, f)| f.name == a.name)
        else {
            return;
        };
        let tick = (time.saturating_sub(b.at) / 125) as u8;
        if f.level == 0 && i >= b.party.len() {
            return;
        }
        let combat = b.max_hp > 0 && i < b.party.len();
        let active = combat && b.approach_at == 0;
        let tick = if active { tick } else { p.rpg.tick };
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
        let center = anchor(b, area);
        let level = crate::game::MOBS
            .get(b.monster as usize)
            .map_or(0, |m| u32::from(m.5));
        if !combat {
            if b.max_hp > 0 && f.level > level + 2 && free && !p.talk && p.act.id == 0 {
                // Watch for a beat, then turn away and carry on walking.
                let start = if b.approach_at != 0 {
                    b.approach_at
                } else {
                    b.at
                };
                let x = roam(a.seed, start, area).0;
                let side = if x < center { -1 } else { 1 };
                let age = if b.approach_at != 0 {
                    time.saturating_sub(start).min(3000) as i32
                } else {
                    3000
                };
                let edge = if side < 0 {
                    area.left + 44
                } else {
                    area.right - 44
                };
                a.x = x + (edge - x) * age.saturating_sub(500).max(0) / 2500;
                p.left = if age < 500 { side > 0 } else { side < 0 };
                p.rpg.walking = (500..3000).contains(&age);
                p.fx = if age < 500 { Fx::Question } else { Fx::Zzz };
                p.phase = (time / 125 % 8) as u8;
            }
            return;
        }
        let helping = f.level + 2 < level;
        p.rpg.supporting = helping;
        let n = b.party.len().min(10) as i32;
        let count_left =
            (n * i32::from(if b.position == 0 { 500 } else { b.position }) + 500) / 1000;
        let left = i < count_left as usize;
        let side = if left { -1 } else { 1 };
        let rank = if left {
            i as i32
        } else {
            i as i32 - count_left
        };
        let slots = if left { count_left } else { n - count_left };
        let reach = (if left {
            center - area.left
        } else {
            area.right - center
        } - 42)
            .max(1);
        let spacing = ((reach - 68) / (slots - 1).max(1)).clamp(1, 72);
        let lunge = if f.hp == 0 || !active {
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
        let distance = (68 + rank * spacing + if helping { 56 } else { -lunge }).clamp(1, reach);
        let goal = center + side * distance;
        p.dy = 0;
        if !active {
            let from = roam(a.seed, b.approach_at, area).0;
            let age = time.saturating_sub(b.approach_at).min(3000) as i32;
            if helping {
                let retreat = (from + if from < center { -75 } else { 75 })
                    .clamp(area.left + 32, (area.right - 32).max(area.left + 32));
                if age < 850 {
                    a.x = from + (retreat - from) * age / 850;
                    p.left = retreat < from;
                    p.rpg.walking = true;
                    p.dy = -((age / 100) % 4).min(4 - (age / 100) % 4) * 3;
                    p.fx = Fx::Drop;
                    p.phase = (age / 125) as u8;
                    return;
                }
                a.x = retreat + (goal - retreat) * (age - 850) / 2150;
            } else {
                a.x = from + (goal - from) * age / 3000;
            }
            p.left = goal < from;
            p.rpg.walking = true;
            return;
        }
        a.x = goal;
        p.rpg.walking = false;
        p.left = side > 0;
        if p.talk || p.act.id != 0 {
            return;
        }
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
    pub(super) fn visitor(&mut self, f: &crate::game::Fighter) {
        self.look = f.look;
        self.class = f.class;
        self.gear = f.gear;
        self.costume = true;
    }
    pub(super) fn preview(&mut self, skin: usize) {
        self.class = (skin % 4) as u8;
        self.look = (skin / 4) as u8;
        self.costume = true;
        self.gear = [None; 15];
        for slot in [1, 5, 8] {
            self.gear[slot] = Some((0, 1, 0));
        }
        if self.class == 1 {
            self.gear[6] = self.gear[5];
        }
    }
    pub(super) fn depart(&mut self, act: stage::Act) {
        self.active = false;
        self.walking = true;
        self.talking = false;
        self.action = (act.id, act.role, act.tick);
    }
    pub(super) fn in_formation(&self) -> bool {
        self.active
    }
    pub(super) fn dress(&self, bits: &mut [u32], left: bool, base: i32) -> bool {
        if !self.costume && !self.active {
            return false;
        }
        if self.active && self.health == 0 {
            return true;
        }
        let mut pixels = [0; equipment::WIDTH * equipment::HEIGHT];
        equipment::compose(&mut pixels, self.class, self.look, &self.gear, self.tick);
        // Anchor the grounded foot, including boots and alternating strides.
        let raised = |i: usize| {
            self.walking && (35..60).contains(&i) && ((self.tick / 2 % 2 == 0) == (i < 48))
        };
        let foot = (45..55)
            .rev()
            .find(|&y| (35..60).any(|i| !raised(i) && pixels[y * equipment::WIDTH + i] != 0))
            .unwrap_or(53) as i32;
        for (y, row) in pixels.chunks_exact(equipment::WIDTH).enumerate() {
            let (id, role, t) = self.action;
            let tiny = id == 16 && role == 0;
            let sitting = !self.active && !self.walking && matches!(self.pose, 4 | 10 | 11 | 13);
            let top = base
                + if tiny {
                    63 - foot * 5 / 8 + y as i32 * 5 / 8
                } else if sitting {
                    63 - foot * 4 / 5 + y as i32 * 4 / 5
                } else {
                    63 - foot + y as i32
                };
            if !(0..H).contains(&top) {
                continue;
            }
            let start = (top * W + W / 2) as usize - equipment::WIDTH / 2;
            for (i, &pixel) in row.iter().enumerate() {
                if pixel != 0 {
                    let idx = y * row.len() + i;
                    if (id == 94 && (idx * 71 + y * 5) % 10 < t as usize)
                        || (id == 95 && role == 0 && (idx * 71 + y * 5) % 12 > t as usize)
                    {
                        continue;
                    }
                    let x = if tiny { 18 + i * 5 / 8 } else { i };
                    let lift = if top >= 2 && y >= 46 && raised(i) {
                        2
                    } else {
                        0
                    };
                    let color = if self.talking
                        && self.tick % 3 != 0
                        && (48..51).contains(&i)
                        && (25..27).contains(&y)
                    {
                        0xff87263d
                    } else {
                        pixel
                    };
                    bits[start - lift * W as usize + if left { row.len() - 1 - x } else { x }] =
                        color;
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
        use crate::game::MOBS;
        use std::sync::OnceLock;
        static LABELS: [OnceLock<String>; MOBS.len()] = [const { OnceLock::new() }; MOBS.len()];
        let id = self.skill as usize;
        let m = MOBS.get(id)?;
        Some(LABELS[id].get_or_init(|| format!("Sv. {} · {}", m.5, m.0)))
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
            let level = crate::game::MOBS[tile].5;
            let base = match tile {
                63 => 60,
                65 | 41 | 47 | 59 => 88,
                103 | 124 | 191 | 199 => 80,
                _ => match level {
                    1..=3 => 34 + i32::from(level) * 3,
                    4..=10 => 46,
                    11..=30 => 52,
                    31..=50 => 58,
                    51..=70 => 64,
                    71..=90 => 70,
                    _ => 76,
                },
            };
            let size = (base
                + if self.world {
                    34
                } else if self.crit {
                    14
                } else {
                    0
                })
            .min(98);
            let img = monster_art(tile);
            let (limits, foot) = equipment::ground(tile + 16, 64, img);
            let y = 64 - (*foot as i32 * size + 63) / 64;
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
                    if a == 0 || row * 64 / size >= i32::from(limits[(x * 64 / size) as usize]) {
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
        false
    }
    pub(super) fn front(&self, bits: &mut [u32], left: bool, base: i32) {
        let mut c = Canvas {
            bits,
            base,
            dir: if left { -1 } else { 1 },
        };
        let t = self.tick as i32;
        if let Some((id, evo)) = self.pet {
            self.draw_pet(&mut c, id, evo);
            if self.active && self.health > 0 {
                self.enchant(&mut c);
                self.procs(&mut c);
            }
        }
        if self.active {
            c.bar(-16, -1, 32, self.health, self.max, MINT);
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
            } else if self.supporting && self.damage > 0 && (1..=6).contains(&t) {
                let x = 20 + t * 9;
                let y = 34 - t * (7 - t);
                c.star(x - 7, y, 2, MINT);
                c.gem(x, y, 4, 0x72ecff);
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
            monster: 65,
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
                        level: 60,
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
        let mut images = std::collections::HashSet::new();
        for (id, m) in crate::game::MOBS.iter().enumerate() {
            assert!(unique.insert((m.1, m.4)));
            assert!(
                images.insert(monster_art(mob_tile(id as u8))),
                "duplicate tile {id}"
            );
            for t in 0..8 {
                let tile = mob_tile(id as u8);
                assert!(tile < crate::game::MOBS.len());
                assert!(
                    monster_art(tile)
                        .chunks_exact(4)
                        .filter(|p| p[3] != 0)
                        .count()
                        > 180
                );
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
    fn mixed_level_reactions_are_synchronized() {
        let mut b = sample(1000);
        b.position = 500;
        b.approach_at = 1000;
        let mut veteran = b.party.pop().unwrap();
        veteran.level = 63;
        b.spectators.push(veteran);
        b.party[0].level = 57;
        let area = RECT {
            right: 1000,
            ..Default::default()
        };
        let mut arena = Arena {
            current: Some(b),
            ..Default::default()
        };
        let now = Instant::now();
        let mut low = Actor::new("Arda", false, &[], now);
        let mut high = Actor::new("Ece", false, &[], now);
        let mut p = low.pose(now, false, true, 160);
        p.act.id = 0;
        arena.style(1400, &mut low, &mut p, area, true);
        assert!(p.rpg.supporting && p.fx == Fx::Drop && p.rpg.walking);
        let mut q = high.pose(now, false, true, 160);
        q.act.id = 0;
        q.talk = false;
        arena.style(2000, &mut high, &mut q, area, true);
        assert!(!q.rpg.active && q.fx == Fx::Zzz);
        arena.current.as_mut().unwrap().approach_at = 0;
        arena.style(4000, &mut low, &mut p, area, true);
        assert!(p.rpg.supporting && p.rpg.active && (low.x - 500).abs() > 100);
        arena.current.as_mut().unwrap().party[0].level = 58;
        arena.style(4000, &mut low, &mut p, area, true);
        assert!(!p.rpg.supporting);
    }
    #[test]
    fn approach_and_social_share_costume() {
        let mut b = sample(1000);
        b.position = 740;
        b.approach_at = 1000;
        let mut a = Actor::new(&b.party[0].name, false, &[], Instant::now());
        let area = RECT {
            right: 1000,
            ..Default::default()
        };
        let mut p = a.pose(Instant::now(), false, true, 120);
        let arena = Arena {
            current: Some(b),
            ..Default::default()
        };
        arena.style(1000, &mut a, &mut p, area, true);
        assert_eq!(a.x, roam(a.seed, 1000, area).0);
        assert!(p.rpg.walking);
        arena.style(4000, &mut a, &mut p, area, true);
        assert_eq!(a.x, 740 - 68);
        for id in 1..=100 {
            p.act.id = id;
            arena.style(4000, &mut a, &mut p, area, false);
            assert_eq!(p.rpg.action.0, id);
            assert!(p.rpg.costume);
        }
    }
    #[test]
    fn every_costume_touches_the_taskbar() {
        let mut bits = vec![0; (W * H) as usize];
        for class in 0..4 {
            for look in 0..4 {
                for tick in 0..8 {
                    let mut l = Layer {
                        costume: true,
                        class,
                        look,
                        walking: tick != 0,
                        tick,
                        ..Default::default()
                    };
                    for boots in [None, Some((0, 1, 0)), Some((6, 10, 0))] {
                        l.gear[4] = boots;
                        bits.fill(0);
                        l.dress(&mut bits, false, H - SPRITE);
                        let bottom = ((H - 1) * W + W / 2) as usize;
                        assert!(bits[bottom - 13..bottom + 12].iter().any(|c| *c != 0));
                    }
                }
            }
        }
    }
    #[test]
    fn desktop_silhouettes() {
        let mut sheet = Vec::new();
        for id in 0..crate::game::MOBS.len() {
            let img = monster_art(id);
            let (limits, foot) = equipment::ground(16 + id, 64, img);
            assert!((30..=64).contains(foot), "tile {id} foot {foot}");
            for (i, px) in img.chunks_exact(4).enumerate() {
                sheet.extend_from_slice(if i / 64 < limits[i % 64] as usize {
                    px
                } else {
                    &[0; 4]
                });
            }
        }
        if std::env::var_os("TOSBA_BATTLE_DEMO").is_some() {
            std::fs::write("target/feet.bgra", sheet).unwrap();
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
                    p.dy = 0;
                } else {
                    arena.style(1375, &mut a, &mut p, area, true);
                    assert_eq!(p.rpg.tick, 3);
                    assert_eq!(p.left, a.x > 300);
                    assert_eq!(p.dy, 0);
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
