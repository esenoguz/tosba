use super::*;

// A private gesture carries identities and voice session IDs only. No DM text.
pub(super) struct Whisper {
    from: String,
    to: String,
    from_since: u64,
    to_since: u64,
    start: Instant,
}
#[derive(Clone, Copy)]
pub(super) struct Secret {
    pub pair: (usize, usize),
    pub sender: usize,
    pub elapsed: u64,
}
impl Whisper {
    pub(super) fn involves(&self, name: &str) -> bool {
        self.from == name || self.to == name
    }
    pub(super) fn scene(&self, actors: &[Actor], now: Instant) -> Option<Secret> {
        let elapsed = now.saturating_duration_since(self.start).as_millis() as u64;
        if elapsed >= 3800 {
            return None;
        }
        let find = |name: &str, since: u64| {
            actors
                .iter()
                .position(|a| a.name == name && a.since == since && a.departure.is_none())
        };
        let i = find(&self.from, self.from_since)?;
        let j = find(&self.to, self.to_since)?;
        Some(Secret {
            pair: (i.min(j), i.max(j)),
            sender: i,
            elapsed,
        })
    }
}
impl Crew {
    pub(in crate::ui) fn shared_whisper(
        &mut self,
        members: &[Member],
        from: &str,
        to: &str,
        at: u64,
    ) {
        let now = Instant::now();
        let age = self.time(now).saturating_sub(at);
        if age < 3800
            && !members
                .iter()
                .any(|m| (m.name == from || m.name == to) && m.voice_since > at)
        {
            self.whisper(
                members,
                from,
                to,
                now.checked_sub(Duration::from_millis(age)).unwrap_or(now),
            );
        }
    }
    pub(in crate::ui) fn whisper(
        &mut self,
        members: &[Member],
        from: &str,
        to: &str,
        now: Instant,
    ) {
        if from == to {
            return;
        }
        let find = |name: &str| members.iter().find(|m| m.voice && m.name == name);
        if let (Some(a), Some(b)) = (find(from), find(to)) {
            self.secret = Some(Whisper {
                from: from.into(),
                to: to.into(),
                from_since: a.voice_since,
                to_since: b.voice_since,
                start: now,
            })
        }
    }
}
const HOLD: u64 = 3600;
#[derive(Clone, Copy)]
pub(super) struct Pulse {
    first: u64,
    last: u64,
    level: u8,
}
impl Crew {
    pub(in crate::ui) fn expression(&mut self, name: String, at: u64, level: u8) {
        if !(1..=3).contains(&level) {
            return;
        }
        if self
            .scene
            .as_ref()
            .is_some_and(|s| matches!(s.id,71..=91|96..=99) && at >= s.at)
        {
            self.scene = None;
        }
        self.pulses.retain(|_, v| at.saturating_sub(v.last) < HOLD);
        if let Some(v) = self.pulses.get_mut(&name) {
            if at >= v.last {
                v.last = at;
                v.level = level
            }
        } else if self.pulses.len() < 32 {
            self.pulses.insert(
                name,
                Pulse {
                    first: at,
                    last: at,
                    level,
                },
            );
        }
    }
}

// Keep the first two active turns together through short pauses. Roster order breaks ties.
pub(super) fn partners(
    actors: &[Actor],
    pulses: &std::collections::HashMap<String, Pulse>,
    time: u64,
) -> Option<(usize, usize)> {
    let mut first = None;
    let mut second = None;
    for (i, a) in actors.iter().enumerate() {
        let Some(v) = pulses.get(&a.name) else {
            continue;
        };
        if a.departure.is_some() || v.last < a.since || time.saturating_sub(v.last) >= HOLD {
            continue;
        }
        let key = (v.first, i);
        if first.is_none_or(|k| key < k) {
            second = first;
            first = Some(key)
        } else if second.is_none_or(|k| key < k) {
            second = Some(key)
        }
    }
    let (i, j) = (first?.1, second?.1);
    Some((i.min(j), i.max(j)))
}

