//! Reading a drive into a [`NameIndex`] (Phase 5 task 5a).
//!
//! Several reading threads list folders at once (a drive answers faster when it's asked for more
//! than one folder at a time, an SSD especially), while the calling thread puts their listings
//! into the index in the order they arrive. A folder gets its item number when its own folder's
//! listing comes in, before it's read, so folders always have smaller numbers than what's inside
//! them. The app makes each reading thread a background one ([`BuildJob::prepare_thread`]), so
//! building never makes the PC feel slow.
//!
//! Only listings are read: no file is ever opened. Links and junctions are kept by name but never
//! followed. A few of Windows' own bookkeeping folders are kept by name but not read
//! ([`NOT_READ`]). A folder that can't be read is counted and skipped; if the drive's root can't
//! be read the build fails. A name Windows holds that isn't valid Unicode (very rare) is left
//! out with everything inside it, since its path couldn't be put back together exactly.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::{Condvar, Mutex};

use super::names::{NameTableBuilder, TooMany};
use super::{Facts, IN_ROOT, ItemFlags, ItemId, NameIndex};
use crate::entry::{Entry, EntryKind};
use crate::fs::{Fs, FsError};

/// Folders (below the drive's root) whose own names are kept but whose contents aren't read:
/// Windows' bookkeeping, unreadable or only clutter in results (`WinSxS` alone holds over
/// 100,000 copies of system files). Compared ignoring case.
pub const NOT_READ: &[&str] = &[
    "System Volume Information",
    "$Recycle.Bin",
    r"Windows\WinSxS",
];

/// How often [`build`] reports its progress.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// How long the calling thread waits for a listing before checking the stop flag again.
const STOP_CHECK_EVERY: Duration = Duration::from_millis(100);

/// What a build needs to know besides the file system.
pub struct BuildJob<'a> {
    /// The folder read (a drive's root, `C:\`).
    pub root: PathBuf,
    /// The drive's serial number, kept with the index (0 when unknown).
    pub volume: u32,
    /// How many folders are read at once (at least one).
    pub threads: usize,
    /// Run at the start of each reading thread (the app puts it in background mode).
    pub prepare_thread: &'a (dyn Fn() + Sync),
    /// Now (kept as the index's "built at").
    pub now: SystemTime,
}

/// How far a build has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Folders read so far.
    pub folders: u64,
    /// Items kept so far.
    pub items: u64,
    /// Folders that couldn't be read.
    pub unreadable: u64,
}

/// Why a build gave no index.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    /// The drive's root couldn't be read.
    #[error("the drive couldn't be read: {0}")]
    Unreadable(FsError),
    /// The stop flag was set.
    #[error("stopped before it was done")]
    Stopped,
    /// The drive holds more items or names than one index can (over 4 billion items, or 4 GB of
    /// distinct names).
    #[error("the drive holds too many items for one list")]
    TooMany,
}

impl From<TooMany> for BuildError {
    fn from(_: TooMany) -> Self {
        Self::TooMany
    }
}

/// A folder waiting to be read.
struct Task {
    /// Its item number ([`IN_ROOT`] for the root).
    folder: ItemId,
    path: PathBuf,
    /// The "a folder above is hidden" flags its contents get.
    inherited: ItemFlags,
}

/// The folders waiting to be read, shared with the reading threads.
#[derive(Default)]
struct Queue {
    tasks: VecDeque<Task>,
    /// No more work: the reading threads end.
    closed: bool,
}

