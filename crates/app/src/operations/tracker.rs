//! [`Tracker`]: one running operation's link to the engine. The engine tells it which item it's
//! on and how far the run has got (on the engine's thread); the card reads the counts (on the UI
//! thread); the card's buttons pause, resume or stop it.
//!
//! Pausing holds the engine where it is, between items or part-way through a big file
//! ([`Progress::hold`]), until resumed or stopped. Stopping wakes a paused operation, so it never
//! waits for a resume that won't come.
//!
//! After a copy, the copies may be checked against their originals: the counts then start again
//! from nothing ([`Progress::checking`]).
//!
//! Measuring the operation's size (on a helper thread) stops when the operation finishes or is
//! stopped. Quitting waits for the run to have ended ([`Tracker::wait_ended`]), so Windows never
//! goes on writing after Shile has gone.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use shile_core::file_ops::Progress;
use shile_core::file_ops::pace::{self, Tally};
use shile_core::measure::Measured;
use shile_platform::WindowsFs;

/// What the card needs from a running operation.
#[derive(Debug, Default)]
pub struct Tracker {
    tally: Mutex<Tally>,
    /// The copying is done and its copies are being checked. Changed only while `tally` is held.
    checking: AtomicBool,
    stop: AtomicBool,
    /// Stops by itself then (unpacking for a preview, which nobody should wait long for).
    until: Option<Instant>,
    paused: Mutex<bool>,
    resumed: Condvar,
    /// Measuring stops once this is set (the operation finished or was stopped).
    measure_stop: AtomicBool,
    /// The engine's run has ended (set on the engine's thread).
    ended: Mutex<bool>,
    ended_now: Condvar,
}

/// The counts at one moment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub bytes: u64,
    pub files: u64,
    pub total: Option<Measured>,
    /// From 0 to 1, by bytes (or files) once measured.
    pub fraction: Option<f64>,
    /// From 0 to 1, by Windows' own measure of the current run.
    pub run_fraction: Option<f64>,
}

impl Tracker {
    /// A tracker for an operation about to start.
    pub fn new() -> Self {
        Self::default()
    }

    /// One that stops its work by itself at `until`.
    pub fn until(until: Instant) -> Self {
        Self {
            until: Some(until),
            ..Self::default()
        }
    }

    fn tally(&self) -> MutexGuard<'_, Tally> {
        self.tally.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn paused_flag(&self) -> MutexGuard<'_, bool> {
        self.paused.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The operation was measured (on a helper thread): it carries this much.
    pub fn set_total(&self, total: Measured) {
        self.tally().set_total(total);
    }

    /// [`Self::set_total`], from adding up the copy alongside it: too late once it's being checked,
    /// which has a total of its own.
    pub fn set_copy_total(&self, total: Measured) {
        let mut tally = self.tally();
        if !self.is_checking() {
            tally.set_total(total);
        }
    }

    /// Whether the copying is done and its copies are being checked.
    pub fn is_checking(&self) -> bool {
        self.checking.load(Ordering::Relaxed)
    }

    /// The counts now.
    pub fn counts(&self) -> Counts {
        let tally = self.tally();
        Counts {
            bytes: tally.bytes(),
            files: tally.files(),
            total: tally.total(),
            fraction: tally.fraction(),
            run_fraction: tally.run_fraction(),
        }
    }

    /// The run is over: the last file counts as done.
    pub fn finish(&self) {
        self.measure_stop.store(true, Ordering::Relaxed);
        self.tally().finish();
    }

    /// Another stretch of work begins (an extraction unpacks, then the engine moves the items in).
    pub fn mark_begun(&self) {
        *self.ended.lock().unwrap_or_else(PoisonError::into_inner) = false;
    }

    /// Unpacking began on a file of `size` bytes.
    pub fn file_begun(&self, size: u64) {
        self.tally().item_started(Some(size));
    }

    /// This much of that file is done.
    pub fn in_file(&self, bytes: u64) {
        self.tally().in_file(bytes);
    }

    /// The engine's run has ended (called on its thread, as it answers).
    pub fn mark_ended(&self) {
        *self.ended.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.ended_now.notify_all();
    }

