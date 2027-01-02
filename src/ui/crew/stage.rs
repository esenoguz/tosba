//! Shared scene timeline. Sample directly from server time, never advance a local RNG.
use super::*;
use crate::wire::Scene;
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Act {
    pub id: u8,
    pub last: bool,
    pub role: u8,
    pub tick: u8,
    personality: u8,
    friend: bool,
}
pub(super) fn duration(id: u8) -> u64 {
    match id {
        92..=94 | 100 => 1200,
        71..=91 | 96..=99 => 7000,
        31..=40 => 3800,
        1..=10 | 61..=70 | 95 => 3400,
        _ => 2400,
    }
}
fn priority(id: u8) -> u8 {
    match id {
        92..=95 | 100 => 5,
        1..=10 | 31..=40 | 49 | 50 | 66..=69 => 4,
        41..=70 => 3,
        11..=30 => 2,
        _ => 1,
    }
}
impl Crew {
    pub(in crate::ui) fn cue(&mut self, scene: Scene) {
        if !(1..=100).contains(&scene.id) || scene.cast.is_empty() || scene.cast.len() > 10 {
            return;
        }
        if scene.id == 43 {
            self.muted_warning = self.time(Instant::now()) + 1800;
            return;
        }
        if self.scene.as_ref().is_some_and(|s| {
            s.at + duration(s.id) > scene.at && priority(s.id) > priority(scene.id)
        }) {
            return;
        }
        if self.clock.is_none() && scene.at >= 60000 {
            self.clock(scene.at.saturating_sub(120), Instant::now());
        }
        if matches!(scene.id, 2 | 100) && scene.visitor.is_some() {
            let name = &scene.cast[0].0;
            self.visits
                .retain(|(s, _)| s.cast[0].0 != *name || s.id == 100 && scene.id == 2);
            if self.visits.len() >= 20 {
                self.visits.remove(0);
            }
            let guest = Actor::new(name, false, &[], Instant::now());
            self.visits.push((scene, guest));
            return;
        }
        self.scene = Some(scene);
    }
}
pub(super) fn perform(
    s: &Scene,
    time: u64,
    a: &mut Actor,
    p: &mut Paint,
    left: i32,
    right: i32,
    home: i32,
) {
    let Some(t) = time.checked_sub(s.at) else {
        return;
    };
    let Some(i) = s.cast.iter().position(|(name, _)| *name == a.name) else {
        return;
    };
    let mut id = s.id;
    if t >= duration(id) || a.since > s.at || a.departure.is_some() && !matches!(id, 92..=94 | 100)
    {
        return;
    }
    let home = if a.departure.is_some() && a.origin != i32::MIN {
        a.origin
    } else {
        home
    };
    if id == 67 && t >= 1700 {
        id = 69;
    }
    let n = s.cast.len() as i32;
    let r = i as i32;
    let main = i == 0;
    let person = s.cast[i].1.min(9);
    let q = (t / 125) as i32;
    let beat = q % 2 == 0;
    let wave = |period: i32| ((q % period) * 2 - period).abs();
    let width = right - left;
    let mid = left + width / 2;
    let stride = (width / n).clamp(36, 74);
    let friend = s.friends && i <= 1;
    let spread = if friend { 54 } else { 68 };
    let mut target = mid + (2 * r + 1 - n) * stride / 2;
    let mut up = 0;
    let mut frame = if beat { 5 } else { 0 };
    let mut fx = Fx::None;
    let mut leftward = r * 2 >= n;
    let mut opacity = 255;
    let pair = matches!(id,11|17|24..=26|30..=40|47|51|64|66..=69|75|81|85|89);
    if pair {
        if i < 2 {
            target = mid + if main { -spread / 2 } else { spread / 2 };
            leftward = !main
        } else {
            target = mid + (if i % 2 == 0 { -1 } else { 1 }) * (r / 2 * stride + 40);
            leftward = target > mid;
        }
    }
    if matches!(id,41..=46|48..=50|52..=60|63|65|72..=74|77..=80|92..=94|100) && !main {
        return;
    }
    if matches!(id,41..=50|52..=60|72..=74|77..=80|92..=94|100) {
        target = home;
    }
    if matches!(id, 1..=10 | 95) {
        if !main {
            frame = if beat { 6 } else { 14 };
            up = wave(6);
            fx = if friend { Fx::Heart } else { Fx::Star };
        }
        if !matches!(id, 10) {
            target = mid
                + if main {
                    0
                } else {
                    ((r + 1) / 2) * stride * (if r % 2 == 1 { -1 } else { 1 })
                };
            leftward = target > mid;
        }
    }
    let reaction = match person {
        0 => (9, Fx::Fire),
        1 => (10, Fx::Zzz),
        2 => (14, Fx::Note),
        3 => (7, Fx::Drop),
        4 => (13, Fx::Question),
        5 => (0, Fx::Star),
        6 => (5, Fx::Heart),
        7 => (8, Fx::Spark),
        8 => (11, Fx::Apple),
        _ => (6, Fx::Glow),
    };
    if !main && (!pair || i > 1) && !matches!(id, 1..=10 | 95) {
        (frame, fx) = reaction;
    }
    match id {
        1 | 9 if i <= 1 => {
            target = mid + if main { -21 } else { 21 };
            frame = 6;
            up = wave(6) * 2;
            fx = Fx::Heart;
        }
        2 if main => {
            up = (52 - q * 3).max(0);
            frame = 8;
        }
        3 if main => {
            opacity = (q * 28).min(255) as u8;
            fx = Fx::Glow;
            frame = 9;
        }
        4 if main => {
            frame = if beat { 5 } else { 6 };
            fx = Fx::Heart;
        }
        5 if main => {
            frame = if q < 10 {
                1 + q as usize % 3
            } else if beat {
                7
            } else {
                4
            };
            fx = Fx::Drop;
        }
        6 if main => {
            frame = 4;
            up = 6 + q % 3;
            fx = Fx::Star;
        }
        7 if main => {
            up = (52 - q * q).max(0);
            frame = if q < 8 {
                8
            } else if q < 18 {
                10
            } else {
                7
            };
            fx = Fx::Spark;
        }
        8 if main => {
            frame = if q < 7 { 7 } else { 6 };
            up = (16 - (q - 10).abs() * 4).max(0);
            fx = Fx::Star;
        }
        10 => {
            frame = if i % 2 == 0 { 6 } else { 9 };
            fx = Fx::Glow;
        }
        11 => {
            if i < 2 {
                target += if main { 10 } else { -10 };
                frame = 18 + q as usize % 2;
                fx = Fx::Fire;
                up = q % 3;
            }
        }
        12..=15 | 19 | 20 | 53 => {
            if main {
                frame = 18 + q as usize % 2;
                fx = if id == 15 { Fx::Fire } else { Fx::Spark };
                up = q % 3;
            } else if id == 12 {
                frame = if q > 8 { 10 } else { 8 };
                up = wave(6) * 2;
                target += 4 - (q % 3) * 4;
            } else if id == 13 {
                frame = 7;
                target += if leftward { 32 } else { -32 };
            } else if id == 19 {
                target += (q * 7).min(78);
                frame = 8;
                up = wave(10);
            }
        }
        16 => {
            frame = if main { 15 } else { 13 };
            fx = Fx::Drop;
        }
        17 if i < 2 => {
            frame = 9;
            fx = Fx::Spark;
        }
        18 => {
            frame = 8;
            up = (28 - (q - 6).abs() * 5).max(0);
            fx = Fx::Question;
        }
        21..=23 | 27 | 28 => {
            if main {
                frame = 16 + q as usize % 2;
                fx = Fx::Voice;
            } else {
                frame = match id {
                    22 => {
                        if beat {
                            7
                        } else {
                            13
                        }
                    }
                    23 => 10,
                    27 => {
                        if beat {
                            4
                        } else {
                            7
                        }
                    }
                    28 => 11,
                    _ => 4,
                };
                fx = if id == 23 { Fx::Zzz } else { Fx::None };
            }
        }
        24 if i < 2 => {
            frame = if main == (q < 9) { 6 } else { 5 };
        }
        25 => {
            leftward = if i < 2 { !main } else { q % 6 < 3 };
            frame = if i < 2 { 16 + q as usize % 2 } else { 13 };
        }
        26 if i < 2 => {
            target += if main { wave(10) * 5 } else { 0 };
            frame = if main { 8 } else { 9 };
        }
        29 => {
            frame = 15 + (q as usize + i) % 5;
            fx = Fx::Question;
            up = (q + r) % 5;
        }
        30 if i < 2 => {
            frame = if q < 7 { 16 } else { 5 };
            fx = Fx::Question;
        }
        31..=40 => {
            if i < 2 {
                frame = if beat { 5 } else { 13 };
                fx = Fx::Whisper;
                if id == 35 {
                    opacity = if q < 8 || q > 23 { 255 } else { 52 };
                }
            } else if i == 2 && matches!(id, 31 | 32 | 38) {
                target = mid - if id == 38 { 0 } else { wave(28) * 7 };
                up = if id == 38 { 32 } else { 0 };
                frame = 13;
                fx = Fx::Question;
            }
        }
        41 | 49 => {
            frame = 7;
            fx = Fx::Drop;
        }
        42 | 46 => {
            frame = 4;
            fx = Fx::Note;
        }
        43 => {
            frame = 8;
            fx = Fx::Question;
            up = wave(6) * 2;
        }
        44 => {
            frame = 4;
            up = wave(12);
            fx = Fx::Glow;
        }
        45 | 48 => {
            frame = 15 + q as usize % 2;
            fx = Fx::Voice;
        }
        47 if i < 2 => {
            frame = if main { if beat { 6 } else { 14 } } else { 4 };
            fx = Fx::Question;
        }
        50 => {
            frame = 9;
            fx = Fx::Star;
            up = wave(8);
        }
        51 if i < 2 => {
            frame = if main { 6 } else { 13 };
            fx = Fx::Star;
        }
        52 | 60 => {
            frame = if beat {
                7
            } else {
                if id == 60 { 10 } else { 11 }
            };
            fx = Fx::Fire;
        }
        54 => {
            frame = if beat { 10 } else { 4 };
            up = wave(8);
            fx = Fx::Note;
        }
        55 => {
            fx = Fx::Heart;
            frame = 6;
        }
        56 => {
            frame = if q < 9 { 5 } else { 7 };
            fx = Fx::Leaf;
        }
        57 => {
            frame = 13;
            fx = Fx::Glow;
        }
        58 => {
            frame = 1 + q as usize % 3;
            target = home - 42 + 4 * q;
        }
        59 => {
            fx = Fx::Question;
            leftward = beat;
        }
        61..=65 => {
            frame = match id {
                62 => 11,
                64 if main => 6,
                65 => 7,
                _ => 4,
            };
            fx = if id == 65 { Fx::Drop } else { Fx::None };
        }
        66..=69 if i < 2 => {
            frame = if id == 67 && !main {
                up = wave(6) * 3;
                8
            } else if beat {
                5
            } else {
                6
            };
        }
        70 => {
            frame = if beat { 5 } else { 6 };
            fx = Fx::Star;
        }
        71 | 76 => {
            frame = if beat { 4 } else { 11 };
            fx = if id == 71 { Fx::Fire } else { Fx::Heart };
        }
        72 => {
            frame = 4;
            leftward = false;
        }
        73 | 74 => {
            frame = 10;
            fx = Fx::Zzz;
        }
        75 if i <= 1 => {
            frame = if main {
                5
            } else if q < 22 {
                10
            } else {
                8
            };
            if q > 22 && main {
                target -= (q - 22) * 5;
                leftward = true;
            }
        }
        77 => {
            frame = 11;
            fx = Fx::Leaf;
        }
        78 => {
            frame = if q % 6 < 3 { 7 } else { 8 };
            up = wave(6);
        }
        79 => {
            frame = 1 + (q % 3) as usize;
            target = home + wave(30) * 3 - 45;
            leftward = q % 30 < 15;
        }
        80 => {
            frame = 4;
            fx = Fx::Apple;
        }
        81 if i < 2 => {
            frame = if q > 26 && !main {
                7
            } else if beat {
                6
            } else {
                5
            };
            fx = if q > 26 && !main { Fx::Drop } else { Fx::Star };
        }
        82 | 83 | 85 => {
            frame = if (q + r * 4) % 10 < 5 { 8 } else { 5 };
            fx = if id == 83 { Fx::Snow } else { Fx::None };
            up = wave(8);
        }
        84 => {
            if main {
                frame = 7;
            } else {
                target = if i % 2 == 1 { left + 18 } else { right - 18 };
                opacity = if q % 12 < 7 { 95 } else { 255 };
            }
        }
        86 | 89 => {
            target = left + 45 + (width - 90) * ((q + r * 3) % 48) / 47;
            frame = 1 + q as usize % 3;
            leftward = false;
            fx = Fx::Drop;
        }
        87 | 88 => {
            up = if id == 87 && i < 2 {
                0
            } else {
                (8 - ((q + r) % 8 - 4).abs() * 2) * 2
            };
            frame = if beat { 6 } else { 14 };
            fx = Fx::Note;
        }
        90 => {
            if q < 37 {
                let row = if i == 0 {
                    0
                } else if i < 3 {
                    1
                } else {
                    2
                };
                up = (2 - row) * 29;
                target = mid
                    + if row == 0 {
                        0
                    } else if row == 1 {
                        (r * 2 - 3) * 27
                    } else {
                        (r * 2 - n - 2) * 26
                    };
                frame = 6;
            } else {
                frame = 10;
                fx = Fx::Star;
            }
        }
        91 => {
            frame = if beat { 9 } else { 8 };
            fx = Fx::Spark;
            up = wave(8);
            target = mid + (if i % 2 == 0 { -1 } else { 1 }) * (65 + r / 2 * stride);
            leftward = i % 2 == 1;
        }
        92..=94 | 100 => {
            if !main {
                return;
            }
            opacity = (255 - q * 26).max(0) as u8;
            up = if id == 92 { q * 6 } else { 0 };
            frame = if id == 93 { 9 } else { 5 };
        }
        95 if main => {
            fx = Fx::Glow;
            opacity = (q * 20).min(255) as u8;
            frame = 9;
        }
        96 => {
            frame = 10;
            fx = Fx::Zzz;
        }
        97 => {
            target += wave(16) * 4 - 32;
            leftward = q % 16 < 8;
            frame = 1 + q as usize % 3;
            fx = Fx::Fire;
        }
        98 => {
            target = mid
                + ((2 * r + 1 - n) * 60) / 2
                + (q - 28) * ((width - n * 60 - 70) / 56).clamp(0, 5);
            frame = 4;
            up = 20 + wave(8) / 2;
            leftward = false;
        }
        99 => {
            frame = if q < 24 { if beat { 7 } else { 6 } } else { 8 };
            fx = Fx::Star;
        }
        _ => {}
    }
    if matches!(id, 1 | 9) && i > 1 {
        target = mid + (if i % 2 == 0 { -1 } else { 1 }) * (40 + r / 2 * stride);
        leftward = target > mid;
    }
    if matches!(id, 61 | 64 | 71 | 76) {
        target = mid + if i % 2 == 0 { -1 } else { 1 } * (45 + r / 2 * stride);
        leftward = i % 2 == 1;
    }
    if id == 88 {
        target = mid + (2 * r + 1 - n) * 33;
    }
    if id == 71 {
        fx = Fx::None;
    }
    if friend && matches!(id, 71 | 76 | 88) {
        target += if main { 9 } else { -9 };
    }
    if !main && person == 3 && !pair && n > 2 && id != 98 {
        target += if leftward { 12 } else { -12 };
    }
    if friend && i == 1 && matches!(id,71..=91|1..=10) {
        fx = Fx::Heart;
    }
    let ease = if matches!(id, 92..=94 | 100) {
        1.0
    } else {
        (t.min(duration(s.id) - t) as f32 / 520.).min(1.)
    };
    if s.visitor.is_some() {
        target = home;
    }
    let target = target.clamp(left + 32, (right - 32).max(left + 32));
    a.x = home + ((target - home) as f32 * ease) as i32;
    p.dy = -up;
    p.left = leftward;
    p.frame = frame;
    p.opacity = opacity;
    p.fx = fx;
    p.phase = (q % 8) as u8;
    if ease < 0.9
        && !matches!(id, 71 | 91 | 98)
        && n > 1
        && !matches!(id,41..=50|52..=60|72..=74|77..=80|92..=94|100)
        && (!main || !matches!(id, 2..=8 | 95))
    {
        p.frame = 1 + (q as usize % 3);
        p.left = (home > target) == (t < 520);
    }
    p.act = Act {
        id,
        last: i + 1 == s.cast.len(),
        role: i as u8,
        tick: q as u8,
        personality: person,
        friend,
    };
}
// Tiny pixel primitives in actor-local coordinates. No sprite sheet per costume or scene.
pub(super) fn props(buf: &mut [u32], p: Paint, base: i32) {
    let Act {
        id,
        role,
        tick,
        personality,
        last,
        friend,
    } = p.act;
    if id == 0 {
        return;
    }
    let q = tick as i32;
    let main = role == 0;
    let d = if p.left { -1 } else { 1 };
    let mut dot = |x: i32, y: i32, c: u32| {
        let x = W / 2 + d * x;
        let y = base + y;
        if (0..W).contains(&x) && (0..H).contains(&y) {
            buf[(x + y * W) as usize] = 0xff000000 | c;
        }
    };
    macro_rules! b {
        ($x:expr,$y:expr,$w:expr,$h:expr,$c:expr) => {{
            let (x, y, w, h, c) = ($x, $y, $w, $h, $c);
            for v in y..y + h {
                for u in x..x + w {
                    dot(u, v, c);
                }
            }
        }};
    }
    macro_rules! ell {
        ($x:expr,$y:expr,$w:expr,$h:expr,$c:expr) => {{
            let (x, y, w, h, c) = ($x, $y, $w, $h, $c);
            for j in -h..=h {
                for i in -w..=w {
                    if i * i * h * h + j * j * w * w <= w * w * h * h {
                        dot(x + i, y + j, c);
                    }
                }
            }
        }};
    }
    macro_rules! line {
        ($x:expr,$y:expr,$a:expr,$z:expr,$c:expr) => {{
            let (x, y, a, z, c): (i32, i32, i32, i32, u32) = ($x, $y, $a, $z, $c);
            let n = (a - x).abs().max((z - y).abs()).max(1);
            for j in 0..=n {
                let u = x + (a - x) * j / n;
                let v = y + (z - y) * j / n;
                dot(u, v, c);
                dot(u, v + 1, c);
            }
        }};
    }
    let ink = 0x281d42;
    let white = 0xfff4dc;
    let blue = 0x65e8ff;
    let pink = 0xff738f;
    let gold = 0xffcf44;
    let green = 0x74df69;
    let wood = 0xa25c40;
    let red = 0xf43c50;
    let violet = 0x995dec;
    let bob = q % 4;
    let f = (q % 12 - 6).abs();
    macro_rules! boxy {
        ($x:expr,$y:expr,$w:expr,$h:expr,$c:expr) => {{
            let (x, y, w, h, c) = ($x, $y, $w, $h, $c);
            b!(x - 2, y - 2, w + 4, h + 4, ink);
            b!(x, y, w, h, c);
            b!(x, y, w, 2, white);
        }};
    }
    macro_rules! heart {
        ($x:expr,$y:expr) => {{
            let (x, y) = ($x, $y);
            ell!(x - 3, y, 3, 3, pink);
            ell!(x + 3, y, 3, 3, pink);
            for j in 0..6 {
                b!(x - 5 + j, y + 2 + j, 11 - 2 * j, 1, pink);
            }
            b!(x - 4, y - 2, 2, 2, white);
        }};
    }
    macro_rules! shades {
        () => {{
            b!(-11, 23, 27, 3, ink);
            for x in [-10, 4] {
                b!(x, 24, 11, 6, ink);
                line!(x + 2, 27, x + 5, 24, blue);
            }
        }};
    }
    macro_rules! spark {
        ($x:expr,$y:expr,$c:expr) => {{
            let (x, y, c) = ($x, $y, $c);
            b!(x - 4, y, 9, 2, c);
            b!(x, y - 4, 2, 9, c);
            b!(x, y, 2, 2, white);
        }};
    }
    macro_rules! rain {
        ($c:expr) => {
            for i in 0..12 {
                let x = (i * 37 + q * 2) % 108 - 54;
                let y = (i * 17 + q * 4) % 74 - 12;
                b!(x, y, 3, 4, $c);
            }
        };
    }
    if friend && role == 1 {
        heart!(-27, 8 - f);
    }
    if role > 0 && matches!(id,1..=30|71..=91) {
        match personality {
            0 => {
                b!(-25, 12, 8, 2, red);
                b!(-22, 9, 2, 8, red);
            }
            1 => b!(-21, 6, 10, 3, blue),
            2 => ell!(10, 30, 4, 3, red),
            3 => b!(-12, 31, 7, 2, pink),
            4 => {
                ell!(21, 27, 7, 7, ink);
                ell!(21, 27, 5, 5, blue);
                line!(25, 32, 32, 40, wood);
            }
            5 => shades!(),
            6 => heart!(28, 9 + bob),
            7 => {
                line!(-18, 42, -32, 12, white);
                line!(-26, 38, -15, 34, gold);
            }
            8 => ell!(-22, 39, 6, 6, red),
            _ => {
                b!(-10, 4, 20, 6, gold);
                for x in [-10, -2, 6] {
                    b!(x, 0, 4, 5, gold);
                }
            }
        }
    }
    match id {
        1 => {
            line!(10, 37, 28, 32 + bob, white);
            heart!(16, 9 - f);
        }
        2 if main => {
            line!(-33, -6, -13, 36, white);
            line!(33, -6, 13, 36, white);
            ell!(0, -9, 36, 13, red);
            ell!(0, -9, 19, 13, white);
            ell!(0, -9, 8, 13, red);
            b!(-36, -9, 73, 5, pink);
        }
        3 if main => {
            for i in 0..38 {
                let x = (i * 13 + q * 3) % 76 - 38;
                let y = (i * 7 + q * 2) % 70 - 5;
                let e = x * x * 3 + (y - 30) * (y - 30) * 4;
                if e > 3100 {
                    b!(x, y, 4, 5, violet);
                }
            }
            ell!(0, 60, 38, 4, violet);
            ell!(0, 60, 28, 2, blue);
        }
        4 => {
            b!(-38, 58, 76, 6, red);
            b!(-38, 58, 76, 2, gold);
            if main {
                spark!(28, 26 - f, gold);
            }
        }
        5 if main => {
            for i in 0..3 {
                ell!(26 + i * 6, 25 - i * 6 - f, 4 - i, 3 - i, white);
            }
        }
        6 if main => {
            shades!();
            for x in [-23, 25] {
                ell!(x, 54, 9, 9, ink);
                ell!(x, 54, 5, 5, blue);
                line!(x, 54, x + f - 3, 50, white);
            }
            line!(25, 54, 17, 34, gold);
            b!(-25, 42, 39, 8, red);
            ell!(7, 43, 14, 7, red);
            b!(20, 36, 6, 5, gold);
        }
        7 if main => {
            for i in -3i32..=3 {
                ell!(i * 10, 58 - (8 - q).max(0), 6, 3, wood);
                line!(i * 11, 56, i * 14, 56 - f, white);
            }
        }
        8 if main => {
            if q < 13 {
                boxy!(-24, 31 + q * 2, 48, 30, red);
                b!(-3, 31 + q * 2, 7, 30, gold);
                boxy!(-28, 25 - q * 3, 56, 7, gold);
            }
            rain!(gold);
        }
        9 => {
            heart!(0, 2 - f);
            heart!(22, 15 - f);
        }
        10 => {
            for j in -3..=3 {
                line!(j * 14, 60, j * 7, 49, gold);
            }
            spark!(0, 2 - f, white);
        }
        11 if role < 2 => {
            line!(19, 20, 30, 15, red);
            line!(29, 15, 24, 25, gold);
            line!(24, 25, 33, 19, white);
        }
        12 => {
            for j in -4..4 {
                line!(j * 10, 60 + (j + q).rem_euclid(4), j * 10 + 10, 56, wood);
            }
        }
        13 if !main => {
            for side in [-1, 1] {
                ell!(side * 17, 27 + bob, 6, 9, white);
            }
        }
        14 if main => {
            for j in 0..20 {
                b!(16 + j, 29 - j / 2, 1, 7 + j, red);
            }
            b!(34, 18, 4, 28, white);
            b!(19, 35, 5, 11, ink);
            line!(43, 30, 48 + f, 26, gold);
        }
        15 if main => {
            for j in -4i32..5 {
                line!(j * 4, 10, j * 6, 2 - j.abs() - f, red);
                line!(j * 4 + 1, 10, j * 6 + 1, 4 - f, gold);
            }
            for x in [-29, 28] {
                ell!(x, 42 - f, 4, 10, red);
                ell!(x, 44 - f, 2, 6, gold);
            }
        }
        16 if !main => {
            ell!(19, 25, 9, 11, pink);
            ell!(19, 25, 5, 7, white);
            ell!(19, 26, 3, 4, wood);
        }
        17 if role < 2 => {
            for j in 0..6 {
                line!(
                    19 + (j + q) % 2 * 10,
                    12 + j * 6,
                    29 - (j + q) % 2 * 10,
                    18 + j * 6,
                    blue
                );
            }
        }
        18 => {
            b!(23, 4 - f, 5, 12, gold);
            b!(23, 20 - f, 5, 4, gold);
        }
        19 if main => {
            for j in 0..3 {
                let x = 23 + (j * 13 + q * 4) % 49;
                line!(x, 16, x + 6, 32, blue);
                line!(x + 6, 32, x, 48, blue);
            }
        }
        20 if main => {
            if q < 13 {
                ell!(23, 35, q, q, blue);
                ell!(23, 35, q / 2, q / 2, white);
            } else {
                ell!(0, 10, 21, 10, ink);
                for x in [-11, 0, 9] {
                    ell!(x, 5 - f, 5, 7, red);
                    ell!(x, 7 - f, 3, 4, gold);
                }
            }
        }
        21..=23 | 27 | 28 => {
            if main {
                boxy!(-21, 40, 42, 24, wood);
                b!(-25, 38, 50, 5, gold);
                line!(14, 36, 19, 24, ink);
                ell!(19, 25, 4, 4, ink);
            } else {
                b!(-22, 53, 45, 6, wood);
                match id {
                    22 => ell!(5, 33, 4, f, ink),
                    23 => b!(-19, 43, 38, 10, blue),
                    27 => {
                        line!(18, 18, 23, 25, green);
                        line!(23, 25, 34, 9, green);
                    }
                    28 => {
                        boxy!(3, 40, 22, 12, white);
                        line!(9 + f, 48, 20 + f, 31, gold);
                    }
                    _ => b!(-21, 59, 5, 5, wood),
                }
            }
        }
        24 if main => {
            let x = 8 + q * 3;
            line!(x, 40 - f * 3, x + 7, 30 - f * 3, ink);
            ell!(x + 7, 28 - f * 3, 5, 5, blue);
        }
        25 if role < 2 => ell!(18 + f * 6, 24 - f * 2, 4, 4, green),
        26 => {
            line!(21, 40, 33, 32 + bob, white);
            ell!(33, 31 + bob, 4, 5, pink);
        }
        29 => {
            for j in 0..6 {
                ell!(j * 7 - 18, 6 - (j + q) % 5, 7, 5, ink);
            }
            spark!(2, 8 + bob, gold);
        }
        30 => {
            line!(15, 40, 33, 38 - f, white);
            b!(28, 36 - f, 12, 4, pink);
        }
        31..=40 => {
            if role < 2 {
                match id {
                    31 => ell!(15, 32 + bob, 6, 5, white),
                    32 => {
                        for j in 0..3 {
                            b!(18 + j * 5, 29 - bob, 3, 3, gold);
                        }
                    }
                    33 => {
                        let x = 10 + q % 16;
                        boxy!(x, 32, 18, 13, white);
                        line!(x, 32, x + 9, 40, red);
                        line!(x + 9, 40, x + 18, 32, red);
                    }
                    34 => {
                        shades!();
                        b!(-13, 36, 26, 17, ink);
                        line!(-8, 36, 0, 46, white);
                        line!(8, 36, 0, 46, white);
                        b!(-2, 41, 4, 10, red);
                    }
                    35 => {
                        for j in 0..12 {
                            ell!(
                                (j * 23 + q) % 64 - 32,
                                55 - (j * 13 + q * 2) % 52,
                                10,
                                9,
                                0xafaaca
                            );
                        }
                    }
                    36 => {
                        b!(12, 28, 10, 11, red);
                        line!(22, 33, 36, 36 + bob, white);
                    }
                    37 => {
                        boxy!(10, 42, 24, 15, wood);
                        b!(16, 37, 12, 5, ink);
                        b!(20, 47, 4, 5, gold);
                    }
                    38 => {
                        ell!(8, 31, 3, 3, ink);
                        spark!(24, 19 - f, blue);
                    }
                    39 => {
                        boxy!(-22, 24 + bob, 47, 28, white);
                        for j in 0..4 {
                            b!(-17, 31 + j * 5 + bob, 17, 2, ink);
                            b!(6, 31 + j * 5 + bob, 15, 2, wood);
                        }
                    }
                    _ => {
                        ell!(23, 51, 15, 12, ink);
                        ell!(23, 42, 16, 5, green);
                        line!(22, 43, 11 + f * 2, 25, wood);
                        ell!(25, 33 - f, 3, 3, green);
                    }
                }
            } else if role == 2 {
                if id == 32 {
                    ell!(18, 25, 8, 10, pink);
                } else {
                    b!(21, 12, 4, 7, gold);
                    b!(21, 22, 4, 4, gold);
                }
            }
        }
        41 | 49 => {
            b!(-9, 30, 25, 6, if id == 49 { gold } else { ink });
            for j in 0..6 {
                b!(j * 4 - 8, 31, 2, 3, white);
            }
            if id == 41 {
                b!(-10 + q, 33, 4, 8, blue);
            }
        }
        42 | 47 => {
            for x in [-19, 14] {
                boxy!(x, 27, 8, 14, pink);
                b!(x + 2, 30, 4, 7, white);
            }
        }
        43 | 45 | 48 => {
            boxy!(17, 31 + bob, 10, 16, ink);
            if id == 48 {
                b!(24, 18 + bob, 2, 16, blue);
                b!(20, 36, 6, 4, green);
            } else {
                ell!(22, 29 + bob, 7, 7, blue);
            }
            if id == 43 {
                line!(11, 42, 34, 19, red);
            }
        }
        44 => ell!(0, 63, 25, 2, violet),
        46 => {
            for y in 8..58 {
                let x = (34.0f32.powi(2) - ((y - 32) as f32).powi(2)).sqrt() as i32;
                dot(x, y, blue);
                dot(-x, y, blue);
            }
            spark!(-22, 17 - f, white);
        }
        50 => {
            for j in [-1, 1] {
                line!(j * (10 + q), 30, j * (20 + q), 24 + bob, gold);
            }
        }
        51 if main => {
            let x = 5 + q * 3;
            line!(x, 28 - f, x + 14, 24 - f, white);
            line!(x + 14, 24 - f, x + 3, 33 - f, white);
        }
        52 | 60 => {
            boxy!(-16, 45 + bob, 39, 11, ink);
            for j in 0..8 {
                b!(j * 5 - 15, 49 + bob, 3, 4, blue);
            }
            if id == 60 {
                spark!(-12, 37 - f, red);
            }
        }
        54 => {
            for j in [-1, 1] {
                ell!(j * 15, 28 + f, 3, 5, blue);
            }
        }
        55 => {
            for j in -2..3 {
                heart!(j * 15, 38 - (q * 3 + j * 7).rem_euclid(42));
            }
        }
        56 => {
            if q < 7 {
                boxy!(14, 14 + q * 3, 21, 12, white);
            } else {
                for j in -3..4 {
                    b!(16 + j * q / 2, 21 + q * 2 + j, 4, 5, white);
                }
            }
        }
        57 => {
            boxy!(1, 22, 25, 17, ink);
            ell!(13, 31, 6, 6, blue);
            ell!(13, 31, 4, 4, ink);
            if q % 6 < 3 {
                spark!(28, 17, white);
            }
        }
        58 => {
            boxy!(-31, 24, 32, 30, wood);
            b!(-19, 24, 7, 30, gold);
        }
        59 => {
            for j in -1..2 {
                let x = j * 25;
                b!(x, 3 + bob, 9, 3, gold);
                b!(x + 6, 5 + bob, 3, 6, gold);
                b!(x + 3, 10 + bob, 5, 3, gold);
                b!(x + 3, 15 + bob, 3, 3, gold);
            }
        }
        61 | 64 => {
            if main {
                boxy!(23, 22, 43, 31, ink);
                b!(26, 25, 37, 24, blue);
                b!(33, 53, 22, 4, ink);
                ell!(36 + f, 37, 6, 6, violet);
                b!(26, 46, 31, 2, white);
                b!(26, 46, q, 2, red);
            } else {
                b!(-19, 54, 38, 9, red);
            }
        }
        62 => {
            boxy!(7, 36, 20, 21, red);
            for j in 0..3 {
                b!(9 + j * 6, 36, 3, 20, white);
                ell!(11 + j * 6, 35 - bob, 5, 5, gold);
            }
        }
        63 => {
            line!(-22, 43, 16, 63, wood);
            line!(16, 43, -22, 63, wood);
            boxy!(-26, 39, 25, 10, ink);
            b!(-26, 37 - f, 25, 4, white);
        }
        65 => {
            b!(23, 41, 25, 4, wood);
            b!(42, 24, 4, 39, wood);
            b!(24, 43, 4, 19, wood);
            ell!(9, 28 + f, 2, 5, blue);
        }
        66 | 68 if main => {
            let x = if id == 66 { q * 2 } else { 54 - q * 2 };
            boxy!(x - 14, 35, 28, 15, violet);
            b!(x - 11, 41, 9, 3, white);
            b!(x - 8, 38, 3, 9, white);
            ell!(x + 8, 41, 3, 3, red);
        }
        67 if role < 2 => {
            b!(-24, -3, 48, 4, wood);
            for x in [-18, 19] {
                line!(x, -1, x + f, 35, white);
            }
        }
        69 if role < 2 => {
            boxy!(-21, 49, 26, 12, red);
            line!(15, 40, 30, 23 + bob, white);
            line!(14, 41, 20, 34, blue);
        }
        70 => {
            let w = (q * 2).min(31);
            for j in [-1, 1] {
                b!(if j < 0 { -32 } else { 32 - w }, 0, w, 63, red);
            }
        }
        71 if main => {
            line!(26, 62, 60, 54, wood);
            line!(26, 54, 60, 62, wood);
            ell!(43, 47, 13, 12, red);
            ell!(43, 45 - f, 8, 11, gold);
            ell!(43, 50, 4, 7, white);
            for j in 0..4 {
                b!(34 + j * 6, 36 - (q + j * 6) % 21, 2, 3, gold);
            }
        }
        72 => {
            line!(12, 41, 43, 8 + f, wood);
            line!(43, 8 + f, 48, 61, blue);
            ell!(48, 59 - bob, 4, 3, red);
        }
        73 => {
            boxy!(-25, 35, 49, 27, violet);
            for j in 0..4 {
                b!(-23, 39 + j * 6, 45, 2, pink);
            }
        }
        74 => {
            ell!(14, 31, 4 + f, 4 + f, blue);
            b!(10, 28 - f, 4, 3, white);
        }
        75 if main => line!(10, 35, 43 + f * 3, 39, wood),
        76 => {
            ell!(18, 42, 9, 9, red);
            line!(22, 43, 33, 34, gold);
            ell!(17, 33, 7, 3, ink);
            for j in 0..3 {
                ell!(23 + bob, 28 - j * 5, 2, 2, white);
            }
        }
        77 => {
            for x in [-15, 2] {
                boxy!(x, 34 + bob, 15, 17, white);
                b!(x + 2, 39 + bob, 10, 2, wood);
            }
        }
        78 => {
            b!(-29, 37 - f, 57, 3, white);
            for x in [-29, 22] {
                boxy!(x, 30 - f, 7, 16, ink);
            }
        }
        79 => {
            line!(12, 26, 29 + f, 56, wood);
            b!(22 + f, 54, 15, 8, gold);
            for x in 0..4 {
                b!(24 + f + x * 4, 57, 1, 6, wood);
            }
        }
        80 => {
            b!(-41, 12, 6, 50, wood);
            for j in -2..3 {
                line!(-38, 12, -38 + j * 11, 6 + j * j * 4, green);
            }
            ell!(-32, 19, 6, 6, wood);
            line!(-20, 42, 29, 61, red);
        }
        81 if role < 2 => {
            let x = 22;
            match (q / 10 + role as i32) % 3 {
                0 => ell!(x, 38, 7, 6, white),
                1 => b!(x, 29, 12, 14, white),
                _ => {
                    line!(x, 37, x + 12, 30, white);
                    line!(x, 37, x + 12, 43, white);
                }
            }
        }
        82 | 83 | 85 => {
            if (q / 6 + role as i32) % 2 == 0 {
                let x = 14 + q % 6 * 10;
                let y = if id == 82 { 50 - f * 2 } else { 28 - f };
                if id == 85 {
                    boxy!(x - 10, y, 24, 16, pink);
                    rain!(white);
                } else {
                    ell!(x, y, 8, 8, white);
                    if id == 82 {
                        ell!(x, y, 4, 4, ink);
                    }
                }
            }
        }
        84 if main => {
            b!(-17, 22, 35, 8, ink);
            b!(-22, 21, 6, 10, pink);
        }
        86 | 89 => {
            if id == 89 && main {
                ell!(0, 6, 16, 7, red);
                b!(-7, 10, 31, 4, red);
            }
            for j in 0..3 {
                b!(-38 - j * 4, 43 + j * 5, 11 + bob, 2, white);
            }
        }
        87 => {
            for x in -37i32..38 {
                dot(x, 35 + (f * 10 - 30) * (1369 - x * x) / 1369, red);
            }
        }
        88 => {
            for j in [-1, 1] {
                line!(j * 11, 37, j * 38, 26 + bob, white);
            }
            if main {
                b!(-40, 13 + bob, 14, 15, red);
            }
        }
        90 => {
            for j in [-1, 1] {
                line!(j * 12, 34, j * 21, 16, white);
            }
            if q > 36 {
                spark!(22, 12 + f, gold);
            }
        }
        91 if main => {
            let x = 59;
            let y = 34 + bob;
            ell!(x, y, 32, 22, ink);
            ell!(x, y - 1, 29, 20, red);
            for j in -1..2 {
                ell!(x + j * 16, y - 6, 7, 8, wood);
                line!(x + j * 16, y - 13, x + j * 16 - 3, y - 20, gold);
            }
            for j in [-1, 1] {
                ell!(x + j * 17, y + 18, 9, 5, 0x328451);
            }
            ell!(x - 20, y, 14, 14, ink);
            ell!(x - 20, y, 12, 12, green);
            b!(x - 30, y - 3, 8, 5, red);
            line!(x - 31, y - 6, x - 21, y - 3, ink);
            b!(x - 32, y + 5, 12, 3, ink);
            b!(x - 26, y + 5, 3, 4, white);
            b!(x - 28, 2, 57, 5, ink);
            b!(x - 27, 3, 55 - q % 56, 3, red);
        }
        98 => {
            let y = 69;
            b!(-31, y - 8, 62, 17, ink);
            b!(-30, y - 6, 60, 13, 0x358458);
            for j in -1..2 {
                ell!(j * 18, y - 4, 10, 9, 0x175b55);
                ell!(j * 18, y - 6, 8, 6, green);
                b!(j * 18 - 4, y - 10, 6, 2, white);
            }
            for j in [-1, 1] {
                ell!(j * 18, y + 8 + j * (bob - 1), 7, 4, green);
            }
            if last {
                ell!(35, y - 7, 14, 12, ink);
                ell!(35, y - 8, 12, 10, green);
                ell!(39, y - 11, 3, 3, ink);
                b!(39, y - 13, 2, 2, white);
                b!(39, y - 4, 8, 2, wood);
                b!(31, y - 6, 5, 2, pink);
            }
            if main {
                line!(-27, y, -41, y - 5, green);
            }
        }
        92 if main => {
            ell!(0, -4, 27, 7, violet);
            ell!(0, -10, 14, 8, blue);
            for j in -2..3 {
                ell!(j * 10, -3, 2, 2, gold);
            }
            line!(-12, 0, -25, 50, blue);
            line!(12, 0, 25, 50, blue);
        }
        93 if main => {
            line!(-24, 50 - q * 5, 31, 50 - q * 2, wood);
            line!(27, 50 - q * 2, 27, 60 - q * 2, wood);
            spark!(15, 18 - f, red);
        }
        94 | 95 if main => rain!(blue),
        96 => {
            ell!(0, 8, 17, 7, violet);
            b!(-18, 11, 37, 4, white);
            ell!(-17, 10 + f, 5, 5, white);
            b!(-14, 37, 28, 18, violet);
            b!(-2, 38, 3, 16, white);
        }
        97 => {
            let x = 46 - q % 16 * 5;
            let y = q % 16 * 4;
            line!(x, y, x + 21, y - 20, red);
            line!(x, y, x + 10, y - 14, gold);
            ell!(x, y, 6, 6, wood);
        }
        99 => {
            if q < 24 {
                line!(11, 28, 29 + f, 56, wood);
                b!(24 + f, 51, 12, 9, white);
            } else {
                boxy!(7, 41, 31, 20, wood);
                b!(9, 39, 28, 6, gold);
                for i in 0..4 {
                    ell!(10 + i * 8, 38 - (i * 12 + q) % 36, 3, 4, gold);
                }
            }
        }
        100 if main => {
            line!(26, 0, 26, 25, white);
            ell!(26, 26, 7, 8, if q < 4 { gold } else { ink });
            b!(23, 33, 6, 4, wood);
            b!(33, 10, q * 4, 54, wood);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cast(id: u8, count: usize) -> Scene {
        Scene {
            id,
            visitor: None,
            at: 67000,
            cast: (0..count).map(|i| (format!("P{i}"), i as u8)).collect(),
            friends: true,
        }
    }
    #[test]
    fn all_100_scenes_follow_clock_and_stay_in_bounds() {
        let now = Instant::now();
        let mut a = Actor::new("P0", true, &[], now);
        let mut b = Actor::new("P0", false, &[], now);
        let mut pixels = vec![0; (W * H) as usize];
        for id in 1..=100 {
            let s = cast(id, 10);
            for (name, _) in &s.cast {
                a.name = name.clone();
                b.name = name.clone();
                for t in (0..duration(id)).step_by(125) {
                    let mut p = a.pose(now, false, false, 128);
                    let mut z = p;
                    perform(&s, s.at + t, &mut a, &mut p, 0, 900, 300);
                    perform(&s, s.at + t, &mut b, &mut z, 0, 1800, 600);
                    assert_eq!(
                        (p.act, p.frame, p.dy, p.fx),
                        (z.act, z.frame, z.dy, z.fx),
                        "scene {id}"
                    );
                    assert!(p.frame < 20 && p.dy >= -90);
                    if p.act.id != 0 {
                        assert!((0..900).contains(&a.x));
                        props(&mut pixels, p, H - 64 + p.dy);
                    }
                }
            }
        }
    }
    #[test]
    #[ignore = "Export native animation contact sheets"]
    fn theatre_export() {
        unsafe {
            let mut surface = Surface::new().unwrap();
            let now = Instant::now();
            let mut actors: Vec<_> = (0..10)
                .map(|i| {
                    let mut a = Actor::new(&format!("P{i}"), false, &[], now);
                    a.skin = i;
                    a
                })
                .collect();
            const WIDTH: usize = 432;
            const HEIGHT: usize = 136;
            let mut time = Duration::ZERO;
            let mut samples = 0;
            for id in 1..=100 {
                let count = match id {
                    10 => 6,
                    80 | 100 | 72..=74 | 41..=46 | 48..=50 | 52..=60 | 92..=94 => 1,
                    9 | 11 | 24 | 30 | 66..=69 | 81 | 85 | 89 => 2,
                    _ => 4,
                };
                let scene = cast(id, count);
                let ticks = duration(id).div_ceil(125) as usize;
                let mut pixels = vec![0u8; WIDTH * HEIGHT * 3 * ticks];
                for t in 0..ticks {
                    let start = Instant::now();
                    for (i, a) in actors.iter_mut().take(count).enumerate() {
                        let mut p = a.pose(now + Duration::from_secs(1), false, false, 100);
                        let home = ((2 * i + 1) * WIDTH / (2 * count)) as i32;
                        a.x = home;
                        perform(
                            &scene,
                            scene.at + t as u64 * 125,
                            a,
                            &mut p,
                            0,
                            WIDTH as i32,
                            home,
                        );
                        surface.paint(a, p);
                        let buf = std::slice::from_raw_parts(surface.bits, (W * H) as usize);
                        for y in 0..HEIGHT {
                            for x in 0..W {
                                let dx = x + a.x - W / 2;
                                if !(0..WIDTH as i32).contains(&dx) {
                                    continue;
                                }
                                let c = buf[(y + H as usize - HEIGHT) * W as usize + x as usize];
                                if c >> 24 == 0 {
                                    continue;
                                }
                                let j = ((y * ticks + t) * WIDTH + dx as usize) * 3;
                                for k in 0..3 {
                                    pixels[j + k] =
                                        (((c >> ((2 - k) * 8)) & 255) * p.opacity as u32 / 255)
                                            as u8;
                                }
                            }
                        }
                    }
                    time += start.elapsed();
                    samples += count;
                }
                let mut enc = png::Encoder::new(
                    std::fs::File::create(format!("target/stage{id}.png")).unwrap(),
                    WIDTH as u32,
                    (HEIGHT * ticks) as u32,
                );
                enc.set_filter(png::Filter::Up);
                enc.set_color(png::ColorType::Rgb);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header()
                    .unwrap()
                    .write_image_data(&pixels)
                    .unwrap();
            }
            eprintln!(
                "Offscreen CPU per actor including export copy {:?} over {samples} samples",
                time / samples as u32
            );
        }
    }
}
