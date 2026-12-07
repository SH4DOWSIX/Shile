//! The PDF helper itself: what `shile.exe --pdf-host` runs instead of Shile's window.
//!
//! It reads [`PdfRequest`]s from its input, one per line, and answers each with one [`PdfReply`]
//! line. When its input closes (Shile quit, or let it go) it quits. Its log goes to standard
//! error; only answers go to standard output.

use std::io::{BufRead as _, Write as _};
use std::path::Path;

use shile_core::search::inside::Looked;
use shile_core::search::inside::message::{PdfReply, PdfRequest};
use shile_core::shell_menu::{decode, encode};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// The most memory a helper may use; past it, it ends (and the file counts as unreadable).
pub const MAX_MEMORY: usize = 1024 * 1024 * 1024;

/// Runs the helper, looking for words in each file asked for with `look`; returns the process's
/// exit code.
pub fn run(look: &dyn Fn(&Path, &[String]) -> Looked) -> i32 {
    crate::helper_process::settle_start_cursor();
    if let Err(e) = limit_memory() {
        log::warn!("the helper's memory isn't limited: {e}");
    }
    for line in std::io::stdin().lock().lines() {
        let request: PdfRequest = match line.map_err(|e| e.to_string()).and_then(|l| decode(&l)) {
            Ok(request) => request,
            Err(e) => {
                log::warn!("unreadable request: {e}");
                return 1;
            }
        };
        let looked = look(&request.path.to_path_buf(), &request.words);
        let answer = match encode(&PdfReply::from(looked)) {
            Ok(answer) => answer,
            Err(e) => {
                log::warn!("couldn't write an answer: {e}");
                return 1;
            }
        };
        let mut out = std::io::stdout().lock();
        if writeln!(out, "{answer}")
            .and_then(|()| out.flush())
            .is_err()
        {
            // Shile has gone.
            return 0;
        }
    }
    0
}

/// Has Windows end this process if it uses more than [`MAX_MEMORY`].
fn limit_memory() -> windows::core::Result<()> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.ProcessMemoryLimit = MAX_MEMORY;
    let size = u32::try_from(size_of_val(&limits)).unwrap_or(0);
    // SAFETY: a new unnamed job; `limits` is the structure this information class takes, `size`
    // its size, and it outlives the call. The job's handle is kept for the process's life.
    unsafe {
        let job = CreateJobObjectW(None, None)?;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size,
        )?;
        AssignProcessToJobObject(job, GetCurrentProcess())
    }
}
