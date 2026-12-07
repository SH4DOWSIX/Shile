//! Which window the mouse pointer is over, and where in it (Phase 2 task 15b: a tab dragged out
//! of one Shile window and let go over another joins that window); and screen positions for
//! showing a menu (at the pointer, or at a point in a window).
//!
//! Windows answers with the topmost window under the pointer, whichever program it belongs to, so
//! windows lying on top of each other are told apart correctly. The caller compares the answer
//! with its own windows.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, WindowFromPoint,
};

use crate::window_frame::WindowId;

/// The top-level window under the pointer, and the pointer's place in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnderPointer {
    pub window: WindowId,
    /// Physical pixels from the left of the window's content (its client area).
    pub x: i32,
    /// Physical pixels from the top of the window's content.
    pub y: i32,
}

/// Where the mouse pointer is now, in screen pixels (for showing a menu there).
pub fn screen_position() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: `point` is a local the call writes the pointer's screen position into.
    match unsafe { GetCursorPos(&raw mut point) } {
        Ok(()) => Some((point.x, point.y)),
        Err(e) => {
            log::debug!("couldn't read the pointer's position: {e}");
            None
        }
    }
}

/// A point in `window`'s content (physical pixels from its top left) as a point on the screen
/// (for showing a menu there), or `None` if Windows can't say.
pub fn screen_point(window: WindowId, x: i32, y: i32) -> Option<(i32, i32)> {
    let mut point = POINT { x, y };
    // SAFETY: `point` is a local the call converts in place; a window that's gone just fails.
    unsafe { ClientToScreen(HWND(window.0 as *mut _), &raw mut point) }
        .as_bool()
        .then_some((point.x, point.y))
}

/// The top-level window under the mouse pointer now (the desktop counts as a window), or `None`
/// if Windows can't say.
pub fn window_under_pointer() -> Option<UnderPointer> {
    let mut point = POINT::default();
    // SAFETY: `point` is a local the call writes the pointer's screen position into.
    if let Err(e) = unsafe { GetCursorPos(&raw mut point) } {
        log::debug!("couldn't read the pointer's position: {e}");
        return None;
    }
    // SAFETY: takes a point by value and only returns a handle (or null).
    let child = unsafe { WindowFromPoint(point) };
    if child.is_invalid() {
        return None;
    }
    // SAFETY: `child` is a window handle Windows just gave; the call only reads it.
    let root: HWND = unsafe { GetAncestor(child, GA_ROOT) };
    let root = if root.is_invalid() { child } else { root };
    // SAFETY: `root` is a live window handle and `point` a local the call converts in place.
    if !unsafe { ScreenToClient(root, &raw mut point) }.as_bool() {
        return None;
    }
    Some(UnderPointer {
        window: WindowId(root.0 as isize),
        x: point.x,
        y: point.y,
    })
}
