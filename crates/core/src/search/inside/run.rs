//! The search inside files itself ([`super`]).
//!
//! One thread finds the files to read (walking folders, or going through a list the whole-PC index
//! gave), a few read them, and the calling thread gathers the results and sends
//! [`Snapshot`]s, as the name search's walk does: a first one soon, then a few times a second,
//! and a last one marked `done`. A stop flag ends it early, with nothing more sent.
//!
//! Near-misses aren't looked into: only names matching as typed (or any, with no name typed).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::time::{Duration, Instant, SystemTime};

use parking_lot::Mutex;

use super::{Inside, Look, Looked, Seen, read_as};
use crate::entry::{Entry, EntryKind};
use crate::fs::{Fs, FsError};
use crate::search::matcher::Found;
use crate::search::order::ResultOrder;
use crate::search::walk::{self, FIRST_SNAPSHOT_AFTER, Job, MAX_FOUND, SNAPSHOT_EVERY, Snapshot};

/// How many files found may wait to be read before the walk pauses.
const WAITING: usize = 20_000;

/// Which files are read.
pub enum Files<'a> {
    /// Those a walk finds.
    Walk(&'a Job<'a>, &'a dyn Fs),
    /// Those the index found, in this order.
    Listed {
        /// The folder searched (what a result's place is below).
        root: &'a Path,
        files: Vec<Entry>,
        /// There were more: these are the newest.
        newest_only: bool,
    },
}

impl std::fmt::Debug for Files<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Walk(job, _) => f.debug_tuple("Walk").field(&job.root).finish(),
            Self::Listed { files, .. } => f.debug_tuple("Listed").field(&files.len()).finish(),
        }
    }
}

/// How files are read.
pub struct ReadJob<'a> {
    /// Reads one file.
    pub look: &'a Look<'a>,
    /// What's known from before, and where what's read now is kept.
    pub seen: &'a Seen,
    /// How many files are read at once.
    pub threads: usize,
    /// Run at the start of each thread (the app puts it in background mode).
    pub prepare_thread: &'a (dyn Fn() + Sync),
    /// The order the results are listed in (asked at each snapshot).
    pub order: &'a (dyn Fn() -> ResultOrder + Sync),
}

/// Whether the file `entry` is worth opening: a real file with something in it, of a kind that
/// holds text.
pub fn is_readable(entry: &Entry) -> bool {
    entry.kind == EntryKind::File && entry.size > 0 && read_as(&entry.name).is_some()
}

/// Counts shared by the threads.
#[derive(Default)]
struct Counts {
    looked: AtomicU64,
    skipped: AtomicU64,
    /// Files to read found so far.
    files: AtomicU64,
    /// Every file to read has been found.
    all_known: AtomicBool,
}

/// Hands the walk's files to the reading threads.
struct Feeder<'a> {
    out: SyncSender<Entry>,
    counts: &'a Counts,
    unreadable: u64,
    folders: u64,
    /// The reading threads have gone (stopped, or enough was found).
    ended: bool,
}

impl Feeder<'_> {
    fn give(&mut self, entry: Entry) {
        if !self.ended && is_readable(&entry) {
            self.counts.files.fetch_add(1, Ordering::Relaxed);
            self.ended = self.out.send(entry).is_err();
        }
    }
}

impl walk::Visitor for Feeder<'_> {
    fn found(&mut self, entry: Entry, _how: Found) {
        self.give(entry);
    }

    fn folder_read(&mut self, _more: bool) -> bool {
        self.folders += 1;
        !self.ended
    }

    fn unreadable(&mut self) {
        self.unreadable += 1;
    }
}

/// What the walk came to.
#[derive(Default)]
struct Walked {
    folders: u64,
    unreadable: u64,
    error: Option<FsError>,
}

/// Reads `files` for the words of `job`, sending snapshots to `send` until it's done or `stop` is
/// set.
pub fn run(job: &ReadJob<'_>, files: Files<'_>, stop: &AtomicBool, send: &mut dyn FnMut(Snapshot)) {
    let started = Instant::now();
    let root: PathBuf = match &files {
        Files::Walk(walk, _) => walk.root.clone(),
        Files::Listed { root, .. } => root.to_path_buf(),
    };
    let newest_only = matches!(
        &files,
        Files::Listed {
            newest_only: true,
            ..
        }
    );
    let counts = Counts::default();
    let walked = Mutex::new(Walked::default());
    // Set once enough has been found.
    let enough = AtomicBool::new(false);
    let mut found: Vec<Entry> = Vec::new();
    std::thread::scope(|scope| {
        let (to_read, waiting) = sync_channel::<Entry>(WAITING);
        let (results, arrived) = channel::<Entry>();
        let (counts, walked, enough, root) = (&counts, &walked, &enough, root.as_path());
        scope.spawn(move || {
            (job.prepare_thread)();
            feed(files, to_read, counts, stop, walked);
        });
        // Each reading thread holds a share: once they've all gone, the feeder notices.
        let waiting = Arc::new(Mutex::new(waiting));
        for _ in 0..job.threads.max(1) {
            let (waiting, results) = (Arc::clone(&waiting), results.clone());
            scope.spawn(move || {
                (job.prepare_thread)();
                let over = || stop.load(Ordering::Relaxed) || enough.load(Ordering::Relaxed);
                read_files(job, root, &waiting, &results, counts, stop, &over);
            });
        }
        drop((waiting, results));
        gather(&arrived, &mut found, enough, |found, looked_before| {
            let looked = counts.looked.load(Ordering::Relaxed);
            let changed = looked != *looked_before;
            *looked_before = looked;
            if changed && !stop.load(Ordering::Relaxed) {
                let snapshot = snapshot(job, found, counts, newest_only, started);
                send(snapshot);
            }
        });
    });
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let walked = walked.into_inner();
    let mut last = snapshot(job, &mut found, &counts, newest_only, started);
    last.done = true;
    last.folders = walked.folders;
    last.unreadable = walked.unreadable;
    last.error = walked.error;
    last.capped = enough.load(Ordering::Relaxed);
    send(last);
}

