//! Deterministic desktop choreography. No per-frame packets or RNG.
//! Everyone samples the same round, partner and pose even after a dropped frame.
use super::*;

const ROUND: u64 = 16_000;
const STEPS: [usize; 4] = [1, 2, 3, 0];
const SOLO: usize = 14;
const DUOS: usize = 16;
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) enum Fx {
    #[default]
    None,
    Voice,
    Whisper,
    Heart,
    Note,
    Star,
    Zzz,
    Glow,
    Apple,
    Question,
    Spark,
    Drop,
    Leaf,
    Ball,
    Fire,
    Snow,
}
fn jump(ms: u64, period: u64, peak: i32) -> i32 {
    let t = (ms % period) as f32 / period as f32;
    (4.0 * t * (1.0 - t) * peak as f32).round() as i32
}
fn solo(id: usize, t: u64) -> (usize, Fx, i32) {
    use Fx::*;
    let beat = t / 380;
    match id % SOLO {
        0 => (4, None, 0),
        1 => (10, Zzz, 0),
        2 => (13, Star, 0),
        3 => (if beat % 4 == 3 { 4 } else { 11 }, Apple, 0),
        4 => (12, Note, jump(t, 680, 3)),
        5 => (if beat % 2 == 0 { 14 } else { 6 }, Note, jump(t, 380, 7)),
        6 => (if beat % 3 == 0 { 0 } else { 5 }, Heart, 0),
        7 => {
            if t % 1200 < 320 {
                (7, None, 0)
            } else {
                (8, Star, jump(t % 1200 - 320, 880, 23))
            }
        }
        8 => (if beat % 2 == 0 { 7 } else { 0 }, Drop, 0),
        9 => (if t % 1700 < 650 { 7 } else { 9 }, Glow, 0),
        10 => (6, Spark, jump(t, 780, 9)),
        11 => (if beat % 3 == 0 { 4 } else { 13 }, Leaf, 0),
        12 => (if beat % 2 == 0 { 5 } else { 0 }, Question, 0),
        _ => (if beat % 2 == 0 { 9 } else { 14 }, Snow, jump(t, 740, 6)),
    }
}
fn duet(id: usize, t: u64, right: bool) -> (usize, Fx, i32) {
    use Fx::*;
    let leader = right == ((t / 1000) % 2 == 1);
    let turn = t % 1000;
    match id % DUOS {
        // Greeting, high five, gift, concert and dance battle.
        0 => {
            if leader {
                (5, Heart, 0)
            } else {
                (0, None, 0)
            }
        }
        1 => match t % 2000 {
            0..=449 => (7, None, 0),
            450..=1199 => (8, Star, jump(t % 2000 - 450, 750, 20)),
            _ => (6, Spark, 0),
        },
        2 => {
            if leader {
                (9, Heart, 0)
            } else {
                (6, Heart, jump(turn, 1000, 6))
            }
        }
        3 => {
            if right {
                (14, Star, jump(t, 450, 9))
            } else {
                (12, Note, jump(t, 450, 2))
            }
        }
        4 => {
            if leader {
                (14, Note, jump(turn, 500, 10))
            } else {
                (5, Star, 0)
            }
        }
        // Spell duel, shared picnic, bedtime story, mirror workout.
        5 => {
            if leader {
                (9, if right { Snow } else { Fire }, 0)
            } else {
                (7, Drop, 0)
            }
        }
        6 => {
            if t < 900 {
                (9, Apple, 0)
            } else {
                (11, Heart, 0)
            }
        }
        7 => {
            if right {
                (10, Zzz, 0)
            } else {
                (13, Star, 0)
            }
        }
        8 => {
            if turn < 500 {
                (7, None, 0)
            } else {
                (6, Drop, 0)
            }
        }
        // Catch, leapfrog, question and answer, shared nap, guitar duet.
        9 => {
            if leader {
                (9, Ball, 0)
            } else {
                (5, None, 0)
            }
        }
        10 => {
            if leader {
                (8, Spark, jump(turn, 1000, 24))
            } else {
                (7, None, 0)
            }
        }
        11 => {
            if leader {
                (5, Question, 0)
            } else {
                (0, Star, 0)
            }
        }
        12 => (10, Zzz, 0),
        13 => (12, Note, jump(t + if right { 300 } else { 0 }, 600, 3)),
        14 => {
            if leader {
                (13, Leaf, 0)
            } else {
                (9, Glow, 0)
            }
        }
        _ => (if turn < 500 { 6 } else { 14 }, Spark, jump(turn, 500, 9)),
    }
}

