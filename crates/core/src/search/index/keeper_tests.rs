//! Tests for keeping a drive's list: each runs [`run`] on a thread with the fake disk, feeding it
//! watch reports and checking what it tells the app.

use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::UNIX_EPOCH;

use super::journal_tests::FakeJournal;
use super::*;
use crate::changes::RawChange;
use crate::fake::FakeFs;
use crate::fs::FsError;
use crate::search::index::{ItemId, NameIndex};

pub(super) const ROOT: &str = r"C:\";
pub(super) const VOLUME: u32 = 7;

pub(super) fn quick() -> Timing {
    Timing {
        gather: Duration::from_millis(10),
        fold_at: 1_000,
        save_every: Duration::from_secs(3_600),
        first_read_delay: Duration::ZERO,
        reread_delay: Duration::from_millis(20),
        min_between_reads: Duration::ZERO,
        full_read_every: Duration::from_secs(7 * 24 * 3_600),
        settle: Duration::from_millis(10),
        min_between_catch_ups: Duration::ZERO,
        mark_every: Duration::ZERO,
        rewatch_after: Duration::from_millis(20),
        retry_after: Duration::from_secs(3_600),
    }
}

pub(super) fn sample() -> Arc<FakeFs> {
    let fs = FakeFs::new();
    fs.add_file(r"C:\Docs\report.pdf", 10)
        .add_file(r"C:\top.txt", 1);
    Arc::new(fs)
}

/// A keeper running on its own thread.
pub(super) struct Running {
    events: Sender<WatchEvent>,
    reports: mpsc::Receiver<Report>,
    stop: Arc<AtomicBool>,
    rewatched: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    pub fn start(fs: &Arc<FakeFs>, file: Option<PathBuf>, timing: Timing) -> Self {
        Self::start_with(fs, file, timing, false, None)
    }

    pub fn start_with(
        fs: &Arc<FakeFs>,
        file: Option<PathBuf>,
        timing: Timing,
        read_now: bool,
        journal: Option<Arc<FakeJournal>>,
    ) -> Self {
        let (events, events_in) = mpsc::channel();
        let (reports_out, reports) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let rewatched = Arc::new(AtomicUsize::new(0));
        let (fs, thread_stop, thread_rewatched) = (fs.clone(), stop.clone(), rewatched.clone());
        let thread = std::thread::spawn(move || {
            let job = KeepJob {
                root: ROOT.into(),
                volume: VOLUME,
                file,
                threads: 2,
                prepare_thread: &|| {},
                journal: journal.as_deref().map(|journal| journal as &dyn Journal),
                timing,
                read_now,
            };
            let mut rewatch = || {
                thread_rewatched.fetch_add(1, Ordering::Relaxed);
            };
            run(
                &job,
                &*fs,
                &events_in,
                &mut rewatch,
                &thread_stop,
                &|report| {
                    // The test may have finished with its reports.
                    if reports_out.send(report).is_err() {}
                },
            );
        });
        Self {
            events,
            reports,
            stop,
            rewatched,
            thread: Some(thread),
        }
    }

    pub fn send(&self, event: WatchEvent) {
        self.events.send(event).expect("keeper running");
    }

    /// Waits for the first report `pick` accepts.
    pub fn wait_for<T>(&self, what: &str, mut pick: impl FnMut(Report) -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.reports.recv_timeout(left) {
                Ok(report) => {
                    if let Some(found) = pick(report) {
                        return found;
                    }
                }
                Err(_) => panic!("no report: {what}"),
            }
        }
    }

    /// Waits for a list holding `path`.
    pub fn ready_with(&self, path: &str) -> Arc<LiveIndex> {
        self.wait_for(&format!("a list with {path}"), |report| match report {
            Report::Ready(live) if holds(&live, path) => Some(live),
            _ => None,
        })
    }

    fn reading(&self) {
        self.wait_for("reading", |report| {
            matches!(report, Report::Reading(_)).then_some(())
        });
    }

    pub fn current(&self) {
        self.wait_for("current", |report| {
            matches!(report, Report::Current).then_some(())
        });
    }

    /// Every report sent within `wait`.
    pub fn reports_within(&self, wait: Duration) -> Vec<Report> {
        let deadline = Instant::now() + wait;
        let mut all = Vec::new();
        while let Ok(report) = self
            .reports
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            all.push(report);
        }
        all
    }

    /// Gives the keeper time to finish what it reported and go back to waiting.
    pub fn settle(&self) {
        std::thread::sleep(Duration::from_millis(50));
    }

    pub fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.join().expect("keeper ended cleanly");
        }
    }
}

