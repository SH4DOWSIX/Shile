//! Keeping one drive's index current while Shile runs (Phase 5 task 5b).
//!
//! [`run`] is the whole life of one drive's list, on that drive's background thread. The app
//! starts watching the drive (every folder on it) first, and passes the watch's reports in, so
//! nothing that happens while the list is loaded or read is missed:
//!
//! 1. **Load** the saved list, so searches answer at once. If there's none (or it's damaged, or
//!    another disk's), **read** the drive.
//! 2. **Catch up** ([`super::catch_up`]) on what changed while Shile was closed, from Windows'
//!    change journal, from where the saved list is known to be complete. In any doubt (no journal,
//!    another one, it doesn't reach back that far, too much changed) the drive is read instead,
//!    shortly after the start ([`Timing::reread_delay`]). It's read once a week all the same
//!    ([`Timing::full_read_every`]), for what the journal never saw.
//! 3. **Follow changes**: reports are gathered for a moment ([`Timing::gather`]) and applied to
//!    the [`LiveIndex`], and each result is handed to the app ([`Report::Ready`]) to search.
//! 4. **Save only the changes** ([`super::changes_file`]) every [`Timing::save_every`] while there are new
//!    ones, and when stopped. The whole list (tens of MB) is written only after a read, or once
//!    many changes have piled up and are **folded** into a fresh compact list
//!    ([`Timing::fold_at`]). The new list goes first, then the old changes: a crash in between
//!    leaves changes that no longer fit, which are ignored.
//! 5. **Catch up again** when a change was lost (Windows says so when too much changes at once),
//!    the watch stopped and was started again, or a batch grew too big; or read the drive if that
//!    can't be done. The old list keeps answering meanwhile; reports that arrive while reading are
//!    applied on top afterwards (applying a change looks at the disk, so a change the read already
//!    saw does no harm). Both are spaced out ([`Timing::min_between_catch_ups`],
//!    [`Timing::min_between_reads`]) so a drive that keeps losing changes isn't read over and over.
//!
//! **Up to where the list is complete** (`Keeper::mark`) decides whether files can go missing, so
//! it's always on the early side: replaying a change does no harm, skipping one loses it. It's the
//! journal's end from *before* a read or a catch-up began. While changes are followed it moves on
//! in two steps (`Keeper::follow_mark`): the journal's end is noted, and counts only once the watch
//! has had time to report everything before it ([`Timing::settle`]) and all of that is applied.
//! The watch starts a moment after it's asked to, so the journal is looked at once more shortly
//! after each start of it (`Keeper::watch_is_new`).
//!
//! Only the drive's listings and its journal are read; the only files written are the saved list and its changes
//! (`%APPDATA%\Shile\index`, S10).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use super::batch::ChangeBatch;
use super::build::{BuildError, BuildJob, Progress, build};
use super::catch_up::{MOST_RECORDS, catch_up};
use super::changes_file::Complete;
use super::journal::{Journal, JournalError, JournalMark};
use super::live::LiveIndex;
use super::saved_file::{Fingerprint, Flush, LoadError};
use super::saver::Saver;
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
    /// How long after the start a drive with no saved list is read.
    pub first_read_delay: Duration,
    /// How long after the start a drive with a saved list is read, if it has to be (so start-up
    /// isn't slowed).
    pub reread_delay: Duration,
    /// The least time between the starts of two reads of the drive.
    pub min_between_reads: Duration,
    /// How often the drive is read in full though all its changes were followed.
    pub full_read_every: Duration,
    /// How long the watch may take to report a change, and how long a burst that lost changes gets
    /// to end before catching up.
    pub settle: Duration,
    /// The least time between the starts of two catch-ups.
    pub min_between_catch_ups: Duration,
    /// How often the place up to which the list is complete moves on while there are changes.
    pub mark_every: Duration,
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
            first_read_delay: Duration::ZERO,
            reread_delay: Duration::from_secs(30),
            min_between_reads: Duration::from_secs(10 * 60),
            full_read_every: Duration::from_secs(7 * 24 * 60 * 60),
            settle: Duration::from_secs(5),
            min_between_catch_ups: Duration::from_secs(60),
            mark_every: Duration::from_secs(60),
            rewatch_after: Duration::from_secs(60),
            retry_after: Duration::from_secs(10 * 60),
        }
    }
}

