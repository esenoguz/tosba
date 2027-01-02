//! Voice companions. Only the existing UI heartbeat drives these passive windows.
use super::*;
mod battle;
mod conversation;
mod equipment;
mod motion;
mod stage;
mod travel;
pub(super) mod unique;
use motion::Fx;
use settings::Settings;
use std::time::{Duration, Instant};

const LIFE: Duration = Duration::from_secs(3);
const EXIT: Duration = Duration::from_millis(1350);
const CLEAR: u32 = 0x010103;
const W: i32 = 190;
const H: i32 = 168;
const SPRITE: i32 = 64;
// Tick only the open lid and its short firework, then reuse the cached surface.
fn burst(pixels: &mut [u32], frame: u8) {
    if !(1..=13).contains(&frame) {
        return;
    }
    let mut dot = |x: i32, y: i32, color: u32| {
        if (0..W - 1).contains(&x) && (0..H - 1).contains(&y) {
            let k = (y * W + x) as usize;
            pixels[k..k + 2].fill(color);
            pixels[k + W as usize..k + W as usize + 2].fill(color);
        }
    };
    let t = i32::from(frame);
    for (cx, cy, delay) in [(W / 2, 23, 0), (W / 2 - 54, 29, 2), (W / 2 + 55, 25, 3)] {
        let age = t - delay;
        if age <= 0 {
            continue;
        }
        if age <= 3 {
            for j in 0..6 {
                dot(
                    W / 2 + (cx - W / 2) * age / 3,
                    H - 24 + (cy - H + 24) * age / 3 + j,
                    0xffffd975,
                );
            }
        } else if age <= 11 {
            let r = age - 3;
            for k in 0..16 {
                let angle = (k as f32 + delay as f32 * 0.22) * std::f32::consts::TAU / 16.;
                let (dy, dx) = angle.sin_cos();
                for trail in 0..3 {
                    let radius = (r * (if k % 2 == 0 { 6 } else { 4 }) - trail * 2) as f32;
                    let color =
                        [0xffffdc65, 0xff54f2d0, 0xfffb89ca, 0xffb0a0ff][(k + delay) as usize % 4];
                    dot(
                        cx + (radius * dx) as i32,
                        cy + (radius * dy) as i32 + r * r / 4,
                        if trail == 0 && r < 5 {
                            0xfffffaf1
                        } else if trail > 0 || r > 6 {
                            (color >> 1 & 0x007f7f7f) | 0xff000000
                        } else {
                            color
                        },
                    );
                }
            }
        }
    }
}
fn open_frame(start: Instant, now: Instant) -> u8 {
    1 + (now.saturating_duration_since(start).as_millis() / 92).min(13) as u8
}
#[test]
fn chest_burst_stops_and_keeps_bounds() {
    let start = Instant::now();
    let mut buf = vec![0u32; (W * H) as usize];
    for i in 1..=13 {
        burst(&mut buf, i);
    }
    assert!(buf.iter().any(|x| *x != 0));
    buf.fill(0);
    burst(&mut buf, open_frame(start, start + Duration::from_secs(2)));
    assert!(buf.iter().all(|x| *x == 0));
}

#[derive(Default)]
pub(super) struct Crew {
    arena: battle::Arena,
    boxes: Vec<Actor>,
    expanded: Option<i64>,
    reward: Option<(Actor, Instant)>,
    pub(super) loot_class: u8,
    pressed: Option<(HWND, Instant)>,
    ground_frame: Option<(RECT, bool, bool)>,
    monitor_dpi: i32,
    trip: travel::Trip,
    muted_warning: u64,
    scene: Option<crate::wire::Scene>,
    visits: Vec<(crate::wire::Scene, Actor)>,
    actors: Vec<Actor>,
    secret: Option<conversation::Whisper>,
    pulses: std::collections::HashMap<String, conversation::Pulse>,
    surface: Option<Surface>,
    last: Option<Instant>,
    bounds: Option<(MONITORINFO, Instant)>,
    preview_until: Option<Instant>,
    trial: Option<u8>,
    clock: Option<(u64, Instant)>,
    foreground: HWND,
    visibility: Visibility,
}

