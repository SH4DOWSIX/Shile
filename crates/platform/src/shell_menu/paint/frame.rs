//! The menu's window frame, while its entries are painted.
//!
//! Once a menu has entries the helper draws itself, Windows 11 stops dressing its window: the
//! rounded corners and dark border give way to Windows' old square frame with a light 3D edge.
//! So each menu window is caught as Windows makes it (a hook on this thread, the helper's only
//! UI thread): it's asked for Windows 11's rounded corners and a border in Shile's colour, and
//! its old frame is painted over in the menu's background. Where Windows can't round windows
//! (Windows 10), the frame gets a 1 px line in Shile's colour instead. The shadow stays Windows'.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, ExcludeClipRect, FillRect, FrameRect, GetWindowDC, HDC, ReleaseDC, RestoreDC,
    SaveDC,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, DefWindowProcW, GWLP_WNDPROC, GetClassNameW, GetClientRect,
    GetWindowRect, HCBT_CREATEWND, HHOOK, PRF_NONCLIENT, SetWindowLongPtrW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_CBT, WM_CREATE, WM_NCDESTROY, WM_NCPAINT, WM_PRINT, WM_SHOWWINDOW,
    WNDPROC,
};

use super::gdi::{Brush, colour};
use crate::windows_version;

/// The first Windows 11 build, which rounds windows' corners on request.
const FIRST_ROUNDED_BUILD: u32 = 22000;

/// The class Windows gives menu windows.
const MENU_CLASS: &str = "#32768";

thread_local! {
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
    /// The menu's background and line colours.
    static COLOURS: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    /// Each menu window caught, with Windows' own handling of its messages and whether it was
    /// rounded.
    static WINDOWS: RefCell<Vec<Caught>> = const { RefCell::new(Vec::new()) };
}

struct Caught {
    window: HWND,
    original: WNDPROC,
    rounded: bool,
}

/// Starts catching menu windows, to dress them in `background` with a `line` border.
pub(super) fn start(background: u32, line: u32) {
    COLOURS.with(|c| c.set((background, line)));
    if HOOK.with(Cell::get).is_some() {
        return;
    }
    // SAFETY: a hook on this thread only, with a procedure that lives as long as the program;
    // taken off by `stop`.
    let hook = unsafe { SetWindowsHookExW(WH_CBT, Some(on_window), None, GetCurrentThreadId()) };
    match hook {
        Ok(hook) => HOOK.with(|h| h.set(Some(hook))),
        Err(e) => log::debug!("couldn't watch for the menu's windows: {e}"),
    }
}

/// Stops catching menu windows (the menu closed; its windows are gone).
pub(super) fn stop() {
    if let Some(hook) = HOOK.with(Cell::take) {
        // SAFETY: the hook set by `start`, taken off once.
        if let Err(e) = unsafe { UnhookWindowsHookEx(hook) } {
            log::debug!("couldn't stop watching for menu windows: {e}");
        }
    }
}

/// Windows' word that a window is being made on this thread: menu windows are dressed.
unsafe extern "system" fn on_window(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if u32::try_from(code).is_ok_and(|code| code == HCBT_CREATEWND) {
        let window = HWND(wparam.0 as *mut _);
        if is_menu(window) {
            dress(window);
        }
    }
    // SAFETY: passes the word on, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn is_menu(window: HWND) -> bool {
    let mut class = [0u16; 16];
    // SAFETY: the buffer and its length match.
    let length = unsafe { GetClassNameW(window, &mut class) };
    let length = usize::try_from(length).unwrap_or(0).min(class.len());
    String::from_utf16_lossy(class.get(..length).unwrap_or_default()) == MENU_CLASS
}

/// Takes over painting `window`'s frame (it's rounded once made, in `menu_window`).
fn dress(window: HWND) {
    // SAFETY: swaps in `menu_window` as the window's message handler; it hands every message to
    // the one it replaced first, and is forgotten when the window goes.
    let original =
        unsafe { SetWindowLongPtrW(window, GWLP_WNDPROC, menu_window as *const () as isize) };
    if original == 0 {
        return;
    }
    // SAFETY: a non-zero value from GWLP_WNDPROC is the window's message handler.
    let original: WNDPROC = unsafe { std::mem::transmute(original) };
    WINDOWS.with(|w| {
        w.borrow_mut().push(Caught {
            window,
            original,
            rounded: false,
        });
    });
}

