//! Asks Windows to draw the window's frame the Shile way (docs/DESIGN.md, "Window"): rounded corners,
//! a 1 px outline in the theme's `frame` colour, light or dark to match the theme, and (when the
//! user switches it on, Phase 2 task 13) the Mica backdrop behind the title bar.
//!
//! Corners, outline and Mica are Windows 11 features (Mica from version 22H2). Older Windows simply
//! says no, which leaves its normal square corners, outline and a solid title bar: the design's
//! planned fallback. Nothing here can fail in a way the user would notice, so problems are only
//! logged; [`style`] reports whether Mica was accepted, so the app draws a solid title bar
//! otherwise.

use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE,
    DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::core::BOOL;

/// A top-level window, as the number Windows knows it by (its `HWND`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowId(pub isize);

/// How Shile wants the window's frame drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameStyle {
    /// The outline's colour (`0xRRGGBB`).
    pub outline_rgb: u32,
    /// Whether the theme is dark (Windows tints Mica and its own frame parts to match).
    pub dark: bool,
    /// Whether to show the Mica backdrop.
    pub mica: bool,
}

/// Asks for rounded corners, the outline, dark or light, and Mica on or off. Call when the window
/// opens and again whenever the theme changes. Returns whether Windows accepted the backdrop
/// request (`false` before Windows 11 22H2), so the caller knows if Mica can show.
pub fn style(window: WindowId, frame: FrameStyle) -> bool {
    let hwnd = HWND(window.0 as *mut core::ffi::c_void);
    let corners: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
    let outline = colorref(frame.outline_rgb);
    let dark = BOOL::from(frame.dark);
    let backdrop: DWM_SYSTEMBACKDROP_TYPE = if frame.mica {
        DWMSBT_MAINWINDOW
    } else {
        DWMSBT_NONE
    };
    // SAFETY: `hwnd` is a live window handle given by the caller (GPUI's own window), and each
    // pointer is to a local value whose exact size is passed alongside it, as DWM requires.
    // DWM only reads the value during the call.
    let results = unsafe {
        [
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                size_of_val(&corners) as u32,
            ),
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&raw const outline).cast(),
                size_of_val(&outline) as u32,
            ),
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_of_val(&dark) as u32,
            ),
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const backdrop).cast(),
                size_of_val(&backdrop) as u32,
            ),
        ]
    };
    for result in &results {
        if let Err(e) = result {
            // Expected on Windows 10.
            log::debug!("window frame styling not supported here: {e}");
        }
    }
    let [.., backdrop_result] = results;
    backdrop_result.is_ok()
}

/// Windows stores colours as `0x00BBGGRR`.
fn colorref(rgb: u32) -> COLORREF {
    let (r, g, b) = ((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff);
    COLORREF(r | (g << 8) | (b << 16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_reordered_for_windows() {
        assert_eq!(colorref(0x112233).0, 0x00332211);
        assert_eq!(colorref(0xffffff).0, 0x00ffffff);
    }
}
