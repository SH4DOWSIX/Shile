//! What Shile's helper processes share (the right-click menu's and the thumbnails'; PLAN.md
//! §5.5): starting without a console window, and settling Windows' "starting" cursor.

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_NULL,
};

/// Starts a process with no console window (debug builds of Shile are console programs).
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Tells Windows the helper has started, first thing. Windows shows its "starting" cursor
/// (arrow and hourglass) from when a program starts until the program first waits for a window
/// message (`GetMessageW`); a helper waits on its input line instead, so without this the cursor
/// stayed busy for seconds every time one started (a menu helper starts as each menu opens). A
/// message sent to itself first makes that wait end at once.
pub(crate) fn settle_start_cursor() {
    let mut message = MSG::default();
    // SAFETY: plain calls on this thread's own queue (the first one makes it); the message sent
    // is the one taken back (WM_NULL does nothing).
    unsafe {
        let _any = PeekMessageW(&raw mut message, None, 0, 0, PM_NOREMOVE);
        if let Err(e) = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0)) {
            log::debug!("couldn't settle the starting cursor: {e}");
            return;
        }
        let _got = GetMessageW(&raw mut message, None, WM_NULL, WM_NULL);
    }
}
