//! Tests for keeping a list with the help of the change journal (a pretend one): caught up instead of
//! read again, read in every case of doubt, and never saved as more complete than it is.

use std::path::Path;

use parking_lot::Mutex;

use super::tests::{
    ROOT, Running, VOLUME, changes, holds, list_holds, quick, sample, saved_with_changes,
};
use super::*;
use crate::changes::RawChange;
use crate::fake::FakeFs;
use crate::fs::FsError;
use crate::search::index::Touched;

const HOUR: Duration = Duration::from_secs(3_600);

/// A journal that notes folders by hand: [`FakeJournal::note`].
pub(super) struct FakeJournal(Mutex<Pretend>);

struct Pretend {
    number: u64,
    /// The oldest position still there.
    first: u64,
    end: u64,
    /// Position, folder, made.
    notes: Vec<(u64, String, bool)>,
    /// How often it was asked what changed, and from where.
    asked: Vec<u64>,
    broken: Option<JournalError>,
}

impl FakeJournal {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Pretend {
            number: 1,
            first: 0,
            end: 100,
            notes: Vec::new(),
            asked: Vec::new(),
            broken: None,
        })))
    }

    /// Something changed in `folder`.
    fn note(&self, folder: &str) {
        let mut j = self.0.lock();
        let at = j.end;
        j.notes.push((at, folder.into(), false));
        j.end += 10;
    }

    fn end(&self) -> u64 {
        self.0.lock().end
    }

    fn asked(&self) -> Vec<u64> {
        self.0.lock().asked.clone()
    }
}

impl Journal for FakeJournal {
    fn newest(&self) -> Result<JournalMark, JournalError> {
        let j = self.0.lock();
        Ok(JournalMark {
            journal: j.number,
            position: j.end,
        })
    }

    fn since(
        &self,
        from: JournalMark,
        most: usize,
        _stop: &AtomicBool,
    ) -> Result<(JournalMark, Touched), JournalError> {
        let mut j = self.0.lock();
        j.asked.push(from.position);
        if let Some(e) = &j.broken {
            return Err(e.clone());
        }
        if from.journal != j.number {
            return Err(JournalError::OtherJournal);
        }
        if from.position < j.first {
            return Err(JournalError::Dropped);
        }
        if from.position > j.end {
            return Err(JournalError::Ahead);
        }
        let new: Vec<_> = j.notes.iter().filter(|n| n.0 >= from.position).collect();
        if new.len() > most {
            return Err(JournalError::TooMuch);
        }
        let paths = |made: bool| new.iter().filter(move |n| n.2 == made).map(|n| n.1.clone());
        let touched = Touched {
            folders: paths(false).collect(),
            made: paths(true).collect(),
            records: new.len(),
        };
        let end = JournalMark {
            journal: j.number,
            position: j.end,
        };
        Ok((end, touched))
    }
}

/// No reads but the first unless a test asks for them.
fn calm() -> Timing {
    Timing {
        reread_delay: HOUR,
        ..quick()
    }
}

fn start(fs: &Arc<FakeFs>, file: &Path, journal: &Arc<FakeJournal>, timing: Timing) -> Running {
    Running::start_with(
        fs,
        Some(file.to_owned()),
        timing,
        false,
        Some(journal.clone()),
    )
}

/// A drive read and saved by a keeper that then ended.
fn saved_before(fs: &Arc<FakeFs>, file: &Path, journal: &Arc<FakeJournal>) {
    let keeper = start(fs, file, journal, calm());
    keeper.current();
    keeper.settle();
    keeper.finish();
    journal.0.lock().asked.clear();
}

/// The place up to which the saved pair at `file` claims to be complete.
fn saved_place(file: &Path) -> Option<Complete> {
    let (list, id) = store::load(file).expect("saved list");
    changes_file::load(&changes_file::file_for(file), &Arc::new(list), id)
        .ok()
        .and_then(|(_, complete)| complete)
}

/// Waits for the keeper to be current; whether it read the drive on the way.
fn read_before_current(keeper: &Running) -> bool {
    let mut read = false;
    keeper.wait_for("current", |report| {
        read |= matches!(report, Report::Reading(_));
        matches!(report, Report::Current).then_some(())
    });
    read
}

#[test]
fn changes_while_closed_are_caught_up_without_a_read() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let journal = FakeJournal::new();
    saved_before(&fs, &file, &journal);
    let list = std::fs::read(&file).expect("saved list");
    fs.add_file(r"C:\Docs\since.txt", 1);
    journal.note("Docs");

    let keeper = start(&fs, &file, &journal, calm());
    keeper.ready_with(r"C:\Docs\since.txt");
    assert!(!read_before_current(&keeper));
    keeper.settle();
    keeper.finish();
    // From where it was complete, then once more because the watch was new.
    assert_eq!(journal.asked(), [100, 110]);
    assert!(holds(&saved_with_changes(&file), r"C:\Docs\since.txt"));
    assert_eq!(saved_place(&file).map(|c| c.mark.position), Some(110));
    assert_eq!(std::fs::read(&file).expect("list"), list, "list untouched");
}