impl Actor {
    // All participants use the server's voice join timestamp. No local spawn
    // timer, so restoring a hidden sprite doesn't replay a welcome.
    pub(super) fn greet(
        &mut self,
        p: &mut Paint,
        ms: u64,
        slot: usize,
        guest: usize,
        center: i32,
        lane: i32,
        step: i32,
    ) {
        let distance = guest as i32 - slot as i32;
        let gap = lane.min(86);
        let target = center + distance * (lane - gap);
        let from = if self.origin == i32::MIN {
            center
        } else {
            self.origin
        };
        let stride = step.saturating_mul(2).max(1);
        self.x = from + (target - from).clamp(-stride, stride);
        self.origin = self.x;
        self.returning = true;
        p.width = gap.clamp(72, W);
        p.left = if distance == 0 {
            guest > 0
        } else {
            distance < 0
        };
        p.phase = (ms / 95 % 8) as u8;
        let t = ms + slot as u64 * 73;
        if self.x != target {
            p.frame = STEPS[(t / 95 % 4) as usize];
            p.dy -= jump(t, 290, 6);
            p.fx = Fx::Spark;
        } else {
            p.frame = if (t / 260) % 2 == 0 { 5 } else { 8 };
            p.dy -= jump(
                t,
                if distance == 0 { 500 } else { 390 },
                if distance == 0 { 14 } else { 10 },
            );
            p.fx = if distance == 0 {
                Fx::Star
            } else if t % 960 < 480 {
                Fx::Heart
            } else {
                Fx::Spark
            };
        }
        if p.talk {
            p.fx = Fx::Voice;
            p.frame = if p.phase >= 4 { 5 } else { 0 };
        }
    }
    pub(super) fn sample(
        &mut self,
        ms: u64,
        slot: usize,
        count: usize,
        center: i32,
        lane: i32,
        p: &mut Paint,
    ) {
        let round = (ms / ROUND) as usize;
        let t = ms % ROUND;
        let shift = if count > 2 { round % 2 } else { 0 };
        let right = (slot + shift) % 2 == 1;
        let pair = count > 1 && if right { slot > 0 } else { slot + 1 < count };
        let towards = if right { -1 } else { 1 };
        let range = ((lane - 94) / 2).max(0);
        let mut left = self.seed & 1 == 0;
        let mut offset = 0;
        let (frame, fx, up) = if t < 3600 {
            let sign = if left { -1 } else { 1 };
            let walk = if t < 1800 { t } else { 3600 - t };
            offset = sign * range.min(88) * walk as i32 / 1800;
            left ^= t >= 1800;
            (
                STEPS[((ms / 140 + self.skin as u64) % 4) as usize],
                Fx::None,
                0,
            )
        } else if pair && t >= 7600 {
            let phase = t - 7600;
            let pace = phase.min(8400 - phase).min(2200);
            offset = towards * range * pace as i32 / 2200;
            left = right ^ (phase >= 6200);
            if (2200..6200).contains(&phase) {
                duet(round + (slot + shift) / 2 * 5, phase - 2200, right)
            } else {
                (STEPS[(ms / 140 % 4) as usize], Fx::None, 0)
            }
        } else {
            let extra = usize::from(t >= 7600) * 3;
            solo(round + self.seed as usize + extra, t - 3600)
        };
        self.x = center + offset;
        p.width = (lane - 2 * offset.abs()).clamp(72, W);
        p.left = left;
        p.frame = frame;
        p.fx = fx;
        p.phase = if fx == Fx::None {
            0
        } else {
            (ms / 125 % 8) as u8
        };
        if p.talk {
            // Lip movement, a head bob and a pulsing speech meter. Keep walking in step.
            p.fx = Fx::Voice;
            p.phase = (ms / 125 % 8) as u8;
            p.frame = if p.phase >= 5 { 5 } else { 0 };
            p.dy -= i32::from(p.phase % 2 == 1) * 2;
        } else {
            p.dy -= up;
        }
    }
}