/// Whether a search of `live` would see the item at `path`.
pub(super) fn holds(live: &LiveIndex, path: &str) -> bool {
    let list = live.list();
    (0..list.len() as ItemId).any(|id| !live.is_gone(id) && list.path_of(id) == Path::new(path))
        || live
            .added()
            .any(|item| item.path_in(live.root()) == Path::new(path))
}

pub(super) fn list_holds(list: &NameIndex, path: &str) -> bool {
    (0..list.len() as ItemId).any(|id| list.path_of(id) == Path::new(path))
}

/// Saves a list of `fs` as read at `when`, for disk `volume`.
fn save_list(fs: &FakeFs, file: &Path, when: SystemTime, volume: u32) {
    let job = BuildJob {
        root: ROOT.into(),
        volume,
        threads: 1,
        prepare_thread: &|| {},
        now: when,
    };
    let list = build(&job, fs, &AtomicBool::new(false), &mut |_| {}).expect("built");
    store::save(&list, file).expect("saved");
}

pub(super) fn changes(list: Vec<RawChange>) -> WatchEvent {
    WatchEvent::Changes(list)
}

#[test]
fn with_no_saved_list_the_drive_is_read_and_saved() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let keeper = Running::start(&fs, Some(file.clone()), quick());
    keeper.reading();
    keeper.ready_with(r"C:\Docs\report.pdf");
    keeper.current();
    keeper.finish();
    let (saved, _) = store::load(&file).expect("saved list");
    assert!(list_holds(&saved, r"C:\top.txt"));
}

/// Signing in: the PC is busy, so no drive is read for a while, saved list or not.
#[test]
fn a_start_at_sign_in_reads_no_drive_at_first() {
    let after = Timing::after_sign_in();
    let soon = Timing::default();
    assert!(after.first_read_delay >= Duration::from_secs(120));
    assert_eq!(after.first_read_delay, after.reread_delay);
    assert_eq!(soon.first_read_delay, Duration::ZERO);

    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let delayed = Timing {
        first_read_delay: Duration::from_millis(300),
        ..quick()
    };
    let keeper = Running::start(&fs, Some(dir.path().join("C.index")), delayed);
    let early = keeper.reports_within(Duration::from_millis(100));
    assert!(matches!(early[..], [Report::Loading]), "{early:?}");
    keeper.reading();
    keeper.ready_with(r"C:\top.txt");
    keeper.finish();
}

/// However young the saved list is, changes since it was saved may be missing from it.
#[test]
fn a_saved_list_answers_then_the_drive_is_read_again() {
    for when in [
        SystemTime::now(),
        UNIX_EPOCH + Duration::from_secs(1_000),
        SystemTime::now() + Duration::from_secs(86_400),
    ] {
        let fs = sample();
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("C.index");
        save_list(&fs, &file, when, VOLUME);
        fs.add_file(r"C:\since.txt", 1);
        let keeper = Running::start(&fs, Some(file), quick());
        let first = keeper.ready_with(r"C:\top.txt");
        assert!(!holds(&first, r"C:\since.txt"));
        keeper.wait_for("stale, not current", |r| match r {
            Report::Stale => Some(()),
            Report::Current => panic!("current before the drive was read"),
            _ => None,
        });
        keeper.reading();
        keeper.ready_with(r"C:\since.txt");
        keeper.current();
        keeper.finish();
    }
}

