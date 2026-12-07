//! The Windows drawing objects the painted menu uses (fonts, brushes), each deleted when dropped,
//! and loading Shile's bundled fonts into the helper.

use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateFontW,
    CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DeleteDC, DeleteObject, FW_NORMAL,
    FW_SEMIBOLD, GetTextFaceW, HBRUSH, HDC, HFONT, HGDIOBJ, OUT_TT_PRECIS, SelectObject,
};
use windows::core::PCWSTR;

use crate::windows_version;

/// The first Windows 11 build, which has "Segoe Fluent Icons" (Windows 10 has "Segoe MDL2
/// Assets", with the same symbols at the same places).
const FIRST_FLUENT_BUILD: u32 = 22000;

/// Makes the bundled font files usable by this process's drawing (nowhere else: they're private
/// to it). A file Windows refuses is logged and skipped; text then falls back to Segoe UI.
pub(in crate::shell_menu) fn load_fonts(files: &[&[u8]]) {
    for file in files {
        let Ok(size) = u32::try_from(file.len()) else {
            continue;
        };
        let count = 0u32;
        // SAFETY: the bytes are a static font file that outlives the process's use of it
        // (Windows copies them anyway); `count` is a local.
        let loaded =
            unsafe { AddFontMemResourceEx(file.as_ptr().cast(), size, None, &raw const count) };
        if loaded.is_invalid() {
            log::debug!("Windows refused a bundled font; the menu falls back to Segoe UI");
        }
    }
}

/// A solid brush.
pub(super) struct Brush(pub(super) HBRUSH);

impl Brush {
    pub(super) fn new(rgb: u32) -> Self {
        // SAFETY: plain call; the brush is deleted on drop.
        Self(unsafe { CreateSolidBrush(colour(rgb)) })
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        // SAFETY: the brush was made by `new` and is deleted once, after the menu closed.
        let _deleted = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
    }
}

/// A font.
pub(super) struct Font(pub(super) HFONT);

impl Font {
    /// `family` at `height` pixels: weight 600 when `bold`.
    ///
    /// Windows' older drawing knows Inter's heavier weights as their own families ("Inter
    /// SemiBold"), so that name is tried first, then the family with a weight asked for.
    pub(super) fn text(family: &str, height: i32, bold: bool) -> Self {
        if bold {
            let named = format!("{family} SemiBold");
            let font = Self::make(&named, height, FW_NORMAL.0);
            if font.face_is(&named) {
                return font;
            }
            return Self::make(family, height, FW_SEMIBOLD.0);
        }
        Self::make(family, height, FW_NORMAL.0)
    }

    /// Windows' symbol font (ticks, dots, arrows) at `height` pixels.
    pub(super) fn symbols(height: i32) -> Self {
        let modern = windows_version::build().is_some_and(|b| b >= FIRST_FLUENT_BUILD);
        let family = if modern {
            "Segoe Fluent Icons"
        } else {
            "Segoe MDL2 Assets"
        };
        Self::make(family, height, FW_NORMAL.0)
    }

    fn make(family: &str, height: i32, weight: u32) -> Self {
        let name: Vec<u16> = family.encode_utf16().chain([0]).collect();
        // SAFETY: a nul-terminated name that outlives the call; the font is deleted on drop.
        // A negative height asks for the letters' own height, as CSS sizes do.
        Self(unsafe {
            CreateFontW(
                -height.abs(),
                0,
                0,
                0,
                i32::try_from(weight).unwrap_or(400),
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_TT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0.into(),
                PCWSTR(name.as_ptr()),
            )
        })
    }

    /// Whether Windows gave the face asked for (it quietly substitutes another when it has none).
    fn face_is(&self, family: &str) -> bool {
        let Some(dc) = MemoryDc::new() else {
            return false;
        };
        let _font = dc.select(HGDIOBJ(self.0.0));
        let mut face = [0u16; 64];
        // SAFETY: the buffer and its length match.
        let length = unsafe { GetTextFaceW(dc.0, Some(&mut face)) };
        let length = usize::try_from(length).unwrap_or(0).min(face.len());
        let got = String::from_utf16_lossy(face.get(..length).unwrap_or_default());
        got.trim_end_matches('\0').eq_ignore_ascii_case(family)
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: the font was made by `make` and is deleted once, never while selected (each
        // selection is put back before the drawing call returns).
        let _deleted = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
    }
}

/// A drawing surface in memory, for measuring text and drawing icons.
pub(super) struct MemoryDc(pub(super) HDC);

impl MemoryDc {
    pub(super) fn new() -> Option<Self> {
        // SAFETY: plain call; the surface is deleted on drop.
        let dc = unsafe { CreateCompatibleDC(None) };
        (!dc.is_invalid()).then_some(Self(dc))
    }

    /// Selects `object` until the returned guard drops.
    pub(super) fn select(&self, object: HGDIOBJ) -> Selected {
        Selected::new(self.0, object)
    }
}

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: made by `new`, deleted once.
        let _deleted = unsafe { DeleteDC(self.0) };
    }
}

/// An object selected into a surface; the one it replaced goes back on drop.
pub(super) struct Selected {
    dc: HDC,
    previous: HGDIOBJ,
}

impl Selected {
    pub(super) fn new(dc: HDC, object: HGDIOBJ) -> Self {
        // SAFETY: `dc` is live for the guard's life; `object` outlives it.
        let previous = unsafe { SelectObject(dc, object) };
        Self { dc, previous }
    }
}

impl Drop for Selected {
    fn drop(&mut self) {
        if !self.previous.is_invalid() {
            // SAFETY: puts back what `new` replaced, on the same live surface.
            let _was = unsafe { SelectObject(self.dc, self.previous) };
        }
    }
}

/// `0xRRGGBB` as Windows writes colours (`0x00BBGGRR`).
pub(super) fn colour(rgb: u32) -> COLORREF {
    let (r, g, b) = ((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff);
    COLORREF(r | (g << 8) | (b << 16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_turned_round_for_windows() {
        assert_eq!(colour(0x112233), COLORREF(0x332211));
        assert_eq!(colour(0xff0000), COLORREF(0x0000ff));
    }
}
