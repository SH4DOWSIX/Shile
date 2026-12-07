//! Keeping one drive's index current while Shile runs (Phase 5 task 5b).
//!
//! [`run`] is the whole life of one drive's list, on that drive's background thread. The app
//! starts watching the drive (every folder on it) first, and passes the watch's reports in, so
//! nothing that happens while the list is loaded or read is missed:
//!
//! 1. **Load** the saved list, so searches answer at once. If there's none (or it's damaged, or
//!    another disk's), **read** the drive. A saved list answers, but the drive is always read
//!    again shortly after start ([`Timing::reread_delay`]), however young the list is: changes
//!    made since it was saved (Shile closed, or not folded in yet) can't be known any other way
//!    without administrator rights.
//! 2. **Follow changes**: reports are gathered for a moment ([`Timing::gather`]) and applied to
//!    the [`LiveIndex`], and each result is handed to the app ([`Report::Ready`]) to search.
//! 3. **Fold** the changes into a fresh compact list once many have piled up, or now and then,
//!    and save it (`%APPDATA%\Shile\index`, S10).
//! 4. **Read the drive again** when a change was lost (Windows says so when too much changes at
//!    once), the watch stopped and was started again, or a batch grew too big. The old list
//!    keeps answering meanwhile; reports that arrive while reading are applied on top afterwards
//!    (applying a change looks at the disk, so a change the read already saw does no harm). Reads
//!    are spaced out ([`Timing::min_between_reads`]) so a drive that keeps losing changes isn't
//!    read over and over.
//!
//! Only the drive's listings are read; the only file written is the saved list.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use super::batch::ChangeBatch;
use super::build::{BuildError, BuildJob, Progress, build};
use super::live::LiveIndex;
use super::{NameIndex, store};
use crate::changes::WatchEvent;
use crate::fs::Fs;

/// How often the loop looks at the stop flag while nothing happens.
const STOP_CHECK_EVERY: Duration = Duration::from_millis(500);

/// When things happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// How long reports are gathered before they're applied.
    pub gather: Duration,
    /// Fold the changes in once this many are kept beside the list…
    pub fold_at: usize,
    /// … or once the oldest has waited this long.
    pub fold_every: Duration,
    /// How long after a saved list is loaded the drive is read again (so start-up isn't slowed).
    pub reread_delay: Duration,
    /// The least time between the starts of two reads of the drive.
    pub min_between_reads: Duration,
    /// How long to wait before watching the drive again once watching stopped.
    pub rewatch_after: Duration,
    /// How long to wait before trying again after the drive couldn't be read.
    pub retry_after: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            gather: Duration::from_secs(1),
            fold_at: 20_000,
            fold_every: Duration::from_secs(30 * 60),
            reread_delay: Duration::from_secs(30),
            min_between_reads: Duration::from_secs(10 * 60),
            rewatch_after: Duration::from_secs(60),
            retry_after: Duration::from_secs(10 * 60),
        }
    }
}

/// What keeping a drive needs to know besides the file system and the watch.
pub struct KeepJob<'a> {
    /// The drive's root (`C:\`).
    pub root: PathBuf,
    /// The drive's serial number (0 when unknown): a saved list with another isn't used.
    pub volume: u32,
    /// Where the list is saved (`None`: never saved, read at every start).
    pub file: Option<PathBuf>,
    /// How many folders are read at once.
    pub threads: usize,
    /// Run at the start of each reading thread (the app puts it in background mode).
    pub prepare_thread: &'a (dyn Fn() + Sync),
    /// When things happen.
    pub timing: Timing,
    /// Read the drive straight away rather than a moment after start ("Rebuild now"); the saved
    /// list answers meanwhile.
    pub read_now: bool,
}

/// What [`run`] tells the app.
#[derive(Clone, Debug)]
pub enum Report {
    /// Loading the saved list.
    Loading,
    /// Reading the drive (any list sent before keeps answering).
    Reading(Progress),
    /// The list to search from now on.
    Ready(Arc<LiveIndex>),
    /// The list matches the drive, and its changes are followed.
    Current,
    /// The list may have missed changes; the drive will be read again shortly.
    Stale,
    /// Watching the drive stopped (the reason); it's tried again in a while.
    Unwatched(String),
    /// The drive couldn't be read (the reason); it's tried again in a while.
    Failed(String),
}

