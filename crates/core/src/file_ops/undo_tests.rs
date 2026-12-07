//! Tests for undo and redo on the fake file system (rule S3).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::plan::{Blocked, Choice, Kind, Plan, Request, plan};
use super::run::{Outcome, Report, Skip, run};
use super::undo::{Change, History, Record};
use super::{Progress, quiet};
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\src\a.txt", 1)
        .add_file(r"C:\src\sub\c.txt", 3)
        .add_dir(r"C:\dest");
    fs
}

fn size(fs: &FakeFs, path: &str) -> Option<u64> {
    fs.metadata(Path::new(path)).ok().map(|e| e.size)
}

fn go(fs: &FakeFs, request: Request, choice: Option<Choice>) -> Report {
    let mut plan = plan(&request, fs).unwrap_or_else(|e| panic!("{e}"));
    if let Some(choice) = choice {
        plan.choose_rest(choice);
    }
    run(&plan, fs, fs, &quiet())
}

fn undo(fs: &FakeFs, record: &Record) -> Report {
    run(&record.undo_plan(), fs, fs, &quiet())
}

fn redo(fs: &FakeFs, record: &Record) -> Report {
    run(&record.redo, fs, fs, &quiet())
}

fn copy_a() -> Request {
    Request::Copy {
        sources: vec![p(r"C:\src\a.txt")],
        dest: p(r"C:\dest"),
    }
}

#[test]
fn undoing_a_copy_recycles_the_copy_and_redo_brings_it_back() {
    let fs = sandbox();
    let first = go(&fs, copy_a(), None).record;
    let undone = undo(&fs, &first);
    assert!(undone.all_done());
    assert!(!fs.exists(r"C:\dest\a.txt"));
    assert!(fs.exists(r"C:\src\a.txt"), "the original is untouched");
    assert_eq!(fs.recycle_bin().len(), 1, "undo recycles, never deletes");
    let again = redo(&fs, &first);
    assert!(again.all_done());
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(1));
}

#[test]
fn undoing_a_move_and_a_rename_puts_items_back() {
    let fs = sandbox();
    let moved = go(
        &fs,
        Request::Move {
            sources: vec![p(r"C:\src\sub")],
            dest: p(r"C:\dest"),
        },
        None,
    )
    .record;
    let renamed = go(
        &fs,
        Request::Rename {
            item: p(r"C:\src\a.txt"),
            name: "b.txt".to_owned(),
        },
        None,
    )
    .record;
    assert!(undo(&fs, &renamed).all_done());
    assert!(undo(&fs, &moved).all_done());
    assert_eq!(size(&fs, r"C:\src\a.txt"), Some(1));
    assert_eq!(size(&fs, r"C:\src\sub\c.txt"), Some(3));
    assert!(!fs.exists(r"C:\dest\sub") && !fs.exists(r"C:\src\b.txt"));
    assert!(redo(&fs, &moved).all_done());
    assert_eq!(size(&fs, r"C:\dest\sub\c.txt"), Some(3));
}

#[test]
fn undoing_a_recycle_brings_items_back_from_the_bin() {
    let fs = sandbox();
    let before = fs.snapshot();
    let record = go(
        &fs,
        Request::Recycle {
            items: vec![p(r"C:\src\a.txt"), p(r"C:\src\sub")],
        },
        None,
    )
    .record;
    assert!(undo(&fs, &record).all_done());
    assert_eq!(fs.snapshot(), before);
    assert!(fs.recycle_bin().is_empty());
}

/// Undoing a replace puts the old item back exactly, and the new one goes to the Bin.
#[test]
fn undoing_a_replace_brings_the_old_item_back() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 99);
    let record = go(&fs, copy_a(), Some(Choice::Replace)).record;
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(1));
    let undone = undo(&fs, &record);
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(99));
    assert_eq!(fs.recycle_bin().len(), 1, "the new copy is in the Bin");
    // Redo replaces again.
    let again = redo(&fs, &record);
    assert!(again.all_done(), "{:?}", again.outcomes);
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(1));
}

/// S2 holds for undo too: an item's old name taken since is never overwritten.
#[test]
fn undo_never_overwrites_what_took_an_items_old_place() {
    let fs = sandbox();
    let record = go(
        &fs,
        Request::Move {
            sources: vec![p(r"C:\src\a.txt")],
            dest: p(r"C:\dest"),
        },
        None,
    )
    .record;
    fs.add_file(r"C:\src\a.txt", 50);
    let undone = undo(&fs, &record);
    assert_eq!(undone.outcomes, [Outcome::Skipped(Skip::NameTaken)]);
    assert_eq!(size(&fs, r"C:\src\a.txt"), Some(50));
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(1));
}

#[test]
fn undo_skips_what_has_gone_since() {
    let fs = sandbox();
    let record = go(&fs, copy_a(), None).record;
    let deleted = go(
        &fs,
        Request::Delete {
            items: vec![p(r"C:\dest\a.txt")],
        },
        None,
    );
    assert!(deleted.all_done());
    assert_eq!(
        undo(&fs, &record).outcomes,
        [Outcome::Skipped(Skip::Blocked(Blocked::Missing))]
    );
}