#[derive(Default)]
struct Visibility {
    held: bool,
    inverted: [bool; 2],
}
impl Visibility {
    fn hidden(&mut self, full: bool, hide_full: bool, down: bool) -> bool {
        let slot = &mut self.inverted[full as usize];
        if down && !self.held {
            *slot = !*slot;
        }
        self.held = down;
        *slot ^ (full && hide_full)
    }
}
struct Actor {
    unique: Option<crate::game::UniqueDrop>,
    name: String,
    local: bool,
    skin: usize,
    projected: Option<(i32, i32, i32)>,
    window: HWND,
    seed: u32,
    x: i32,
    origin: i32,
    returning: bool,
    since: u64,
    arrival: Instant,
    departure: Option<Instant>,
    bubble: Option<(String, Instant)>,
    excluded: bool,
    previous: Option<Paint>,
    loot: Option<(i64, u32)>,
    contents: Option<Vec<Option<crate::game::Loot>>>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Paint {
    rpg: battle::Layer,
    act: stage::Act,
    fx: Fx,
    level: u8,
    phase: u8,
    frame: usize,
    left: bool,
    talk: bool,
    names: bool,
    width: i32,
    dy: i32,
    opacity: u8,
}
impl Actor {
    fn label(&self) -> &str {
        if self.local { "" } else { &self.name }
    }
    fn new(name: &str, local: bool, used: &[Actor], now: Instant) -> Self {
        let seed = name
            .bytes()
            .fold(2166136261u32, |a, b| (a ^ b as u32).wrapping_mul(16777619));
        let skin = (0..10)
            .map(|i| (seed as usize % 10 + i) % 10)
            .find(|&i| !used.iter().any(|a| a.skin == i && a.departure.is_none()))
            .unwrap_or(0);
        Self {
            name: name.to_owned(),
            local,
            skin,
            projected: None,
            seed,
            window: null_mut(),
            x: i32::MIN,
            origin: i32::MIN,
            returning: false,
            since: 0,
            arrival: now,
            departure: None,
            bubble: None,
            excluded: false,
            previous: None,
            unique: None,
            loot: None,
            contents: None,
        }
    }
    fn pose(&self, now: Instant, talk: bool, names: bool, width: i32) -> Paint {
        let (dy, opacity) = if let Some(start) = self.departure {
            let t = (now.duration_since(start).as_secs_f32() / EXIT.as_secs_f32()).min(1.);
            ((116. * t * t - 49. * t) as i32, (255. * (1. - t * t)) as u8)
        } else {
            let t = (now.duration_since(self.arrival).as_secs_f32() / 0.85).min(1.);
            (
                (22. * (1. - t).powi(2) - 2. * (t * std::f32::consts::PI).sin()) as i32,
                255,
            )
        };
        Paint {
            rpg: Default::default(),
            act: Default::default(),
            frame: 0,
            fx: Fx::None,
            level: 0,
            phase: 0,
            left: false,
            talk,
            names,
            width,
            dy,
            opacity,
        }
    }
    unsafe fn create(&mut self) -> bool {
        if self.window.is_null() {
            self.window = CreateWindowExW(
                WS_EX_LAYERED
                    | if self.local && (self.loot.is_some() || !self.name.is_empty()) {
                        0
                    } else {
                        WS_EX_TRANSPARENT
                    }
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Tosba"),
                WS_POPUP
                    | if self.local && (self.loot.is_some() || !self.name.is_empty()) {
                        0x100 /* SS_NOTIFY */
                    } else {
                        0
                    },
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if self.window.is_null() {
                return false;
            }
            // Desktop streaming tools need the default display affinity. Tosba sharing is handled in update().
        }
        true
    }
}
impl Drop for Actor {
    fn drop(&mut self) {
        if !self.window.is_null() {
            unsafe {
                DestroyWindow(self.window);
            }
        }
    }
}

// One reusable DIB for the entire room. Windows retains the last image of each window.
fn sprite_dpi(percent: u16, monitor: i32) -> i32 {
    if percent == 0 {
        monitor.clamp(96, 384)
    } else {
        (i32::from(percent) * 96 / 100).clamp(96, 384)
    }
}
struct Surface {
    dpi: i32,
    origin: i32,
    enlarged: Option<Box<Surface>>,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    fonts: Fonts,
}
impl Surface {
    unsafe fn new() -> Option<Self> {
        Self::allocate(W, H)
    }
    unsafe fn allocate(width: i32, height: i32) -> Option<Self> {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        canvas(dc, 96);
        Some(Self {
            dpi: 96,
            origin: 0,
            enlarged: None,
            dc,
            bmp,
            old,
            bits: bits.cast(),
            fonts: Fonts::new(96),
        })
    }
    unsafe fn scale(&mut self, dpi: i32, origin: i32) -> bool {
        self.origin = origin;
        if self.dpi == dpi {
            return false;
        }
        self.enlarged = if dpi == 96 {
            None
        } else {
            Self::allocate(scaled(W, dpi), scaled(H, dpi)).map(Box::new)
        };
        self.dpi = if self.enlarged.is_some() { dpi } else { 96 };
        true
    }
    fn top_left(&self, x: i32, bottom: i32) -> POINT {
        POINT {
            x: self.origin + scaled(x - self.origin, self.dpi) - scaled(W, self.dpi) / 2,
            y: bottom - scaled(H, self.dpi),
        }
    }
    unsafe fn paint_loot(&mut self, count: u32, frame: u8) {
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(self.bits, (W * H) as usize);
        pixels.fill(0);
        let rows = [
            "  ############  ",
            " #yyooooooooyy# ",
            "#ygbrbbbbbbbrgy#",
            "#ogbrbbbbbbbrgo#",
            "#yggooooooooggy#",
            "#gggggyyyyggggg#",
            "######gyyg######",
            "#ygrrrg##grrrgy#",
            "#ogrbbgyygrbrgo#",
            "#ygrrrrrrrrrrgy#",
            "#gggooooooooggg#",
            " ############## ",
        ];
        let open = usize::from(frame.min(3)) * 3;
        if open > 0 {
            for y in H as usize - 14 - open..H as usize - 11 {
                let k = y * W as usize + W as usize / 2 - 13;
                pixels[k..k + 26].fill(if y % 2 == 0 { 0xffffe882 } else { 0xffffb931 });
            }
        }
        for (j, row) in rows.iter().enumerate() {
            for (i, c) in row.bytes().enumerate() {
                let rgb = match c {
                    b'#' => 0x241630,
                    b'y' => 0xfff4ac,
                    b'g' => 0xffbe39,
                    b'o' => 0xb45a19,
                    b'b' => 0xe26936,
                    b'r' => 0x892c28,
                    _ => continue,
                };
                for dy in 0..2 {
                    let k = (H as usize - 24 + 2 * j + dy - if j < 6 { open } else { 0 })
                        * W as usize
                        + W as usize / 2
                        - 16
                        + 2 * i;
                    pixels[k..k + 2].fill(0xff000000 | rgb);
                }
            }
        }
        burst(pixels, frame);
        if count > 1 {
            let r = rect(W / 2 - 18, H - 43, 36, 18);
            panel(self.dc, r, rgb(0x242130), 6);
            draw(
                self.dc,
                self.fonts.small,
                TEXT,
                &format!("×{count}"),
                r,
                LINE_TEXT | DT_CENTER,
            );
            GdiFlush();
            for p in &mut pixels[((H - 43) * W) as usize..((H - 24) * W) as usize] {
                if *p != 0 {
                    *p |= 0xff000000;
                }
            }
        }
    }
    unsafe fn paint_prizes(&mut self, rows: &[Option<crate::game::Loot>], class: u8) {
        use crate::game::{CHESTS, Loot};
        for (i, row) in rows.iter().take(5).enumerate() {
            let Some(row) = row else { continue };
            let y = H - 27 - 26 * (i as i32 + 1);
            let bg = 0x191c29;
            let (label, tint) = match row {
                Loot::Gold(n) => (format!("{n} altın"), rgb(0xffcf59)),
                Loot::Gems(n) => (format!("{n} kristal"), MINT),
                Loot::Chest(t) => (
                    format!("{} sandık", CHESTS[*t as usize]),
                    adventure::TINT[*t as usize],
                ),
                Loot::Gear(it) => (
                    format!("{} · +{} {}", it.class_name(), it.plus, it.name()),
                    adventure::TINT[it.rarity as usize],
                ),
            };
            panel(self.dc, rect(1, y, W - 2, 24), rgb(bg), 7);
            panel(self.dc, rect(2, y + 5, 3, 14), tint, 2);
            match row {
                Loot::Gear(it) => item_icon(self.dc, class, it, 6, y + 1, 22, bg),
                Loot::Gold(_) => {
                    panel(self.dc, rect(9, y + 3, 17, 17), rgb(0xd87c25), 9);
                    panel(self.dc, rect(10, y + 4, 14, 14), tint, 7);
                    panel(self.dc, rect(15, y + 7, 4, 8), rgb(0xfff9b3), 2);
                }
                Loot::Chest(_) => {
                    panel(self.dc, rect(8, y + 5, 18, 14), rgb(0xaa5330), 3);
                    panel(self.dc, rect(8, y + 10, 18, 2), tint, 0);
                    panel(self.dc, rect(15, y + 9, 4, 6), tint, 1);
                }
                Loot::Gems(_) => {
                    for j in 0i32..17 {
                        let w = 8 - (8 - j).abs();
                        panel(
                            self.dc,
                            rect(17 - w, y + 3 + j, w * 2 + 1, 1),
                            if j < 6 { TEXT } else { MINT },
                            0,
                        );
                    }
                }
            }
            draw(
                self.dc,
                self.fonts.small,
                tint,
                &label,
                rect(32, y, W - 35, 24),
                LINE_TEXT,
            );
        }
        GdiFlush();
        for px in std::slice::from_raw_parts_mut(self.bits, (W * (H - 24)) as usize) {
            if *px != 0 {
                *px |= 0xff000000;
            }
        }
    }
    unsafe fn paint(&mut self, a: &Actor, mut p: Paint) {
        if let Some(drop) = &a.unique {
            self.unique_card(drop, p.phase);
            return;
        }
        if let Some((_, count)) = a.loot {
            self.paint_loot(if a.contents.is_some() { 1 } else { count }, p.phase);
            if p.phase >= 5
                && let Some(rows) = &a.contents
            {
                self.paint_prizes(rows, a.skin as u8);
            }
            return;
        }
        let dc = self.dc;
        let mid = W / 2;
        let width = p.width.min(W) - 4;
        let base = H - SPRITE + p.dy;
        let label = if p.rpg.in_formation() {
            base - 8
        } else {
            (base
                + if matches!(p.frame, 4 | 7 | 10 | 11 | 13) {
                    7
                } else {
                    -4
                })
            .max(72)
        };
        GdiFlush();
        std::slice::from_raw_parts_mut(self.bits, (W * H) as usize).fill(CLEAR);
        if let Some(name) = p.rpg.enemy_name() {
            let r = rect(
                mid - 82,
                base - if p.rpg.world_boss() { 72 } else { 60 },
                164,
                19,
            );
            draw(dc, self.fonts.small, TEXT, name, r, LINE_TEXT | DT_CENTER);
        } else if !a.local && (p.names || p.talk) {
            let n = width.min((a.label().chars().count() as i32 * 9 + 24).clamp(52, 144));
            let r = rect(mid - n / 2, label - 20, n, 20);
            panel(
                dc,
                r,
                if p.talk {
                    rgb(match p.level {
                        3 => 0xb83145,
                        1 => 0x35649a,
                        _ => 0x16744f,
                    })
                } else if a.local {
                    BRAND
                } else {
                    DEEP
                },
                9,
            );
            draw(
                dc,
                self.fonts.small,
                if p.talk || a.local {
                    TEXT
                } else {
                    rgb(0xe0e3ec)
                },
                a.label(),
                rect(r.left + 4, r.top, n - 8, 20),
                LINE_TEXT | DT_CENTER,
            );
        }
        if let Some((text, _)) = &a.bubble {
            let flags = DT_WORDBREAK | DT_CENTER | DT_END_ELLIPSIS | DT_EDITCONTROL;
            let h = draw(
                dc,
                self.fonts.small,
                TEXT,
                text,
                rect(0, 0, width - 16, 52),
                DT_WORDBREAK | DT_CALCRECT,
            )
            .clamp(17, if label < 90 { 34 } else { 51 });
            let bottom = label
                - if !a.local && (p.names || p.talk) {
                    28
                } else {
                    6
                };
            let r = rect(mid - width / 2, bottom - h - 10, width, h + 10);
            panel(dc, r, rgb(0xf5f6ff), 10);
            for i in 0..6 {
                panel(
                    dc,
                    rect(mid - 6 + i, bottom - 1 + i, 12 - i * 2, 1),
                    rgb(0xf5f6ff),
                    0,
                );
            }
            draw(
                dc,
                self.fonts.small,
                DEEP,
                text,
                rect(r.left + 8, r.top + 5, width - 16, h),
                flags,
            );
        }
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(self.bits, (W * H) as usize);
        for c in pixels.iter_mut() {
            *c = if *c == CLEAR { 0 } else { *c | 0xff000000 };
        }
        if p.rpg.behind(pixels, p.left, base) {
            return;
        }
        if !p.rpg.costume && !p.rpg.in_formation() {
            p.rpg.preview(a.skin);
        }
        p.rpg.dress(pixels, p.left, base);
        p.rpg.front(pixels, p.left, base);
        motion::effects(pixels, p, base, a.skin);
        stage::props(pixels, p, base);
    }
    unsafe fn present(
        &mut self,
        a: &mut Actor,
        p: Paint,
        old: i32,
        resized: bool,
        sharing: bool,
        bottom: i32,
    ) {
        if sharing != a.excluded {
            if !a.create() {
                return;
            }
            let affinity = if sharing {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_NONE
            };
            if SetWindowDisplayAffinity(a.window, affinity) == 0 {
                ShowWindow(a.window, SW_HIDE);
                a.previous = None;
                return;
            }
            a.excluded = sharing;
            a.previous = None;
        }
        if a.previous != Some(p)
            || old != a.x
            || resized
            || a.window.is_null()
            || IsWindowVisible(a.window) == 0
        {
            if !resized
                && a.previous == Some(p)
                && !a.window.is_null()
                && IsWindowVisible(a.window) != 0
            {
                SetWindowPos(
                    a.window,
                    HWND_TOPMOST,
                    self.top_left(a.x, bottom).x,
                    self.top_left(a.x, bottom).y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                );
            } else if self.render(a, p, bottom, true) {
                a.previous = Some(p);
            }
        }
    }
    unsafe fn render(&mut self, a: &mut Actor, p: Paint, bottom: i32, show: bool) -> bool {
        if !a.create() {
            return false;
        }
        self.paint(a, p);
        let alpha = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: p.opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE {
            cx: scaled(W, self.dpi),
            cy: scaled(H, self.dpi),
        };
        let dc = if let Some(large) = &self.enlarged {
            SetStretchBltMode(large.dc, COLORONCOLOR as i32);
            if StretchBlt(
                large.dc, 0, 0, size.cx, size.cy, self.dc, 0, 0, W, H, SRCCOPY,
            ) == 0
            {
                return false;
            }
            large.dc
        } else {
            self.dc
        };
        let ok = UpdateLayeredWindow(
            a.window,
            null_mut(),
            &self.top_left(a.x, bottom),
            &size,
            dc,
            &POINT::default(),
            0,
            &alpha,
            ULW_ALPHA,
        ) != 0;
        if ok && show && (IsWindowVisible(a.window) == 0 || a.previous.is_none()) {
            return SetWindowPos(
                a.window,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            ) != 0;
        }
        ok
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

pub(super) fn mob_tile(id: u8) -> usize {
    crate::game::MOBS
        .get(id as usize)
        .map_or(0, |m| m.1 as usize)
}
fn monster_art(tile: usize) -> &'static [u8] {
    const BYTES: usize = 64 * 64 * 4;
    static ATLAS: &[u8; crate::game::MOBS.len() * BYTES] = include_bytes!("../iso-beasts.bgra");
    &ATLAS[tile * BYTES..(tile + 1) * BYTES]
}

fn in_call(members: &[Member], me: Option<&str>) -> bool {
    members
        .iter()
        .any(|m| m.voice && Some(m.name.as_str()) == me)
}
impl Crew {
    pub(super) fn bounds_changed(&mut self) {
        self.bounds = None;
        self.trip = Default::default();
        self.last = None;
    }
    pub(super) fn reset(&mut self) {
        *self = Self {
            clock: self.clock,
            ..Self::default()
        };
    }
    pub(super) fn clock(&mut self, ms: u64, stamp: Instant) {
        self.clock = Some((ms, stamp));
    }
    fn time(&self, now: Instant) -> u64 {
        self.clock.map_or_else(
            || {
                self.actors
                    .first()
                    .map_or(0, |a| now.duration_since(a.arrival).as_millis() as u64)
            },
            |(ms, stamp)| ms.saturating_add(now.duration_since(stamp).as_millis() as u64),
        )
    }
    pub(super) fn cancel_trial(&mut self) {
        self.trial = None;
        self.preview_until = None;
        self.visibility = Visibility::default();
    }
    pub(super) fn try_skin(&mut self, id: u8) {
        self.locate();
        self.trial = Some(id.min(9));
    }
    fn sync(&mut self, members: &[Member], me: Option<&str>, now: Instant) {
        let joined = in_call(members, me);
        self.actors
            .retain(|a| a.departure.is_none_or(|t| now.duration_since(t) < EXIT));
        for a in &mut self.actors {
            if joined && members.iter().any(|m| m.voice && m.name == a.name) {
                if a.departure.take().is_some() {
                    a.arrival = now;
                    a.previous = None;
                }
            } else if a.departure.is_none() {
                a.origin = a.x;
                a.departure = Some(now);
                a.bubble = None;
                a.previous = None;
            }
            if a.bubble.as_ref().is_some_and(|(_, until)| now >= *until) {
                a.bubble = None;
                a.previous = None;
            }
        }
        if !joined {
            return;
        }
        for m in members.iter().filter(|m| m.voice).take(10) {
            if self.actors.iter().any(|a| a.name == m.name) {
                continue;
            }
            if self.actors.len() >= 10 {
                if let Some(i) = self.actors.iter().position(|a| a.departure.is_some()) {
                    self.actors.remove(i);
                } else {
                    break;
                }
            }
            self.actors.push(Actor::new(
                &m.name,
                Some(m.name.as_str()) == me,
                &self.actors,
                now,
            ));
        }
        // Use server roster order even when the local user joined last.
        self.actors.sort_by_key(|a| {
            members
                .iter()
                .position(|m| m.voice && m.name == a.name)
                .unwrap_or(usize::MAX)
        });
        let mut used = [false; 10];
        for m in members.iter().filter(|m| m.voice) {
            if let Some(id) = m.skin.filter(|&id| id < 10) {
                used[id as usize] = true;
            }
        }
        for a in self.actors.iter_mut().filter(|a| a.departure.is_none()) {
            let Some(m) = members.iter().find(|m| m.name == a.name) else {
                continue;
            };
            a.since = m.voice_since;
            let selected = m
                .skin
                .filter(|&x| x < 10)
                .map(usize::from)
                .unwrap_or_else(|| {
                    (0..10)
                        .map(|i| (a.seed as usize + i) % 10)
                        .find(|&i| !used[i])
                        .unwrap_or(0)
                });
            used[selected] = true;
            let skin = if a.local {
                self.trial.map_or(selected, usize::from)
            } else {
                selected
            };
            if a.skin != skin {
                a.skin = skin;
                a.previous = None;
            }
        }
    }
    pub(super) fn message(&mut self, members: &[Member], me: Option<&str>, name: &str, text: &str) {
        let s = settings::get();
        if !s.crew || !s.crew_chat {
            return;
        }
        let now = Instant::now();
        if in_call(members, me) {
            self.sync(members, me, now);
        } else if me != Some(name) {
            return;
        }
        if self.secret.as_ref().is_some_and(|w| w.involves(name)) {
            self.secret = None;
        }
        self.say(name, text, now);
    }
    fn say(&mut self, name: &str, text: &str, now: Instant) {
        if let Some(a) = self
            .actors
            .iter_mut()
            .find(|a| a.name == name && a.departure.is_none())
        {
            let mut body: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some((idx, _)) = body.char_indices().nth(100) {
                body.truncate(idx);
                body.push('…');
            }
            a.bubble = Some((body, now + LIFE));
            a.previous = None;
            self.last = None;
        }
    }
    pub(super) fn locate(&mut self) {
        self.trial = None;
        self.preview_until = Some(Instant::now() + Duration::from_secs(8));
        self.last = None;
        self.bounds = None;
        for a in &mut self.actors {
            if a.local {
                a.x = i32::MIN;
            }
            a.previous = None;
        }
    }
    pub(super) unsafe fn hero_click(&mut self, window: HWND, msg: u32, now: Instant) -> bool {
        if window.is_null()
            || !self
                .actors
                .iter()
                .any(|a| a.local && a.window == window && a.departure.is_none())
        {
            self.pressed = None;
            return false;
        }
        let double = msg == WM_LBUTTONDBLCLK
            || self.pressed.is_some_and(|(hwnd, t)| {
                window == hwnd
                    && now.saturating_duration_since(t).as_millis() <= GetDoubleClickTime() as u128
            });
        self.pressed = if double { None } else { Some((window, now)) };
        double
    }
    pub(super) fn loot_click(&self, window: HWND) -> Option<i64> {
        if window.is_null() {
            return None;
        }
        self.boxes
            .iter()
            .find(|a| a.window == window)
            .and_then(|a| a.loot.map(|v| v.0))
    }
    pub(super) fn show_reward(&mut self, it: crate::game::Item, class: u8) {
        let now = Instant::now();
        let mut a = Actor::new("", false, &[], now);
        a.loot = Some((-1, 1));
        a.skin = class as usize;
        a.contents = Some(vec![Some(crate::game::Loot::Gear(it))]);
        self.reward = Some((a, now));
    }
    pub(super) unsafe fn choose_loot(&mut self, id: i64, lp: LPARAM) -> Option<crate::game::Cmd> {
        let dpi = self.surface.as_ref()?.dpi;
        let y = (lp >> 16) as i16 as i32 * 96 / dpi;
        let a = self
            .boxes
            .iter_mut()
            .find(|a| a.loot.is_some_and(|(k, _)| k == id))?;
        if y >= H - 25 {
            self.expanded = if self.expanded == Some(id) {
                None
            } else {
                a.contents = None;
                a.previous = None;
                Some(id)
            };
            self.last = None;
            SetWindowPos(
                a.window,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
            return None;
        }
        if a.previous.is_none_or(|p| p.phase < 5) {
            return None;
        }
        let index = (H - 28 - y) / 26;
        if self.expanded == Some(id) && a.contents.as_ref()?.get(index as usize)?.is_some() {
            return Some(crate::game::Cmd::Collect(id, index as u8));
        }
        None
    }
    pub(super) unsafe fn draw_ground(&mut self, ground: &[crate::game::GroundLoot]) {
        let Some((area, sharing, resized)) = self.ground_frame.take() else {
            return;
        };
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        if self
            .reward
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(4))
        {
            self.reward = None;
        }
        if let Some((a, _)) = &mut self.reward {
            let old = a.x;
            a.x = area.left + (area.right - area.left) * 3 / 4;
            let mut p = a.pose(Instant::now(), false, false, W);
            p.phase = open_frame(a.arrival, Instant::now());
            p.opacity = 255;
            p.dy = 0;
            surface.present(a, p, old, resized, sharing, area.bottom);
        }
        if !ground.iter().any(|b| Some(b.id) == self.expanded) {
            self.expanded = None;
        }
        self.boxes.retain(|a| {
            ground
                .iter()
                .any(|b| a.loot.is_some_and(|(id, _)| id == b.id))
        });
        for b in ground {
            let now = Instant::now();
            let idx = self
                .boxes
                .iter()
                .position(|a| a.loot.is_some_and(|(id, _)| id == b.id))
                .unwrap_or_else(|| {
                    self.boxes.push(Actor::new("", true, &[], now));
                    self.boxes.len() - 1
                });
            let a = &mut self.boxes[idx];
            let rows = (self.expanded == Some(b.id)).then_some(&b.contents);
            if a.contents.as_ref() != rows || a.skin != self.loot_class as usize {
                if rows.is_some() && a.contents.is_none() {
                    a.arrival = now;
                }
                a.contents = rows.cloned();
                a.skin = self.loot_class as usize;
                a.previous = None;
            }
            if a.loot != Some((b.id, b.count)) {
                a.loot = Some((b.id, b.count));
                a.previous = None;
            }
            let old = a.x;
            a.x = area.left + (area.right - area.left) * i32::from(b.position) / 1000;
            if a.contents.is_some() && area.right - area.left >= W {
                a.x = a.x.clamp(area.left + W / 2, area.right - W / 2);
            }
            let mut p = a.pose(now, false, false, W);
            if a.contents.is_some() {
                p.phase = open_frame(a.arrival, now);
            }
            p.opacity = 255;
            p.dy = 0;
            surface.present(a, p, old, resized, sharing, area.bottom);
        }
    }
    pub(super) unsafe fn update(
        &mut self,
        owner: HWND,
        members: &[Member],
        me: Option<&str>,
        s: &Settings,
    ) {
        let now = Instant::now();
        self.ground_frame = None;
        let sharing = members
            .iter()
            .any(|m| m.sharing && Some(m.name.as_str()) == me);
        if !s.crew && !s.rpg {
            if !self.actors.is_empty()
                || self.preview_until.is_some()
                || self.surface.is_some()
                || !self.pulses.is_empty()
                || self.secret.is_some()
            {
                self.reset();
            }
            return;
        }
        let voice = in_call(members, me);
        self.arena.advance(self.time(now));
        let solo = self.arena.context(voice, s.rpg) && (s.rpg || s.crew);
        let down = (voice || solo)
            && (1..=254).contains(&s.crew_key)
            && GetAsyncKeyState(s.crew_key as i32) < 0;
        if self.preview_until.is_some_and(|end| now >= end) && !voice && !solo {
            self.reset();
            return;
        }
        if down != self.visibility.held {
            self.last = None;
            self.preview_until = None;
        }
        let preview = self.preview_until.is_some_and(|end| now < end);
        if !preview {
            self.preview_until = None;
            self.trial = None;
        }
        // A local preview never joins voice, starts audio or changes the server roster.
        let demo;
        let members = if (preview || solo) && !voice {
            let Some(name) = me else {
                self.reset();
                return;
            };
            demo = [Member {
                skin: members
                    .iter()
                    .find(|m| Some(m.name.as_str()) == me)
                    .and_then(|m| m.skin),
                watcher: None,
                seat: (0, 0),
                server_muted: false,
                deafened: false,
                protected: false,
                voice_rights: Default::default(),
                presence: Default::default(),
                voice_since: 0,
                name: name.to_owned(),
                voice: true,
                voice_channel: 0,
                muted: true,
                speaking: false,
                sharing: false,
                path: None,
            }];
            &demo[..]
        } else {
            members
        };
        if me.is_none() || (!in_call(members, me) && self.actors.is_empty()) {
            if !self.actors.is_empty() || self.surface.is_some() {
                self.reset()
            }
            return;
        }
        self.sync(members, me, now);
        if self.actors.is_empty() {
            self.reset();
            return;
        }
        let elapsed = self
            .last
            .map_or(Duration::ZERO, |last| now.duration_since(last));
        let transition = self.actors.iter().any(|a| {
            a.departure.is_some() || now.duration_since(a.arrival) < Duration::from_millis(430)
        });
        if !transition
            && self.actors.iter().all(|a| a.excluded == sharing)
            && self.last.is_some()
            && elapsed < Duration::from_millis(105)
            && self
                .actors
                .iter()
                .all(|a| a.previous.is_some() || a.window.is_null())
        {
            return;
        }
        self.last = Some(now);
        let mut resized = false;
        let foreground = GetForegroundWindow();
        let changed = self.foreground != foreground;
        if (changed && !owner.is_null())
            || self
                .bounds
                .as_ref()
                .is_none_or(|(_, stamp)| now.duration_since(*stamp) > Duration::from_millis(500))
        {
            let (info, dpi) = self.trip.refresh(now, &s.sprite_monitor, owner);
            self.monitor_dpi = dpi;
            resized = self.bounds.is_none_or(|(old, _)| {
                old.rcWork.bottom != info.rcWork.bottom
                    || old.rcWork.left != info.rcWork.left
                    || old.rcWork.right != info.rcWork.right
            });
            self.bounds = Some((info, now));
        }
        let info = self.bounds.unwrap().0;
        let full = foreground != owner && fullscreen(foreground, info.rcMonitor);
        let mut area = if full { info.rcMonitor } else { info.rcWork };
        if changed {
            self.foreground = foreground;
            for a in &mut self.actors {
                a.previous = None;
            }
        }
        let hide = !preview && self.visibility.hidden(full, s.crew_fullscreen, down);
        if hide {
            self.arena.hide();
            self.visits.clear();
            self.boxes.clear();
            self.expanded = None;
            self.reward = None;
            for a in &mut self.actors {
                a.previous = None;
                if !a.window.is_null() && IsWindowVisible(a.window) != 0 {
                    ShowWindow(a.window, SW_HIDE);
                }
                a.bubble = None;
            }
            return;
        }
        let time = self.time(now);
        self.visits
            .retain(|(event, _)| s.crew && time < event.at + stage::duration(event.id));
        if self
            .scene
            .as_ref()
            .is_some_and(|s| time > s.at + stage::duration(s.id))
        {
            self.scene = None;
        }
        let start = self
            .actors
            .iter()
            .filter(|a| a.departure.is_none())
            .map(|a| a.since)
            .max()
            .unwrap_or(0);
        let ms = if self.clock.is_some() {
            time.saturating_sub(start)
        } else {
            time
        };
        if self.surface.is_none() {
            self.surface = Surface::new();
        }
        let Some(surface) = &mut self.surface else {
            return;
        };
        resized |= surface.scale(sprite_dpi(s.sprite_scale, self.monitor_dpi), area.left);
        area.right = area.left + (area.right - area.left) * 96 / surface.dpi;
        self.ground_frame = Some((area, sharing, resized));
        let count = self
            .actors
            .iter()
            .filter(|a| a.departure.is_none())
            .count()
            .max(1) as i32;
        let combat = self.arena.fighting();
        let excursion = self.trip.route(
            now,
            combat || preview || full,
            foreground,
            s.crew_fullscreen,
            s.sprite_scale,
        );
        self.arena
            .draw_enemy(time, &self.actors, area, sharing, resized, surface);
        let lane = (area.right - area.left) / count;
        let width = lane.clamp(72, W);
        self.pulses.retain(|name, _| {
            members
                .iter()
                .any(|m| m.voice && !m.muted && &m.name == name)
        });
        if !s.crew {
            self.secret = None;
            self.scene = None;
            self.pulses.clear();
        }
        let secret = self
            .secret
            .as_ref()
            .and_then(|w| w.scene(&self.actors, now));
        if secret.is_none() {
            self.secret = None;
        }
        let pair = secret
            .map(|w| w.pair)
            .or_else(|| conversation::partners(&self.actors, &self.pulses, time));
        let guest = if s.crew
            && count > 1
            && start > 0
            && self.clock.is_some()
            && ms < 4200
            && secret.is_none()
        {
            self.actors
                .iter()
                .rposition(|a| a.departure.is_none() && a.since == start)
        } else {
            None
        };
        let step = (elapsed.as_secs_f32().min(0.15) * if guest.is_some() { 128. } else { 155. })
            .round()
            .max(1.) as i32;
        for (i, a) in self.actors.iter_mut().enumerate() {
            if (!s.crew || !s.crew_chat) && a.bubble.take().is_some() {
                a.previous = None;
            }
            let talk = s.crew
                && members
                    .iter()
                    .any(|m| m.name == a.name && m.voice && m.speaking && !m.muted);
            let center = area.left + lane * i as i32 + lane / 2;
            let old = a.x;
            let mut p = a.pose(now, talk, s.crew_names, width);
            if a.departure.is_none() {
                if a.since != 0 && time.saturating_sub(a.since) > 450 {
                    p.opacity = 255;
                    p.dy = 0;
                }
                if let Some(guest) = guest {
                    a.greet(&mut p, ms, i, guest, center, lane, step);
                } else if s.crew {
                    a.sample(
                        ms,
                        i,
                        if pair.is_some() { 1 } else { count as usize },
                        center,
                        lane,
                        &mut p,
                    );
                    a.converse(
                        &mut p,
                        i,
                        center,
                        lane,
                        time,
                        pair,
                        self.pulses.get(&a.name),
                        step,
                        secret,
                    );
                }
            } else if a.x == i32::MIN {
                continue;
            }
            if let Some((scene, _)) = self
                .visits
                .iter()
                .find(|(scene, _)| time >= scene.at && scene.cast[0].0 == a.name)
            {
                let home = if old == i32::MIN { center } else { old };
                stage::perform(scene, time, a, &mut p, area.left, area.right, home);
            } else if let Some(scene) = &self.scene {
                stage::perform(scene, time, a, &mut p, area.left, area.right, center);
            }
            if a.departure.is_none() {
                let chatting = pair.is_some_and(|(first, second)| i == first || i == second);
                self.arena
                    .style(time, a, &mut p, area, guest.is_none() && !chatting);

                self.arena.social(
                    time,
                    a,
                    &mut p,
                    area,
                    guest.is_none() && !chatting,
                    i,
                    count,
                );
                if !combat && old != i32::MIN && !resized {
                    let delta = a.x - old;
                    if delta.abs() > step {
                        p.left = delta < 0;
                        p.rpg.walking = true;
                    }
                    a.x = old + delta.clamp(-step, step);
                }
                if a.local && self.trial.is_some() {
                    p.rpg.preview(a.skin);
                }
            } else {
                if let Some(previous) = a.previous {
                    p.rpg = previous.rpg;
                } else {
                    p.rpg.preview(a.skin);
                }
                p.rpg.depart(p.act);
            }
            if s.crew && a.local && time < self.muted_warning && a.departure.is_none() {
                p.act.id = 43;
                p.act.tick = (time / 125 % 16) as u8;
                p.act.role = 0;
                p.fx = Fx::Question;
            }
            let logical = a.x;
            let (visiting, projected) = travel::project(area, logical, excursion, &mut p);
            let (screen, bottom) = if visiting {
                (
                    self.trip.surface.as_mut().unwrap(),
                    excursion.unwrap().0.bottom,
                )
            } else {
                (&mut *surface, area.bottom)
            };
            let prior = a.projected.replace((projected, bottom, screen.dpi));
            a.x = projected;
            screen.present(
                a,
                p,
                prior.map_or(i32::MIN, |v| v.0),
                resized || prior.is_none_or(|v| v.1 != bottom || v.2 != screen.dpi),
                sharing,
                bottom,
            );
            a.x = logical;
        }
        for (scene, a) in &mut self.visits {
            if time < scene.at || self.actors.iter().any(|b| b.name == a.name) {
                if !a.window.is_null() {
                    ShowWindow(a.window, SW_HIDE);
                }
                continue;
            }
            let old = a.x;
            let home = area.left
                + ((area.right - area.left) as i64 * (200 + (a.seed % 601)) as i64 / 1000) as i32;
            let mut p = a.pose(now, false, s.crew_names, W);
            stage::perform(scene, time, a, &mut p, area.left, area.right, home);
            if let Some(f) = &scene.visitor {
                p.rpg.visitor(f);
            }
            if scene.id == 2 {
                p.opacity = p
                    .opacity
                    .min(((scene.at + stage::duration(2) - time) * 255 / 500).min(255) as u8);
            }
            surface.present(a, p, old, resized, sharing, area.bottom);
        }
    }
}
unsafe fn fullscreen(hwnd: HWND, monitor: RECT) -> bool {
    if hwnd.is_null() || hwnd == GetShellWindow() || monitor.right <= monitor.left {
        return false;
    }
    let mut r = RECT::default();
    let mut class = [0u16; 64];
    let n = GetClassNameW(hwnd, class.as_mut_ptr(), 64);
    if n > 0
        && matches!(
            String::from_utf16_lossy(&class[..n as usize]).as_str(),
            "WorkerW" | "Progman"
        )
    {
        return false;
    }
    let mut origin = POINT::default();
    if GetClientRect(hwnd, &mut r) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
        return false;
    }
    origin.x <= monitor.left
        && origin.y <= monitor.top
        && origin.x + r.right >= monitor.right
        && origin.y + r.bottom >= monitor.bottom
}
pub(super) unsafe fn hero_portrait(
    dc: HDC,
    a: &crate::game::Hero,
    class: u8,
    preview: Option<&crate::game::Item>,
    x: i32,
    y: i32,
    size: i32,
    bg: u32,
) {
    let mut gear = [None; 15];
    let class = preview.and_then(|it| it.class).unwrap_or(class);
    for obj in a
        .items
        .iter()
        .filter(|i| i.equipped && class == a.class)
        .chain(preview)
    {
        if let Some(slot) = gear.get_mut(obj.slot as usize) {
            *slot = Some((obj.rarity, obj.plus, obj.kind))
        }
    }
    if a.level == 0 && preview.is_none() {
        for slot in [1, 5, 8] {
            gear[slot] = Some((0, 1, 0))
        }
        if class == 1 {
            gear[6] = gear[5]
        }
    }
    let mut pixels = [bg; equipment::WIDTH * equipment::HEIGHT];
    equipment::compose(&mut pixels, class, a.look, &gear, 0);
    let wide = gear[8].is_some_and(|g| g.1 >= 7) || gear[14].is_some();
    let side = if wide { 80 } else { 68 };
    let h = size * 64 / side;
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: 40,
        biWidth: 96,
        biHeight: -64,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    StretchDIBits(
        dc,
        x,
        y + (size - h) / 2,
        size,
        h,
        (96 - side) / 2,
        0,
        side,
        64,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
pub(super) unsafe fn item_icon(
    dc: HDC,
    class: u8,
    obj: &crate::game::Item,
    x: i32,
    y: i32,
    size: i32,
    bg: u32,
) {
    let pixels = equipment::icon(obj.class.unwrap_or(class), obj.slot, obj.plus, obj.kind, bg);
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: 40,
        biWidth: 32,
        biHeight: -32,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    StretchDIBits(
        dc,
        x,
        y,
        size,
        size,
        0,
        0,
        32,
        32,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}

pub(super) unsafe fn portrait(dc: HDC, skin: usize, x: i32, y: i32, size: i32, bg: u32) {
    let hero = crate::game::Hero {
        look: (skin / 4) as u8,
        ..Default::default()
    };
    hero_portrait(dc, &hero, (skin % 4) as u8, None, x, y, size, bg);
}

pub(super) unsafe fn monster_portrait(dc: HDC, skin: usize, x: i32, y: i32, size: i32, bg: u32) {
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: 64,
        biHeight: -64,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let image = monster_art(skin);
    let (limits, _) = equipment::ground(skin + 16, 64, image);
    let mut buf = [0u32; 64 * 64];
    for (i, (dst, src)) in buf.iter_mut().zip(image.chunks_exact(4)).enumerate() {
        *dst = if src[3] == 0 || i / 64 >= limits[i % 64] as usize {
            bg
        } else {
            u32::from_le_bytes(src.try_into().unwrap())
        };
    }
    StretchDIBits(
        dc,
        x,
        y,
        size,
        size,
        0,
        0,
        64,
        64,
        buf.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    fn room() -> Vec<Member> {
        (0..10)
            .map(|i| Member {
                skin: None,
                watcher: None,
                seat: (0, 0),
                server_muted: false,
                deafened: false,
                protected: false,
                voice_rights: Default::default(),
                presence: Default::default(),
                voice_since: 0,
                name: format!("Oyuncu{i}"),
                voice: true,
                voice_channel: 0,
                muted: false,
                speaking: i == 2,
                sharing: false,
                path: None,
            })
            .collect()
    }
    #[test]
    fn private_replies_only_animate_active_partners() {
        let now = Instant::now();
        let mut c = Crew::default();
        let mut roster = room();
        roster[1].voice = false;
        c.sync(&roster, Some("Oyuncu0"), now);
        c.whisper(&roster, "Oyuncu0", "Oyuncu1", now);
        assert!(c.secret.is_none());
        c.whisper(&roster, "Oyuncu0", "Oyuncu2", now);
        let w = c.secret.as_ref().unwrap();
        let scene = w.scene(&c.actors, now).unwrap();
        assert_eq!(scene.pair, (0, 1));
        assert_eq!(scene.sender, 0);
        assert!(c.actors.iter().all(|a| a.bubble.is_none()));
        assert!(w.scene(&c.actors, now + Duration::from_secs(4)).is_none());
        c.actors[1].since += 1;
        assert!(w.scene(&c.actors, now).is_none());
    }
    #[test]
    fn local_sprite_alone_muted_and_with_friends() {
        let t = Instant::now();
        let mut c = Crew::default();
        let mut members = room();
        let me = Some("Oyuncu4");
        members[4].muted = true;
        c.sync(&members[4..5], me, t);
        assert_eq!(c.actors.len(), 1);
        let skin = c.actors[0].skin;
        assert_eq!(c.actors[0].label(), "");
        c.say("Oyuncu4", "Selam!", t);
        assert_eq!(c.actors[0].bubble.as_ref().unwrap().0, "Selam!");
        unsafe {
            let mut surface = Surface::new().unwrap();
            let a = &mut c.actors[0];
            a.x = 160;
            let p = a.pose(t + Duration::from_secs(1), false, true, 190);
            assert!(surface.render(a, p, 800, false));
            if std::env::var_os("SES_RENDER_PREFS").is_some() {
                std::fs::write(
                    "target/crew-self.raw",
                    std::slice::from_raw_parts(surface.bits.cast::<u8>(), (W * H * 4) as usize),
                )
                .unwrap();
            }
        }
        c.sync(&members, me, t + LIFE);
        assert_eq!(c.actors.len(), 10);
        assert_eq!(c.actors.iter().filter(|a| a.local).count(), 1);
        assert_eq!(c.actors[4].skin, skin);
        assert!(c.actors[0].bubble.is_none());
        assert_eq!(c.actors[0].label(), "Oyuncu0");
    }
    #[test]
    fn join_chat_walk_sit_leave() {
        let mut c = Crew::default();
        let mut m = room();
        let t = Instant::now();
        let me = Some("Oyuncu0");
        m[0].voice = false;
        c.sync(&m, me, t);
        assert!(c.actors.is_empty());
        m[0].voice = true;
        c.sync(&m, me, t);
        assert_eq!(
            c.actors
                .iter()
                .map(|a| a.skin)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            10
        );
        c.say("Oyuncu1", "Selam!", t);
        c.sync(&m, me, t + LIFE - Duration::from_millis(1));
        assert_eq!(c.actors[1].bubble.as_ref().unwrap().0, "Selam!");
        c.sync(&m, me, t + LIFE);
        assert!(c.actors.iter().all(|a| a.bubble.is_none()));
        let mut sit = false;
        let mut walk = false;
        for i in 0..1900 {
            let now = t + Duration::from_millis(i * 120);
            let a = &mut c.actors[1];
            let mut p = a.pose(now, false, true, 130);
            a.sample(i * 120, 0, 1, 165, 130, &mut p);
            assert!((100..=230).contains(&a.x));
            sit |= matches!(p.frame, 4 | 10 | 11 | 13);
            walk |= a.x != 165;
        }
        assert!(sit && walk);
        let end = t + Duration::from_secs(19);
        m[1].voice = false;
        c.sync(&m, me, end);
        assert!(
            c.actors
                .last()
                .unwrap()
                .pose(end + EXIT / 2, false, true, 140)
                .opacity
                < 255
        );
        c.sync(&m, me, end + EXIT);
        assert_eq!(c.actors.len(), 9);
        c.say("Oyuncu1", "gone", end + EXIT);
        assert!(c.actors.iter().all(|a| a.bubble.is_none()));
        m[0].voice = false;
        c.sync(&m, me, end + EXIT);
        c.sync(&m, me, end + EXIT * 2);
        assert!(c.actors.is_empty());
    }
    #[test]
    fn welcome_converges_at_the_guest_on_either_edge() {
        let now = Instant::now();
        for guest in [0, 4, 9] {
            let mut c = Crew::default();
            c.sync(&room(), Some("Oyuncu0"), now);
            for (i, a) in c.actors.iter_mut().enumerate() {
                let mut p = a.pose(now, false, true, 160);
                for t in (0..2400).step_by(100) {
                    a.greet(&mut p, t, i, guest, 80 + 160 * i as i32, 160, 70);
                }
                let guest_x = 80 + 160 * guest as i32;
                assert_eq!(a.x - guest_x, (i as i32 - guest as i32) * 86);
                assert_eq!(p.fx == Fx::Star, i == guest);
                assert!(a.returning);
            }
        }
    }
    #[test]
    fn game_visibility_is_independent_and_key_repeat_is_ignored() {
        let mut v = Visibility::default();
        assert!(v.hidden(true, true, false));
        assert!(!v.hidden(true, true, true));
        assert!(!v.hidden(true, true, true));
        assert!(!v.hidden(false, true, false));
        assert!(v.hidden(false, true, true));
        assert!(!v.hidden(true, true, false));
        assert!(v.hidden(true, true, true));
        assert!(!Visibility::default().hidden(true, false, false));
    }
    #[test]
    fn scaled_loot_is_clickable_only_while_pending() {
        unsafe {
            let mut c = Crew::default();
            let mut cfg = Settings::default();
            cfg.crew_fullscreen = false;
            let mut members = room();
            members.truncate(1);
            let info = MONITORINFO {
                rcWork: rect(-30000, -30000, 1920, 1080),
                ..Default::default()
            };
            let ground = [crate::game::GroundLoot {
                id: 41,
                position: 500,
                count: 2,
                contents: vec![
                    Some(crate::game::Loot::Gold(50)),
                    Some(crate::game::Loot::Gear(crate::game::Item {
                        slot: 5,
                        plus: 3,
                        rarity: 3,
                        ..Default::default()
                    })),
                    Some(crate::game::Loot::Chest(2)),
                    Some(crate::game::Loot::Gems(5)),
                ],
            }];
            for (pct, dpi) in [
                (0, 144),
                (100, 96),
                (125, 120),
                (150, 144),
                (200, 192),
                (250, 240),
            ] {
                cfg.sprite_scale = pct;
                c.monitor_dpi = 144;
                c.bounds = Some((info, Instant::now()));
                c.last = None;
                c.update(null_mut(), &members, Some("Oyuncu0"), &cfg);
                c.draw_ground(&ground);
                let chest = c.boxes[0].window;
                let hero = c.actors[0].window;
                assert_eq!(c.loot_click(chest), Some(41));
                assert_eq!(c.loot_click(hero), None);
                c.expanded = None;
                let click = |y| (scaled(y, dpi) as isize) << 16;
                assert!(c.choose_loot(41, click(H - 6)).is_none());
                c.update(null_mut(), &members, Some("Oyuncu0"), &cfg);
                c.draw_ground(&ground);
                assert!(c.choose_loot(41, click(H - 39)).is_none());
                c.boxes[0].arrival = Instant::now() - Duration::from_millis(760);
                c.last = None;
                c.update(null_mut(), &members, Some("Oyuncu0"), &cfg);
                c.draw_ground(&ground);
                assert!(matches!(
                    c.choose_loot(41, click(H - 39)),
                    Some(crate::game::Cmd::Collect(41, 0))
                ));
                assert!(matches!(
                    c.choose_loot(41, click(H - 65)),
                    Some(crate::game::Cmd::Collect(41, 1))
                ));
                if dpi == 96 && std::env::var_os("SES_RENDER_PREFS").is_some() {
                    let _ = std::fs::write(
                        "target/rpg-loot.raw",
                        std::slice::from_raw_parts(
                            c.surface.as_ref().unwrap().bits as *const u8,
                            (W * H * 4) as usize,
                        ),
                    );
                }
                let now = Instant::now();
                assert!(!c.hero_click(chest, WM_LBUTTONDBLCLK, now));
                assert!(!c.hero_click(hero, WM_LBUTTONDOWN, now));
                assert!(c.hero_click(hero, WM_LBUTTONDOWN, now + Duration::from_millis(20)));
                assert!(c.hero_click(hero, WM_LBUTTONDBLCLK, now));
                assert_eq!(
                    GetWindowLongW(chest, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT,
                    0
                );
                for window in [hero, chest] {
                    let mut rect = RECT::default();
                    assert_ne!(GetWindowRect(window, &mut rect), 0);
                    assert_eq!(rect.bottom, info.rcWork.bottom);
                    assert_eq!(rect.right - rect.left, scaled(W, dpi));
                    if window == chest {
                        assert!(
                            ((rect.left + rect.right) / 2 - (info.rcWork.left + 960)).abs() <= 2
                        );
                    }
                }
            }
            let old = c.boxes[0].window;
            c.last = None;
            c.update(null_mut(), &members, Some("Oyuncu0"), &cfg);
            c.draw_ground(&[]);
            assert!(c.boxes.is_empty());
            assert_eq!(IsWindow(old), 0);
        }
    }
    #[test]
    fn solo_without_voice_uses_the_same_actor() {
        unsafe {
            let mut c = Crew::default();
            let mut members = room();
            members.truncate(1);
            members[0].voice = false;
            let settings = Settings::default();
            c.bounds = Some((
                MONITORINFO {
                    rcWork: rect(-30000, -30000, 1280, 720),
                    ..Default::default()
                },
                Instant::now(),
            ));
            c.clock(100000, Instant::now());
            c.battle(crate::game::Battle {
                at: 99900,
                solo: true,
                party: vec![crate::game::Fighter {
                    name: "Oyuncu0".into(),
                    level: 1,
                    ..Default::default()
                }],
                ..Default::default()
            });
            c.update(null_mut(), &members, Some("Oyuncu0"), &settings);
            assert_eq!(c.actors.len(), 1);
            assert!(c.actors[0].previous.unwrap().rpg.costume);
            let hwnd = c.actors[0].window;
            members[0].voice = true;
            c.update(null_mut(), &members, Some("Oyuncu0"), &settings);
            assert_eq!(c.actors.len(), 1);
            assert_eq!(c.actors[0].window, hwnd);
        }
    }
    #[test]
    fn solo_window_is_visible_and_topmost() {
        // Exercise the real update path outside the virtual desktop without covering user windows.
        unsafe {
            let mut c = Crew::default();
            let mut s = Settings::default();
            s.crew_fullscreen = false;
            let mut members = room();
            members.truncate(1);
            let info = MONITORINFO {
                rcWork: rect(-30000, -30000, 1280, 720),
                ..Default::default()
            };
            c.bounds = Some((info, Instant::now()));
            c.update(null_mut(), &members, Some("Oyuncu0"), &s);
            let hwnd = c.actors[0].window;
            assert!(!hwnd.is_null());
            assert_ne!(IsWindowVisible(hwnd), 0);
            let mut affinity = u32::MAX;
            assert_ne!(GetWindowDisplayAffinity(hwnd, &mut affinity), 0);
            assert_eq!(affinity, WDA_NONE);
            assert_ne!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            let mut r = RECT::default();
            assert_ne!(GetWindowRect(hwnd, &mut r), 0);
            assert_eq!(r.bottom, info.rcWork.bottom);
            assert!((info.rcWork.left + 48..=info.rcWork.right - 48).contains(&(r.left + W / 2)));
            assert!(c.actors[0].previous.unwrap().rpg.costume);
            c.actors[0].arrival = Instant::now() - Duration::from_secs(1);
            c.last = None;
            c.update(null_mut(), &members, Some("Oyuncu0"), &s);
            assert_eq!(c.actors[0].previous.unwrap().dy, 0);
            members[0].sharing = true;
            c.update(null_mut(), &members, Some("Oyuncu0"), &s);
            assert!(IsWindowVisible(hwnd) == 0 || c.actors[0].excluded);
            members[0].sharing = false;
            s.crew = false;
            s.rpg = false;
            c.update(null_mut(), &members, Some("Oyuncu0"), &s);
            assert_eq!(IsWindow(hwnd), 0);
            c.locate();
            c.bounds = Some((info, Instant::now()));
            c.update(null_mut(), &[], Some("Oyuncu0"), &s);
            assert!(c.actors.is_empty() && c.surface.is_none() && c.preview_until.is_none());
            s.crew = true;
            s.rpg = true;
            c.locate();
            c.bounds = Some((info, Instant::now()));
            c.update(null_mut(), &[], Some("Oyuncu0"), &s);
            assert_ne!(IsWindowVisible(c.actors[0].window), 0);
            c.preview_until = Some(Instant::now());
            c.update(null_mut(), &[], Some("Oyuncu0"), &s);
            assert!(c.actors.is_empty());
        }
    }
    #[test]
    fn two_clients_same_timeline_and_costumes() {
        let t = Instant::now();
        let mut m = room();
        for (i, v) in m.iter_mut().enumerate() {
            v.voice_since = 60000 + i as u64 * 10;
        }
        m[6].skin = Some(2);
        let mut a = Crew::default();
        let mut b = Crew::default();
        a.clock(60300, t);
        b.clock(63300, t + Duration::from_secs(3));
        a.sync(&m[4..], Some("Oyuncu6"), t);
        a.sync(&m, Some("Oyuncu6"), t + Duration::from_secs(1));
        b.sync(&m, Some("Oyuncu1"), t + Duration::from_secs(3));
        assert_eq!(a.actors[6].skin, 2);
        let mut poses = std::collections::HashSet::new();
        for k in 0..2500 {
            let now = t + Duration::from_millis(4000 + k * 121);
            let x = a.time(now) - 60090;
            let y = b.time(now) - 60090;
            for (i, (one, two)) in a.actors.iter_mut().zip(&mut b.actors).enumerate() {
                assert_eq!((&one.name, one.skin), (&two.name, two.skin));
                let mut p = one.pose(now, k % 20 == 0, true, 120);
                let mut q = two.pose(now, k % 20 == 0, true, 120);
                one.sample(x, i, 10, 100, 120, &mut p);
                two.sample(y, i, 10, 100, 120, &mut q);
                assert_eq!((p, one.x), (q, two.x));
                q = two.pose(now, k % 20 == 0, true, 190);
                two.sample(y, i, 10, 200, 320, &mut q);
                assert_eq!(
                    (p.frame, p.left, p.phase, p.fx, p.dy),
                    (q.frame, q.left, q.phase, q.fx, q.dy)
                );
                poses.insert(p.frame);
            }
        }
        assert_eq!(poses.len(), 15);
    }
    #[test]
    fn ten_hidden_windows() {
        unsafe {
            let mut c = Crew::default();
            let now = Instant::now();
            c.sync(&room(), Some("Oyuncu0"), now);
            c.say("Oyuncu2", "Selam! Oyuna girelim mi?", now);
            let mut surf = Surface::new().unwrap();
            let start = Instant::now();
            for j in 0..20 {
                for (i, a) in c.actors.iter_mut().enumerate() {
                    a.x = i as i32 * 160 + 80;
                    let mut pose = a.pose(now + Duration::from_secs(1), i == 2, true, 160);
                    pose.frame = j % 5;
                    assert!(surf.render(a, pose, 800, false));
                    assert_eq!(IsWindowVisible(a.window), 0);
                    let ex = GetWindowLongW(a.window, GWL_EXSTYLE) as u32;
                    assert_eq!(ex & WS_EX_TRANSPARENT == 0, a.local);
                    assert_ne!(ex & WS_EX_NOACTIVATE, 0);
                    if j == 1 && i == 2 && std::env::var_os("SES_RENDER_PREFS").is_some() {
                        std::fs::write(
                            "target/crew-bubble.raw",
                            std::slice::from_raw_parts(
                                surf.bits.cast::<u8>(),
                                (W * H * 4) as usize,
                            ),
                        )
                        .unwrap();
                    }
                }
            }
            eprintln!("10 hidden companions per frame: {:?}", start.elapsed() / 20);
            let hwnd = c.actors[0].window;
            c.reset();
            assert_eq!(IsWindow(hwnd), 0);
        }
    }
}

#[test]
#[ignore = "Exports a synthetic desktop strip using the native sprite renderer"]
fn export_crew_demo() {
    use std::io::Write;
    unsafe {
        let mut surface = Surface::new().unwrap();
        let begin = Instant::now();
        let mut actors = Vec::new();
        for (i, name) in ["Deniz", "Ece", "Ali", "Ada"].into_iter().enumerate() {
            let mut actor = Actor::new(name, i == 0, &actors, begin);
            actor.skin = [0, 1, 5, 9][i];
            actors.push(actor);
        }
        let greeting = std::env::var_os("TOSBA_GREETING_DEMO").is_some();
        let mut out = std::io::BufWriter::new(
            std::fs::File::create(if greeting {
                "target/greeting.bgra"
            } else {
                "target/crew-demo.bgra"
            })
            .unwrap(),
        );
        let mut frame = vec![0u32; 800 * 190];
        for j in 0..80 {
            let t = j * 100;
            let now = begin + Duration::from_millis(t);
            let secret = match t {
                _ if greeting => None,
                500..=4299 => Some(conversation::Secret {
                    pair: (0, 3),
                    sender: 0,
                    elapsed: t - 500,
                }),
                4300..=7599 => Some(conversation::Secret {
                    pair: (0, 3),
                    sender: 3,
                    elapsed: t - 4300,
                }),
                _ => None,
            };
            let pair = secret.map(|w| w.pair);
            frame[..800 * 168].fill(0xff272938);
            frame[800 * 168..].fill(0xff181923);
            frame[800 * 168..800 * 169].fill(0xff55586f);
            for (i, a) in actors.iter_mut().enumerate() {
                if greeting && i == 3 && t < 1000 {
                    continue;
                }
                if greeting && i == 3 && t == 1000 {
                    a.arrival = now;
                }
                let mid = i as i32 * 200 + 100;
                let mut pose = a.pose(now, false, true, 184);
                if greeting && (1000..4200).contains(&t) {
                    a.greet(&mut pose, t - 1000, i, 3, mid, 200, 38);
                } else {
                    a.sample(t + 3600, i, 1, mid, 200, &mut pose);
                    a.converse(&mut pose, i, mid, 200, t, pair, None, 38, secret);
                }
                surface.paint(a, pose);
                let pixels = std::slice::from_raw_parts(surface.bits, (W * H) as usize);
                for (k, &src) in pixels.iter().enumerate() {
                    if src == 0 {
                        continue;
                    }
                    let x = a.x - W / 2 + k as i32 % W;
                    if !(0..800).contains(&x) {
                        continue;
                    }
                    let dest = &mut frame[k / W as usize * 800 + x as usize];
                    let alpha = pose.opacity as u32;
                    let mix = |n: u32| {
                        ((((src >> n) & 255) * alpha + ((*dest >> n) & 255) * (255 - alpha)) / 255)
                            << n
                    };
                    *dest = 0xff000000 | mix(0) | mix(8) | mix(16);
                }
            }
            out.write_all(std::slice::from_raw_parts(
                frame.as_ptr().cast(),
                frame.len() * 4,
            ))
            .unwrap();
        }
    }
}
