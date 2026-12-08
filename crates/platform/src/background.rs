//! Background priority for helper threads that read a lot of the disk (Phase 5: the subfolder
//! search walk, later the name index): Windows' "background mode" lowers the thread's CPU and
//! disk priority, so a long search never makes the rest of the PC feel slow. And the whole of
//! Shile made quiet while it runs with no window ([`set_quiet`]).

use windows::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetCurrentThread, NORMAL_PRIORITY_CLASS,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetPriorityClass,
    SetProcessInformation, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
    THREAD_PRIORITY_BELOW_NORMAL,
};

/// Makes the whole process quiet (below normal priority, and Windows' power-saving mode, which
/// prefers slow, frugal processor cores) or puts it back to full speed. Quick: for any thread.
/// Failing is harmless, and logged.
///
/// Not Windows' "background mode" for processes: that also holds a program to a little memory, so
/// the search lists would be pushed out to the disk and read back over and over.
pub fn set_quiet(quiet: bool) {
    let throttling = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        // Back at full speed, Windows decides again, as it does for any program.
        ControlMask: if quiet {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
        StateMask: if quiet {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    let class = if quiet {
        BELOW_NORMAL_PRIORITY_CLASS
    } else {
        NORMAL_PRIORITY_CLASS
    };
    let size = u32::try_from(size_of_val(&throttling)).unwrap_or(0);
    // SAFETY: both only change this process's own scheduling, through its pseudo-handle;
    // `throttling` is the structure this kind of information takes, with its true size.
    let (priority, saving) = unsafe {
        (
            SetPriorityClass(GetCurrentProcess(), class),
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                (&raw const throttling).cast(),
                size,
            ),
        )
    };
    for failed in [priority.err(), saving.err()].into_iter().flatten() {
        log::debug!("Shile's priority not changed (quiet: {quiet}): {failed}");
    }
}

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