    /// Waits until the run has ended, or `until` comes; says whether it ended.
    pub fn wait_ended(&self, until: Instant) -> bool {
        let mut ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        while !*ended {
            let Some(left) = until.checked_duration_since(Instant::now()) else {
                return false;
            };
            ended = self
                .ended_now
                .wait_timeout(ended, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }

    /// Pauses (`true`) or resumes (`false`) the work.
    pub fn set_paused(&self, paused: bool) {
        *self.paused_flag() = paused;
        self.resumed.notify_all();
    }

    /// Whether the work is paused.
    pub fn is_paused(&self) -> bool {
        *self.paused_flag()
    }

    /// Asks the work to stop as soon as it safely can (a paused one included).
    pub fn cancel(&self) {
        // Set under the pause lock, so a `hold` about to wait can't miss it.
        let _paused = self.paused_flag();
        self.stop.store(true, Ordering::Relaxed);
        self.measure_stop.store(true, Ordering::Relaxed);
        self.resumed.notify_all();
    }

    /// Whether stopping was asked for, or its time is up.
    pub fn is_cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.until.is_some_and(|t| Instant::now() >= t)
    }

    /// The switch that stops measuring (when the operation finishes or is stopped).
    pub fn measure_stop(&self) -> &AtomicBool {
        &self.measure_stop
    }
}

impl Progress for Tracker {
    fn item(&self, path: &Path) {
        // Read on the engine's thread, never the UI's.
        let size = pace::file_size(&WindowsFs, path);
        self.tally().item_started(size);
    }

    fn amount(&self, done: u64, total: u64) {
        self.tally().amount(done, total);
    }

    fn stopped(&self) -> bool {
        self.is_cancelled()
    }

    fn hold(&self) {
        let mut paused = self.paused_flag();
        while *paused && !self.is_cancelled() {
            paused = self
                .resumed
                .wait(paused)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn checking(&self, total: Measured) {
        self.measure_stop.store(true, Ordering::Relaxed);
        let mut tally = self.tally();
        self.checking.store(true, Ordering::Relaxed);
        *tally = Tally::new();
        tally.set_total(total);
    }

    fn check_file(&self, size: u64) {
        self.file_begun(size);
    }

    fn check_in_file(&self, bytes: u64) {
        self.in_file(bytes);
    }
}

/// Passes on pausing and stopping, but not what's being worked on: the engine moving in what was
/// unpacked, which the card has counted already.
pub struct AlreadyCounted(pub std::sync::Arc<Tracker>);

impl Progress for AlreadyCounted {
    fn stopped(&self) -> bool {
        self.0.stopped()
    }

    fn hold(&self) {
        self.0.hold();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn hold_waits_until_resumed() {
        let tracker = Arc::new(Tracker::new());
        tracker.set_paused(true);
        let held = Arc::clone(&tracker);
        let worker = std::thread::spawn(move || held.hold());
        std::thread::sleep(Duration::from_millis(50));
        assert!(!worker.is_finished(), "still held while paused");
        tracker.set_paused(false);
        worker.join().unwrap();
    }

    #[test]
    fn stopping_wakes_a_paused_operation() {
        let tracker = Arc::new(Tracker::new());
        tracker.set_paused(true);
        let held = Arc::clone(&tracker);
        let worker = std::thread::spawn(move || {
            held.hold();
            held.stopped()
        });
        std::thread::sleep(Duration::from_millis(50));
        tracker.cancel();
        assert!(worker.join().unwrap(), "it sees the stop once woken");
    }

    #[test]
    fn measuring_stops_when_the_operation_finishes_or_stops() {
        let tracker = Tracker::new();
        assert!(!tracker.measure_stop().load(Ordering::Relaxed));
        tracker.finish();
        assert!(tracker.measure_stop().load(Ordering::Relaxed));
        assert!(!tracker.is_cancelled(), "finishing isn't stopping");
        let stopped = Tracker::new();
        stopped.cancel();
        assert!(stopped.measure_stop().load(Ordering::Relaxed));
    }

    #[test]
    fn waiting_for_the_end_gives_up_in_time() {
        let tracker = Arc::new(Tracker::new());
        let soon = Instant::now() + Duration::from_millis(30);
        assert!(!tracker.wait_ended(soon), "never ended");
        let ender = Arc::clone(&tracker);
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            ender.mark_ended();
        });
        assert!(tracker.wait_ended(Instant::now() + Duration::from_secs(5)));
        worker.join().unwrap();
    }

    #[test]
    fn checking_counts_from_nothing_with_its_own_total() {
        let total = |files, bytes| Measured {
            files,
            bytes,
            ..Measured::default()
        };
        let tracker = Tracker::new();
        tracker.set_copy_total(total(2, 100));
        tracker.file_begun(60);
        tracker.checking(total(1, 60));
        assert!(tracker.is_checking() && !tracker.is_cancelled());
        // Adding up the copy ended late: not taken for the check's total.
        tracker.set_copy_total(total(2, 100));
        let counts = tracker.counts();
        assert_eq!((counts.files, counts.bytes), (0, 0));
        assert_eq!(counts.total, Some(total(1, 60)));
        tracker.check_file(60);
        tracker.check_in_file(30);
        assert_eq!(tracker.counts().fraction, Some(0.5));
    }

    #[test]
    fn hold_returns_at_once_when_not_paused() {
        Tracker::new().hold();
    }
}
