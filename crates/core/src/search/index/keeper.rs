//! Keeping one drive's index current while Shile runs (Phase 5 task 5b).
//!
//! [`run`] is the whole life of one drive's list, on that drive's background thread. The app
//! starts watching the drive (every folder on it) first, and passes the watch's reports in, so
//! nothing that happens while the list is loaded or read is missed:
//!
//! 1. **Load** the saved list, so searches answer at once. If there's none (or it's damaged, or
//!    another disk's), **read** the drive. A saved list answers, but the drive is always read
//!    again shortly after start ([`Timing::reread_delay`]), however young the list is: changes
//!    while Shile was closed can't be known any other way without administrator rights.
//! 2. **Follow changes**: reports are gathered for a moment ([`Timing::gather`]) and applied to
//!    the [`LiveIndex`], and each result is handed to the app ([`Report::Ready`]) to search.
//! 3. **Save only the changes** ([`changes_file`]) every [`Timing::save_every`] while there are new
//!    ones, and when stopped. The whole list (tens of MB) is written only after a read, or once
//!    many changes have piled up and are **folded** into a fresh compact list
//!    ([`Timing::fold_at`]). The new list goes first, then the old changes: a crash in between
//!    leaves changes that no longer fit, which are ignored.
//! 4. **Read the drive again** when a change was lost (Windows says so when too much changes at
//!    once), the watch stopped and was started again, or a batch grew too big. The old list
//!    keeps answering meanwhile; reports that arrive while reading are applied on top afterwards
//!    (applying a change looks at the disk, so a change the read already saw does no harm). Reads
//!    are spaced out ([`Timing::min_between_reads`]) so a drive that keeps losing changes isn't
//!    read over and over.
//!
//! Only the drive's listings are read; the only files written are the saved list and its changes
//! (`%APPDATA%\Shile\index`, S10).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use super::batch::ChangeBatch;
use super::build::{BuildError, BuildJob, Progress, build};
use super::live::LiveIndex;
use super::saved_file::{Fingerprint, Flush, LoadError};
use super::{NameIndex, changes_file, store};
use crate::changes::WatchEvent;
use crate::fs::Fs;

/// How often the loop looks at the stop flag while nothing happens. (A report with no changes in
/// it makes it look at once.)
const STOP_CHECK_EVERY: Duration = Duration::from_millis(500);

