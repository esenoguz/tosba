//! Shared paper doll for the desktop, character sheet, bag and vault.
//! The atlas stores 16 classic portraits and 16 matching attacks followed by 17 families x 11 levels x
//! (wearable, inventory icon). Six bytes per entry: LE offset, width, height.
pub(crate) type Gear = [Option<(u8, u8, u8)>; 15];
static ATLAS: &[u8] = include_bytes!("../../equipment.bgra");
pub const WIDTH: usize = 96;
pub const HEIGHT: usize = 64;
pub type Frame = [u32; WIDTH * HEIGHT];

#[derive(Clone, Copy)]
struct Sprite {
    tint: Option<usize>,
    w: usize,
    h: usize,
    p: &'static [u8],
}
fn tile(id: usize) -> Sprite {
    let header = &ATLAS[id * 6..][..6];
    let start = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    let (w, h) = (header[4] as usize, header[5] as usize);
    Sprite {
        tint: None,
        w,
        h,
        p: &ATLAS[start..start + 4 * w * h],
    }
}
fn item(class: u8, slot: usize, level: u8, icon: bool) -> Sprite {
    let family = match slot {
        5 => 13 + class.min(3) as usize,
        6 if class == 1 => 14,
        _ => [0, 1, 5, 6, 7, 13, 2, 4, 3, 9, 10, 10, 11, 8, 12][slot],
    };
    tile(32 + 2 * (family * 11 + level.min(10) as usize) + icon as usize)
}
// A single, lazily computed silhouette per atlas entry. Cut at the first
// grass row of each column, keeping boot tips and paws at different heights.
pub(super) fn ground(id: usize, w: usize, pixels: &[u8]) -> &'static ([u8; 64], usize) {
    use std::sync::OnceLock;
    static LIMITS: [OnceLock<([u8; 64], usize)>; 16 + crate::game::MOBS.len()] =
        [const { OnceLock::new() }; 16 + crate::game::MOBS.len()];
    LIMITS[id].get_or_init(|| {
        // Standalone sprites already have transparent feet and no turf.
        if id >= 76 {
            let foot = pixels
                .chunks_exact(4)
                .rposition(|px| px[3] != 0)
                .map_or(0, |i| i / w + 1);
            return ([64; 64], foot);
        }
        let mut limits = [0u8; 64];

        for (x, limit) in limits.iter_mut().enumerate().take(w) {
            for y in 0..55 {
                let px = &pixels[(y * w + x) * 4..];
                if px[3] == 0 {
                    continue;
                }
                let (b, g, r) = (px[0] as u32, px[1] as u32, px[2] as u32);
                if y >= 39 && g > 40 && g * 10 > r * 9 && g * 10 > b * 15 {
                    break;
                }
                *limit = (y + 1) as u8;
            }
        }
        // Remove one-pixel spikes caused by isolated highlights in the turf.
        let raw = limits;
        for x in 1..w - 1 {
            let mut neighbours = [raw[x - 1], raw[x], raw[x + 1]];
            neighbours.sort_unstable();
            if raw[x] > neighbours[1] + 2 {
                limits[x] = neighbours[1];
            }
        }
        let foot = limits.iter().copied().max().unwrap_or(0) as usize;
        (limits, foot)
    })
}
#[test]
fn starter_palette_has_distinct_hues() {
    for slot in 0..15 {
        let a = icon(0, slot, 0, 0, 0);
        assert_ne!(a, icon(0, slot, 0, 1, 0), "slot {slot}");
    }
}
fn dye(p: u32, tint: Option<usize>) -> u32 {
    let Some(i) = tint else { return p };
    let [b, g, r, a] = p.to_le_bytes();
    let light = (r as u32 * 3 + g as u32 * 5 + b as u32 * 2) / 10;
    if light < 38 || light > 233 || (i >= 8 && r.max(b).max(g) - r.min(b).min(g) > 47) {
        return p;
    }
    let color: [u32; 3] = [
        [74, 195, 255],
        [246, 124, 88],
        [55, 222, 175],
        [189, 127, 255],
        [255, 185, 58],
        [99, 155, 255],
        [251, 102, 150],
        [159, 224, 93],
    ][i % 8];
    let [r, g, b] = color.map(|c| {
        if light < 150 {
            (c * light / 150) as u8
        } else {
            (c + (255 - c) * (light - 150) / 105) as u8
        }
    });
    u32::from_le_bytes([b, g, r, a])
}
impl Sprite {
    fn blit(&self, dst: &mut Frame, center: i32, y: i32, flip: bool) {
        let left = WIDTH as i32 / 2 + center - self.w as i32 / 2;
        for (j, row) in self.p.chunks_exact(self.w * 4).enumerate() {
            let yy = y + j as i32;
            if !(0..HEIGHT as i32).contains(&yy) {
                continue;
            }
            let line = &mut dst[yy as usize * WIDTH..][..WIDTH];
            for (i, px) in row.chunks_exact(4).enumerate() {
                if px[3] == 0 {
                    continue;
                }
                let x = left + if flip { self.w - 1 - i } else { i } as i32;
                if let Some(d) = line.get_mut(x as usize) {
                    *d = dye(u32::from_le_bytes(px.try_into().unwrap()), self.tint)
                }
            }
        }
    }
}

