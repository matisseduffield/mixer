//! A program's own icon, for when there's no logo.

use image::RgbaImage;
use windows::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

pub fn of_program(path: &str) -> Option<RgbaImage> {
    const SIZE: i32 = 64;
    let mut file = [0u16; 260];
    let long = path.encode_utf16().count();
    if long >= file.len() {
        return None;
    }
    file.iter_mut().zip(path.encode_utf16()).for_each(|(to, from)| *to = from);
    unsafe {
        let mut icons = [HICON::default()];
        let found = PrivateExtractIconsW(&file, 0, SIZE, SIZE, Some(&mut icons), None, 0);
        if found == 0 || found == u32::MAX || icons[0].is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let asked = GetIconInfo(icons[0], &mut info);
        let _ = DestroyIcon(icons[0]);
        asked.ok()?;
        let read = |bitmap: HBITMAP| {
            let mut dots = vec![0u8; (SIZE * SIZE * 4) as usize];
            let mut about = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: SIZE, biHeight: -SIZE, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let screen = GetDC(None);
            let lines = GetDIBits(screen, bitmap, 0, SIZE as u32, Some(dots.as_mut_ptr().cast()), &mut about, DIB_RGB_COLORS);
            ReleaseDC(None, screen);
            (lines == SIZE).then_some(dots)
        };
        let (colour, mask) = (read(info.hbmColor), read(info.hbmMask));
        let _ = (DeleteObject(info.hbmColor.into()), DeleteObject(info.hbmMask.into()));
        let mut dots = colour?;
        // Old icons don't say how solid each dot is, only which are there.
        if dots.chunks_exact(4).all(|dot| dot[3] == 0) {
            let mask = mask?;
            dots.chunks_exact_mut(4).zip(mask.chunks_exact(4)).for_each(|(dot, mask)| dot[3] = if mask[0] == 0 { 255 } else { 0 });
        }
        dots.chunks_exact_mut(4).for_each(|dot| dot.swap(0, 2));
        trimmed(&RgbaImage::from_raw(SIZE as u32, SIZE as u32, dots)?)
    }
}

/// Without the empty edges, so that every icon is as big as the next. `None` if there's nothing on it.
fn trimmed(picture: &RgbaImage) -> Option<RgbaImage> {
    let solid = || picture.enumerate_pixels().filter(|(.., dot)| dot[3] > 20);
    let (left, right) = (solid().map(|(x, ..)| x).min()?, solid().map(|(x, ..)| x).max()?);
    let (top, bottom) = (solid().map(|(_, y, _)| y).min()?, solid().map(|(_, y, _)| y).max()?);
    let (w, h) = (right - left + 1, bottom - top + 1);
    let size = w.max(h);
    let mut out = RgbaImage::new(size, size);
    image::imageops::replace(&mut out, &image::imageops::crop_imm(picture, left, top, w, h).to_image(), i64::from((size - w) / 2), i64::from((size - h) / 2));
    Some(out)
}