impl Timing {
    /// For a start as the user signs in: the PC is busy enough with its own start, so no drive is
    /// read for a few minutes. (Catching up from the journal isn't held up.)
    pub fn after_sign_in() -> Self {
        let delay = Duration::from_secs(3 * 60);
        Self {
            first_read_delay: delay,
            reread_delay: delay,
            ..Self::default()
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
    /// The drive's change journal (`None`: there's none to follow, so the drive is read at every
    /// start and whenever changes were lost).
    pub journal: Option<&'a dyn Journal>,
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
    /// The list may have missed changes; it's brought up to date shortly.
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
        mark: None,
        next_mark: None,
        mark_at: Instant::now(),
        followed_since_mark: false,
        catch_up_at: None,
        last_catch_up: None,
        last_full_read: None,
        watch_is_new: true,
        rewatch_at: None,
        saver: Saver::new(&job.root, job.file.clone()),
        save_at: None,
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
    /// Up to where in the journal everything is in `live` (`None`: not known).
    mark: Option<JournalMark>,
    /// The journal's end as noted at that moment, to become `mark` once everything the watch had
    /// to report up to then is applied.
    next_mark: Option<(JournalMark, Instant)>,
    /// When the journal's end is noted next, at the earliest.
    mark_at: Instant,
    /// Changes were applied since `mark` was noted (on a quiet drive it stays where it is).
    followed_since_mark: bool,
    /// When to catch up from the journal (`None`: not planned).
    catch_up_at: Option<Instant>,
    /// When the last catch-up started.
    last_catch_up: Option<Instant>,
    /// When the drive was last read in full, also before this start.
    last_full_read: Option<SystemTime>,
    /// The watch was just asked to start and may have missed the first moment.
    watch_is_new: bool,
    /// When to watch the drive again (watching stopped).
    rewatch_at: Option<Instant>,
    /// The saved list and changes.
    saver: Saver,
    /// When the changes are saved next (`None`: nothing new to save).
    save_at: Option<Instant>,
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
                self.watch_is_new = true;
                self.lost("the drive wasn't watched for a while");
            }
            self.plan_weekly_read();
            if self.rewatch_at.is_none() && self.catch_up_at.is_some_and(|at| now >= at) {
                self.catch_up();
                // Stopped part-way through, the list may be half done: never save it.
                if self.stopped() {
                    return;
                }
                self.fold_if_due();
                continue;
            }
            if self.rewatch_at.is_none() && self.read_at.is_some_and(|at| now >= at) {
                self.read_drive(events);
                continue;
            }
            // Both wait for the watch, so they mustn't wake the loop before then.
            let watched = self.rewatch_at.is_none();
            let read_at = self.read_at.filter(|_| watched);
            let catch_up_at = self.catch_up_at.filter(|_| watched);
            let wake = [self.batch_due, read_at, catch_up_at, self.rewatch_at]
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
                self.lost("too much changed at once");
            }
            if self.batch_due.is_some_and(|due| Instant::now() >= due) {
                self.apply_batch();
                // Stopped part-way through, the list may lack part of a folder: never save it.
                if self.stopped() {
                    return;
                }
            }
            if !self.follow_mark(events) {
                return;
            }
            self.fold_if_due();
            if self.save_at.is_some_and(|at| Instant::now() >= at) {
                self.save_changes(Flush::Wait);
            }
        }
    }

    /// Loads the saved list, if it's usable, and plans how to bring it up to date.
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
            self.read_at = Some(Instant::now() + self.job.timing.first_read_delay);
            return;
        };
        let items = list.len();
        let (live, complete) = self.with_saved_changes(Arc::new(list), id);
        let kept = live.changes();
        self.saver.loaded(id, complete);
        self.mark = complete.map(|c| c.mark);
        self.last_full_read = complete.map(|c| c.last_read);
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
        (self.report)(Report::Stale);
        self.bring_up_to_date(Instant::now());
    }

    /// The saved `list` (fingerprint `id`) with the changes saved beside it, if they're usable, and
    /// up to where they're complete, if that's known.
    fn with_saved_changes(
        &self,
        list: Arc<NameIndex>,
        id: Fingerprint,
    ) -> (LiveIndex, Option<Complete>) {
        let loaded = match &self.job.file {
            Some(file) => changes_file::load(&changes_file::file_for(file), &list, id),
            None => Err(LoadError::Missing),
        };
        match loaded {
            Ok(loaded) => return loaded,
            Err(LoadError::Missing) => {}
            // Shile ended between saving a new list and removing the old one's changes.
            Err(e @ LoadError::OtherList) => log::info!("index {}: {e}", self.root()),
            Err(e) => log::warn!("index {}: changes not used: {e}", self.root()),
        }
        (LiveIndex::new(list), None)
    }

    /// Plans a catch-up from the journal at `when`, or a read of the drive if that can't be done.
    fn bring_up_to_date(&mut self, when: Instant) {
        if self.mark.is_some() && self.job.journal.is_some() {
            self.catch_up_at = Some(self.catch_up_at.map_or(when, |planned| planned.min(when)));
        } else {
            self.plan_read();
        }
    }

    /// Plans a read of the drive: a while after the start, then spaced out from the last one.
    fn plan_read(&mut self) {
        let now = Instant::now();
        let timing = self.job.timing;
        let earliest = self.last_read.map_or(now + timing.reread_delay, |last| {
            (last + timing.min_between_reads).max(now)
        });
        self.read_at = Some(
            self.read_at
                .map_or(earliest, |planned| planned.min(earliest)),
        );
    }

    /// Plans the weekly read once it's time.
    fn plan_weekly_read(&mut self) {
        let Some(last) = self.last_full_read else {
            return;
        };
        // A last read in the future means a clock was wrong: don't wait for it.
        let due = SystemTime::now()
            .duration_since(last)
            .map_or(true, |age| age >= self.job.timing.full_read_every);
        if due && self.read_at.is_none() {
            log::info!("index {}: time for a full read", self.root());
            self.read_at = Some(Instant::now() + self.job.timing.reread_delay);
        }
    }

    /// Brings the list up to date from the change journal, or plans a read if that can't be done.
    fn catch_up(&mut self) {
        self.catch_up_at = None;
        self.next_mark = None;
        let (Some(journal), Some(from), Some(live)) =
            (self.job.journal, self.mark, self.live.as_mut())
        else {
            self.plan_read();
            return;
        };
        let started = Instant::now();
        self.last_catch_up = Some(started);
        let caught_up = journal
            .since(from, MOST_RECORDS, self.stop)
            .and_then(|(mark, touched)| {
                catch_up(live, &touched, self.fs, self.stop)?;
                Ok((mark, touched))
            });
        match caught_up {
            Ok((mark, touched)) => {
                let live = Arc::new(live.clone());
                log::info!(
                    "index {}: caught up in {:.2} s ({} journal records, {} folders looked at, {} \
                     made or renamed; {} changes kept)",
                    self.root(),
                    started.elapsed().as_secs_f64(),
                    touched.records,
                    touched.folders.len(),
                    touched.made.len(),
                    live.changes()
                );
                (self.report)(Report::Ready(live));
                self.mark = Some(mark);
                if touched.records > 0 {
                    self.save_soon();
                }
                self.now_current();
            }
            Err(JournalError::Stopped) => {}
            Err(e) => {
                log::info!("index {}: the drive is read instead: {e}", self.root());
                // It would only fail the same way again.
                self.mark = None;
                self.trusted = false;
                self.plan_read();
                (self.report)(Report::Stale);
            }
        }
    }

    /// The list has everything up to a moment ago and the watch reports the rest, unless it stopped
    /// meanwhile.
    fn now_current(&mut self) {
        self.trusted = self.rewatch_at.is_none();
        if !self.trusted {
            return;
        }
        (self.report)(Report::Current);
        if std::mem::take(&mut self.watch_is_new) && self.mark.is_some() {
            self.bring_up_to_date(Instant::now() + self.job.timing.settle);
        }
    }

    /// Moves `mark` on while changes are followed (see the module comment). `false` if it was stopped
    /// part-way through applying them: the list mustn't be saved.
    fn follow_mark(&mut self, events: &Receiver<WatchEvent>) -> bool {
        let now = Instant::now();
        let Some((mark, noted)) = self.next_mark else {
            if let Some(journal) = self.job.journal
                && self.trusted
                && self.mark.is_some()
                && self.catch_up_at.is_none()
                && self.followed_since_mark
                && now >= self.mark_at
            {
                self.mark_at = now + self.job.timing.mark_every;
                self.followed_since_mark = false;
                match journal.newest() {
                    Ok(newest) => self.next_mark = Some((newest, Instant::now())),
                    Err(e) => log::debug!("index {}: {e}", self.root()),
                }
            }
            return true;
        };
        if now < noted + self.job.timing.settle {
            return true;
        }
        // Everything reported so far, applied.
        while let Ok(event) = events.try_recv() {
            self.on_event(event);
        }
        if self.batch.overflowed() {
            self.lost("too much changed at once");
        }
        // Losing changes takes it back.
        if self.next_mark.take().is_none() {
            return true;
        }
        if !self.batch.is_empty() {
            self.apply_batch();
            if self.stopped() {
                return false;
            }
        }
        self.mark = Some(mark);
        true
    }

    /// Reads the drive afresh, then saves the list and answers from it.
    fn read_drive(&mut self, events: &Receiver<WatchEvent>) {
        self.read_at = None;
        self.last_read = Some(Instant::now());
        self.catch_up_at = None;
        self.next_mark = None;
        // Reports not applied yet are dropped below, so the old list isn't complete any more if the
        // read fails. (Its mark still holds: they came after it.)
        self.trusted = false;
        let began = SystemTime::now();
        // The journal's end before anything is read: whatever changes meanwhile comes after it.
        let mark = self.job.journal.and_then(|journal| {
            journal
                .newest()
                .inspect_err(|e| log::info!("index {}: {e}", self.root()))
                .ok()
        });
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
            now: began,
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
                self.mark = mark;
                self.last_full_read = Some(began);
                let live = LiveIndex::new(Arc::new(list));
                self.save_list(&live);
                self.set_live(live);
                self.now_current();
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
            WatchEvent::Overflow => {
                self.lost("more changed at once than Windows could report");
            }
            WatchEvent::Stopped(reason) => {
                log::warn!("index {}: watching stopped: {reason}", self.root());
                self.trusted = false;
                self.next_mark = None;
                self.batch.clear();
                self.batch_due = None;
                if self.rewatch_at.is_none() {
                    self.rewatch_at = Some(Instant::now() + self.job.timing.rewatch_after);
                }
                (self.report)(Report::Unwatched(reason.to_string()));
            }
        }
    }

    /// Changes were lost (`why`): plan to bring the list up to date, spaced out from the last time.
    fn lost(&mut self, why: &str) {
        log::info!("index {}: changes missed: {why}", self.root());
        self.trusted = false;
        self.next_mark = None;
        self.batch.clear();
        self.batch_due = None;
        let timing = self.job.timing;
        let settled = Instant::now() + timing.settle;
        self.bring_up_to_date(self.last_catch_up.map_or(settled, |last| {
            settled.max(last + timing.min_between_catch_ups)
        }));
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
            self.followed_since_mark = true;
            self.save_soon();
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
                let live = LiveIndex::new(Arc::new(list));
                self.save_list(&live);
                self.set_live(live);
            }
            Err(e) => {
                log::warn!("index {}: {e}", self.root());
                self.plan_read();
            }
        }
    }

    /// Answers from `live` from now on.
    fn set_live(&mut self, live: LiveIndex) {
        (self.report)(Report::Ready(Arc::new(live.clone())));
        self.live = Some(live);
    }

    /// Up to where `live` is complete, if that's known.
    fn complete(&self) -> Option<Complete> {
        Some(Complete {
            mark: self.mark?,
            last_read: self.last_full_read?,
        })
    }

    /// Plans saving the changes, if that isn't planned yet.
    fn save_soon(&mut self) {
        if self.saver.saves() && self.save_at.is_none() {
            self.save_at = Some(Instant::now() + self.job.timing.save_every);
        }
    }

    /// Saves the whole list of `live`, about to be the one in use (or already so), and what's beside
    /// it. If that fails it's tried again later.
    fn save_list(&mut self, live: &LiveIndex) {
        self.save_at = None;
        if !self.saver.save_list(live, self.complete()) {
            self.save_soon();
        }
    }

    /// Saves the changes kept beside the list (and the list itself if it couldn't be before).
    fn save_changes(&mut self, flush: Flush) {
        self.save_at = None;
        let Some(live) = self.live.clone() else {
            return;
        };
        if !self.saver.has_list() {
            self.save_list(&live);
        } else if !self.saver.save_changes(&live, self.complete(), flush) {
            self.save_soon();
        }
    }

    /// Saves what's new when stopped. Shile may be closing, so only the small changes file is
    /// written, without waiting for the disk (a damaged one is noticed, and costs little).
    fn save_last_changes(&mut self) {
        let complete = self.complete();
        let moved_on = complete.is_some() && complete != self.saver.complete();
        if self.saver.has_list() && (self.save_at.is_some() || moved_on) {
            self.save_changes(Flush::Later);
        }
    }

    fn root(&self) -> std::path::Display<'_> {
        self.job.root.display()
    }
}

#[cfg(test)]
#[path = "keeper_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "keeper_journal_tests.rs"]
mod journal_tests;