/// When things happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// How long reports are gathered before they're applied.
    pub gather: Duration,
    /// Fold the changes in, and save the whole list, once this many are kept beside it.
    pub fold_at: usize,
    /// Save the changes once the oldest unsaved one has waited this long.
    pub save_every: Duration,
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
            save_every: Duration::from_secs(10 * 60),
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
    /// Where the list is saved, its changes beside it (`None`: never saved, read at every start).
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
/// telling the app through `report`. `events` are the drive watch's reports (one with no changes
/// in it just has `stop` looked at straight away, for closing quickly); `rewatch` starts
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
        list_on_disk: None,
        changes_on_disk: None,
        save_at: None,
        written: 0,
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
    /// The saved list's fingerprint, if the list in `live` is the one saved (changes only fit
    /// that one).
    list_on_disk: Option<Fingerprint>,
    /// The fingerprint of the changes saved beside it since the start, if any.
    changes_on_disk: Option<Fingerprint>,
    /// When the changes are saved next (`None`: nothing new to save).
    save_at: Option<Instant>,
    /// How many bytes this drive's list and changes have had written since the start.
    written: u64,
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
                self.save_last_changes();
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
                Err(RecvTimeoutError::Disconnected) => {
                    self.save_last_changes();
                    return;
                }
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
            if self.save_at.is_some_and(|at| Instant::now() >= at) {
                self.save_changes(Flush::Wait);
            }
        }
    }

    /// Loads the saved list, if it's usable, and plans a read of the drive.
    fn load(&mut self) {
        let saved = self
            .job
            .file
            .as_deref()
            .and_then(|file| match store::load(file) {
                Ok((list, id))
                    if list.volume() == self.job.volume && list.root() == self.job.root =>
                {
                    Some((list, id))
                }
                Ok(_) => {
                    log::info!("index {}: saved list is another disk's", self.root());
                    None
                }
                Err(LoadError::Missing) => None,
                Err(e) => {
                    log::warn!("index {}: {e}", self.root());
                    None
                }
            });
        let Some((list, id)) = saved else {
            self.read_at = Some(Instant::now());
            return;
        };
        let items = list.len();
        let live = self.with_saved_changes(Arc::new(list), id);
        let kept = live.changes();
        self.list_on_disk = Some(id);
        self.set_live(live);
        if self.job.read_now {
            log::info!("index {}: read again on request", self.root());
            self.read_at = Some(Instant::now());
            return;
        }
        log::info!(
            "index {}: {items} items and {kept} changes loaded",
            self.root()
        );
        self.read_at = Some(Instant::now() + self.job.timing.reread_delay);
        (self.report)(Report::Stale);
    }

    /// The saved `list` (fingerprint `id`) with the changes saved beside it, if they're usable.
    fn with_saved_changes(&self, list: Arc<NameIndex>, id: Fingerprint) -> LiveIndex {
        let loaded = match &self.job.file {
            Some(file) => changes_file::load(&changes_file::file_for(file), &list, id),
            None => Err(LoadError::Missing),
        };
        match loaded {
            Ok(live) => return live,
            Err(LoadError::Missing) => {}
            // Shile ended between saving a new list and removing the old one's changes.
            Err(e @ LoadError::OtherList) => log::info!("index {}: {e}", self.root()),
            Err(e) => log::warn!("index {}: changes not used: {e}", self.root()),
        }
        LiveIndex::new(list)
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
                self.save_list(&list);
                self.set_live(LiveIndex::new(Arc::new(list)));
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
            // Only to have the stop flag looked at.
            WatchEvent::Changes(changes) if changes.is_empty() => {}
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
            if self.job.file.is_some() && self.save_at.is_none() {
                self.save_at = Some(Instant::now() + self.job.timing.save_every);
            }
        }
        self.batch.clear();
    }

    /// Folds the changes into a fresh list and saves it, if enough have piled up.
    fn fold_if_due(&mut self) {
        let Some(live) = &self.live else {
            return;
        };
        let kept = live.changes();
        if kept < self.job.timing.fold_at {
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
                self.save_list(&list);
                self.set_live(LiveIndex::new(Arc::new(list)));
            }
            Err(e) => {
                log::warn!("index {}: {e}", self.root());
                self.lost();
            }
        }
    }

    /// Answers from `live` from now on.
    fn set_live(&mut self, live: LiveIndex) {
        (self.report)(Report::Ready(Arc::new(live.clone())));
        self.live = Some(live);
    }

    /// Saves `list`, about to be the one in `live` (or already so), then removes the changes
    /// saved beside the old one. If it can't be saved, the old list and its changes stay as they
    /// are, still fitting each other, and it's tried again later.
    fn save_list(&mut self, list: &NameIndex) {
        let Some(file) = &self.job.file else {
            return;
        };
        self.save_at = None;
        self.list_on_disk = None;
        self.changes_on_disk = None;
        match store::save(list, file) {
            Ok(saved) => {
                self.list_on_disk = Some(saved.fingerprint);
                self.count_written("the whole list", saved.bytes);
            }
            Err(e) => {
                log::warn!("index {}: not saved: {e}", self.root());
                self.save_at = Some(Instant::now() + self.job.timing.save_every);
                return;
            }
        }
        if let Err(e) = changes_file::remove(&changes_file::file_for(file)) {
            // They no longer fit the list, so they're ignored if they stay.
            log::warn!("index {}: old changes not removed: {e}", self.root());
        }
    }

    /// Saves the changes kept beside the list, unless the same ones are saved already.
    fn save_changes(&mut self, flush: Flush) {
        self.save_at = None;
        let (Some(file), Some(live)) = (&self.job.file, &self.live) else {
            return;
        };
        let kept = live.changes();
        let Some(list_id) = self.list_on_disk else {
            // The list itself couldn't be saved: try that again, its changes next time.
            let list = live.list().clone();
            self.save_list(&list);
            if kept > 0 {
                self.save_at = Some(Instant::now() + self.job.timing.save_every);
            }
            return;
        };
        let saved = changes_file::encode(live, list_id).and_then(|bytes| {
            if self.changes_on_disk == Some(Fingerprint::of(&bytes)) {
                return Ok(None);
            }
            changes_file::save(&bytes, &changes_file::file_for(file), flush).map(Some)
        });
        match saved {
            Ok(None) => {}
            Ok(Some(saved)) => {
                self.changes_on_disk = Some(saved.fingerprint);
                self.count_written(&format!("{kept} changes"), saved.bytes);
            }
            Err(e) => {
                log::warn!("index {}: changes not saved: {e}", self.root());
                self.save_at = Some(Instant::now() + self.job.timing.save_every);
            }
        }
    }

    /// Saves what's new when stopped. Shile may be closing, so only the small changes file is
    /// written, without waiting for the disk (a damaged one is noticed, and costs little).
    fn save_last_changes(&mut self) {
        if self.save_at.is_some() && self.list_on_disk.is_some() {
            self.save_changes(Flush::Later);
        }
    }

    fn count_written(&mut self, what: &str, bytes: u64) {
        self.written += bytes;
        log::info!(
            "index {}: {what} saved ({bytes} bytes; {} since the start)",
            self.root(),
            self.written
        );
    }

    fn root(&self) -> std::path::Display<'_> {
        self.job.root.display()
    }
}

#[cfg(test)]
#[path = "keeper_tests.rs"]
mod tests;