pub fn icon(class: u8, slot: u8, level: u8, kind: u8, bg: u32) -> [u32; 1024] {
    let mut out = [bg; 1024];
    if slot < 15 {
        for (dst, p) in out
            .iter_mut()
            .zip(item(class, slot as usize, level, true).p.chunks_exact(4))
        {
            if p[3] != 0 {
                *dst = dye(
                    u32::from_le_bytes(p.try_into().unwrap()),
                    Some((slot as usize + kind as usize) % 8 + 8 * usize::from(level > 1)),
                )
            }
        }
    }
    out
}

pub fn compose(dst: &mut Frame, class: u8, look: u8, gear: &Gear, tick: u8) {
    let class = class.min(3);
    let attack = tick & 128 != 0;
    let body = tile((look & 3) as usize * 4 + class as usize + 16 * usize::from(attack));
    // Anchors are relative to the center of the boots, independent of gear.
    let get = |slot: usize| {
        gear[slot].map(|(_, level, kind)| {
            let mut t = item(class, slot, level, false);
            t.tint = Some((slot + kind as usize) % 8 + 8 * usize::from(level > 1));
            t
        })
    };
    let flap = [0, 1, 2, 3, 3, 2, 1, 0][tick as usize % 8];
    if let Some(a) = get(14) {
        a.blit(dst, 0, 51 - a.h as i32 / 2, false)
    }
    if let Some(w) = get(8) {
        w.blit(dst, -2, 39 - w.h as i32 * 3 / 4 - flap, false)
    }
    if let Some(c) = get(7) {
        c.blit(dst, -(c.w as i32) / 2, 28, false)
    }
    // Preserve the original face, silhouette and held weapons. Use the
    // wearable sprites as material masks within the pre-drawn costume.
    body.blit(dst, 0, 0, false);
    let mut mask = [0; WIDTH * HEIGHT];
    let target = dst;
    let dst = &mut mask;
    if let Some(p) = get(3) {
        p.blit(dst, 0, 38, false)
    }
    if let Some(b) = get(4) {
        b.blit(dst, -7, 55 - b.h as i32, false);
        b.blit(dst, 7, 53 - b.h as i32, false)
    }
    if let Some(a) = get(1) {
        a.blit(dst, 0, 28, false)
    }
    if let Some(n) = get(9) {
        n.blit(dst, 1, 29, false)
    }
    if let Some(h) = get(0) {
        h.blit(dst, 2, 18 - h.h as i32, false)
    }
    if let Some(e) = get(12) {
        e.blit(dst, -6, 23, false)
    }
    if let Some(t) = get(13) {
        t.blit(dst, 4, 39, false)
    }
    let strike = i32::from(attack);
    if let Some(w) = get(5) {
        let x = 8 + w.w as i32 * 35 / 100;
        w.blit(dst, x + strike, 41 - w.h as i32 * 84 / 100 - strike, false)
    }
    if let Some(g) = get(2) {
        g.blit(dst, -9, 35, false);
        g.blit(dst, 9, 34, true)
    }
    if let Some(o) = get(6) {
        if class == 1 {
            o.blit(dst, -9 - o.w as i32 / 3, 42 - o.h as i32 * 84 / 100, true)
        } else {
            o.blit(dst, -12, 41 - o.h as i32 / 2, false)
        }
    }
    // Rings sit on the exposed cuff and shield boss respectively.
    if let Some(r) = get(10) {
        r.blit(dst, 9, 39, false)
    }
    if let Some(r) = get(11) {
        r.blit(dst, -11, 40, true)
    }
    for (j, row) in body.p.chunks_exact(body.w * 4).enumerate() {
        for (i, px) in row.chunks_exact(4).enumerate() {
            if px[3] == 0 {
                continue;
            }
            let x = i + (WIDTH - body.w) / 2;
            let k = j * WIDTH + x;
            if mask[k] == 0 || (14..27).contains(&j) && (40..68).contains(&x) {
                continue;
            }
            let p = target[k].to_le_bytes();
            let m = mask[k].to_le_bytes();
            if p[0].max(p[1]).max(p[2]) < 60 {
                continue;
            }
            let mix = |v: u8, c: u8| ((u16::from(v) * 3 + u16::from(c)) / 4) as u8;
            target[k] =
                u32::from_le_bytes([mix(p[0], m[0]), mix(p[1], m[1]), mix(p[2], m[2]), 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(class: u8, look: u8, gear: &Gear) -> Frame {
        let mut dst = [0; WIDTH * HEIGHT];
        compose(&mut dst, class, look, gear, 0);
        dst
    }
    fn fingerprint(data: &[u32]) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        data.hash(&mut h);
        h.finish()
    }
    #[test]
    fn every_slot_has_eleven_independent_looks() {
        for class in 0..4 {
            for slot in 0..15 {
                let mut gear = [Some((2, 7, 0)); 15];
                gear[slot] = None;
                let original = frame(class, 0, &gear);
                let mut images = std::collections::HashSet::from([fingerprint(&original)]);
                let mut icons = std::collections::HashSet::new();
                for plus in 0..=10 {
                    gear[slot] = Some((2, plus, 0));
                    let pixels = frame(class, 0, &gear);
                    assert!(
                        images.insert(fingerprint(&pixels)),
                        "unchanged slot {slot} +{plus} class {class}"
                    );
                    assert!(
                        icons.insert(fingerprint(&icon(class, slot as u8, plus, 0, 0))),
                        "duplicate icon {slot} +{plus}"
                    );
                }
                gear[slot] = None;
                assert!(frame(class, 0, &gear) == original);
            }
        }
    }
    #[test]
    fn classic_attacks_match_all_sixteen_looks() {
        let mut poses = std::collections::HashSet::new();
        for look in 0..4 {
            for class in 0..4 {
                for tick in [0, 128] {
                    let mut pixels = [0; WIDTH * HEIGHT];
                    compose(&mut pixels, class, look, &[None; 15], tick);
                    assert!(poses.insert(fingerprint(&pixels)));
                    assert!(pixels.iter().filter(|v| **v != 0).count() > 700);
                }
            }
        }
    }
    #[test]
    fn bodies_and_time_are_deterministic() {
        let mut ids = std::collections::HashSet::new();
        for look in 0..4 {
            for class in 0..4 {
                assert!(ids.insert(fingerprint(&frame(class, look, &[None; 15]))));
                let mut a = [0; WIDTH * HEIGHT];
                let mut b = a;
                compose(&mut a, class, look, &[Some((6, 10, 3)); 15], 2);
                compose(&mut b, class, look, &[Some((6, 10, 3)); 15], 2);
                assert!(a == b);
            }
        }
    }
}
