use super::*;
use crate::model::UploadSource;
use crate::wire::FILE_LIMIT;
use windows_sys::Win32::System::DataExchange::*;
const COLORS: [u32; 7] = [
    0xff485c, 0xffb028, 0x3bdf8b, 0x42acff, 0xb288ff, 0xffffff, 0x14151a,
];
type Target = (i64, i64, Option<String>, Option<String>, bool);
fn target(s: &State) -> Target {
    (s.active, s.text_id, s.peer.clone(), s.me.clone(), s.dm)
}
fn width(r: RECT) -> i32 {
    r.right - r.left
}
fn height(r: RECT) -> i32 {
    r.bottom - r.top
}
fn bitmap(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}
unsafe fn clipboard(hwnd: HWND) -> Result<Option<(i32, i32, Vec<u32>)>> {
    const BITMAP_FORMAT: u32 = 2;
    if IsClipboardFormatAvailable(BITMAP_FORMAT) == 0 {
        return Ok(None);
    }
    ensure!(OpenClipboard(hwnd) != 0, "Pano meşgul. Tekrar dene.");
    struct Close;
    impl Drop for Close {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let _close = Close;
    let handle = GetClipboardData(BITMAP_FORMAT);
    let mut b = BITMAP::default();
    ensure!(
        !handle.is_null()
            && GetObjectW(
                handle,
                size_of::<BITMAP>() as _,
                (&mut b as *mut BITMAP).cast()
            ) != 0,
        "Fotoğraf okunamadı."
    );
    let (w, h) = (b.bmWidth, b.bmHeight);
    ensure!(
        w > 0 && h > 0 && w <= 16384 && h <= 16384 && w * h <= 16_777_216,
        "En fazla 16 megapiksel bir görsel yapıştır."
    );
    let mut data = vec![0u32; (w * h) as usize];
    let dc = GetDC(hwnd);
    let rows = GetDIBits(
        dc,
        handle,
        0,
        h as _,
        data.as_mut_ptr().cast(),
        &mut bitmap(w, h),
        DIB_RGB_COLORS,
    );
    ReleaseDC(hwnd, dc);
    ensure!(rows == h, "Fotoğraf panodan alınamadı.");
    Ok(Some((w, h, data)))
}
enum Change {
    Crop(RECT),
    Ink {
        color: u32,
        radius: i32,
        points: Vec<POINT>,
    },
}
pub(super) struct Editor {
    dest: Target,
    w: i32,
    h: i32,
    pixels: Vec<u32>,
    original: Option<Vec<u32>>,
    crop: RECT,
    pen: Option<usize>,
    changes: Vec<Change>,
    drag: Option<(POINT, POINT)>,
    error: String,
}
fn line(pixels: &mut [u32], w: i32, h: i32, a: POINT, b: POINT, r: i32, color: u32) {
    let n = (a.x - b.x).abs().max((a.y - b.y).abs()).max(1);
    for i in 0..=n {
        let x = a.x + (b.x - a.x) * i / n;
        let y = a.y + (b.y - a.y) * i / n;
        for yy in (y - r).max(0)..=(y + r).min(h - 1) {
            let dx = (((r * r) - (yy - y) * (yy - y)) as f64).sqrt() as i32;
            pixels[(yy * w + (x - dx).max(0)) as usize..(yy * w + (x + dx + 1).min(w)) as usize]
                .fill(color);
        }
    }
}
fn selection(a: POINT, b: POINT) -> RECT {
    rect(
        a.x.min(b.x),
        a.y.min(b.y),
        (a.x - b.x).abs() + 1,
        (a.y - b.y).abs() + 1,
    )
}
fn tools(w: i32, h: i32) -> [RECT; 5] {
    [
        rect(24, 56, 94, 36),
        rect(126, 56, 94, 36),
        rect(w - 120, 56, 96, 36),
        rect(w - 244, h - 56, 96, 38),
        rect(w - 138, h - 56, 114, 38),
    ]
}
fn swatch(i: usize) -> RECT {
    rect(244 + i as i32 * 37, 58, 32, 32)
}
impl Editor {
    pub(super) unsafe fn paint(&self, dc: HDC, f: &Fonts, w: i32, h: i32) {
        let c = self.crop;
        let v = self.view(w, h);
        draw(
            dc,
            f.heading,
            TEXT,
            "Fotoğrafı düzenle",
            rect(24, 7, w - 240, 36),
            LINE_TEXT,
        );
        draw(
            dc,
            f.small,
            MUTED,
            &format!("{} × {} px   ·   PNG", width(c), height(c)),
            rect(w - 224, 7, 198, 36),
            LINE_TEXT | DT_RIGHT,
        );
        for (i, (r, title)) in tools(w, h)
            .into_iter()
            .zip(["Kırp", "Kalem", "Geri al", "Vazgeç", "Gönder"])
            .enumerate()
        {
            let active = i == 4 || i == 0 && self.pen.is_none() || i == 1 && self.pen.is_some();
            panel(dc, r, if active { BRAND } else { FIELD }, 7);
            draw(
                dc,
                f.strong,
                if i == 2 && self.changes.is_empty() {
                    MUTED
                } else {
                    TEXT
                },
                title,
                r,
                LINE_TEXT | DT_CENTER,
            );
        }
        for (i, &color) in COLORS.iter().enumerate() {
            let r = swatch(i);
            if self.pen == Some(i) {
                panel(dc, r, TEXT, 16);
                panel(dc, rect(r.left + 2, r.top + 2, 28, 28), BG, 14);
            }
            panel(dc, rect(r.left + 5, r.top + 5, 22, 22), rgb(color), 11);
        }
        panel(dc, rect(20, 104, w - 40, h - 174), DEEP, 10);
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchDIBits(
            dc,
            v.left,
            v.top,
            width(v),
            height(v),
            c.left,
            0,
            width(c),
            height(c),
            self.pixels[(self.w * c.top) as usize..].as_ptr().cast(),
            &bitmap(self.w, height(c)),
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if self.pen.is_none()
            && let Some((a, b)) = self.drag
        {
            let sel = selection(a, b);
            let x = |n: i32| v.left + (n - c.left) * width(v) / width(c);
            let y = |n: i32| v.top + (n - c.top) * height(v) / height(c);
            let (l, t, r, bot) = (x(sel.left), y(sel.top), x(sel.right), y(sel.bottom));
            for band in [
                rect(l, t, r - l, 2),
                rect(l, bot - 2, r - l, 2),
                rect(l, t, 2, bot - t),
                rect(r - 2, t, 2, bot - t),
            ] {
                panel(dc, band, MINT, 0);
            }
        }
        let tip = if !self.error.is_empty() {
            &self.error
        } else if self.pen.is_none() {
            "Kalmasını istediğin alanı sürükleyerek seç."
        } else {
            "Renk seçip çiz.   Ctrl+Z  Geri al    ·    Esc  Vazgeç"
        };
        draw(
            dc,
            f.small,
            if self.error.is_empty() { MUTED } else { RED },
            tip,
            rect(24, h - 61, w - 284, 54),
            DT_WORDBREAK | DT_NOPREFIX,
        );
    }
}
impl Ui {
    pub(super) unsafe fn edit_key(&self, m: &MSG) -> bool {
        if m.message != WM_KEYDOWN {
            return false;
        }
        let key = m.wParam as u16;
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        if self.presence_menu.get() {
            if key == VK_ESCAPE {
                self.presence_menu.set(false);
                self.layout();
            }
            return true;
        }
        if self.editor.borrow().is_some() {
            if key == VK_ESCAPE {
                self.close_editor()
            } else if ctrl && key == VK_Z {
                if let Some(e) = self.editor.borrow_mut().as_mut() {
                    e.undo();
                }
                if GetCapture() == self.hwnd {
                    ReleaseCapture();
                }
                InvalidateRect(self.hwnd, null(), 0);
            }
            return true;
        }
        if GetDlgCtrlID(m.hwnd) != CHAT
            || !((ctrl && key == VK_V) || (key == VK_INSERT && GetKeyState(VK_SHIFT as i32) < 0))
            || !self.state.borrow().writable()
        {
            return false;
        }
        match clipboard(self.hwnd) {
            Ok(None) => return false,
            Err(e) => self.status(&e.to_string()),
            Ok(Some((w, h, pixels))) => {
                self.state.borrow_mut().mentions.clear();
                let dest = target(&self.state.borrow());
                self.editor.replace(Some(Editor::new(dest, w, h, pixels)));
                SetFocus(self.hwnd);
                self.layout();
            }
        }
        true
    }
    unsafe fn close_editor(&self) {
        self.editor.borrow_mut().take();
        if GetCapture() == self.hwnd {
            ReleaseCapture();
        }
        self.layout();
        SetFocus(self.child(CHAT));
    }
    pub(super) unsafe fn editor_event(&self, msg: u32, _wp: WPARAM, lp: LPARAM) -> bool {
        if !matches!(
            msg,
            WM_LBUTTONDOWN
                | WM_LBUTTONDBLCLK
                | WM_MOUSEMOVE
                | WM_LBUTTONUP
                | WM_RBUTTONDOWN
                | WM_MOUSEWHEEL
                | WM_CAPTURECHANGED
                | WM_SETCURSOR
        ) {
            return false;
        }
        let mut editor = self.editor.borrow_mut();
        let Some(e) = editor.as_mut() else {
            return false;
        };
        if msg == WM_SETCURSOR {
            if lp as u16 != HTCLIENT as u16 {
                return false;
            }
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            return true;
        }
        let dpi = self.dpi.get();
        let p = POINT {
            x: lp as i16 as i32 * 96 / dpi,
            y: (lp >> 16) as i16 as i32 * 96 / dpi - MODAL_INSET,
        };
        let (w, h) = self.size();
        let v = e.view(w, h);
        let mut grab = false;
        let mut release = false;
        match msg {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if PtInRect(&v, p) != 0 {
                    e.start(v, e.point(v, p));
                    grab = e.drag.is_some();
                } else if let Some(i) = (0..COLORS.len()).find(|&i| PtInRect(&swatch(i), p) != 0) {
                    e.pen = Some(i);
                } else if let Some(i) = tools(w, h).iter().position(|r| PtInRect(r, p) != 0) {
                    match i {
                        0 => e.pen = None,
                        1 => e.pen = Some(e.pen.unwrap_or(0)),
                        2 => e.undo(),
                        3 => {
                            drop(editor);
                            self.close_editor();
                            return true;
                        }
                        4 => {
                            let result = (|| -> Result<()> {
                                let s = self.state.borrow();
                                ensure!(
                                    s.writable() && target(&s) == e.dest,
                                    "Sohbet değişti. Fotoğrafı yeniden yapıştır."
                                );
                                let (space, channel, peer, _, _) = e.dest.clone();
                                self.bridge
                                    .actions
                                    .send(Action::Upload {
                                        source: UploadSource::Image(e.encode()?),
                                        peer,
                                        space,
                                        channel,
                                    })
                                    .context("Bağlantı kesildi.")?;
                                Ok(())
                            })();
                            match result {
                                Ok(()) => {
                                    drop(editor);
                                    self.close_editor();
                                    return true;
                                }
                                Err(err) => e.error = err.to_string(),
                            }
                        }
                        _ => {}
                    }
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONUP if e.drag.is_some() => {
                release = msg == WM_LBUTTONUP;
                e.extend(e.point(v, p), release);
            }
            WM_CAPTURECHANGED => {
                e.drag = None;
            }
            _ => return true,
        }
        drop(editor);
        if grab {
            SetCapture(self.hwnd);
        }
        if release {
            ReleaseCapture();
        }
        InvalidateRect(self.hwnd, null(), 0);
        true
    }
}
impl Editor {
    fn new(dest: Target, w: i32, h: i32, pixels: Vec<u32>) -> Self {
        Self {
            dest,
            w,
            h,
            pixels,
            original: None,
            crop: rect(0, 0, w, h),
            pen: Some(0),
            changes: vec![],
            drag: None,
            error: String::new(),
        }
    }
    fn view(&self, w: i32, h: i32) -> RECT {
        let (cw, ch) = (width(self.crop), height(self.crop));
        let scale = ((w - 64).max(1) as f64 / cw as f64)
            .min((h - 198).max(1) as f64 / ch as f64)
            .min(3.);
        let (a, b) = (
            ((cw as f64 * scale) as i32).max(1),
            ((ch as f64 * scale) as i32).max(1),
        );
        rect((w - a) / 2, 116 + (h - 198 - b) / 2, a, b)
    }
    fn point(&self, v: RECT, p: POINT) -> POINT {
        let map =
            |pos: i32, size: i32, len: i32| pos.clamp(0, size - 1) * (len - 1) / (size - 1).max(1);
        POINT {
            x: self.crop.left + map(p.x - v.left, width(v), width(self.crop)),
            y: self.crop.top + map(p.y - v.top, height(v), height(self.crop)),
        }
    }
    fn start(&mut self, v: RECT, p: POINT) {
        self.error.clear();
        if self.changes.len() >= 256 {
            self.error = "İşlem sınırına ulaştın. Geri al veya gönder.".into();
            return;
        }
        self.drag = Some((p, p));
        if let Some(idx) = self.pen {
            if self.original.is_none() {
                self.original = Some(self.pixels.clone())
            }
            let radius = ((width(self.crop) * 2 + width(v) / 2) / width(v)).clamp(1, 48);
            let color = COLORS[idx];
            line(&mut self.pixels, self.w, self.h, p, p, radius, color);
            self.changes.push(Change::Ink {
                color,
                radius,
                points: vec![p],
            });
        }
    }
    fn extend(&mut self, p: POINT, done: bool) {
        let Some((a, b)) = self.drag else { return };
        if self.pen.is_some() {
            if let Some(Change::Ink {
                color,
                radius,
                points,
            }) = self.changes.last_mut()
            {
                if points.len() < 8192 && (p.x != b.x || p.y != b.y) {
                    line(&mut self.pixels, self.w, self.h, b, p, *radius, *color);
                    points.push(p);
                }
            }
        } else if done && a.x != p.x && a.y != p.y {
            self.changes.push(Change::Crop(self.crop));
            self.crop = selection(a, p);
            self.pen = Some(0);
        }
        self.drag = (!done).then_some((a, p));
    }
    fn undo(&mut self) {
        self.drag = None;
        self.error.clear();
        match self.changes.pop() {
            Some(Change::Crop(old)) => self.crop = old,
            Some(Change::Ink { .. }) => {
                self.pixels.copy_from_slice(self.original.as_ref().unwrap());
                for change in &self.changes {
                    if let Change::Ink {
                        color,
                        radius,
                        points,
                    } = change
                    {
                        let mut last = points[0];
                        for &p in points {
                            line(&mut self.pixels, self.w, self.h, last, p, *radius, *color);
                            last = p;
                        }
                    }
                }
            }
            None => {}
        }
    }
    fn encode(&self) -> Result<Vec<u8>> {
        let c = self.crop;
        let mut out = Vec::new();
        {
            let mut png = png::Encoder::new(&mut out, width(c) as u32, height(c) as u32);
            png.set_color(png::ColorType::Rgb);
            png.set_depth(png::BitDepth::Eight);
            png.set_compression(png::Compression::Fast);
            let mut writer = png.write_header()?;
            let mut stream = writer.stream_writer()?;
            let mut row = Vec::with_capacity(width(c) as usize * 3);
            for y in c.top..c.bottom {
                row.clear();
                for x in c.left..c.right {
                    row.extend_from_slice(
                        &self.pixels[(y * self.w + x) as usize].to_be_bytes()[1..],
                    );
                }
                std::io::Write::write_all(&mut stream, &row)?;
            }
            stream.finish()?;
            writer.finish()?;
        }
        ensure!(
            out.len() <= FILE_LIMIT as usize,
            "Fotoğraf 20 MiB sınırını aşıyor. Daha küçük bir alan kırp."
        );
        Ok(out)
    }
}

#[cfg(test)]
pub(super) unsafe fn test_view(dc: HDC, f: &Fonts, s: &State, w: i32, h: i32) {
    let data = (0..400 * 200)
        .map(|i| {
            if (i % 400 / 40 + i / 400 / 40) % 2 == 0 {
                0x3f5172
            } else {
                0x52688a
            }
        })
        .collect();
    let mut e = Editor::new(target(s), 400, 200, data);
    let v = e.view(w, h);
    e.start(v, POINT { x: 70, y: 100 });
    e.extend(POINT { x: 170, y: 150 }, false);
    e.extend(POINT { x: 305, y: 52 }, true);
    e.paint(dc, f, w, h);
}
#[test]
fn cropped_png_has_no_outside_pixels_and_undo_restores_source() -> Result<()> {
    let mut e = Editor::new(target(&State::default()), 16, 12, vec![0x123456; 192]);
    let v = rect(0, 0, 16, 12);
    e.pen = None;
    e.start(v, POINT { x: 12, y: 10 });
    e.extend(POINT { x: 3, y: 2 }, true);
    assert_eq!((width(e.crop), height(e.crop)), (10, 9));
    e.start(v, POINT { x: 4, y: 3 });
    e.extend(POINT { x: 8, y: 6 }, true);
    let bytes = e.encode()?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
    let mut rgb = vec![0; 270];
    let info = reader.next_frame(&mut rgb)?;
    assert_eq!((info.width, info.height), (10, 9));
    assert_eq!(rgb[33..36], [0xff, 0x48, 0x5c]);
    assert_eq!(rgb[267..270], [0x12, 0x34, 0x56]);
    e.undo();
    assert!(e.pixels.iter().all(|&p| p == 0x123456));
    e.undo();
    assert_eq!((width(e.crop), height(e.crop)), (16, 12));
    Ok(())
}