#[test]
fn rebuild_now_reads_the_drive_without_waiting() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    save_list(&fs, &file, SystemTime::now(), VOLUME);
    fs.add_file(r"C:\since.txt", 1);
    let timing = Timing {
        reread_delay: Duration::from_secs(3_600),
        ..quick()
    };
    let keeper = Running::start_with(&fs, Some(file), timing, true, None);
    // The saved list answers while the drive is read.
    let first = keeper.ready_with(r"C:\top.txt");
    assert!(!holds(&first, r"C:\since.txt"));
    keeper.reading();
    keeper.ready_with(r"C:\since.txt");
    keeper.current();
    keeper.finish();
}

#[test]
fn another_disks_saved_list_is_not_used() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    save_list(&fs, &file, SystemTime::now(), 99);
    let keeper = Running::start(&fs, Some(file), quick());
    keeper.reading();
    keeper.ready_with(r"C:\top.txt");
    keeper.finish();
}

#[test]
fn reported_changes_reach_the_list() {
    let fs = sample();
    let keeper = Running::start(&fs, None, quick());
    keeper.current();
    fs.add_file(r"C:\Docs\new.txt", 3);
    keeper.send(changes(vec![RawChange::Added(r"Docs\new.txt".into())]));
    let live = keeper.ready_with(r"C:\Docs\new.txt");
    assert_eq!(live.changes(), 1, "kept beside the list, not folded yet");
    keeper.finish();
}

#[test]
fn a_lost_change_reads_the_drive_again() {
    let fs = sample();
    let keeper = Running::start(&fs, None, quick());
    keeper.current();
    fs.add_file(r"C:\unreported.txt", 1);
    keeper.send(WatchEvent::Overflow);
    keeper.wait_for("stale", |r| matches!(r, Report::Stale).then_some(()));
    keeper.reading();
    keeper.ready_with(r"C:\unreported.txt");
    keeper.finish();
}

#[test]
fn reads_after_a_lost_change_are_spaced_out() {
    let fs = sample();
    let timing = Timing {
        min_between_reads: Duration::from_secs(3_600),
        ..quick()
    };
    let keeper = Running::start(&fs, None, timing);
    keeper.current();
    keeper.send(WatchEvent::Overflow);
    let reports = keeper.reports_within(Duration::from_millis(300));
    keeper.finish();
    assert!(reports.iter().any(|r| matches!(r, Report::Stale)));
    assert!(!reports.iter().any(|r| matches!(r, Report::Reading(_))));
}

#[test]
fn watching_stopped_is_started_again_and_the_drive_read() {
    let fs = sample();
    let keeper = Running::start(&fs, None, quick());
    keeper.current();
    fs.add_file(r"C:\meanwhile.txt", 1);
    keeper.send(WatchEvent::Stopped(FsError::NotFound));
    keeper.wait_for("unwatched", |r| {
        matches!(r, Report::Unwatched(_)).then_some(())
    });
    keeper.reading();
    keeper.ready_with(r"C:\meanwhile.txt");
    assert_eq!(keeper.rewatched.load(Ordering::Relaxed), 1);
    keeper.finish();
}

#[test]
fn piled_up_changes_are_folded_in_and_saved() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let timing = Timing {
        fold_at: 2,
        ..quick()
    };
    let keeper = Running::start(&fs, Some(file.clone()), timing);
    keeper.current();
    fs.add_file(r"C:\a.txt", 1).add_file(r"C:\b.txt", 2);
    keeper.send(changes(vec![
        RawChange::Added("a.txt".into()),
        RawChange::Added("b.txt".into()),
    ]));
    keeper.wait_for("a folded list", |report| match report {
        Report::Ready(live) if live.changes() == 0 && list_holds(live.list(), r"C:\b.txt") => {
            Some(())
        }
        _ => None,
    });
    keeper.finish();
    let (saved, _) = store::load(&file).expect("saved list");
    assert!(list_holds(&saved, r"C:\a.txt"));
}

