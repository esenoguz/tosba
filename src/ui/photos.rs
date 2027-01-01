//! Only a fixed-size thumbnail crosses the network. Decode local files with
//! Windows GDI+ and discard the source path, EXIF and other file metadata.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::collections::HashMap;
use windows_sys::Win32::{Graphics::GdiPlus as gp, UI::Controls::Dialogs::*};

thread_local! {
    static IMAGES:RefCell<HashMap<String,Vec<u8>>>=RefCell::new(HashMap::new());
}
fn pixels(value: &str) -> Option<Vec<u8>> {
    if value.len() != 16384 {
        return None;
    }
    let mut rgb = STANDARD.decode(value).ok()?;
    if rgb.len() != 64 * 64 * 3 {
        return None;
    }
    for px in rgb.chunks_exact_mut(3) {
        px.swap(0, 2);
    }
    Some(rgb)
}
pub fn clear() {
    IMAGES.with_borrow_mut(|m| m.clear());
}
pub fn store(items: Vec<(String, String)>) {
    IMAGES.with_borrow_mut(|m| {
        for (name, v) in items {
            if let Some(rgb) = pixels(&v) {
                if m.len() >= 128 && !m.contains_key(&name) {
                    m.clear();
                }
                m.insert(name, rgb);
            } else {
                m.remove(&name);
            }
        }
    });
}
unsafe fn paint(dc: HDC, p: &[u8], x: i32, y: i32, size: i32) {
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: 64,
        biHeight: -64,
        biPlanes: 1,
        biBitCount: 24,
        ..Default::default()
    };
    let saved = SaveDC(dc);
    let mut pts = [
        POINT { x, y },
        POINT {
            x: x + size,
            y: y + size,
        },
    ];
    LPtoDP(dc, pts.as_mut_ptr(), 2);
    let clip = CreateEllipticRgn(pts[0].x, pts[0].y, pts[1].x, pts[1].y);
    ExtSelectClipRgn(dc, clip, RGN_AND);
    DeleteObject(clip);
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, null_mut());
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
        p.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    RestoreDC(dc, saved);
}
pub unsafe fn draw_cached(dc: HDC, name: &str, x: i32, y: i32, size: i32) -> bool {
    IMAGES.with_borrow(|m| {
        if let Some(p) = m.get(name) {
            paint(dc, p, x, y, size);
            true
        } else {
            false
        }
    })
}
pub unsafe fn preview(dc: HDC, data: &str, x: i32, y: i32, size: i32) {
    if let Some(p) = pixels(data) {
        paint(dc, &p, x, y, size);
    }
}
pub unsafe fn pick(hwnd: HWND) -> Result<Option<String>> {
    let mut path = vec![0u16; 32768];
    let filter = wide("Fotoğraflar (PNG, JPEG, BMP)\0*.png;*.jpg;*.jpeg;*.bmp\0");
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrTitle: w!("Profil fotoğrafı seç"),
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_EXPLORER,
        ..Default::default()
    };
    if GetOpenFileNameW(&mut dialog) == 0 {
        ensure!(CommDlgExtendedError() == 0, "Fotoğraf seçimi açılamadı.");
        return Ok(None);
    }
    Ok(Some(thumbnail(&path)?))
}
unsafe fn thumbnail(path: &[u16]) -> Result<String> {
    use std::os::windows::ffi::OsStringExt;
    let file = std::ffi::OsString::from_wide(
        &path[..path.iter().position(|c| *c == 0).unwrap_or(path.len())],
    );
    ensure!(
        std::fs::metadata(file)?.len() <= 16 * 1024 * 1024,
        "Fotoğraf 16 MB veya daha küçük olmalı."
    );
    struct Runtime(usize);
    impl Drop for Runtime {
        fn drop(&mut self) {
            unsafe { gp::GdiplusShutdown(self.0) }
        }
    }
    struct Image(*mut gp::GpImage);
    impl Drop for Image {
        fn drop(&mut self) {
            unsafe {
                gp::GdipDisposeImage(self.0);
            }
        }
    }
    let mut token = 0;
    let start = gp::GdiplusStartupInput {
        GdiplusVersion: 1,
        SuppressExternalCodecs: 1,
        ..Default::default()
    };
    ensure!(
        gp::GdiplusStartup(&mut token, &start, null_mut()) == 0,
        "Görüntü kitaplığı açılamadı."
    );
    let _runtime = Runtime(token);
    let mut raw = null_mut();
    ensure!(
        gp::GdipLoadImageFromFile(path.as_ptr(), &mut raw) == 0,
        "Geçerli bir PNG, JPEG veya BMP seç."
    );
    let src = Image(raw);
    let (mut w, mut h) = (0, 0);
    ensure!(
        gp::GdipGetImageWidth(raw, &mut w) == 0
            && gp::GdipGetImageHeight(raw, &mut h) == 0
            && w > 0
            && h > 0
            && u64::from(w) * u64::from(h) <= 32_000_000,
        "En fazla 32 megapiksel fotoğraf seç."
    );
    let mut orientation = [0usize; 8];
    let prop = orientation.as_mut_ptr().cast::<gp::PropertyItem>();
    if gp::GdipGetPropertyItem(raw, 0x112, size_of_val(&orientation) as u32, prop) == 0
        && (*prop).length == 2
        && !(*prop).value.is_null()
    {
        let flag = std::ptr::read_unaligned((*prop).value as *const u16);
        if (2..=8).contains(&flag) {
            let rotation = [0, 0, 4, 2, 6, 5, 1, 7, 3][flag as usize];
            if gp::GdipImageRotateFlip(raw, rotation) == 0 && flag >= 5 {
                std::mem::swap(&mut w, &mut h);
            }
        }
    }
    let side = w.min(h);
    let mut dest = null_mut();
    ensure!(
        gp::GdipCreateBitmapFromScan0(64, 64, 0, 0x26200a, null(), &mut dest) == 0,
        "Fotoğraf hazırlanamadı."
    );
    let _dst = Image(dest.cast());
    let mut graphics = null_mut();
    ensure!(
        gp::GdipGetImageGraphicsContext(dest.cast(), &mut graphics) == 0,
        "Fotoğraf okunamadı."
    );
    gp::GdipGraphicsClear(graphics, 0xff313338);
    gp::GdipSetInterpolationMode(
        graphics,
        if side < 64 {
            gp::InterpolationModeNearestNeighbor
        } else {
            gp::InterpolationModeHighQualityBicubic
        },
    );
    let status = gp::GdipDrawImageRectRectI(
        graphics,
        src.0,
        0,
        0,
        64,
        64,
        ((w - side) / 2) as i32,
        ((h - side) / 2) as i32,
        side as i32,
        side as i32,
        gp::UnitPixel,
        null(),
        0,
        null_mut(),
    );
    gp::GdipDeleteGraphics(graphics);
    ensure!(status == 0, "Fotoğraf küçültülemedi.");
    let mut rgb = Vec::with_capacity(64 * 64 * 3);
    for y in 0..64 {
        for x in 0..64 {
            let mut pixel = 0;
            ensure!(
                gp::GdipBitmapGetPixel(dest, x, y, &mut pixel) == 0,
                "Fotoğraf okunamadı."
            );
            rgb.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }
    }
    Ok(STANDARD.encode(rgb))
}
#[test]
fn thumbnail_is_fixed_size_and_round_trips() -> Result<()> {
    let path = std::env::temp_dir().join(format!("ses-avatar-{}.bmp", rand::random::<u64>()));
    let mut bmp = vec![0u8; 70];
    bmp[..2].copy_from_slice(b"BM");
    bmp[2] = 70;
    bmp[10] = 54;
    bmp[14] = 40;
    bmp[18] = 2;
    bmp[22] = 2;
    bmp[26] = 1;
    bmp[28] = 24;
    bmp[54..].fill(115);
    std::fs::write(&path, bmp)?;
    let value = unsafe { thumbnail(&wide(&path.to_string_lossy())) };
    std::fs::remove_file(path)?;
    let value = value?;
    assert_eq!(value.len(), 16384);
    let decoded = pixels(&value).unwrap();
    let center = decoded[32 * 64 * 3 + 32 * 3];
    assert!(center.abs_diff(115) < 3, "center={center}");
    assert!(pixels(&value[..100]).is_none());
    Ok(())
}

pub const COUNT: usize = 180;
pub fn gamer(index: usize) -> String {
    const STRIDE: usize = 64 * 64 * 3;
    static DATA: &[u8; COUNT * STRIDE] = include_bytes!("../avatars.rgb");
    STANDARD.encode(&DATA[index * STRIDE..(index + 1) * STRIDE])
}

#[test]
fn unique_gamer_avatars() {
    let all: std::collections::HashSet<_> = (0..COUNT).map(gamer).collect();
    assert_eq!(all.len(), COUNT);
    assert!(all.iter().all(|v| pixels(v).is_some()));
}