impl Actor {
    pub(super) fn converse(
        &mut self,
        p: &mut Paint,
        slot: usize,
        center: i32,
        lane: i32,
        time: u64,
        pair: Option<(usize, usize)>,
        pulse: Option<&Pulse>,
        step: i32,
        secret: Option<Secret>,
    ) {
        let level = pulse
            .filter(|v| v.last >= self.since && time.saturating_sub(v.last) < 460)
            .map_or(0, |v| v.level);
        let mut listening = false;
        let mut walking = false;
        if let Some((lo, hi)) = pair {
            let middle = (lo + hi - 1) / 2;
            let gap = lane.min(if secret.is_some() { 50 } else { 116 });
            let target = if slot == lo || slot == hi {
                listening = true;
                p.left = slot == hi;
                p.width = gap.clamp(72, W);
                center
                    + (middle as i32 - slot as i32) * lane
                    + lane / 2
                    + if p.left { gap / 2 } else { -gap / 2 }
            } else {
                // Shift bystanders to the free lanes on either side.
                let rank = slot - usize::from(slot > lo) - usize::from(slot > hi);
                let dest = rank + if rank >= middle { 2 } else { 0 };
                center + (dest as i32 - slot as i32) * lane
            };
            if listening {
                self.x = target;
            } else {
                self.x = target + (self.x.saturating_sub(center)).clamp(-lane / 2, lane / 2);
            }
            if listening {
                p.frame = 19;
                p.fx = Fx::None;
                p.phase = 0;
                p.dy = if time / 260 % 5 == 0 { -2 } else { 0 };
            }
        }
        if pair.is_some() || self.returning {
            let delta = self.x.saturating_sub(self.origin);
            if self.origin != i32::MIN && delta.unsigned_abs() > step as u32 {
                self.x = self.origin + delta.signum() * step;
                walking = true;
                p.left = delta < 0;
                p.frame = [1, 2, 3, 0][(time / 130 % 4) as usize];
                p.fx = Fx::None;
                p.dy = 0;
            }
            self.returning = pair.is_some() || walking;
        }
        self.origin = self.x;
        if let Some(scene) = secret.filter(|_| listening) {
            if self.bubble.take().is_some() {
                self.previous = None;
            }
            p.talk = false;
            if !walking {
                p.phase = (time / 125 % 8) as u8;
                let t = scene.elapsed;
                if slot == scene.sender {
                    p.frame = if t < 2850 { 17 } else { 6 };
                    p.fx = if t < 2850 { Fx::Whisper } else { Fx::None };
                    p.dy = -i32::from(p.phase % 3 == 0) * 2;
                } else if t < 2350 {
                    p.frame = 19;
                    p.fx = Fx::None;
                    p.dy = -i32::from(p.phase % 4 == 0) * 2;
                } else if t < 3030 {
                    p.frame = 8;
                    p.fx = Fx::Question;
                    p.dy = -((std::f32::consts::PI * (t - 2350) as f32 / 680.).sin() * 12.) as i32;
                } else {
                    // Pretend to be absorbed in a book.
                    p.frame = 13;
                    p.fx = Fx::None;
                    p.dy = 0;
                }
            }
            return;
        }
        if level > 0 || (p.talk && pair.is_some()) {
            p.talk = true;
            p.fx = Fx::Voice;
            p.phase = (time / 125 % 8) as u8;
            p.level = level;
            if !walking {
                p.dy = 0;
                match level {
                    3 => {
                        p.frame = 15 + usize::from(p.phase % 4 >= 2);
                        p.dy = -[0, 6, 3, 1][p.phase as usize % 4];
                    }
                    1 => {
                        p.frame = 17;
                        p.dy = -i32::from(p.phase >= 4);
                    }
                    _ => {
                        p.frame = if p.phase % 4 == 3 { 0 } else { 18 };
                        p.dy = -2 * i32::from(p.phase % 2 == 1);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn conversation_turns() {
    let mut c = Crew::default();
    let now = Instant::now();
    for n in ["A", "B", "C", "D"] {
        let a = Actor::new(n, false, &c.actors, now);
        c.actors.push(a);
    }
    c.expression("D".into(), 1000, 2);
    c.expression("A".into(), 1850, 3);
    c.expression("B".into(), 2000, 1);
    let pair = partners(&c.actors, &c.pulses, 2150);
    assert_eq!(pair, Some((0, 3)));
    for (i, a) in c.actors.iter_mut().enumerate() {
        let mut p = a.pose(now, false, true, 180);
        a.sample(3600, i, 1, 100 + i as i32 * 200, 200, &mut p);
        a.converse(
            &mut p,
            i,
            100 + i as i32 * 200,
            200,
            2150,
            pair,
            c.pulses.get(&a.name),
            60,
            None,
        );
        assert_eq!(a.x, [342, 100, 700, 458][i]);
        match i {
            0 => assert!(!p.left && matches!(p.frame, 15 | 16)),
            1 => assert_eq!(p.frame, 17),
            3 => assert!(p.left && p.frame == 19),
            _ => (),
        }
    }
    assert_eq!(partners(&c.actors, &c.pulses, 4600), Some((0, 1)));
    assert_eq!(partners(&c.actors, &c.pulses, 5600), None);
    c.actors[3].departure = Some(now);
    assert_eq!(partners(&c.actors, &c.pulses, 2150), Some((0, 1)));
}
