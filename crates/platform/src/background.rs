//! Background priority for helper threads that read a lot of the disk (Phase 5: the subfolder
//! search walk, later the name index): Windows' "background mode" lowers the thread's CPU and
//! disk priority, so a long search never makes the rest of the PC feel slow.

use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_PRIORITY_BELOW_NORMAL,
};

/// Puts the calling thread in background mode for the rest of its life. Call it at the start of
/// a helper thread made for the job (never on the window's thread). Failing is harmless: the
/// thread just runs at normal priority, and that's logged.
pub fn lower_this_thread() {
    // SAFETY: GetCurrentThread returns a pseudo-handle for the calling thread, valid for the
    // call; SetThreadPriority only changes this thread's own scheduling.
    let result = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    if let Err(e) = result {
        log::debug!("background mode not set: {e}");
    }
}

/// Lowers only the calling thread's share of the processor, not its disk priority: for work the
/// user is waiting for (reading inside files), which Windows' background mode slows down many
/// times over. Failing is harmless, as above.
pub fn ease_this_thread() {
    // SAFETY: as in `lower_this_thread`.
    let result = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    if let Err(e) = result {
        log::debug!("thread priority not lowered: {e}");
    }
}
