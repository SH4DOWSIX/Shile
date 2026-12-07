//! How far along an operation is, how fast it's going and how long it has left (the operations
//! panel, Phase 3 task 8). Plain logic: times are passed in, so it's tested without waiting.
//!
//! - [`size_of`]: adds up what a plan will copy or move (on a helper thread, before or while it
//!   runs), so progress can be told in bytes and files.
//! - [`Tally`]: hears which file the engine is on and how much of its current run is done, and
//!   keeps the bytes and files done. A file counts once the next one starts (or the work ends);
//!   inside a big file, Windows' own measure of the run says how far it has got, never past the
//!   file's size, so the count only ever moves forward a file at a time and doesn't jump back.
//! - [`Speed`]: bytes per second over the last few seconds, and [`time_left`].

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::plan::Plan;
use crate::fs::Fs;
use crate::measure::{self, Measured};

/// What `plan`'s items hold, everything inside folders included (what a copy or move carries).
/// `None` if `stop` was set before it finished.
pub fn size_of(plan: &Plan, fs: &dyn Fs, stop: &AtomicBool) -> Option<Measured> {
    let mut total = Measured::default();
    for step in plan.steps.iter().filter(|s| s.will_run()) {
        let Some(source) = step.action.source() else {
            continue;
        };
        let Some(dir) = source.parent() else {
            continue;
        };
        let entry = match &step.incoming {
            Some(entry) => entry.clone(),
            None => match fs.metadata(source) {
                Ok(entry) => entry,
                Err(_) => continue,
            },
        };
        let measured = measure::item(dir, &entry, fs, stop)?;
        total.files += measured.files;
        total.folders += measured.folders;
        total.bytes = total.bytes.saturating_add(measured.bytes);
        total.unreadable += measured.unreadable;
    }
    Some(total)
}

/// The bytes and files an operation has done so far.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    /// What the whole operation carries, once measured.
    total: Option<Measured>,
    /// Bytes of the files finished.
    finished_bytes: u64,
    /// Files started (the current one included).
    files_started: u64,
    /// The size of the file being worked on.
    current: Option<u64>,
    /// Bytes of the current file done, as Windows' measure of the run suggests.
    in_file: u64,
    /// Where Windows' measure of the run stood when the current file started.
    file_start_units: u64,
    /// Windows' measure of the current run: done, out of total (its own units).
    units: (u64, u64),
}

impl Tally {
    /// Nothing done yet, size not known.
    pub fn new() -> Self {
        Self::default()
    }

    /// The operation measured: it carries this much.
    pub fn set_total(&mut self, total: Measured) {
        self.total = Some(total);
    }

    /// What the operation carries, once measured.
    pub fn total(&self) -> Option<Measured> {
        self.total
    }

    /// Work began on another item: a file of `size` bytes, or `None` for a folder (or anything
    /// that isn't counted as a file). The file before it, if any, is done.
    pub fn item_started(&mut self, size: Option<u64>) {
        self.file_done();
        if let Some(size) = size {
            self.current = Some(size);
            self.files_started += 1;
            self.file_start_units = self.units.0;
        }
    }

    /// Windows' measure of the current run: `done` out of `total`, in its own units. A run that
    /// starts again from nothing (the next batch) is taken in its stride.
    pub fn amount(&mut self, done: u64, total: u64) {
        if done < self.units.0 || total != self.units.1 {
            // A new run: the current file is measured from here.
            self.file_start_units = done.min(self.file_start_units);
        }
        self.units = (done, total);
        let (Some(size), Some(all), true) = (self.current, self.total, total > 0) else {
            return;
        };
        let units = u128::from(done.saturating_sub(self.file_start_units));
        let estimate = units * u128::from(all.bytes) / u128::from(total);
        let estimate = u64::try_from(estimate).unwrap_or(u64::MAX).min(size);
        self.in_file = self.in_file.max(estimate);
    }

    /// Exactly `bytes` of the current file are done (Shile's own unpacking knows).
    pub fn in_file(&mut self, bytes: u64) {
        self.in_file = bytes.min(self.current.unwrap_or(0));
    }

