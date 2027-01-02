//! Authoritative one-second simulation. Only the wire snapshot needs to be shared.
use super::{Reply, Result, Room, crew_ms, economy, json};
use crate::game::{Battle, Fighter, Hero};
use std::collections::HashMap;
include!("mob_hp.rs");

#[derive(Default)]
pub(super) struct Engine {
    arenas: HashMap<(i64, i64), Arena>,
}

#[derive(Default)]
struct State {
    class: u8,
    session: u64,
    taunt: u8,
    dot: u8,
    evade: bool,
    revived: bool,
    down: u8,
}

struct Seat<'a> {
    id: u8,
    session: u64,
    name: &'a str,
    partner: Option<u8>,
    bond: u8,
    hero: &'a Hero,
}

#[derive(Default)]
struct Arena {
    hitters: Vec<(String, u8)>,
    bonus: bool,
    next_spawn: u64,
    approach_at: u64,
    position: u16,
    idle: Option<Battle>,

    area: u8,
    monster: u8,
    prey_level: u8,
    last_target: Option<u8>,
    alternate: u128,
    hp: u32,
    max_hp: u32,
    wave: u8,
    boss_cycle: u8,
    world_boss: bool,
    turn: u32,
    pause: bool,
    guard: u8,
    stun: u8,
    states: HashMap<u8, State>,
}

// Weighted seconds from the existing voice friendship counters. Never expose
// the raw score or a partner outside this particular combat party.
fn bond_tier(score: u64) -> u8 {
    [180, 900, 3600, 18_000, 72_000].partition_point(|&threshold| threshold <= score) as u8
}

// Snapshot effect bits 0..7 follow UNIQUE. Higher bits are shared feedback.
const COMBO: u16 = 1 << 8;
const PET: u16 = 1 << 9;
const PROTECTED: u16 = 1 << 10;
const AURA: u16 = 1 << 11;
const LINK_HEAL: u16 = 1 << 12;

fn teamwork(party: &mut [Fighter], turn: u32) {
    for i in 0..party.len() {
        let Some(j) = party[i].partner.map(usize::from) else {
            continue;
        };
        if i == j || j >= party.len() || party[i].hp == 0 || party[j].hp == 0 {
            continue;
        }
        let bond = party[i].bond;
        // Several friends may share the same partner. Flags do not stack.
        let mut flags = 0;
        if bond >= 2 {
            flags |= PROTECTED;
        }
        if bond >= 3 && turn % 3 == 1 {
            flags |= COMBO;
        }
        if bond >= 5 {
            flags |= AURA;
        }
        party[i].effects |= flags;
        party[j].effects |= flags;
        if bond >= 4 && turn % 5 == 1 {
            // Each beneficiary receives at most one linked heal per round.
            for k in [i, j] {
                if party[k].effects & LINK_HEAL == 0 {
                    let amount = party[k].max_hp.div_ceil(12);
                    restore(&mut party[k], amount);
                    party[k].effects |= LINK_HEAL;
                }
            }
        }
    }
}

fn restore(f: &mut Fighter, amount: u32) {
    let gain = amount.min(f.max_hp.saturating_sub(f.hp));
    f.hp += gain;
    f.heal += gain;
}

fn advance(h: &mut Hero, boss: bool, friend: bool) {
    h.kills = h.kills.saturating_add(1);
    h.bosses = h.bosses.saturating_add(u32::from(boss));
    h.pet_xp = h.pet_xp.saturating_add(if boss { 5 } else { 1 });
    let xp = (8 + h.level.min(100)) * if boss { 3 } else { 1 };
    h.xp =
        h.xp.saturating_add(xp + if friend { xp.div_ceil(10) } else { 0 });
    let before = h.level;
    while h.level < 100 && h.xp >= h.next_xp() {
        h.xp -= h.next_xp();
        h.level += 1;
    }
    if h.level > before
        && (!h.can_hunt_in(h.area) || h.area as u32 == before.saturating_sub(1) / 10)
    {
        h.area = ((h.level - 1) / 10).min(9) as u8;
    }
    if h.level >= 100 {
        h.xp = 0;
    }
    if h.level != before || boss {
        h.hp = h.max_hp();
    } else if h.hp > 0 {
        h.hp = (h.hp + h.max_hp() / 4).min(h.max_hp());
    }
}

