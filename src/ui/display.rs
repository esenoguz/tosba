use super::*;
fn fitted_dpi(work: RECT, dpi: i32) -> i32 {
    dpi.min((work.right - work.left) * 96 / 800)
        .min((work.bottom - work.top) * 96 / 540)
        .max(1)
}
pub(super) unsafe fn metrics(m: HMONITOR) -> (RECT, i32) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(m, &mut info) == 0 {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            (&mut info.rcWork as *mut RECT).cast(),
            0,
        );
    }
    let mut dx = GetDpiForSystem().max(96);
    let mut dy = dx;
    GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    (info.rcWork, dx as i32)
}
pub(super) unsafe fn launch() -> (RECT, i32) {
    let mut point = POINT::default();
    GetCursorPos(&mut point);
    let (work, dpi) = metrics(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST));
    (work, fitted_dpi(work, dpi))
}
fn fit(work: RECT, dpi: i32, from: RECT, previous: i32, left: i32, top: i32) -> RECT {
    let size = |v: i32, min: i32, max: i32| {
        ((v * dpi + previous / 2) / previous)
            .max(scaled(min, dpi))
            .min(max)
    };
    let w = size(from.right - from.left, 800, work.right - work.left);
    let h = size(from.bottom - from.top, 540, work.bottom - work.top);
    rect(
        left.clamp(work.left, work.right - w),
        top.clamp(work.top, work.bottom - h),
        w,
        h,
    )
}
impl Ui {
    pub(super) unsafe fn match_display(&self, suggested: Option<(RECT, i32)>) {
        let hwnd = self.hwnd;
        if IsIconic(hwnd) != 0 {
            return;
        }
        let mut old = RECT::default();
        if GetWindowRect(hwnd, &mut old) == 0 {
            return;
        }
        let anchor = suggested.map_or(old, |v| v.0);
        let (work, monitor) = metrics(MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST));
        let dpi = fitted_dpi(work, suggested.map_or(monitor, |v| v.1));
        let previous = self.dpi.replace(dpi);
        if dpi != previous {
            let fonts = self.fonts.replace(Fonts::new(dpi));
            self.apply_font();
            drop(fonts);
        }
        if IsZoomed(hwnd) == 0 {
            let r = fit(work, dpi, old, previous, anchor.left, anchor.top);
            if (r.left, r.top, r.right, r.bottom) != (old.left, old.top, old.right, old.bottom) {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        self.layout();
        InvalidateRect(hwnd, null(), 0);
    }
}
#[test]
fn fits_small_and_high_dpi_monitors() {
    for (work, dpi) in [
        (rect(-1366, 70, 1366, 728), 192),
        (rect(1920, -40, 3840, 2040), 192),
        (rect(0, 0, 1024, 720), 144),
    ] {
        let d = fitted_dpi(work, dpi);
        let r = fit(work, d, rect(0, 0, 1190, 780), 96, 0, 0);
        assert!(
            r.left >= work.left
                && r.right <= work.right
                && r.top >= work.top
                && r.bottom <= work.bottom
        );
        assert!(r.right - r.left >= scaled(800, d) && r.bottom - r.top >= scaled(540, d));
        if work.left == 1920 {
            assert_eq!(r.right - r.left, 2380);
        }
    }
}
