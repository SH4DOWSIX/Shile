//! A Windows bitmap's pixels, copied out as plain bytes (for icons and thumbnails).

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    GetDIBits, GetObjectW, HBITMAP, HDC,
};

/// A bitmap's pixels as top-down 32-bit BGRA: `(width, height, pixels)`. `None` if it can't be
/// read or either side is over `max_side` pixels.
pub(crate) fn bitmap_bgra(bitmap: HBITMAP, max_side: u32) -> Option<(u32, u32, Vec<u8>)> {
    if bitmap.is_invalid() {
        return None;
    }
    let mut info = BITMAP::default();
    // SAFETY: `bitmap` is valid; `info` is a BITMAP of the size passed.
    let got = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut info).cast()),
        )
    };
    let (width, height) = (info.bmWidth.unsigned_abs(), info.bmHeight.unsigned_abs());
    if got == 0 || width == 0 || height == 0 || width > max_side || height > max_side {
        return None;
    }
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // negative: rows from the top
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    // SAFETY: a memory device context created here and deleted below.
    let dc: HDC = unsafe { CreateCompatibleDC(None) };
    // SAFETY: `bgra` holds exactly width × height 32-bit pixels, as `header` describes; `bitmap`
    // is valid and not selected into any device context.
    let lines = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &mut header,
            DIB_RGB_COLORS,
        )
    };
    // SAFETY: deletes the device context created above, once.
    if !unsafe { DeleteDC(dc) }.as_bool() {
        log::debug!("could not free a device context");
    }
    (lines == height as i32).then_some((width, height, bgra))
}