    /// The work is over (or paused for long): the file being worked on counts as done.
    pub fn finish(&mut self) {
        self.file_done();
    }

    fn file_done(&mut self) {
        if let Some(size) = self.current.take() {
            self.finished_bytes = self.finished_bytes.saturating_add(size);
        }
        self.in_file = 0;
    }

    /// Bytes done (never more than the total, once it's known).
    pub fn bytes(&self) -> u64 {
        let done = self.finished_bytes.saturating_add(self.in_file);
        match self.total {
            Some(total) => done.min(total.bytes),
            None => done,
        }
    }

    /// Files finished (never more than the total, once it's known).
    pub fn files(&self) -> u64 {
        let done = self.files_started - u64::from(self.current.is_some());
        match self.total {
            Some(total) => done.min(total.files),
            None => done,
        }
    }

    /// How much is done, from 0 to 1: by bytes once measured (by files where there are no
    /// bytes to carry), or `None` while not known.
    pub fn fraction(&self) -> Option<f64> {
        let total = self.total?;
        if total.bytes > 0 {
            Some(ratio(self.bytes(), total.bytes))
        } else if total.files > 0 {
            Some(ratio(self.files(), total.files))
        } else {
            None
        }
    }

    /// How much of the current run Windows says is done, from 0 to 1 (for work counted in items
    /// rather than bytes, such as sending things to the Recycle Bin).
    pub fn run_fraction(&self) -> Option<f64> {
        let (done, total) = self.units;
        (total > 0).then(|| ratio(done, total))
    }
}

#[expect(clippy::cast_precision_loss, reason = "a progress bar needs no more")]
fn ratio(done: u64, total: u64) -> f64 {
    (done as f64 / total as f64).clamp(0.0, 1.0)
}

/// How long the speed is averaged over.
const SPEED_WINDOW: Duration = Duration::from_secs(5);
/// How long it must have been watched before a speed is given.
const SPEED_SETTLES: Duration = Duration::from_millis(1500);

/// Bytes per second over the last few seconds.
#[derive(Clone, Debug, Default)]
pub struct Speed {
    /// (when, bytes done by then), oldest first.
    samples: VecDeque<(Duration, u64)>,
}

impl Speed {
    /// No samples yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Notes that `bytes` were done by `at` (time since any fixed moment, rising).
    pub fn record(&mut self, at: Duration, bytes: u64) {
        self.samples.push_back((at, bytes));
        // Keep one sample from before the window, so the window is always full once it can be.
        while self
            .samples
            .get(1)
            .is_some_and(|(second, _)| at.saturating_sub(*second) >= SPEED_WINDOW)
        {
            self.samples.pop_front();
        }
    }

    /// Starts again (after a pause: the time paused isn't averaged in).
    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// Bytes per second, or `None` until it has been watched long enough.
    pub fn per_second(&self) -> Option<u64> {
        let (first, last) = (self.samples.front()?, self.samples.back()?);
        let span = last.0.saturating_sub(first.0);
        if span < SPEED_SETTLES {
            return None;
        }
        let bytes = u128::from(last.1.saturating_sub(first.1));
        u64::try_from(bytes * 1000 / span.as_millis().max(1)).ok()
    }
}

/// How long `remaining` bytes take at `per_second`; `None` when nothing is moving.
pub fn time_left(remaining: u64, per_second: u64) -> Option<Duration> {
    (per_second > 0).then(|| Duration::from_secs(remaining.div_ceil(per_second)))
}

