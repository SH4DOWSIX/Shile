//! Shile's side of the PDF helpers: [`look`] asks one about a file, and waits.
//!
//! Each of a search's reading threads takes a helper from the pool ([`PdfHelpers`]) for one file
//! and puts it back. One that **crashes**, **takes too long** ([`TIME_LIMIT`]), **says something
//! garbled** or is working on a search no longer wanted is stopped instead, and the next file gets
//! a new one. Helpers nobody has used for [`IDLE_CLOSE`] are let go.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use shile_core::exact_path::ExactPath;
use shile_core::search::inside::Looked;
use shile_core::search::inside::message::{PdfReply, PdfRequest};
use shile_core::shell_menu::{decode, encode};

use super::HOST_ARGUMENT;
use crate::helper_process::CREATE_NO_WINDOW;

/// A file taking longer than this is given up. (The helper gives up by itself a little earlier;
/// this is for one that's stuck.)
pub const TIME_LIMIT: Duration = Duration::from_secs(15);
/// A helper nobody has used for this long is let go.
const IDLE_CLOSE: Duration = Duration::from_secs(30);
/// How often the stop flag is looked at while waiting for an answer.
const STOP_CHECK: Duration = Duration::from_millis(50);
/// No answer is longer than this (a snippet is a few hundred characters).
const MAX_ANSWER: u64 = 64 * 1024;
/// Helpers run below Shile's priority, so reading PDFs never slows the window.
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// The helpers kept ready for the next file.
static HELPERS: LazyLock<Option<PdfHelpers>> = LazyLock::new(|| match std::env::current_exe() {
    Ok(exe) => Some(PdfHelpers::starting(exe)),
    Err(e) => {
        log::warn!("no PDF helpers: {e}");
        None
    }
});

/// Looks for `words` in the PDF at `path`, in a helper process. Returns early, whatever the
/// answer, once `stop` is set.
pub fn look(path: &Path, words: &[String], stop: &AtomicBool) -> Looked {
    match &*HELPERS {
        Some(helpers) => helpers.look(path, words, stop),
        None => Looked::Skipped,
    }
}

/// Helper processes, started when needed.
#[derive(Debug)]
pub struct PdfHelpers {
    exe: PathBuf,
    idle: Arc<Mutex<Idle>>,
}

/// Helpers not working now.
#[derive(Debug, Default)]
struct Idle {
    /// Each, and since when.
    helpers: Vec<(Helper, Instant)>,
    /// The thread that lets go of unused ones is running.
    tidying: bool,
}

/// A running helper. Stopped when dropped.
#[derive(Debug)]
struct Helper {
    child: Child,
    input: ChildStdin,
    answers: Receiver<String>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        if let Err(e) = self.child.kill() {
            log::debug!("couldn't stop a PDF helper: {e}");
        }
    }
}

impl PdfHelpers {
    /// Helpers that are `exe --pdf-host`.
    pub fn starting(exe: PathBuf) -> Self {
        Self {
            exe,
            idle: Arc::default(),
        }
    }

    /// Looks for `words` in the PDF at `path` (see [`look`]).
    pub fn look(&self, path: &Path, words: &[String], stop: &AtomicBool) -> Looked {
        let waiting = self.idle.lock().helpers.pop();
        let mut helper = match waiting {
            Some((helper, _)) => helper,
            None => match Helper::start(&self.exe) {
                Ok(helper) => helper,
                Err(e) => {
                    log::warn!("couldn't start a PDF helper: {e}");
                    return Looked::Skipped;
                }
            },
        };
        let request = PdfRequest {
            path: ExactPath::new(path),
            words: words.to_vec(),
        };
        match helper.ask(&request, stop) {
            Ok(reply) => {
                self.put_back(helper);
                reply.into()
            }
            Err(why) => {
                if !stop.load(Ordering::Relaxed) {
                    log::info!("{} not searched: {why}", path.display());
                }
                Looked::Skipped
            }
        }
    }

    /// Keeps `helper` for the next file, with a thread letting go of those no longer used (it
    /// ends once none are left here).
    fn put_back(&self, helper: Helper) {
        let mut idle = self.idle.lock();
        idle.helpers.push((helper, Instant::now()));
        if std::mem::replace(&mut idle.tidying, true) {
            return;
        }
        drop(idle);
        let idle = Arc::downgrade(&self.idle);
        let spawned = std::thread::Builder::new()
            .name("pdf-helpers".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(IDLE_CLOSE / 2);
                    let Some(idle) = idle.upgrade() else { return };
                    let mut idle = idle.lock();
                    idle.helpers
                        .retain(|(_, since)| since.elapsed() < IDLE_CLOSE);
                    if idle.helpers.is_empty() {
                        idle.tidying = false;
                        return;
                    }
                }
            });
        if let Err(e) = spawned {
            log::warn!("PDF helpers stay until the next search: {e}");
            self.idle.lock().tidying = false;
        }
    }
}

impl Helper {
    fn start(exe: &Path) -> std::io::Result<Self> {
        let mut child = Command::new(exe)
            .arg(HOST_ARGUMENT)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
            .spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(std::io::Error::other("no line to the helper"));
        };
        let (sender, answers) = channel();
        let helper = Self {
            child,
            input,
            answers,
        };
        std::thread::Builder::new()
            .name("pdf-helper-out".into())
            .spawn(move || {
                let mut output = BufReader::new(output);
                loop {
                    let mut line = String::new();
                    match output.by_ref().take(MAX_ANSWER).read_line(&mut line) {
                        Ok(0) | Err(_) => return,
                        Ok(_) if sender.send(line).is_err() => return,
                        Ok(_) => {}
                    }
                }
            })?;
        Ok(helper)
    }

    /// Sends `request` and waits for the answer.
    fn ask(&mut self, request: &PdfRequest, stop: &AtomicBool) -> Result<PdfReply, String> {
        let line = encode(request)?;
        writeln!(self.input, "{line}")
            .and_then(|()| self.input.flush())
            .map_err(|e| format!("the helper has ended ({e})"))?;
        let asked = Instant::now();
        loop {
            match self.answers.recv_timeout(STOP_CHECK) {
                Ok(line) => return decode(&line),
                Err(RecvTimeoutError::Disconnected) => return Err("the helper ended".to_owned()),
                Err(RecvTimeoutError::Timeout) if stop.load(Ordering::Relaxed) => {
                    return Err("no longer wanted".to_owned());
                }
                Err(RecvTimeoutError::Timeout) if asked.elapsed() > TIME_LIMIT => {
                    return Err("it took too long".to_owned());
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}