/// Keeps drive `job.root`'s list current until `stop` is set (or the watch's reports end),
/// telling the app through `report`. `events` are the drive watch's reports; `rewatch` starts
/// watching the drive again (its reports arriving on `events`) after watching stopped.
pub fn run(
    job: &KeepJob<'_>,
    fs: &dyn Fs,
    events: &Receiver<WatchEvent>,
    rewatch: &mut dyn FnMut(),
    stop: &AtomicBool,
    report: &dyn Fn(Report),
) {
    Keeper {
        job,
        fs,
        stop,
        report,
        live: None,
        trusted: false,
        batch: ChangeBatch::default(),
        batch_due: None,
        read_at: None,
        last_read: None,
        rewatch_at: None,
        last_fold: Instant::now(),
    }
    .run(events, rewatch);
}

/// One drive's state, on its thread.
struct Keeper<'a> {
    job: &'a KeepJob<'a>,
    fs: &'a dyn Fs,
    stop: &'a AtomicBool,
    report: &'a dyn Fn(Report),
    /// The list and its changes, once there is one.
    live: Option<LiveIndex>,
    /// Whether the list has matched the drive since it was read, every change followed (only
    /// then is "now" its time when folded).
    trusted: bool,
    /// Reports gathered and not yet applied.
    batch: ChangeBatch,
    /// When the gathered reports are applied.
    batch_due: Option<Instant>,
    /// When the drive is read next (`None`: no read planned).
    read_at: Option<Instant>,
    /// When the last read started.
    last_read: Option<Instant>,
    /// When to watch the drive again (watching stopped).
    rewatch_at: Option<Instant>,
    /// When changes were last folded in (or the list read).
    last_fold: Instant,
}

impl Keeper<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn run(&mut self, events: &Receiver<WatchEvent>, rewatch: &mut dyn FnMut()) {
        (self.report)(Report::Loading);
        self.load();
        loop {
            if self.stopped() {
                return;
            }
            let now = Instant::now();
            if self.rewatch_at.is_some_and(|at| now >= at) {
                self.rewatch_at = None;
                rewatch();
                // Changes made while nobody watched are unknown.
                self.lost();
            }
            if self.rewatch_at.is_none() && self.read_at.is_some_and(|at| now >= at) {
                self.read_drive(events);
                continue;
            }
            // A read waits for the watch, so it mustn't wake the loop before then.
            let read_at = self.read_at.filter(|_| self.rewatch_at.is_none());
            let wake = [self.batch_due, read_at, self.rewatch_at]
                .into_iter()
                .flatten()
                .fold(now + STOP_CHECK_EVERY, Instant::min);
            match events.recv_timeout(wake.saturating_duration_since(now)) {
                Ok(event) => self.on_event(event),
                Err(RecvTimeoutError::Timeout) => {}
                // Nobody can watch any more: the app is closing.
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.batch.overflowed() {
                self.lost();
            }
            if self.batch_due.is_some_and(|due| Instant::now() >= due) {
                self.apply_batch();
                // Stopped part-way through, the list may lack part of a folder: never save it.
                if self.stopped() {
                    return;
                }
            }
            self.fold_if_due();
        }
    }

    /// Loads the saved list, if it's usable, and plans a read of the drive.
    fn load(&mut self) {
        let saved = self
            .job
            .file
            .as_deref()
            .and_then(|file| match store::load(file) {
                Ok(saved) if saved.volume() == self.job.volume && saved.root() == self.job.root => {
                    Some(saved)
                }
                Ok(_) => {
                    log::info!("index {}: saved list is another disk's", self.root());
                    None
                }
                Err(store::LoadError::Missing) => None,
                Err(e) => {
                    log::warn!("index {}: {e}", self.root());
                    None
                }
            });
        let Some(saved) = saved else {
            self.read_at = Some(Instant::now());
            return;
        };
        if self.job.read_now {
            log::info!("index {}: read again on request", self.root());
            self.set_list(saved);
            self.read_at = Some(Instant::now());
            return;
        }
        log::info!("index {}: {} items loaded", self.root(), saved.len());
        self.set_list(saved);
        self.read_at = Some(Instant::now() + self.job.timing.reread_delay);
        (self.report)(Report::Stale);
    }