/// The feeding thread: hands over every file to read.
fn feed(
    files: Files<'_>,
    out: SyncSender<Entry>,
    counts: &Counts,
    stop: &AtomicBool,
    walked: &Mutex<Walked>,
) {
    match files {
        Files::Walk(walk, fs) => {
            let mut feeder = Feeder {
                out,
                counts,
                unreadable: 0,
                folders: 0,
                ended: false,
            };
            let outcome = walk::visit(walk, fs, stop, false, &mut feeder);
            *walked.lock() = Walked {
                folders: feeder.folders,
                unreadable: feeder.unreadable,
                error: outcome.err(),
            };
        }
        Files::Listed { files, .. } => {
            let files: Vec<Entry> = files.into_iter().filter(is_readable).collect();
            counts.files.store(files.len() as u64, Ordering::Relaxed);
            counts.all_known.store(true, Ordering::Relaxed);
            for file in files {
                if out.send(file).is_err() {
                    break;
                }
            }
        }
    }
    counts.all_known.store(true, Ordering::Relaxed);
}

/// A reading thread: reads files until there are no more, or it's `over`.
fn read_files(
    job: &ReadJob<'_>,
    root: &Path,
    waiting: &Mutex<Receiver<Entry>>,
    results: &Sender<Entry>,
    counts: &Counts,
    stop: &AtomicBool,
    over: &dyn Fn() -> bool,
) {
    while !over() {
        // Waiting here holds the lock; the others then wait for the lock instead, and a file (or
        // the end) wakes them in turn.
        let Ok(entry) = waiting.lock().recv() else {
            return;
        };
        let path = entry.path_in(root);
        let holds = match job.seen.recall(&path, &entry) {
            Some(holds) => holds,
            None => {
                let read_at = SystemTime::now();
                let looked = match read_as(&entry.name) {
                    Some(kind) => catch_unwind(AssertUnwindSafe(|| (job.look)(&path, kind, stop)))
                        .unwrap_or_else(|_| {
                            log::error!("reading inside a file panicked: {}", path.display());
                            Looked::Skipped
                        }),
                    None => Looked::NotFound,
                };
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if looked == Looked::Skipped {
                    counts.skipped.fetch_add(1, Ordering::Relaxed);
                }
                let holds = matches!(looked, Looked::Found(_));
                job.seen.keep(path, &entry, &looked, read_at);
                holds
            }
        };
        if holds && results.send(entry).is_err() {
            return;
        }
        counts.looked.fetch_add(1, Ordering::Relaxed);
    }
}

/// Collects results into `found` until the reading threads are done, calling `show` now and then.
fn gather(
    arrived: &Receiver<Entry>,
    found: &mut Vec<Entry>,
    enough: &AtomicBool,
    mut show: impl FnMut(&mut Vec<Entry>, &mut u64),
) {
    let mut next = Instant::now() + FIRST_SNAPSHOT_AFTER;
    let mut looked = 0;
    loop {
        let wait = next.saturating_duration_since(Instant::now());
        match arrived.recv_timeout(wait.max(Duration::from_millis(1))) {
            Ok(entry) if found.len() < MAX_FOUND => found.push(entry),
            Ok(_) => enough.store(true, Ordering::Relaxed),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if Instant::now() >= next {
            show(found, &mut looked);
            next = Instant::now() + SNAPSHOT_EVERY;
        }
    }
}

/// Everything found so far, sorted.
fn snapshot(
    job: &ReadJob<'_>,
    found: &mut [Entry],
    counts: &Counts,
    newest_only: bool,
    started: Instant,
) -> Snapshot {
    (job.order)().sort(found);
    Snapshot {
        as_typed: (&*found).into(),
        similar: Arc::new([]),
        folders: 0,
        unreadable: 0,
        elapsed: started.elapsed(),
        done: false,
        capped: false,
        error: None,
        inside: Some(Inside {
            looked: counts.looked.load(Ordering::Relaxed),
            total: counts
                .all_known
                .load(Ordering::Relaxed)
                .then(|| counts.files.load(Ordering::Relaxed)),
            skipped: counts.skipped.load(Ordering::Relaxed),
            newest_only,
        }),
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // a list of one range is what's meant
#[path = "run_tests.rs"]
mod tests;