fn priest(party: &mut [Fighter], skill: u8, power: u32) {
    if matches!(skill, 3 | 5) {
        for ally in party.iter_mut().filter(|f| f.hp == 0) {
            let gain = ally.max_hp / 2;
            restore(ally, gain);
            if skill == 3 {
                break;
            }
        }
    }
    if skill == 0 {
        if let Some(ally) = party
            .iter_mut()
            .filter(|f| f.hp > 0)
            .min_by_key(|f| f.hp * 100 / f.max_hp)
        {
            restore(ally, power);
        }
    } else if matches!(skill, 1 | 4 | 5) {
        for ally in party.iter_mut().filter(|f| f.hp > 0) {
            restore(ally, power / 2);
        }
    }
}

pub(super) fn hunting(l: &super::Link) -> bool {
    l.desktop.unwrap_or(l.user.voice) && l.hero.as_ref().is_some_and(|h| h.enabled && h.level > 0)
}
pub(super) fn visible(l: &super::Link) -> bool {
    l.hero.is_some() && (l.user.voice || l.desktop.is_some())
}
pub(super) fn visitor(l: &super::Link) -> Option<Box<Fighter>> {
    let h = l.hero.as_ref().filter(|h| h.level > 0)?;
    Some(Box::new(fighter(&Seat {
        id: l.user.id,
        session: l.user.session,
        name: &l.user.name,
        partner: None,
        bond: 0,
        hero: h,
    })))
}
fn fighter(seat: &Seat<'_>) -> Fighter {
    let h = seat.hero;
    let max_hp = h.max_hp();
    let mut f = Fighter {
        name: seat.name.into(),
        class: h.class,
        look: h.look,
        level: h.level,
        hp: h.hp.min(max_hp),
        max_hp,
        pet: h.pet,
        evolution: h.evolution(),
        skill: 255,
        friend: seat.bond > 0,
        partner: seat.partner,
        bond: seat.bond,
        ..Default::default()
    };
    for item in h.items.iter().filter(|x| x.equipped) {
        if let Some(slot) = f.gear.get_mut(item.slot as usize) {
            *slot = Some((item.rarity, item.plus, item.kind));
        }
    }

    f
}
impl Arena {
    // Freeze the target through approach and combat. Rotate by server seat, even across regions.
    fn participants(
        &mut self,
        now: u64,
        ids: &mut Vec<u8>,
        stats: impl Fn(u8) -> (u32, u32),
    ) -> u8 {
        if self.hp > 0
            && !ids
                .iter()
                .any(|&id| stats(id).0.abs_diff(self.prey_level as u32) <= 2)
        {
            // Nobody can lead the hunt anymore. No kill, XP or loot.
            self.hp = 0;
            self.idle = None;
        }
        if self.hp == 0 && self.next_spawn != 0 && now >= self.next_spawn && !ids.is_empty() {
            let id = ids
                .iter()
                .copied()
                .find(|&i| self.last_target.is_none_or(|last| i > last))
                .unwrap_or(ids[0]);
            self.last_target = Some(id);
            self.prey_level = stats(id).1.clamp(1, 100) as u8;
        } else if self.hp == 0 {
            return self.area;
        }
        ids.retain(|&id| stats(id).0 <= u32::from(self.prey_level) + 2);
        ids.sort_by_key(|&id| stats(id).0 + 2 < u32::from(self.prey_level));
        (self.prey_level - 1) / 10
    }
    fn schedule(&mut self, now: u64, area: u8, seats: &[Seat<'_>]) -> bool {
        let delay = || 180_000 + rand::random::<u64>() % 60_001;
        if seats.is_empty() {
            self.next_spawn = 0;
            self.hp = 0;
            return false;
        }
        if self.next_spawn == 0 {
            self.next_spawn = now + delay();
        }
        if self.area != area {
            self.hp = 0;
        }
        if self.hp == 0 && now >= self.next_spawn {
            self.spawn(area, seats);
            self.position = 140 + rand::random::<u16>() % 17 * 45;
            self.approach_at = now;
            self.next_spawn = now + delay();
            self.idle = None;
        }
        self.hp > 0 && now.saturating_sub(self.approach_at) >= 3000
    }

    fn spawn(&mut self, area: u8, seats: &[Seat<'_>]) {
        let level = if self.prey_level == 0 {
            seats
                .first()
                .map_or(1, |s| s.hero.level.clamp(1, 100) as u8)
        } else {
            self.prey_level
        };
        self.prey_level = level;
        self.area = area;
        self.turn = 0;
        self.wave = self.wave % 6 + 1;
        let boss = self.wave == 6;
        if boss {
            self.boss_cycle = (self.boss_cycle + 1) % 3;
        }
        self.world_boss = boss && self.boss_cycle == 0;
        use crate::game::MOBS;
        // One bit per level. Interleaved level groups keep their own species rotation.
        let bit = 1u128 << (level - 1);
        let mut pool = MOBS.iter().enumerate().filter(|(_, m)| m.5 == level);
        let first = pool.next().expect("first species");
        let second = pool.next().expect("second species");
        self.monster = if self.alternate & bit == 0 {
            first.0
        } else {
            second.0
        } as u8;
        self.alternate ^= bit;
        let variant = usize::from(self.monster as usize == second.0);
        let hp = MOB_HP[level as usize - 1][variant];
        self.max_hp = if self.world_boss {
            hp * 9 / 4
        } else if boss {
            hp * 3 / 2
        } else {
            hp
        };
        self.hitters.clear();
        self.bonus = false;
        self.hp = self.max_hp;
        self.guard = 0;
        self.stun = 0;
        for state in self.states.values_mut() {
            state.evade = false;
            state.taunt = 0;
            state.revived = false;
            state.dot = 0;
        }
    }

    fn round(&mut self, seats: &[Seat<'_>], area: u8) -> Battle {
        if self.hp == 0 || self.area != area {
            self.spawn(area, seats);
        }
        self.turn += 1;
        self.states
            .retain(|id, _| seats.iter().any(|s| s.id == *id));
        let mut party: Vec<_> = seats
            .iter()
            .map(|seat| {
                let state = self.states.entry(seat.id).or_default();
                if state.session != seat.session || state.class != seat.hero.class {
                    *state = State {
                        session: seat.session,
                        class: seat.hero.class,
                        ..Default::default()
                    };
                }
                let mut f = fighter(seat);
                if f.hp == 0 {
                    state.down += 1;
                    if state.down >= 4 {
                        let hp = f.max_hp;
                        restore(&mut f, hp);
                    }
                } else {
                    state.down = 0;
                }
                f
            })
            .collect();

        teamwork(&mut party, self.turn);
        let mut taunt = None;
        for (i, seat) in seats.iter().enumerate() {
            if self.hp == 0 {
                break;
            }
            if party[i].hp == 0 {
                continue;
            }
            let state = self.states.get_mut(&seat.id).unwrap();
            let h = seat.hero;
            if h.level + 2 < u32::from(self.prey_level) {
                let f = &mut party[i];
                f.skill = 255;
                f.damage = (h.attack() / 2)
                    .clamp(1, (self.max_hp / 30).max(1))
                    .min(self.hp);
                self.hp -= f.damage;
                let key = (seat.name.to_lowercase(), h.class);
                if !self.hitters.contains(&key) {
                    self.hitters.push(key);
                }
                self.bonus |= h.unique(5);
                continue;
            }
            let skill = if self.turn % 3 == 1 {
                h.skill.min(h.highest_skill())
            } else {
                255
            };
            let power = h.attack();
            let mut percent = if skill == 255 {
                100
            } else {
                145 + u32::from(skill) * 23
            };
            if party[i].friend {
                percent += 8;
            }
            if party[i].effects & COMBO != 0 {
                percent += 25;
            }
            if self.turn % 4 == 1 {
                let evo = u32::from(party[i].evolution);
                party[i].effects |= PET;
                match h.pet {
                    0 => state.dot = state.dot.max(2 + evo as u8),
                    1 => percent += 25 + 10 * evo,
                    2 => restore(&mut party[i], power / 3 + 2 * evo),
                    3 => percent += (if self.wave == 6 { 45 } else { 20 }) + 10 * evo,
                    4 => state.evade |= self.turn % 8 == 1,
                    5 => self.guard = self.guard.max(2 + evo as u8),
                    6 => priest(&mut party, 0, power / 2 + 2 * evo),
                    _ => priest(&mut party, 1, power / 3 + 2 * evo),
                }
            }
            let roll = rand::random::<u32>();
            let mut crit = roll % 100 < if h.class == 1 { 19 } else { 8 };
            match (h.class, skill) {
                (0, 1 | 5) => {
                    state.taunt = 3;
                    if skill == 5 {
                        self.guard = 3;
                    }
                }
                (0, 2) | (3, 2) => self.guard = 3,
                (0, 3) => restore(&mut party[i], power),
                (0, 4) | (2, 4) => self.stun = 3,
                (1, 1) => percent += 45,
                (1, 2) | (2, 1) | (2, 5) => state.dot = 3,
                (1, 3) => state.evade = true,
                (1, 4) => crit = true,
                (1, 5) if self.hp * 100 < self.max_hp * 35 => percent *= 2,
                (2, 2) => self.stun = self.stun.max(2),
                (2, 3) => percent += 60,
                (3, 0..=5) => priest(&mut party, skill, power),
                _ => {}
            }
            if h.unique(1) && self.turn % 3 == 0 {
                // One shared enemy: lightning chains through allies back to it.
                let links = party.iter().filter(|f| f.hp > 0).count().saturating_sub(1);
                percent += 70 + 5 * links.min(9) as u32;
                party[i].effects |= 1 << 1;
            }
            if h.unique(3) && skill != 255 {
                state.dot = 3;
                party[i].effects |= 1 << 3;
            }
            if h.unique(4) && (roll / 100) % 4 == 0 {
                percent *= 2;
                party[i].effects |= 1 << 4;
            }
            if h.unique(6) && (roll / 400) % 5 == 0 {
                self.stun = self.stun.max(2);
                party[i].effects |= 1 << 6;
            }
            if h.unique(7) && self.turn % 5 == 1 {
                self.guard = self.guard.max(2);
                party[i].effects |= 1 << 7;
            }
            if state.taunt > 0 {
                taunt = Some(i);
                state.taunt -= 1;
            }
            if state.dot > 0 {
                percent += 25;
                state.dot -= 1;
            }
            let f = &mut party[i];
            f.skill = skill;
            f.crit = crit;
            f.damage = power * percent / 100 * if crit { 2 } else { 1 };
            if f.damage > 0 {
                let key = (seat.name.to_lowercase(), h.class);
                if !self.hitters.contains(&key) {
                    self.hitters.push(key);
                }
                self.bonus |= h.unique(5);
            }
            if h.unique(0) {
                let gain = f.damage / 8;
                restore(f, gain);
                f.effects |= 1;
            }
            self.hp = self.hp.saturating_sub(f.damage);
        }

        let boss = self.wave == 6;
        let pulse = boss && self.turn % (if self.world_boss { 4 } else { 6 }) == 0;
        if self.hp > 0 && self.turn % 2 == 0 && (self.stun == 0 || pulse) {
            let target = taunt.or_else(|| {
                party
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.hp > 0 && f.level + 2 >= u32::from(self.prey_level))
                    .min_by_key(|(_, f)| rand::random::<u32>() / if f.class == 0 { 2 } else { 1 })
                    .map(|(i, _)| i)
            });
            for (i, f) in party.iter_mut().enumerate() {
                if f.hp == 0 || (Some(i) != target && !pulse) {
                    continue;
                }
                let h = seats[i].hero;
                let state = self.states.get_mut(&seats[i].id).unwrap();
                if std::mem::take(&mut state.evade) {
                    continue;
                }
                let raw = (10
                    + 19 * u32::from(crate::game::MOBS[self.monster as usize].5 - 1) / 10)
                    * if boss { 3 } else { 2 }
                    / 2;
                let raw = if h.level + 2 < u32::from(self.prey_level) {
                    raw.min(h.max_hp() / 5)
                } else {
                    raw
                };
                let mut hit = raw.saturating_sub(h.defense() / 2).max(raw / 5);
                if f.effects & AURA != 0 {
                    hit = (hit * 75).div_ceil(100);
                } else if f.effects & PROTECTED != 0 {
                    hit = (hit * 88).div_ceil(100);
                }
                f.hp = f.hp.saturating_sub(if self.guard > 0 || taunt == Some(i) {
                    hit.div_ceil(2)
                } else {
                    hit
                });
                if f.hp == 0 && !state.revived && h.unique(2) {
                    state.revived = true;
                    f.effects |= 1 << 2;
                    let gain = f.max_hp / 2;
                    restore(f, gain);
                }
            }
        }
        self.guard = self.guard.saturating_sub(1);
        self.stun = self.stun.saturating_sub(1);
        self.pause = self.hp == 0;
        if self.pause {
            for (f, seat) in party.iter_mut().zip(seats) {
                if seat.hero.unique(5) {
                    f.effects |= 1 << 5;
                }
            }
        }
        Battle {
            at: crew_ms() + 150,
            area,
            monster: self.monster,
            boss,
            world_boss: self.world_boss,
            entrance: self.turn == 1,
            hp: self.hp,
            max_hp: self.max_hp,
            party,
            ..Default::default()
        }
    }
}

pub(super) fn tick(room: &mut Room) -> Result<()> {
    tick_at(room, crew_ms())
}
pub(super) fn tick_at(room: &mut Room, now: u64) -> Result<()> {
    let mut groups = HashMap::new();
    for (&id, l) in &room.members {
        if visible(l) {
            groups
                .entry(if l.user.voice {
                    (l.media_space(), l.lobby())
                } else {
                    (0, l.user.session as i64)
                })
                .or_insert_with(Vec::new)
                .push(id);
        }
    }
    room.engine.arenas.retain(|key, _| groups.contains_key(key));
    for (key, mut seats) in groups {
        seats.sort_unstable();
        let arena = room.engine.arenas.entry(key).or_default();
        if std::mem::take(&mut arena.pause) {
            continue;
        }
        let audience = seats.clone();
        seats.retain(|id| hunting(&room.members[id]));
        let area = arena.participants(now, &mut seats, |id| {
            let h = room.members[&id].hero.as_ref().unwrap();
            (h.level, h.hunt_level())
        });
        let spectators = audience
            .iter()
            .filter(|id| !seats.contains(id))
            .map(|id| {
                let l = &room.members[id];
                fighter(&Seat {
                    id: *id,
                    session: l.user.session,
                    name: &l.user.name,
                    hero: l.hero.as_ref().unwrap(),
                    partner: None,
                    bond: 0,
                })
            })
            .collect::<Vec<_>>();
        let roster: Vec<_> = seats
            .iter()
            .map(|&id| {
                let link = &room.members[&id];
                let partner = link
                    .player
                    .partner
                    .get()
                    .and_then(|other| seats.iter().position(|&id| id == other))
                    .map(|index| index as u8);
                Seat {
                    id,
                    session: link.user.session,
                    name: &link.user.name,
                    hero: link.hero.as_ref().unwrap(),
                    partner,
                    bond: partner.map_or(0, |_| bond_tier(link.player.score.get())),
                }
            })
            .collect();

        if !arena.schedule(now, area, &roster) {
            let party = roster.iter().map(fighter).collect::<Vec<_>>();
            if arena.hp == 0
                && arena.idle.as_ref().is_some_and(|b| {
                    b.area == area
                        && b.party == party
                        && b.spectators == spectators
                        && now + 150 < b.at + 10000
                })
            {
                continue;
            }
            let mut b = Battle {
                at: now + 150,
                area,
                party,
                spectators,
                solo: key.0 == 0,
                ..Default::default()
            };
            if arena.hp > 0 {
                b.max_hp = arena.max_hp;
                b.hp = arena.hp;
                b.position = arena.position;
                b.approach_at = arena.approach_at + 150;
                b.monster = arena.monster;
                b.boss = arena.wave == 6;
                b.world_boss = arena.world_boss;
            } else {
                arena.idle = Some(b.clone());
            }
            let packet = json(&Reply::Battle(b));
            for id in audience {
                let _ = room.members[&id].control.try_send(packet.clone());
            }
            continue;
        }
        let mut b = arena.round(&roster, area);
        b.at = now + 150;
        b.solo = key.0 == 0;
        b.spectators = spectators;
        b.position = arena.position;
        b.entrance = false;
        let victory = if b.hp == 0 {
            Some(room.db.unchecked_transaction()?)
        } else {
            None
        };
        for (&id, f) in seats.iter().zip(&b.party) {
            room.members[&id].game_dirty.set(true);
            let h = room.members.get_mut(&id).unwrap().hero.as_mut().unwrap();
            if f.hp == 0 && h.hp > 0 {
                h.deaths = h.deaths.saturating_add(1);
            }
            h.hp = f.hp;
            if let Some(tx) = &victory {
                if arena.hitters.contains(&(f.name.to_lowercase(), h.class)) {
                    advance(h, b.boss, f.friend);
                }
                economy::save(tx, &f.name, h)?;
            }
        }
        if let Some(tx) = victory {
            economy::reward(&tx, &arena.hitters, arena.bonus, &b)?;
            tx.commit()?;
            let hitters = std::mem::take(&mut arena.hitters);
            if key.0 != 0 {
                economy::guild_xp(room, key.0, b.boss, hitters.len() as u32)?;
            }
            for &id in &seats {
                room.members[&id].game_dirty.set(false);
            }
            for (&id, l) in &room.members {
                if l.hero
                    .as_ref()
                    .is_some_and(|h| hitters.contains(&(l.user.name.to_lowercase(), h.class)))
                {
                    economy::push(room, id, "Ganimet kutusunu tıklayıp istediğini al.");
                }
            }
        }
        let packet = json(&Reply::Battle(b));
        for id in audience {
            let _ = room.members[&id].control.try_send(packet.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(id: u8, h: &Hero) -> Seat<'_> {
        Seat {
            id,
            hero: h,
            name: "Tosba",
            session: 1,
            partner: None,
            bond: 0,
        }
    }

    #[test]
    fn late_joiner_cannot_hit_a_defeated_monster() {
        let h = Hero::new(0);
        let mut a = Arena::default();
        let mut late = seat(2, &h);
        late.name = "Late";
        let party = [seat(1, &h), late];
        a.spawn(0, &party);
        a.hp = 1;
        let b = a.round(&party, 0);
        assert_eq!(b.party[1].damage, 0);
        assert_eq!(a.hitters, vec![("tosba".into(), 0)]);
        a.spawn(0, &party);
        assert!(a.hitters.is_empty());
    }
    #[test]
    fn hunt_waits_and_approaches_before_damage() {
        let h = Hero::new(0);
        let roster = [seat(0, &h)];
        let mut a = Arena::default();
        assert!(!a.schedule(1000, 0, &roster));
        for _ in 0..30 {
            let t = a.next_spawn;
            assert!(!a.schedule(t - 1, 0, &roster));
            assert_eq!(a.hp, 0);
            assert!(!a.schedule(t, 0, &roster));
            assert!(a.hp > 0);
            assert!((135..=865).contains(&a.position));
            assert!((180000..=240000).contains(&(a.next_spawn - t)));
            assert!(!a.schedule(t + 2999, 0, &roster));
            assert!(a.schedule(t + 3000, 0, &roster));
            a.hp = 0;
        }
    }
    #[test]
    fn bestiary_rotates_every_species_in_its_own_region() {
        use crate::game::MOBS;
        let mut h = Hero::new(0);
        let mut a = Arena::default();
        let mut seen = std::collections::HashSet::new();
        for level in 1..=100 {
            h.level = level;
            let zone = ((level - 1) / 10) as u8;
            for n in 0..18 {
                a.prey_level = level as u8;
                a.spawn(zone, &[seat(1, &h)]);
                let mob = MOBS[a.monster as usize];
                assert_eq!(mob.2, zone);

                assert_eq!(mob.5 as u32, level);
                if n == 0 {
                    match level {
                        1 => assert_eq!(mob.0, "Toprak Solucanı"),
                        4 => assert_eq!(mob.0, "Boz Kurt"),
                        60 => assert_eq!(mob.0, "Alev Ejderi"),
                        _ => {}
                    }
                }
                seen.insert(a.monster);
            }
        }
        assert_eq!(seen.len(), MOBS.len());
        let low = Hero::new(0);
        a.prey_level = 1;
        a.spawn(0, &[seat(1, &h), seat(2, &low)]);
        assert_eq!(MOBS[a.monster as usize].5, 1);
        h.level = 59;
        h.area = 5;
        h.xp = h.next_xp() - 1;
        advance(&mut h, false, false);
        assert_eq!((h.level, h.area), (60, 5));
        advance(&mut h, true, false);
        h.xp = h.next_xp() - 1;
        advance(&mut h, false, false);
        assert_eq!(h.area, 6);
    }
    fn reference(level: u32, class: u8) -> Hero {
        use crate::game::Item;
        let mut h = Hero::new(class);
        h.level = level;
        h.pet_xp = if level >= 45 {
            500
        } else if level >= 14 {
            100
        } else {
            0
        };
        // Start with weapon + chest. Fill armour first, then accessories.
        let order = [5, 1, 4, 0, 2, 3, 6, 7, 9, 10, 12, 11, 8, 13, 14];
        let pieces = match level {
            1..=10 => 2 + level / 2,
            11..=30 => 7 + (level - 10) / 5,
            31..=62 => 11 + (level - 30) / 8,
            _ => 15,
        };
        let (rarity, plus) = match level {
            1..=2 => (0, 0),
            3..=4 => (0, 1),
            5..=7 => (1, 1),
            8..=11 => (1, 2),
            12..=16 => (2, 2),
            17..=23 => (2, 3),
            24..=31 => (2, 4),
            32..=39 => (3, 4),
            40..=49 => (3, 5),
            50..=59 => (4, 5),
            60..=69 => (4, 6),
            70..=79 => (4, 7),
            80..=89 => (5, 7),
            90..=99 => (5, 8),
            _ => (5, 9),
        };
        for &slot in &order[..pieces as usize] {
            h.items.push(Item {
                id: slot as u64 + 1,
                slot,
                rarity,
                plus,
                equipped: true,
                ..Default::default()
            });
        }
        assert_eq!(h.prepare_bag(), 0, "level {level}");
        h.hp = h.max_hp();
        h
    }
    fn seconds(base: &Hero, variant: usize, health: u32) -> u32 {
        let mut h = base.clone();
        let mut a = Arena::default();
        a.alternate = (variant as u128) << (h.level - 1);
        a.spawn(0, &[seat(1, &h)]);
        a.max_hp = health;
        a.hp = health;
        for n in 0..200 {
            let b = a.round(&[seat(1, &h)], 0);
            if b.hp == 0 {
                return n;
            }
            h.hp = b.party[0].hp;
        }
        panic!("fight did not resolve")
    }
    #[test]
    fn fixed_hp_independent_of_party_and_gear() {
        for level in 1..=100 {
            let h = reference(level, 0);
            let mut stronger = h.clone();
            for it in &mut stronger.items {
                it.plus = 10;
                it.rarity = 6;
            }
            let mut solo = Arena::default();
            let mut team = Arena::default();
            for kind in 0..2 {
                solo.spawn(0, &[seat(1, &h)]);
                team.spawn(0, &[seat(1, &stronger), seat(2, &h)]);
                assert_eq!(solo.max_hp, team.max_hp);
                assert_eq!(solo.max_hp, MOB_HP[level as usize - 1][kind]);
            }
        }
    }
    #[test]
    #[ignore = "Offline balance worksheet. No player data is used."]
    fn spawn_health_worksheet() {
        use std::io::Write;
        let mut file = std::fs::File::create("balance.csv").unwrap();
        for level in 1..=100 {
            let h = reference(level, 0);
            let hp = MOB_HP[level as usize - 1];
            write!(
                file,
                "{level},{},{},{},{},{},{},{},{},{}",
                h.items.len(),
                h.items[0].rarity,
                h.items[0].plus,
                h.items[0].power(),
                h.attack(),
                h.defense(),
                h.evolution(),
                hp[0],
                hp[1]
            )
            .unwrap();
            for class in 0..4 {
                let base = reference(level, class);
                let mut total = 0;
                for (v, life) in hp.into_iter().enumerate() {
                    for _ in 0..64 {
                        total += seconds(&base, v, life);
                    }
                }
                write!(file, ",{:.2}", total as f64 / 128.).unwrap();
            }
            writeln!(file).unwrap();
        }
        for level in [30, 100] {
            let mut h = reference(level, 1);
            for it in &mut h.items {
                if level == 100 {
                    it.rarity = 6;
                    it.plus = 10;
                    it.kind = it.slot % 8;
                } else {
                    it.rarity = 4;
                    it.plus = 4;
                }
            }
            h.hp = h.max_hp();
            assert_eq!(h.prepare_bag(), 0);
            let total: u32 = (0..128)
                .map(|_| seconds(&h, 0, MOB_HP[level as usize - 1][0]))
                .sum();
            println!(
                "enhanced rogue level={level} seconds={:.2}",
                total as f64 / 128.
            );
        }
    }
    #[test]
    fn every_class_can_clear_six_waves_and_reach_the_first_boss() {
        for class in 0..4 {
            let mut h = Hero::new(class);
            let mut a = Arena::default();
            for wave in 1..=6 {
                for turn in 1..=260 {
                    let b = a.round(&[seat(1, &h)], 0);
                    let f = &b.party[0];
                    assert_eq!(b.boss, wave == 6);
                    assert!(f.hp <= f.max_hp);
                    h.hp = f.hp;
                    if b.hp == 0 {
                        advance(&mut h, b.boss, false);
                        break;
                    }
                    assert!(turn < 260);
                }
            }
            assert_eq!((h.kills, h.bosses, h.level, h.pet_xp), (6, 1, 2, 10));
        }
    }

    #[test]
    fn skills_are_limited_by_level_and_recharge_on_the_server() {
        for class in 0..4 {
            for (idx, lvl) in crate::game::LEVELS.iter().enumerate() {
                let mut h = Hero::new(class);
                h.level = *lvl;
                h.skill = 5;
                let mut arena = Arena::default();
                // A lucky critical strike must not reset the cooldown by
                // spawning a fresh encounter halfway through this test.
                arena.spawn(9, &[seat(0, &h)]);
                arena.max_hp = 100_000;
                arena.hp = arena.max_hp;
                for expected in [idx as u8, 255, 255, idx as u8] {
                    let b = arena.round(&[seat(0, &h)], 9);
                    assert_eq!(b.party[0].skill, expected);
                }
            }
        }
    }

    #[test]
    fn priest_revives_only_at_the_right_skill_and_hp_is_capped() {
        let mut priest = Hero::new(3);
        let mut ally = Hero::new(0);
        ally.hp = 0;
        priest.level = 29;
        let test = |p: &Hero| {
            Arena::default()
                .round(&[seat(0, &ally), seat(1, p)], 0)
                .party[0]
                .hp
        };
        assert_eq!(test(&priest), 0);
        priest.level = 30;
        assert_eq!(test(&priest), ally.max_hp() / 2);
        priest.level = 75;
        assert!(test(&priest) <= ally.max_hp());
        assert!(test(&priest) > ally.max_hp() / 2);
    }

    #[test]
    fn friendship_boost_and_level_cap() {
        let mut h = Hero::new(2);
        advance(&mut h, false, true);
        assert_eq!(h.xp, 10);
        h.level = 99;
        h.xp = h.next_xp() - 1;
        advance(&mut h, true, true);
        assert_eq!((h.level, h.xp, h.hp), (100, 0, h.max_hp()));
    }

    #[test]
    fn linked_healing_is_capped_and_never_revives() {
        assert_eq!(
            [0, 180, 900, 3600, 18_000, 72_000].map(bond_tier),
            [0, 1, 2, 3, 4, 5]
        );
        let pair = |partner| Fighter {
            hp: 60,
            max_hp: 120,
            bond: 5,
            partner: Some(partner),
            ..Default::default()
        };
        let mut party = [pair(1), pair(0), pair(0), pair(0)];
        party[3].hp = 0;
        teamwork(&mut party, 1);
        for f in &party[..3] {
            assert_eq!(f.effects, COMBO | PROTECTED | AURA | LINK_HEAL);
            assert_eq!((f.hp, f.heal), (70, 10));
        }
        assert_eq!((party[3].hp, party[3].effects), (0, 0));
    }

    #[test]
    fn stronger_species_never_lose_base_health_at_region_boundaries() {
        let mut prev = 0;
        let mut hero = Hero::new(0);
        for lvl in 1..=100 {
            hero.level = lvl;
            let mut arena = Arena::default();
            arena.spawn(((lvl - 1) / 10) as u8, &[seat(1, &hero)]);
            assert!(arena.max_hp >= prev);
            prev = arena.max_hp;
        }
    }

    #[test]
    fn level_rotation_support_and_personal_xp() {
        let mut a = Arena {
            next_spawn: 1,
            ..Default::default()
        };
        let levels = [1, 3, 4, 60];
        for (index, level) in levels.iter().enumerate() {
            let mut ids = vec![0, 1, 2, 3];
            a.participants(1, &mut ids, |i| (levels[i as usize], levels[i as usize]));
            assert_eq!(a.prey_level as u32, *level);
            if index == 0 {
                assert_eq!(ids, vec![0, 1]);
            }
        }
        let mut small = Hero::new(0);
        let mut big = Hero::new(1);
        big.level = 60;
        let mut helper = seat(1, &small);
        helper.name = "helper";
        let group = [seat(3, &big), helper];
        a.spawn(5, &group);
        a.hp = 100000;
        let snap = a.round(&group, 5);
        assert!(snap.party[1].damage > 0 && a.hitters.contains(&("helper".into(), 0)));
        let mut only_helper = vec![0];
        a.participants(2, &mut only_helper, |_| (1, 1));
        assert_eq!(a.hp, 0);
        advance(&mut small, false, false);
        advance(&mut big, false, false);
        assert_eq!((small.xp, big.xp), (9, 68));
    }

    #[test]
    fn world_boss_is_every_third_regional_boss_with_fixed_health() {
        let h = Hero::new(0);
        let mut solo = Arena::default();
        let mut duo = Arena::default();
        for wave in 1..=36 {
            solo.spawn(0, &[seat(1, &h)]);
            duo.spawn(0, &[seat(1, &h), seat(2, &h)]);
            assert_eq!(solo.world_boss, wave % 18 == 0);
            if solo.world_boss {
                assert!(duo.world_boss && duo.max_hp == solo.max_hp);
                assert_eq!(crate::game::MOBS[duo.monster as usize].5, 1);
            }
        }
    }

    #[test]
    fn companion_and_unique_effects_are_in_the_snapshot() {
        let mut h = Hero::new(0);
        for kind in [0, 1, 3, 5, 7] {
            h.items.push(crate::game::Item {
                equipped: true,
                slot: kind,
                rarity: 6,
                kind,
                ..Default::default()
            });
        }
        let mut arena = Arena::default();
        let first = arena.round(&[seat(1, &h)], 9);
        let expected = PET | 1 | (1 << 3) | (1 << 7);
        assert_eq!(first.party[0].effects, expected);
        assert_eq!(arena.round(&[seat(1, &h)], 9).party[0].effects, 1);
        arena.hp = 1;
        let last = arena.round(&[seat(1, &h)], 9);
        assert_eq!(last.party[0].effects, 1 | (1 << 1) | (1 << 5));
    }
}