/// Reads everything below `job.root` into an index, reporting progress to `progress` a few
/// times a second. Returns early with [`BuildError::Stopped`] once `stop` is set (reading
/// threads finish the folder they're on, then end).
pub fn build(
    job: &BuildJob<'_>,
    fs: &dyn Fs,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<NameIndex, BuildError> {
    let queue = Mutex::new(Queue::default());
    let ready = Condvar::new();
    std::thread::scope(|scope| {
        let (send, listings) = mpsc::channel::<(Task, Result<Vec<Entry>, FsError>)>();
        for _ in 0..job.threads.max(1) {
            let send = send.clone();
            let (queue, ready) = (&queue, &ready);
            scope.spawn(move || {
                (job.prepare_thread)();
                while let Some(task) = next_task(queue, ready) {
                    // A listing that panics counts as unreadable: its answer must still come
                    // back, or the build would wait for it forever.
                    let listing =
                        std::panic::catch_unwind(AssertUnwindSafe(|| fs.read_dir(&task.path)))
                            .unwrap_or_else(|_panicked| {
                                Err(FsError::Other("reading the folder failed".to_owned()))
                            });
                    if send.send((task, listing)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(send);
        let result = gather(job, &queue, &ready, &listings, stop, progress);
        queue.lock().closed = true;
        ready.notify_all();
        result
    })
}

/// The next folder to read, waiting for one; `None` once the queue is closed.
fn next_task(queue: &Mutex<Queue>, ready: &Condvar) -> Option<Task> {
    let mut queue = queue.lock();
    loop {
        if queue.closed {
            return None;
        }
        if let Some(task) = queue.tasks.pop_front() {
            return Some(task);
        }
        ready.wait(&mut queue);
    }
}

/// The calling thread's part: hands out folders and puts the listings into the index.
fn gather(
    job: &BuildJob<'_>,
    queue: &Mutex<Queue>,
    ready: &Condvar,
    listings: &mpsc::Receiver<(Task, Result<Vec<Entry>, FsError>)>,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<NameIndex, BuildError> {
    let mut index = NameIndex::starting(job.root.clone(), job.volume, seconds(job.now), 0);
    let mut names = NameTableBuilder::default();
    let mut done = Progress::default();
    let mut outstanding = 1_usize;
    queue.lock().tasks.push_back(Task {
        folder: IN_ROOT,
        path: job.root.clone(),
        inherited: ItemFlags::empty(),
    });
    ready.notify_one();
    let mut next_report = Instant::now() + PROGRESS_EVERY;
    while outstanding > 0 {
        if stop.load(Ordering::Relaxed) {
            return Err(BuildError::Stopped);
        }
        let (task, listing) = match listings.recv_timeout(STOP_CHECK_EVERY) {
            Ok(received) => received,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            // Every reading thread ended (one panicked): the listing can't be finished.
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(BuildError::Unreadable(FsError::Other(
                    "the reading threads stopped".to_owned(),
                )));
            }
        };
        outstanding -= 1;
        let children = match listing {
            Ok(children) => children,
            Err(e) if task.folder == IN_ROOT => return Err(BuildError::Unreadable(e)),
            Err(_) => {
                done.unreadable += 1;
                continue;
            }
        };
        done.folders += 1;
        let mut found = Vec::new();
        for child in children {
            if !child.has_exact_name() {
                continue;
            }
            let facts = Facts::of(&child, task.inherited);
            let id = index.push(&mut names, task.folder, &child.name, facts)?;
            // A cloud folder never opened isn't asked for its list: it's kept as a name only.
            if child.kind == EntryKind::Dir && !child.attributes.online_only {
                let path = child.path_in(&task.path);
                if !is_not_read(&job.root, &path) {
                    found.push(Task {
                        folder: id,
                        path,
                        inherited: facts.flags.for_contents(),
                    });
                }
            }
        }
        done.items = index.len() as u64;
        if !found.is_empty() {
            outstanding += found.len();
            queue.lock().tasks.extend(found);
            ready.notify_all();
        }
        let now = Instant::now();
        if now >= next_report {
            next_report = now + PROGRESS_EVERY;
            progress(done);
        }
    }
    index.unreadable = done.unreadable;
    index.finish(names);
    progress(done);
    Ok(index)
}

/// A moment in whole seconds since 1970 (0 before it).
pub(super) fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether `path` (below `root`) is one of the folders not read.
fn is_not_read(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root)
        .is_ok_and(|below| is_not_read_below(&below.to_string_lossy()))
}

/// Whether `below` (a path below the drive's root, `Windows\WinSxS`) is one of the folders not
/// read.
pub(super) fn is_not_read_below(below: &str) -> bool {
    NOT_READ
        .iter()
        .any(|skipped| skipped.eq_ignore_ascii_case(below))
}

/// Whether `below` (a path below the drive's root) is somewhere inside one of the folders not
/// read (not the folder itself).
pub(super) fn is_inside_not_read(below: &str) -> bool {
    NOT_READ.iter().any(|skipped| {
        below
            .get(..skipped.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(skipped))
            && below.as_bytes().get(skipped.len()) == Some(&b'\\')
    })
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod tests;