#[test]
fn the_drive_is_read_whenever_the_journal_is_in_doubt() {
    type Upset = fn(&mut Pretend);
    let cases: [(&str, Upset); 6] = [
        ("another journal", |j| j.number = 2),
        ("dropped", |j| j.first = 105),
        ("ahead", |j| j.end = 50),
        ("broken", |j| {
            j.broken = Some(JournalError::Unavailable("no".into()));
        }),
        ("unclear", |j| {
            j.broken = Some(JournalError::Unclear("odd".into()));
        }),
        ("too much", |j| {
            j.notes = vec![(100, "Docs".into(), false); MOST_RECORDS + 1];
        }),
    ];
    for (what, upset) in cases {
        let fs = sample();
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("C.index");
        let journal = FakeJournal::new();
        saved_before(&fs, &file, &journal);
        fs.add_file(r"C:\Docs\since.txt", 1);
        upset(&mut journal.0.lock());
        let keeper = start(&fs, &file, &journal, quick());
        keeper.ready_with(r"C:\top.txt");
        assert!(read_before_current(&keeper), "{what}");
        keeper.finish();
        let (list, _) = store::load(&file).expect("saved");
        assert!(list_holds(&list, r"C:\Docs\since.txt"), "{what}");
    }
}

/// A folder that doesn't answer can't be caught up on.
#[test]
fn a_folder_that_doesnt_answer_means_a_read() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let journal = FakeJournal::new();
    saved_before(&fs, &file, &journal);
    fs.fail(r"C:\Docs", FsError::TimedOut);
    journal.note("Docs");
    let keeper = start(&fs, &file, &journal, quick());
    assert!(read_before_current(&keeper));
    keeper.finish();
}

/// As after a crash between saving a new list and the file beside it.
#[test]
fn a_list_without_its_place_is_read_again() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let journal = FakeJournal::new();
    saved_before(&fs, &file, &journal);
    let beside = changes_file::file_for(&file);
    let old = std::fs::read(&beside).expect("place");
    std::fs::remove_file(&beside).expect("removed");
    let keeper = start(&fs, &file, &journal, quick());
    assert!(read_before_current(&keeper));
    keeper.finish();
    // The older list's file beside a newer list.
    let job = BuildJob {
        root: ROOT.into(),
        volume: VOLUME,
        threads: 1,
        prepare_thread: &|| {},
        now: std::time::UNIX_EPOCH,
    };
    let list = build(&job, &*fs, &AtomicBool::new(false), &mut |_| {}).expect("built");
    store::save(&list, &file).expect("saved");
    std::fs::write(&beside, old).expect("put back");
    let keeper = start(&fs, &file, &journal, quick());
    assert!(read_before_current(&keeper));
    keeper.finish();
}

#[test]
fn lost_changes_are_caught_up_without_a_read() {
    for event in [WatchEvent::Overflow, WatchEvent::Stopped(FsError::NotFound)] {
        let fs = sample();
        let dir = tempfile::tempdir().expect("temp dir");
        let journal = FakeJournal::new();
        let keeper = start(&fs, &dir.path().join("C.index"), &journal, calm());
        keeper.current();
        keeper.settle();
        fs.add_file(r"C:\Docs\unreported.txt", 1);
        journal.note("Docs");
        keeper.send(event);
        keeper.ready_with(r"C:\Docs\unreported.txt");
        assert!(!read_before_current(&keeper));
        keeper.finish();
    }
}

/// Something that happened in the moment before the watch really started is found by the second look.
#[test]
fn the_first_moment_of_a_new_watch_is_looked_at_again() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let journal = FakeJournal::new();
    let timing = Timing {
        settle: Duration::from_millis(150),
        ..calm()
    };
    let keeper = start(&fs, &dir.path().join("C.index"), &journal, timing);
    keeper.current();
    fs.add_file(r"C:\Docs\unseen.txt", 1);
    journal.note("Docs");
    keeper.ready_with(r"C:\Docs\unseen.txt");
    keeper.finish();
}

#[test]
fn the_place_moves_on_as_changes_are_followed() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let journal = FakeJournal::new();
    let keeper = start(&fs, &file, &journal, calm());
    keeper.current();
    keeper.settle();
    fs.add_file(r"C:\Docs\new.txt", 3);
    journal.note("Docs");
    let end = journal.end();
    keeper.send(changes(vec![RawChange::Added(r"Docs\new.txt".into())]));
    keeper.ready_with(r"C:\Docs\new.txt");
    // Noted and confirmed at the loop's next looks.
    std::thread::sleep(3 * STOP_CHECK_EVERY);
    keeper.finish();
    assert_eq!(saved_place(&file).map(|c| c.mark.position), Some(end));
    assert!(holds(&saved_with_changes(&file), r"C:\Docs\new.txt"));
}