    /// Reads the drive afresh, then saves the list and answers from it.
    fn read_drive(&mut self, events: &Receiver<WatchEvent>) {
        self.read_at = None;
        self.last_read = Some(Instant::now());
        // What's already reported is covered by the read (but watching stopping isn't).
        while let Ok(event) = events.try_recv() {
            if let WatchEvent::Stopped(reason) = event {
                self.on_event(WatchEvent::Stopped(reason));
            }
        }
        self.batch.clear();
        self.batch_due = None;
        (self.report)(Report::Reading(Progress::default()));
        let job = BuildJob {
            root: self.job.root.clone(),
            volume: self.job.volume,
            threads: self.job.threads,
            prepare_thread: self.job.prepare_thread,
            now: SystemTime::now(),
        };
        let started = Instant::now();
        let report = self.report;
        match build(&job, self.fs, self.stop, &mut |progress| {
            report(Report::Reading(progress));
        }) {
            Ok(list) => {
                log::info!(
                    "index {}: {} items read in {:.1} s ({:.1} MB)",
                    self.root(),
                    list.len(),
                    started.elapsed().as_secs_f64(),
                    list.memory_bytes() as f64 / 1e6
                );
                self.save(&list);
                self.set_list(list);
                // Followed throughout, unless watching stopped meanwhile.
                self.trusted = self.rewatch_at.is_none();
                if self.trusted {
                    (self.report)(Report::Current);
                }
            }
            Err(BuildError::Stopped) => {}
            Err(e) => {
                log::warn!("index {}: {e}", self.root());
                (self.report)(Report::Failed(e.to_string()));
                self.read_at = Some(Instant::now() + self.job.timing.retry_after);
            }
        }
    }

    fn on_event(&mut self, event: WatchEvent) {
        match event {
            WatchEvent::Changes(changes) => {
                self.batch.add(changes);
                if self.batch_due.is_none() {
                    self.batch_due = Some(Instant::now() + self.job.timing.gather);
                }
            }
            WatchEvent::Overflow => self.lost(),
            WatchEvent::Stopped(reason) => {
                log::warn!("index {}: watching stopped: {reason}", self.root());
                self.trusted = false;
                self.batch.clear();
                self.batch_due = None;
                if self.rewatch_at.is_none() {
                    self.rewatch_at = Some(Instant::now() + self.job.timing.rewatch_after);
                }
                (self.report)(Report::Unwatched(reason.to_string()));
            }
        }
    }

    /// Changes were lost: plan a read of the drive, spaced out from the last one.
    fn lost(&mut self) {
        self.trusted = false;
        self.batch.clear();
        self.batch_due = None;
        let earliest = self
            .last_read
            .map_or_else(Instant::now, |last| {
                last + self.job.timing.min_between_reads
            })
            .max(Instant::now());
        self.read_at = Some(
            self.read_at
                .map_or(earliest, |planned| planned.min(earliest)),
        );
        if self.live.is_some() {
            (self.report)(Report::Stale);
        }
    }

    /// Applies the gathered reports and hands the result to the app.
    fn apply_batch(&mut self) {
        self.batch_due = None;
        if let Some(live) = &mut self.live {
            live.apply(&self.batch, self.fs, self.stop);
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            log::debug!(
                "index {}: {} paths looked at, {} changes kept",
                self.job.root.display(),
                self.batch.len(),
                live.changes()
            );
            (self.report)(Report::Ready(Arc::new(live.clone())));
        }
        self.batch.clear();
    }

    /// Folds the changes into a fresh list, if enough have piled up or waited long enough.
    fn fold_if_due(&mut self) {
        let timing = self.job.timing;
        let Some(live) = &self.live else {
            return;
        };
        let kept = live.changes();
        let due =
            kept >= timing.fold_at || (kept > 0 && self.last_fold.elapsed() >= timing.fold_every);
        if !due {
            return;
        }
        let as_of = if self.trusted {
            SystemTime::now()
        } else {
            live.list().built_at()
        };
        match live.fold(as_of) {
            Ok(list) => {
                log::info!(
                    "index {}: {kept} changes folded in ({} items)",
                    self.root(),
                    list.len()
                );
                self.save(&list);
                self.set_list(list);
            }
            Err(e) => {
                log::warn!("index {}: {e}", self.root());
                self.last_fold = Instant::now();
                self.lost();
            }
        }
    }

    /// Answers from `list` (with no changes beside it) from now on.
    fn set_list(&mut self, list: NameIndex) {
        let live = LiveIndex::new(Arc::new(list));
        (self.report)(Report::Ready(Arc::new(live.clone())));
        self.live = Some(live);
        self.last_fold = Instant::now();
    }

    fn save(&self, list: &NameIndex) {
        if let Some(file) = &self.job.file
            && let Err(e) = store::save(list, file)
        {
            log::warn!("index {}: not saved: {e}", self.root());
        }
    }

    fn root(&self) -> std::path::Display<'_> {
        self.job.root.display()
    }
}

#[cfg(test)]
#[path = "keeper_tests.rs"]
mod tests;