#[test]
fn changes_made_while_reading_are_applied_afterwards() {
    let fs = sample();
    // The Docs folder answers slowly, so the read is still going when the change comes.
    fs.delay(r"C:\Docs", Duration::from_millis(300));
    let keeper = Running::start(&fs, None, quick());
    keeper.reading();
    std::thread::sleep(Duration::from_millis(100));
    fs.add_file(r"C:\late.txt", 1);
    keeper.send(changes(vec![RawChange::Added("late.txt".into())]));
    keeper.ready_with(r"C:\late.txt");
    keeper.finish();
}

/// Stopped while taking in a big folder: the half-read folder is neither reported nor saved.
#[test]
fn stopping_part_way_through_a_change_saves_nothing() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let timing = Timing {
        fold_at: 1,
        ..quick()
    };
    let keeper = Running::start(&fs, Some(file.clone()), timing);
    keeper.current();
    fs.add_file(r"C:\Big\a.txt", 1)
        .add_file(r"C:\Big\Deep\b.txt", 1);
    fs.delay(r"C:\Big", Duration::from_millis(400));
    keeper.send(changes(vec![RawChange::Added("Big".into())]));
    std::thread::sleep(Duration::from_millis(150));
    keeper.finish();
    let (saved, _) = store::load(&file).expect("saved list");
    assert!(list_holds(&saved, r"C:\top.txt"));
    assert!(!list_holds(&saved, r"C:\Big"));
    assert!(!changes_file::file_for(&file).exists());
}

#[test]
fn a_drive_that_cant_be_read_says_so() {
    let fs = sample();
    fs.fail(ROOT, FsError::AccessDenied);
    let keeper = Running::start(&fs, None, quick());
    keeper.wait_for("failed", |r| matches!(r, Report::Failed(_)).then_some(()));
    keeper.finish();
}

#[test]
fn the_watch_ending_ends_it() {
    let fs = sample();
    let keeper = Running::start(&fs, None, quick());
    keeper.current();
    let Running {
        events, mut thread, ..
    } = keeper;
    drop(events);
    if let Some(thread) = thread.take() {
        thread.join().expect("keeper ended cleanly");
    }
}

/// The list saved at `file` with the changes saved beside it.
pub(super) fn saved_with_changes(file: &Path) -> LiveIndex {
    let (list, id) = store::load(file).expect("saved list");
    changes_file::load(&changes_file::file_for(file), &Arc::new(list), id)
        .expect("saved changes")
        .0
}

/// Waits until `done` says so.
fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A drive read and saved, then one file added and reported; gives the saved list's bytes.
fn with_one_change(fs: &Arc<FakeFs>, file: &Path, timing: Timing) -> (Running, Vec<u8>) {
    let keeper = Running::start(fs, Some(file.to_owned()), timing);
    keeper.current();
    let list = std::fs::read(file).expect("saved list");
    fs.add_file(r"C:\Docs\new.txt", 3);
    keeper.send(changes(vec![RawChange::Added(r"Docs\new.txt".into())]));
    keeper.ready_with(r"C:\Docs\new.txt");
    (keeper, list)
}

#[test]
fn changes_are_saved_now_and_then_without_the_list() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let timing = Timing {
        save_every: Duration::from_millis(20),
        ..quick()
    };
    let (keeper, list) = with_one_change(&fs, &file, timing);
    let saved = changes_file::file_for(&file);
    until("changes saved", || saved.exists());
    assert!(holds(&saved_with_changes(&file), r"C:\Docs\new.txt"));
    assert_eq!(std::fs::read(&file).expect("list"), list, "list untouched");
    keeper.finish();
}

#[test]
fn stopping_saves_the_changes_and_the_next_start_has_them() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let (keeper, list) = with_one_change(&fs, &file, quick());
    assert!(!changes_file::file_for(&file).exists(), "not due yet");
    keeper.settle();
    keeper.finish();
    assert_eq!(std::fs::read(&file).expect("list"), list, "list untouched");
    let timing = Timing {
        reread_delay: Duration::from_secs(3_600),
        ..quick()
    };
    let keeper = Running::start(&fs, Some(file), timing);
    let first = keeper.ready_with(r"C:\Docs\new.txt");
    assert_eq!(first.changes(), 1, "from the changes, not a read");
    keeper.finish();
}

