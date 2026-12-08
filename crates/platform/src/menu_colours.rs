//! Draws Windows' own menus dark or light, matching Shile rather than Windows' setting: the
//! right-click menu ([`crate::shell_menu`]) and the menu of the icon in the system tray
//! ([`crate::notification_icon`]).
//!
//! Windows has no public switch for this. Explorer and many programs (Notepad++, for one) use
//! three functions `uxtheme.dll` exports by number only, present since Windows 10 version 1903
//! (build 18362): "SetPreferredAppMode" (135), "AllowDarkModeForWindow" (133) and
//! "FlushMenuThemes" (136). On older builds number 135 means something else, so nothing is done
//! there and the menu follows Windows. If a function is missing the menu is simply drawn
//! Windows' way: it only changes colours.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{BOOL, PCSTR, w};

use crate::windows_version;

/// The first build with these functions (Windows 10 version 1903).
const FIRST_BUILD: u32 = 18362;

/// How a menu is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuColours {
    /// As Windows' own setting says when the menu opens.
    #[default]
    LikeWindows,
    Dark,
    Light,
}

/// "SetPreferredAppMode": 1 = as Windows' setting says, 2 = always dark, 3 = always light.
type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
/// "AllowDarkModeForWindow".
type AllowDarkModeForWindow = unsafe extern "system" fn(HWND, BOOL) -> BOOL;
/// "FlushMenuThemes".
type FlushMenuThemes = unsafe extern "system" fn();

/// Draws this process's menus in `colours`, with `window` owning them.
pub(crate) fn follow(colours: MenuColours, window: HWND) {
    if !windows_version::build().is_some_and(|b| b >= FIRST_BUILD) {
        return;
    }
    // SAFETY: loads a Windows library from System32 only; the handle is kept for the process's
    // life (the functions are used once, and the menu keeps using the library).
    let Ok(uxtheme) =
        (unsafe { LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) })
    else {
        return;
    };
    // An export by number is asked for with the number in place of a name pointer.
    let by_number = |n: usize| PCSTR(n as *const u8);
    // SAFETY: `uxtheme` is loaded; each address is cast to the type these exports have had since
    // build 18362 (checked above), and called with plain values and a live window handle.
    unsafe {
        if let Some(set_mode) = GetProcAddress(uxtheme, by_number(135)) {
            let set_mode: SetPreferredAppMode = std::mem::transmute(set_mode);
            set_mode(match colours {
                MenuColours::LikeWindows => 1,
                MenuColours::Dark => 2,
                MenuColours::Light => 3,
            });
        }
        if let Some(allow) = GetProcAddress(uxtheme, by_number(133)) {
            let allow: AllowDarkModeForWindow = std::mem::transmute(allow);
            let _was_allowed = allow(window, BOOL::from(colours != MenuColours::Light));
        }
        if let Some(flush) = GetProcAddress(uxtheme, by_number(136)) {
            let flush: FlushMenuThemes = std::mem::transmute(flush);
            flush();
        }
    }
}