#[test]
fn undo_and_redo_follow_keep_both_names() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 99);
    let record = go(&fs, copy_a(), Some(Choice::KeepBoth)).record;
    assert!(undo(&fs, &record).all_done());
    assert!(!fs.exists(r"C:\dest\a (2).txt"));
    assert_eq!(
        size(&fs, r"C:\dest\a.txt"),
        Some(99),
        "only the new copy went"
    );
    assert!(redo(&fs, &record).all_done());
    assert_eq!(size(&fs, r"C:\dest\a (2).txt"), Some(1));
}

fn record(kind: Kind, changes: Vec<Change>) -> Record {
    Record {
        kind,
        changes,
        redo: Plan::new(kind, Vec::new()),
    }
}

#[test]
fn history_undoes_newest_first_and_a_new_operation_ends_redo() {
    let mut history = History::new(2);
    let a = record(Kind::Copy, vec![Change::Created(p("a"))]);
    let b = record(
        Kind::Rename,
        vec![Change::Moved {
            from: p("x"),
            to: p("y"),
        }],
    );
    let c = record(Kind::NewFolder, vec![Change::Created(p("c"))]);
    history.record(a);
    history.record(b.clone());
    history.record(c.clone());
    assert_eq!(history.next_undo().map(|r| r.kind), Some(Kind::NewFolder));

    let taken = history.take_undo();
    assert_eq!(taken.as_ref(), Some(&c));
    history.undone(c.clone());
    assert_eq!(history.next_redo(), Some(&c));
    assert_eq!(
        history.take_undo(),
        Some(b),
        "the limit of 2 dropped the oldest"
    );
    assert_eq!(history.take_undo(), None);

    let redone = history.take_redo();
    assert_eq!(redone.as_ref(), Some(&c));
    history.redone(c);
    assert_eq!(history.next_undo().map(|r| r.kind), Some(Kind::NewFolder));

    history.undone(record(Kind::Copy, vec![Change::Created(p("z"))]));
    history.record(record(Kind::Copy, vec![Change::Created(p("w"))]));
    assert_eq!(history.next_redo(), None, "a new operation ends redo");
}

#[test]
fn history_leaves_out_what_cant_be_undone() {
    let mut history = History::default();
    history.record(record(Kind::Delete, vec![Change::Deleted(p("gone"))]));
    history.record(record(Kind::Copy, Vec::new()));
    assert_eq!(history.next_undo(), None);
}

#[test]
fn an_operation_that_changed_nothing_leaves_the_history_alone() {
    let mut history = History::default();
    let a = record(
        Kind::Rename,
        vec![Change::Moved {
            from: p("x"),
            to: p("y"),
        }],
    );
    history.record(a.clone());
    let taken = history.take_undo();
    history.undone(taken.expect("a"));
    history.record(record(Kind::Rename, Vec::new()));
    assert_eq!(
        history.next_redo(),
        Some(&a),
        "a failed rename doesn't end redo"
    );
    assert_eq!(history.next_undo(), None);
}

#[test]
fn a_partial_undo_keeps_what_it_couldnt_reverse() {
    let moved = |name: &str| Change::Moved {
        from: p(&format!(r"C:\x\{name}")),
        to: p(&format!(r"C:\y\{name}")),
    };
    let record = record(
        Kind::Move,
        vec![moved("a"), Change::Deleted(p("gone")), moved("b")],
    );
    let plan = record.undo_plan();
    assert_eq!(plan.steps.len(), 2, "the permanent delete can't be undone");
    // Newest first: b failed (open in another program), a went back.
    let outcomes = [
        Outcome::Failed {
            error: FsError::InUse,
            leftover: None,
        },
        Outcome::Done(p(r"C:\x\a")),
    ];
    let left = record.not_undone(&outcomes).expect("b is left");
    assert_eq!(left.changes, [moved("b")]);
    assert_eq!(left.kind, Kind::Move);

    let mut history = History::default();
    history.undone(record.clone());
    history.keep_undo(left.clone());
    assert_eq!(history.next_undo(), Some(&left));
    assert_eq!(history.next_redo(), Some(&record), "redo stays");

    let all_done = [Outcome::Done(p("b")), Outcome::Done(p("a"))];
    assert_eq!(record.not_undone(&all_done), None);
}

/// Stops once an item has started.
#[derive(Default)]
struct StopAfterOne(AtomicUsize);

impl Progress for StopAfterOne {
    fn item(&self, _: &Path) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed) > 0
    }
}

/// S4: Shile quitting stops an undo. Every item is then whole in one place or the other.
#[test]
fn an_undo_stopped_part_way_leaves_each_item_whole() {
    let fs = sandbox();
    let request = Request::Move {
        sources: vec![p(r"C:\src\a.txt"), p(r"C:\src\sub")],
        dest: p(r"C:\dest"),
    };
    let moved = go(&fs, request, None).record;
    let stop: Arc<dyn Progress> = Arc::new(StopAfterOne::default());
    let report = run(&moved.undo_plan(), &fs, &fs, &stop);
    assert_eq!(report.done(), 1);
    assert!(
        report.outcomes.contains(&Outcome::NotStarted),
        "{:?}",
        report.outcomes
    );
    for (before, after, bytes) in [
        (r"C:\src\a.txt", r"C:\dest\a.txt", 1),
        (r"C:\src\sub\c.txt", r"C:\dest\sub\c.txt", 3),
    ] {
        let sizes = [size(&fs, before), size(&fs, after)];
        assert!(
            sizes == [Some(bytes), None] || sizes == [None, Some(bytes)],
            "{before}: {sizes:?}"
        );
    }
    assert!(fs.recycle_bin().is_empty());
}
