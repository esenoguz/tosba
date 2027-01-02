use super::*;
use crate::game::{Item, UniqueDrop};

#[derive(Default)]
pub(in crate::ui) struct Announcements {
    queue: std::collections::VecDeque<(Instant, UniqueDrop)>,
    showing: Option<(Actor, Surface, Instant, i32)>,
}
const LIFE_MS: u64 = 6000;
impl Announcements {
    pub(in crate::ui) fn push(&mut self, crew: &Crew, at: u64, drop: UniqueDrop) {
        let now = Instant::now();
        let delay = if crew.clock.is_some() {
            at.saturating_sub(crew.time(now)).min(500)
        } else {
            0
        };
        let start = now + Duration::from_millis(delay);
        self.queue.push_back((start, drop));
    }
    pub(in crate::ui) unsafe fn tick(&mut self, owner: HWND, sharing: bool) {
        let now = Instant::now();
        if self.showing.as_ref().is_some_and(|(_, _, start, _)| {
            now.duration_since(*start).as_millis() >= u128::from(LIFE_MS)
        }) {
            self.showing = None;
        }
        if self.showing.is_none() && self.queue.front().is_some_and(|(at, _)| *at <= now) {
            let Some(mut surface) = Surface::new() else {
                return;
            };
            let (area, dpi) = display::metrics(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST));
            let center = area.left + (area.right - area.left) / 2;
            surface.scale(dpi.clamp(96, 384), center);
            let (start, drop) = self.queue.pop_front().unwrap();
            let mut actor = Actor::new("", false, &[], now);
            actor.x = center;
            actor.unique = Some(drop);
            self.showing = Some((
                actor,
                surface,
                start.max(now - Duration::from_millis(100)),
                area.top + scaled(H + 8, dpi),
            ));
        }
        if let Some((a, s, start, bottom)) = &mut self.showing {
            let elapsed = now.duration_since(*start).as_millis() as u64;
            let mut p = a.pose(now, false, false, W);
            p.dy = 0;
            p.phase = (elapsed / 90).min(28) as u8;
            p.opacity = (elapsed.min(LIFE_MS.saturating_sub(elapsed)).min(300) * 255 / 300) as u8;
            s.present(a, p, a.x, false, sharing, *bottom);
        }
    }
}
impl Surface {
    pub(super) unsafe fn unique_card(&mut self, drop: &UniqueDrop, phase: u8) {
        let it = Item {
            kind: drop.kind,
            slot: drop.slot,
            plus: drop.plus,
            rarity: 6,
            ..Default::default()
        };
        let dc = self.dc;
        GdiFlush();
        std::slice::from_raw_parts_mut(self.bits, (W * H) as usize).fill(0);
        let bg = 0x19152d;
        let gold = rgb(0xffdc88);
        let tint = [0xfd86cd, 0xb69bff, 0x5ae2ec, 0xffdc88];
        panel(
            dc,
            rect(4, 36, W - 8, 130),
            rgb(tint[(phase as usize / 2) % 4]),
            14,
        );
        panel(dc, rect(6, 38, W - 12, 126), rgb(bg), 12);
        for i in 0..4 {
            panel(dc, rect(19 + i * 38, 39, 38, 2), rgb(tint[i as usize]), 1);
        }
        let lift = if phase < 18 {
            [0, 2, 3, 2, 0, -2, -3, -2][phase as usize % 8]
        } else {
            0
        };
        item_icon(dc, drop.class, &it, W / 2 - 17, 64 - lift, 34, bg);
        let center = LINE_TEXT | DT_CENTER;
        draw(
            dc,
            self.fonts.small,
            gold,
            "✦  UNIQUE DÜŞTÜ  ✦",
            rect(8, 43, W - 16, 18),
            center,
        );
        draw(
            dc,
            self.fonts.strong,
            TEXT,
            &format!("{} +{}", it.name(), it.plus),
            rect(7, 99, W - 14, 23),
            center,
        );
        draw(
            dc,
            self.fonts.small,
            MINT,
            &drop.source,
            rect(9, 121, W - 18, 19),
            center,
        );
        draw(
            dc,
            self.fonts.small,
            rgb(0xc4b6e6),
            &format!(
                "{} · {}",
                crate::game::CLASSES[drop.class.min(3) as usize],
                drop.space
            ),
            rect(10, 140, W - 20, 18),
            center,
        );
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(self.bits, (W * H) as usize);
        for px in pixels.iter_mut() {
            if *px != 0 {
                *px |= 0xff000000;
            }
        }
        if phase < 28 {
            let mut sparks = [0; (W * H) as usize];
            burst(&mut sparks, phase % 14 + 1);
            for (p, c) in pixels.iter_mut().zip(sparks).take((W * 40) as usize) {
                if c != 0 {
                    *p = c;
                }
            }
        }
    }
}
#[test]
fn unique_card_renders_without_a_voice_session() {
    unsafe {
        let mut surface = Surface::new().unwrap();
        let drop = UniqueDrop {
            space: "Tosba".into(),
            source: "Oğuz · Sandık".into(),
            slot: 5,
            class: 0,
            plus: 7,
            kind: 1,
        };
        surface.unique_card(&drop, 9);
        let data = std::slice::from_raw_parts(surface.bits, (W * H) as usize);
        assert!(data[..(W * 36) as usize].iter().any(|p| *p != 0));
        assert_ne!(data[(W * 88 + 90) as usize], 0);
        if std::env::var_os("SES_RENDER_PREFS").is_some() {
            std::fs::write(
                "target/rpg-unique.raw",
                std::slice::from_raw_parts(surface.bits.cast::<u8>(), data.len() * 4),
            )
            .unwrap();
        }
        let mut a = Announcements::default();
        a.push(&Crew::default(), 0, drop);
        a.tick(null_mut(), false);
        assert!(a.showing.is_some());
        a.showing.as_mut().unwrap().2 -= Duration::from_secs(7);
        a.tick(null_mut(), false);
        assert!(a.showing.is_none());
    }
}