// Tiny pixel symbols. Each effect is composited into the same DIB as its actor.
pub(super) fn effects(buf: &mut [u32], p: Paint, base: i32, skin: usize) {
    use Fx::*;
    let mid = W / 2;
    let dir = if p.left { -1 } else { 1 };
    let dot = |buf: &mut [u32], x: i32, y: i32, color: u32| {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            buf[(y * W + x) as usize] = 0xff000000 | color;
        }
    };
    if p.fx == None {
        return;
    }
    if p.fx == Whisper {
        for j in 0..3 {
            let x = mid + dir * (18 + 5 * j);
            let y = base + 24 - ((p.phase as i32 + j) % 4);
            for u in 0..3 {
                for v in 0..3 {
                    dot(
                        buf,
                        x + u,
                        y + v,
                        if (p.phase as i32 / 2) % 3 == j {
                            0xfff6b2
                        } else {
                            0xc59bff
                        },
                    );
                }
            }
        }
        return;
    }
    if p.fx == Voice {
        for j in 0..4 {
            let h = [4, 8, 14, 6, 11, 5, 9, 3][(p.phase as usize + j * 3) % 8];
            let h = match p.level {
                3 => h * 2,
                1 => h / 3 + 1,
                _ => h,
            };
            for x in 0..3 {
                for y in 0..h {
                    dot(
                        buf,
                        mid + dir * (26 + j as i32 * 4 + x),
                        base + 25 + y - h / 2,
                        match p.level {
                            3 => 0xff5542,
                            1 => 0x83dfff,
                            _ => 0x59ffc1,
                        },
                    );
                }
            }
        }
        if p.frame == 0 && p.phase % 2 == 1 {
            let (x, y) = [
                (27, 30),
                (39, 28),
                (38, 30),
                (41, 29),
                (39, 27),
                (40, 29),
                (41, 28),
                (40, 28),
                (39, 29),
                (43, 26),
            ][skin];
            for col in -1..=1 {
                dot(buf, mid + dir * (x - 32) + col, base + y, 0x76294d);
                dot(buf, mid + dir * (x - 32) + col, base + y + 1, 0xff7896);
            }
        }
        return;
    }
    let (shape, color): ([u8; 7], u32) = match p.fx {
        Heart => ([0, 54, 127, 127, 62, 28, 8], 0xff6987),
        Note => ([31, 17, 17, 17, 55, 119, 96], 0x86edff),
        Star => ([8, 28, 127, 62, 62, 54, 34], 0xffd853),
        Zzz => ([0, 62, 4, 8, 16, 62, 0], 0xb3caff),
        Glow => ([28, 54, 99, 73, 99, 54, 28], 0xbf8bff),
        Apple => ([6, 8, 54, 127, 127, 62, 54], 0xff584e),
        Question => ([28, 34, 2, 4, 8, 0, 8], 0xffe696),
        Spark => ([8, 8, 28, 127, 28, 8, 8], 0xffffad),
        Drop => ([8, 8, 28, 28, 62, 62, 28], 0x51caff),
        Leaf => ([3, 15, 29, 59, 55, 30, 48], 0x82ef82),
        Ball => ([28, 62, 119, 127, 127, 62, 28], 0xffac52),
        Fire => ([4, 12, 30, 54, 127, 127, 62], 0xff7744),
        Snow => ([42, 28, 42, 127, 42, 28, 42], 0xa2f7ff),
        _ => return,
    };
    let t = p.phase as i32;
    let travel = matches!(p.fx, Ball | Fire | Snow | Heart | Apple);
    let x = mid + dir * (if travel { 22 + t * 5 } else { 28 + t / 3 }) - 7;
    let y = base
        + if travel {
            26 - jump(t as u64, 8, 14)
        } else {
            18 - 2 * t
        };
    for (r, row) in shape.iter().enumerate() {
        for c in 0..7 {
            if row & (64 >> c) != 0 {
                for dx in 0..2 {
                    for dy in 0..2 {
                        dot(buf, x + c * 2 + dx, y + r as i32 * 2 + dy, color);
                    }
                }
            }
        }
    }
}