/// Closing Shile only waits a moment, so stopping mustn't take until the next look at the flag.
#[test]
fn an_empty_report_makes_it_stop_at_once() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let (keeper, _) = with_one_change(&fs, &file, quick());
    keeper.settle();
    let started = Instant::now();
    keeper.stop.store(true, Ordering::Relaxed);
    keeper.send(changes(Vec::new()));
    keeper.finish();
    let took = started.elapsed();
    assert!(took < STOP_CHECK_EVERY / 2, "{took:?}");
    assert!(holds(&saved_with_changes(&file), r"C:\Docs\new.txt"));
}

#[test]
fn reading_the_drive_again_removes_the_old_changes() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let (keeper, _) = with_one_change(&fs, &file, quick());
    keeper.settle();
    keeper.finish();
    assert!(changes_file::file_for(&file).exists());
    let keeper = Running::start(&fs, Some(file.clone()), quick());
    keeper.reading();
    keeper.current();
    keeper.finish();
    assert!(!changes_file::file_for(&file).exists());
    let (saved, _) = store::load(&file).expect("saved list");
    assert!(list_holds(&saved, r"C:\Docs\new.txt"));
}

/// As after a crash between saving a new list and removing the old one's changes.
#[test]
fn changes_for_an_older_list_or_damaged_ones_are_ignored() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let (keeper, list) = with_one_change(&fs, &file, quick());
    keeper.settle();
    keeper.finish();
    let beside = changes_file::file_for(&file);
    let good = std::fs::read(&beside).expect("changes");
    let timing = Timing {
        reread_delay: Duration::from_secs(3_600),
        ..quick()
    };
    let first_list = || {
        let keeper = Running::start(&fs, Some(file.clone()), timing);
        let first = keeper.ready_with(r"C:\top.txt");
        keeper.finish();
        first
    };
    let mut damaged = good.clone();
    damaged[60] ^= 1;
    std::fs::write(&beside, damaged).expect("damaged");
    assert_eq!(first_list().changes(), 0);
    // The same disk's other list, with this one's changes still there.
    std::fs::write(&beside, &good).expect("put back");
    save_list(&sample(), &file, UNIX_EPOCH, VOLUME);
    assert_eq!(first_list().changes(), 0);
    // And with their own list they're used.
    std::fs::write(&file, list).expect("put back");
    assert_eq!(first_list().changes(), 1);
}

/// The new list can't be saved: the old one and its changes stay, and still fit each other.
#[test]
fn a_list_that_cant_be_saved_leaves_the_old_pair() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let (keeper, _) = with_one_change(&fs, &file, quick());
    keeper.settle();
    keeper.finish();
    // A folder in the way of the temporary file.
    let blocker = dir.path().join("C.index.tmp");
    std::fs::create_dir(&blocker).expect("in the way");
    let timing = Timing {
        save_every: Duration::from_millis(50),
        ..quick()
    };
    let keeper = Running::start(&fs, Some(file.clone()), timing);
    keeper.current();
    fs.add_file(r"C:\later.txt", 1);
    keeper.send(changes(vec![RawChange::Added("later.txt".into())]));
    keeper.ready_with(r"C:\later.txt");
    std::thread::sleep(Duration::from_millis(150));
    let pair = saved_with_changes(&file);
    assert!(holds(&pair, r"C:\Docs\new.txt") && !holds(&pair, r"C:\later.txt"));
    // Once it can be, the list is saved, then its changes.
    std::fs::remove_dir(&blocker).expect("out of the way");
    until("the list, then its changes", || {
        store::load(&file).is_ok_and(|(list, id)| {
            let beside = changes_file::file_for(&file);
            changes_file::load(&beside, &Arc::new(list), id)
                .is_ok_and(|(live, _)| holds(&live, r"C:\later.txt"))
        })
    });
    keeper.finish();
}
