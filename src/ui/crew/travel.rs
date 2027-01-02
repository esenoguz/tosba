use super::*;
#[derive(Default)]
pub(super) struct Trip {
    since: Option<Instant>,
    guest: Option<(MONITORINFO, i32)>,
    pub(super) surface: Option<Surface>,
}

fn itinerary(n: usize, fixed: Option<usize>, automatic: bool, ms: u64) -> (usize, Option<usize>) {
    if !automatic {
        return (fixed.unwrap_or(0), None);
    }
    if n < 2 {
        return (0, None);
    }
    let idx = (ms / 90000) as usize % (n - 1);
    (1, Some(if idx == 0 { 0 } else { idx + 1 }))
}
unsafe fn metrics(m: HMONITOR) -> Option<(MONITORINFO, i32)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(m, &mut info) == 0 {
        return None;
    }
    let (mut dx, mut dy) = (96, 96);
    GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    Some((info, dx as i32))
}
impl Trip {
    pub(super) unsafe fn refresh(
        &mut self,
        now: Instant,
        pin: &str,
        owner: HWND,
    ) -> (MONITORINFO, i32) {
        let screens = crate::screen::monitors();
        let elapsed = now
            .duration_since(*self.since.get_or_insert(now))
            .as_millis() as u64;
        let (home, guest) = itinerary(
            screens.len(),
            screens.iter().position(|m| m.device_id() == pin),
            pin.is_empty(),
            elapsed,
        );
        self.guest = guest.and_then(|i| metrics(screens[i].handle()));
        if self.guest.is_none() {
            self.surface = None;
        }
        let (info, dpi) = screens
            .get(home)
            .and_then(|m| metrics(m.handle()))
            .or_else(|| metrics(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST)))
            .unwrap_or((MONITORINFO::default(), 96));
        // One pixel scale across the whole trip, even when Windows reports different DPIs.
        let shared = if guest.is_some() {
            screens
                .iter()
                .filter_map(|m| metrics(m.handle()))
                .map(|(_, d)| d)
                .fold(dpi, i32::max)
        } else {
            dpi
        };
        if let Some((_, scale)) = &mut self.guest {
            *scale = shared;
        }
        (info, shared)
    }
    pub(super) unsafe fn route(
        &mut self,
        now: Instant,
        stay: bool,
        foreground: HWND,
        hide_full: bool,
        scale: u16,
    ) -> Option<(RECT, i32)> {
        let (info, dpi) = self.guest?;
        let t = (now.duration_since(self.since?).as_millis() % 90000) as i32;
        if stay || t < 54000 || t >= 88000 {
            return None;
        }
        let full = fullscreen(foreground, info.rcMonitor);
        if full && hide_full {
            return None;
        }
        let mut r = if full { info.rcMonitor } else { info.rcWork };
        if self.surface.is_none() {
            self.surface = Surface::new();
        }
        let surface = self.surface.as_mut()?;
        surface.scale(sprite_dpi(scale, dpi), r.left);
        r.right = r.left + (r.right - r.left) * 96 / surface.dpi;
        Some((r, t - 54000))
    }
}
// Keep server combat and social coordinates intact. Project only the final window position.
pub(super) fn project(
    home: RECT,
    x: i32,
    trip: Option<(RECT, i32)>,
    pose: &mut Paint,
) -> (bool, i32) {
    let Some((guest, t)) = trip else {
        return (false, x);
    };
    let left = guest.left < home.left;
    let dx = (x - home.left).clamp(0, (home.right - home.left).max(0));
    let target = guest.left
        + ((dx as i64 * (guest.right - guest.left) as i64) / (home.right - home.left).max(1) as i64)
            as i32;
    let elapsed = t.min(34000 - t);
    if elapsed >= 8000 {
        return (true, target);
    }
    pose.left = left ^ (t >= 17000);
    pose.rpg.walking = true;
    let edge = if left { home.left } else { home.right };
    if elapsed < 4000 {
        return (false, x + (edge - x) * elapsed / 4000);
    }
    let entry = if left { guest.right } else { guest.left };
    (true, entry + (target - entry) * (elapsed - 4000) / 4000)
}
#[test]
fn attached_display_selection_and_return() {
    unsafe {
        let list = crate::screen::monitors();
        if list.is_empty() {
            return;
        }
        let mut trip = Trip::default();
        let now = Instant::now();
        let (home, _) = trip.refresh(now, "", null_mut());
        let expected = &list[usize::from(list.len() > 1)];
        assert_eq!(
            (home.rcMonitor.left, home.rcMonitor.top),
            (expected.x, expected.y)
        );
        println!("Attached displays: {}", list.len());
        if list.len() > 1 {
            let later = now + Duration::from_secs(70);
            let (guest, t) = trip.route(later, false, null_mut(), false, 0).unwrap();
            assert_eq!(guest.left, trip.guest.unwrap().0.rcWork.left);
            assert_eq!(t, 16000);
            assert!(trip.route(later, true, null_mut(), false, 0).is_none());
        }
        for m in &list {
            let (info, _) = trip.refresh(now, &m.device_id(), null_mut());
            assert_eq!((info.rcMonitor.left, info.rcMonitor.top), (m.x, m.y));
            assert!(trip.guest.is_none());
        }
    }
}
#[test]
fn second_screen_home_visits_every_other_and_respects_pin() {
    assert_eq!(itinerary(1, None, true, 0), (0, None));
    assert_eq!(itinerary(3, None, true, 0), (1, Some(0)));
    assert_eq!(itinerary(3, None, true, 90000), (1, Some(2)));
    assert_eq!(itinerary(3, Some(2), false, 90000), (2, None));
    assert_eq!(itinerary(1, None, false, 0), (0, None));
    let a = Actor::new("", true, &[], Instant::now());
    let mut p = a.pose(Instant::now(), false, false, W);
    let mut path = [0; 5];
    for (i, t) in [0, 4000, 10000, 30000, 34000].into_iter().enumerate() {
        path[i] = project(
            rect(0, 0, 1920, 1080),
            960,
            Some((rect(-1280, -200, 1280, 720), t)),
            &mut p,
        )
        .1;
    }
    assert_eq!(path, [960, 0, -640, 0, 960]);
}