/// Asks Windows 11 to round `window` with a border in Shile's colour; whether it agreed.
fn round(window: HWND) -> bool {
    if !windows_version::build().is_some_and(|b| b >= FIRST_ROUNDED_BUILD) {
        return false;
    }
    let (_, line) = COLOURS.with(Cell::get);
    let corners = DWMWCP_ROUND;
    let border = colour(line);
    // SAFETY: a live window of this thread; each value is a local of the size given.
    let agreed = unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            std::ptr::from_ref(&corners).cast(),
            size_of_u32(&corners),
        )
        .and_then(|()| {
            DwmSetWindowAttribute(
                window,
                DWMWA_BORDER_COLOR,
                std::ptr::from_ref(&border).cast(),
                size_of_u32(&border),
            )
        })
    };
    if let Err(e) = &agreed {
        log::debug!("Windows wouldn't round the menu: {e}");
    }
    agreed.is_ok()
}

fn size_of_u32<T>(_: &T) -> u32 {
    u32::try_from(std::mem::size_of::<T>()).unwrap_or(0)
}

/// A caught menu window's messages: Windows handles each as usual, then the frame is painted
/// over.
unsafe extern "system" fn menu_window(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let caught = WINDOWS.with(|w| {
        w.borrow()
            .iter()
            .find(|c| c.window == window)
            .map(|c| (c.original, c.rounded))
    });
    let Some((original, rounded)) = caught else {
        // SAFETY: not one caught (can't happen); Windows' usual handling.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    // SAFETY: Windows' own handler for this window, with the message as given.
    let result = unsafe { CallWindowProcW(original, window, message, wparam, lparam) };
    match message {
        // Windows' own handler sets the menu's frame up as it's made and shown, which undoes a
        // rounding asked for earlier, so it's asked again then.
        WM_CREATE | WM_SHOWWINDOW => {
            let rounded = round(window);
            WINDOWS.with(|w| {
                if let Some(caught) = w.borrow_mut().iter_mut().find(|c| c.window == window) {
                    caught.rounded = rounded;
                }
            });
        }
        WM_NCPAINT => {
            // SAFETY: the window's whole surface, given back once painted.
            unsafe {
                let dc = GetWindowDC(Some(window));
                if !dc.is_invalid() {
                    paint_frame(window, dc, rounded);
                    let _released = ReleaseDC(Some(window), dc);
                }
            }
        }
        // Menus fade in from a picture of themselves, made with WM_PRINT.
        WM_PRINT if lparam.0 & PRF_NONCLIENT as isize != 0 => {
            paint_frame(window, HDC(wparam.0 as *mut _), rounded);
        }
        WM_NCDESTROY => WINDOWS.with(|w| w.borrow_mut().retain(|c| c.window != window)),
        _ => {}
    }
    result
}

/// Paints the frame around the menu's entries: the background, and on square windows a line.
fn paint_frame(window: HWND, dc: HDC, rounded: bool) {
    let (background, line) = COLOURS.with(Cell::get);
    let mut outer = RECT::default();
    let mut inner = RECT::default();
    let mut corner = POINT::default();
    // SAFETY: the window is live; the outputs are locals.
    let measured = unsafe {
        GetWindowRect(window, &raw mut outer).is_ok()
            && GetClientRect(window, &raw mut inner).is_ok()
            && ClientToScreen(window, &raw mut corner).as_bool()
    };
    if !measured {
        return;
    }
    let whole = RECT {
        left: 0,
        top: 0,
        right: outer.right - outer.left,
        bottom: outer.bottom - outer.top,
    };
    let (dx, dy) = (corner.x - outer.left, corner.y - outer.top);
    let background = Brush::new(background);
    let line = Brush::new(line);
    // SAFETY: a live surface for the whole window; its drawing area is put back after.
    unsafe {
        let saved = SaveDC(dc);
        let _left = ExcludeClipRect(dc, dx, dy, dx + inner.right, dy + inner.bottom);
        FillRect(dc, &raw const whole, background.0);
        if !rounded {
            FrameRect(dc, &raw const whole, line.0);
        }
        let _restored = RestoreDC(dc, saved);
    }
}