/// The journal has a change the watch hasn't reported yet: the place saved stays before it, and the
/// next start finds the change.
#[test]
fn the_place_never_goes_past_what_is_applied() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let journal = FakeJournal::new();
    let keeper = start(&fs, &file, &journal, calm());
    keeper.current();
    keeper.settle();
    let timing = Timing {
        settle: HOUR,
        ..calm()
    };
    keeper.finish();
    let keeper = start(&fs, &file, &journal, timing);
    keeper.current();
    fs.add_file(r"C:\a.txt", 1)
        .add_file(r"C:\Docs\unreported.txt", 1);
    let before = journal.end();
    journal.note("");
    journal.note("Docs");
    keeper.send(changes(vec![RawChange::Added("a.txt".into())]));
    keeper.ready_with(r"C:\a.txt");
    std::thread::sleep(2 * STOP_CHECK_EVERY);
    keeper.finish();
    assert_eq!(saved_place(&file).map(|c| c.mark.position), Some(before));
    let keeper = start(&fs, &file, &journal, calm());
    keeper.ready_with(r"C:\Docs\unreported.txt");
    keeper.finish();
}

/// Changes lost after the journal's end was noted: it doesn't count.
#[test]
fn losing_changes_takes_the_noted_place_back() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let journal = FakeJournal::new();
    saved_before(&fs, &file, &journal);
    let timing = Timing {
        settle: Duration::from_millis(700),
        min_between_catch_ups: HOUR,
        ..calm()
    };
    let keeper = start(&fs, &file, &journal, timing);
    keeper.current();
    // The second look after the start.
    keeper.current();
    let before = journal.end();
    fs.add_file(r"C:\a.txt", 1);
    journal.note("");
    keeper.send(changes(vec![RawChange::Added("a.txt".into())]));
    keeper.ready_with(r"C:\a.txt");
    // Noted by now or soon, but not settled.
    std::thread::sleep(Duration::from_millis(100));
    keeper.send(WatchEvent::Overflow);
    std::thread::sleep(Duration::from_millis(1_500));
    keeper.finish();
    assert_eq!(saved_place(&file).map(|c| c.mark.position), Some(before));
}

/// The old list keeps its place when many changes are folded into a new one.
#[test]
fn a_folded_list_is_saved_with_its_place() {
    let fs = sample();
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("C.index");
    let journal = FakeJournal::new();
    saved_before(&fs, &file, &journal);
    fs.add_file(r"C:\a.txt", 1).add_file(r"C:\b.txt", 1);
    journal.note("");
    let timing = Timing {
        fold_at: 2,
        ..calm()
    };
    let keeper = start(&fs, &file, &journal, timing);
    keeper.wait_for("a folded list", |report| match report {
        Report::Ready(live) => list_holds(live.list(), r"C:\b.txt").then_some(()),
        _ => None,
    });
    keeper.settle();
    keeper.finish();
    let (list, _) = store::load(&file).expect("saved");
    assert!(list_holds(&list, r"C:\a.txt"));
    assert_eq!(saved_place(&file).map(|c| c.mark.position), Some(110));
}

#[test]
fn the_drive_is_read_once_a_week_all_the_same() {
    let week = Timing::default().full_read_every;
    let hour_ago = SystemTime::now() - HOUR;
    for (last_read, read) in [
        (hour_ago, false),
        (SystemTime::now() - week - HOUR, true),
        // The clock was wrong then.
        (SystemTime::now() + week, true),
    ] {
        let fs = sample();
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("C.index");
        let journal = FakeJournal::new();
        saved_before(&fs, &file, &journal);
        let place = saved_place(&file).expect("a place");
        let (list, id) = store::load(&file).expect("saved list");
        let live = LiveIndex::new(Arc::new(list));
        let bytes = changes_file::encode(&live, id, Some(Complete { last_read, ..place }))
            .expect("encoded");
        changes_file::save(&bytes, &changes_file::file_for(&file), Flush::Wait).expect("saved");
        // The journal never saw this one.
        fs.add_file(r"C:\from another system.txt", 1);
        let keeper = start(&fs, &file, &journal, quick());
        // Current first, from the journal.
        let reports = keeper.reports_within(Duration::from_millis(400));
        keeper.finish();
        let first = |pick: fn(&Report) -> bool| reports.iter().position(pick);
        let current = first(|r| matches!(r, Report::Current)).expect("current");
        let reading = first(|r| matches!(r, Report::Reading(_)));
        assert_eq!(reading.is_some(), read);
        assert!(reading.is_none_or(|at| at > current));
        // And the next start knows it was read.
        let place = saved_place(&file).expect("a place");
        let age = SystemTime::now().duration_since(place.last_read);
        assert_eq!(age.is_ok_and(|age| age < HOUR / 2), read);
    }
}
