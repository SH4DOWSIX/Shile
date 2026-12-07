//! The thumbnail helper itself: what `shile.exe --thumb-host` runs instead of Shile's window.
//!
//! It says [`Reply::Ready`], then reads [`ThumbRequest`]s from its input, one per line, and
//! answers each with a [`Reply`] frame on its output, from [`PARALLEL`] threads of its own (each
//! with COM set up, as Windows' thumbnail add-ons expect). When its input closes (Shile quit, or
//! let it go after a quiet spell) it quits. It runs at lower priority than Shile (set when Shile
//! starts it), so making thumbnails never slows the window down.
//!
//! Its log goes to standard error, which Shile copies into its own. Nothing else may write to
//! standard output: that line carries only frames.

use std::collections::VecDeque;
use std::io::{BufRead as _, Write as _};
use std::sync::Arc;

use parking_lot::{Condvar, Mutex};
use shile_core::shell_menu::decode;
use shile_core::thumbnails::protocol::{Reply, ThumbRequest, write_reply};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

use super::PARALLEL;
use super::extract;

/// Requests read but not yet started, oldest first (Shile already sends them in its order).
type Inbox = Arc<(Mutex<VecDeque<ThumbRequest>>, Condvar)>;

/// Runs the helper; returns the process's exit code.
pub fn run() -> i32 {
    crate::helper_process::settle_start_cursor();
    let inbox: Inbox = Arc::default();
    for n in 0..PARALLEL {
        let inbox = Arc::clone(&inbox);
        let started = std::thread::Builder::new()
            .name(format!("thumbnails-{n}"))
            .spawn(move || work(&inbox));
        if let Err(e) = started {
            log::warn!("couldn't start a thumbnail thread: {e}");
            return 1;
        }
    }
    send(&Reply::Ready);
    for line in std::io::stdin().lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(e) => {
                log::warn!("couldn't read a request: {e}");
                return 1;
            }
        };
        match decode::<ThumbRequest>(&line) {
            Ok(request) => {
                let (queue, wake) = &*inbox;
                queue.lock().push_back(request);
                wake.notify_one();
            }
            Err(e) => {
                log::warn!("unreadable request: {e}");
                return 1;
            }
        }
    }
    // Shile closed the line: quit, leaving any thumbnails still being made.
    0
}

/// One of the helper's threads: makes thumbnails until the process ends.
fn work(inbox: &Inbox) {
    // SAFETY: called once at the start of this thread, before any other COM use on it.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if init.is_err() {
        log::warn!("COM setup failed ({init:?}); trying anyway");
    }
    let (queue, wake) = &**inbox;
    loop {
        let request = {
            let mut waiting = queue.lock();
            loop {
                if let Some(request) = waiting.pop_front() {
                    break request;
                }
                wake.wait(&mut waiting);
            }
        };
        let path = request.path.to_path_buf();
        let reply = match extract::thumbnail(&path, request.size) {
            Some(thumb) => Reply::Picture {
                id: request.id,
                thumb,
            },
            None => Reply::Nothing { id: request.id },
        };
        send(&reply);
    }
}

/// Writes one frame to Shile, whole: the output is shared by the helper's threads, and holding
/// its lock keeps another thread's frame from landing in the middle.
fn send(reply: &Reply) {
    let mut out = std::io::stdout().lock();
    if let Err(e) = write_reply(&mut out, reply).and_then(|()| out.flush()) {
        // Shile has gone; nothing more to tell.
        log::debug!("couldn't answer Shile: {e}");
    }
}