/// Whether `path`'s item is a file (for [`Tally::item_started`]), and its size.
pub fn file_size(fs: &dyn Fs, path: &Path) -> Option<u64> {
    let entry = fs.metadata(path).ok()?;
    (entry.kind == crate::entry::EntryKind::File).then_some(entry.size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeFs;
    use crate::file_ops::{Action, Kind, Step};
    use std::path::PathBuf;

    fn measured(files: u64, bytes: u64) -> Measured {
        Measured {
            files,
            bytes,
            ..Measured::default()
        }
    }

    #[test]
    fn a_plan_is_measured_with_everything_inside_its_folders() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\a\photos\one.jpg", 100)
            .add_file(r"C:\a\photos\trip\two.jpg", 250)
            .add_file(r"C:\a\notes.txt", 7);
        let step = |name: &str| {
            Step::ready(
                Action::Copy {
                    from: PathBuf::from(r"C:\a").join(name),
                    to: PathBuf::from(r"E:\").join(name),
                },
                None,
            )
        };
        let mut gone = step("gone.txt");
        gone.blocked = Some(crate::file_ops::Blocked::Missing);
        // Left out by the user in the "name already exists" question: not carried.
        let mut skipped = step("notes.txt");
        skipped.choice = Some(crate::file_ops::Choice::Skip);
        let plan = Plan::new(
            Kind::Copy,
            vec![step("photos"), step("notes.txt"), gone, skipped],
        );
        let size = size_of(&plan, &fs, &AtomicBool::new(false)).unwrap();
        assert_eq!((size.files, size.bytes), (3, 357));
        assert!(size_of(&plan, &fs, &AtomicBool::new(true)).is_none());
    }

    #[test]
    fn files_count_once_the_next_one_starts() {
        let mut tally = Tally::new();
        tally.set_total(measured(3, 600));
        tally.item_started(None); // the folder
        tally.item_started(Some(100));
        assert_eq!((tally.files(), tally.bytes()), (0, 0));
        tally.item_started(Some(200));
        assert_eq!((tally.files(), tally.bytes()), (1, 100));
        tally.item_started(Some(300));
        tally.finish();
        assert_eq!((tally.files(), tally.bytes()), (3, 600));
        assert_eq!(tally.fraction(), Some(1.0));
    }

    #[test]
    fn a_big_file_moves_forward_but_never_past_its_size() {
        let mut tally = Tally::new();
        tally.set_total(measured(2, 1000));
        tally.amount(0, 100);
        tally.item_started(Some(900));
        tally.amount(45, 100); // Windows' units: 45 % of the run.
        assert_eq!(tally.bytes(), 450);
        tally.amount(99, 100);
        assert_eq!(tally.bytes(), 900, "held at the file's own size");
        tally.amount(40, 100); // a new run starting over: never back
        assert_eq!(tally.bytes(), 900);
        tally.item_started(Some(100));
        assert_eq!(tally.bytes(), 900);
        assert_eq!(tally.files(), 1);
    }

    #[test]
    fn nothing_is_a_fraction_until_measured() {
        let mut tally = Tally::new();
        tally.item_started(Some(10));
        tally.item_started(Some(10));
        assert_eq!(tally.fraction(), None);
        assert_eq!(tally.bytes(), 10);
        tally.set_total(measured(0, 0));
        assert_eq!(tally.fraction(), None);
        tally.amount(3, 4);
        assert_eq!(tally.run_fraction(), Some(0.75));
    }

    #[test]
    fn counts_never_pass_the_total() {
        let mut tally = Tally::new();
        tally.set_total(measured(1, 50));
        tally.item_started(Some(80)); // grew since it was measured
        tally.item_started(Some(5));
        tally.finish();
        assert_eq!((tally.files(), tally.bytes()), (1, 50));
    }

    #[test]
    fn speed_needs_a_moment_then_averages_the_last_seconds() {
        let ms = Duration::from_millis;
        let mut speed = Speed::new();
        speed.record(ms(0), 0);
        speed.record(ms(1000), 10_000_000);
        assert_eq!(speed.per_second(), None, "too soon");
        speed.record(ms(2000), 20_000_000);
        assert_eq!(speed.per_second(), Some(10_000_000));
        // It speeds up: after the window has passed, only the fast part counts.
        for s in 3..=10 {
            speed.record(Duration::from_secs(s), 20_000_000 + (s - 2) * 50_000_000);
        }
        assert_eq!(speed.per_second(), Some(50_000_000));
        speed.reset();
        assert_eq!(speed.per_second(), None);
    }

    #[test]
    fn time_left_rounds_up_and_needs_movement() {
        assert_eq!(time_left(1000, 300), Some(Duration::from_secs(4)));
        assert_eq!(time_left(0, 300), Some(Duration::ZERO));
        assert_eq!(time_left(1000, 0), None);
    }
}
