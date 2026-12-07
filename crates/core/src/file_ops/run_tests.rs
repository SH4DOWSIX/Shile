//! Tests for running plans on the fake file system: the safety rules S1–S4 (docs/PLAN.md §3).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::plan::{Blocked, Choice, Request, plan};
use super::run::{Outcome, Report, Skip, run};
use super::undo::Change;
use std::sync::Arc;

use super::{Action, Done, Progress, Writer, quiet};
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\src\a.txt", 1)
        .add_file(r"C:\src\b.txt", 2)
        .add_file(r"C:\src\sub\c.txt", 3)
        .add_dir(r"C:\dest");
    fs
}

fn size(fs: &FakeFs, path: &str) -> Option<u64> {
    fs.metadata(Path::new(path)).ok().map(|e| e.size)
}

/// Plans `request`, answers every clash with `choice`, runs it.
fn go(fs: &FakeFs, request: Request, choice: Option<Choice>) -> Report {
    let mut plan = plan(&request, fs).unwrap_or_else(|e| panic!("{e}"));
    if let Some(choice) = choice {
        plan.choose_rest(choice);
    }
    run(&plan, fs, fs, &quiet())
}

fn copy(sources: &[&str], dest: &str) -> Request {
    Request::Copy {
        sources: sources.iter().map(|s| p(s)).collect(),
        dest: p(dest),
    }
}

fn moving(sources: &[&str], dest: &str) -> Request {
    Request::Move {
        sources: sources.iter().map(|s| p(s)).collect(),
        dest: p(dest),
    }
}

#[test]
fn copy_copies_folders_whole_and_records_it() {
    let fs = sandbox();
    let report = go(
        &fs,
        copy(&[r"C:\src\a.txt", r"C:\src\sub"], r"C:\dest"),
        None,
    );
    assert!(report.all_done());
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(1));
    assert_eq!(size(&fs, r"C:\dest\sub\c.txt"), Some(3));
    assert_eq!(
        size(&fs, r"C:\src\sub\c.txt"),
        Some(3),
        "the original stays"
    );
    assert_eq!(
        report.record.changes,
        [
            Change::Created(p(r"C:\dest\a.txt")),
            Change::Created(p(r"C:\dest\sub"))
        ]
    );
}

#[test]
fn move_and_rename_move_and_record_where_from() {
    let fs = sandbox();
    let report = go(&fs, moving(&[r"C:\src\sub"], r"C:\dest"), None);
    assert!(report.all_done());
    assert!(!fs.exists(r"C:\src\sub"));
    assert_eq!(size(&fs, r"C:\dest\sub\c.txt"), Some(3));
    let renamed = go(
        &fs,
        Request::Rename {
            item: p(r"C:\src\a.txt"),
            name: "A.TXT".to_owned(),
        },
        None,
    );
    assert_eq!(renamed.outcomes, [Outcome::Done(p(r"C:\src\A.TXT"))]);
    let listed = fs.read_dir(Path::new(r"C:\src")).unwrap_or_default();
    assert!(
        listed.iter().any(|e| e.name == "A.TXT"),
        "letter case changed"
    );
}

/// S2: an unanswered clash is left alone, never overwritten.
#[test]
fn an_unanswered_clash_never_overwrites() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 99);
    let report = go(
        &fs,
        copy(&[r"C:\src\a.txt", r"C:\src\b.txt"], r"C:\dest"),
        None,
    );
    assert_eq!(report.outcomes[0], Outcome::Skipped(Skip::NameTaken));
    assert_eq!(report.outcomes[1], Outcome::Done(p(r"C:\dest\b.txt")));
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(99));
}

#[test]
fn skip_and_keep_both_do_what_they_say() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 99);
    let skipped = go(
        &fs,
        copy(&[r"C:\src\a.txt"], r"C:\dest"),
        Some(Choice::Skip),
    );
    assert_eq!(skipped.outcomes, [Outcome::Skipped(Skip::Chosen)]);
    let both = go(
        &fs,
        copy(&[r"C:\src\a.txt"], r"C:\dest"),
        Some(Choice::KeepBoth),
    );
    assert_eq!(both.outcomes, [Outcome::Done(p(r"C:\dest\a (2).txt"))]);
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(99));
    assert_eq!(size(&fs, r"C:\dest\a (2).txt"), Some(1));
}

/// S1 + S2: replacing sends the old item to the Recycle Bin; nothing is lost or left behind.
#[test]
fn replace_recycles_the_old_item() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 99);
    let report = go(
        &fs,
        copy(&[r"C:\src\a.txt"], r"C:\dest"),
        Some(Choice::Replace),
    );
    assert_eq!(report.outcomes, [Outcome::Done(p(r"C:\dest\a.txt"))]);
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(1));
    let bin = fs.recycle_bin();
    assert_eq!(bin.len(), 1);
    assert_eq!(bin[0].1, p(r"C:\dest\a.txt"));
    assert_eq!(
        fs.read_dir(Path::new(r"C:\dest")).map(|v| v.len()),
        Ok(1),
        "no temporary name left behind"
    );
    assert_eq!(
        report.record.changes,
        [
            Change::Recycled {
                from: p(r"C:\dest\a.txt"),
                bin_id: bin[0].0.clone()
            },
            Change::Created(p(r"C:\dest\a.txt")),
        ]
    );
}

/// S4: the old file is open in another program, so it can't go to the Recycle Bin: everything
/// stays as it was.
#[test]
fn replace_that_cant_remove_the_old_item_changes_nothing() {
    for request in [
        copy(&[r"C:\src\a.txt"], r"C:\dest"),
        moving(&[r"C:\src\a.txt"], r"C:\dest"),
    ] {
        let fs = sandbox();
        fs.add_file(r"C:\dest\a.txt", 99)
            .fail_writes(r"C:\dest\a.txt", FsError::InUse);
        let before = fs.snapshot();
        let report = go(&fs, request, Some(Choice::Replace));
        assert_eq!(
            report.outcomes,
            [Outcome::Failed {
                error: FsError::InUse,
                leftover: None
            }]
        );
        assert_eq!(fs.snapshot(), before);
        assert!(report.record.changes.is_empty());
    }
}

/// S4: the disk fills up while the new item comes in: the old one was never touched.
#[test]
fn replace_that_cant_bring_the_new_item_in_changes_nothing() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 99)
        .fail_writes(r"C:\dest\~shile-replacing-1.txt", FsError::DiskFull);
    let before = fs.snapshot();
    let report = go(
        &fs,
        copy(&[r"C:\src\a.txt"], r"C:\dest"),
        Some(Choice::Replace),
    );
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::DiskFull,
            leftover: None
        }]
    );
    assert_eq!(fs.snapshot(), before);
    assert!(fs.recycle_bin().is_empty());
}

/// Things change between planning and running: a name taken since is a clash (not overwritten),
/// an item gone since is skipped.
#[test]
fn the_disk_is_checked_again_just_before_starting() {
    let fs = sandbox();
    let plan = plan(&copy(&[r"C:\src\a.txt", r"C:\src\b.txt"], r"C:\dest"), &fs)
        .unwrap_or_else(|e| panic!("{e}"));
    fs.add_file(r"C:\dest\a.txt", 99);
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(report.outcomes[0], Outcome::Skipped(Skip::NameTaken));
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(99));

    let fs2 = sandbox();
    let plan2 = super::plan::plan(&copy(&[r"C:\src\a.txt"], r"C:\dest"), &fs2)
        .unwrap_or_else(|e| panic!("{e}"));
    let deleted = go(
        &fs2,
        Request::Delete {
            items: vec![p(r"C:\src\a.txt")],
        },
        None,
    );
    assert!(deleted.all_done());
    let report2 = run(&plan2, &fs2, &fs2, &quiet());
    assert_eq!(
        report2.outcomes,
        [Outcome::Skipped(Skip::Blocked(Blocked::Missing))]
    );
}

/// Stops after `after` items have started.
struct StopAfter {
    after: usize,
    started: AtomicUsize,
}

impl Progress for StopAfter {
    fn item(&self, _: &Path) {
        self.started.fetch_add(1, Ordering::Relaxed);
    }
    fn stopped(&self) -> bool {
        self.started.load(Ordering::Relaxed) >= self.after
    }
}

/// S4: stopping reports exactly what was and wasn't done, and only records what was.
#[test]
fn stopping_part_way_reports_each_item() {
    let fs = sandbox();
    let plan = plan(
        &copy(
            &[r"C:\src\a.txt", r"C:\src\b.txt", r"C:\src\sub"],
            r"C:\dest",
        ),
        &fs,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let progress: Arc<dyn Progress> = Arc::new(StopAfter {
        after: 1,
        started: AtomicUsize::new(0),
    });
    let report = run(&plan, &fs, &fs, &progress);
    assert_eq!(
        report.outcomes,
        [
            Outcome::Done(p(r"C:\dest\a.txt")),
            Outcome::NotStarted,
            Outcome::NotStarted
        ]
    );
    assert!(!fs.exists(r"C:\dest\b.txt"));
    assert_eq!(report.record.changes.len(), 1);
    assert_eq!(report.record.redo.steps.len(), 1);
}

/// S4: one item failing doesn't stop the rest, and each says what happened.
#[test]
fn one_failure_doesnt_stop_the_others() {
    let fs = sandbox();
    fs.fail_writes(r"C:\src\b.txt", FsError::AccessDenied);
    let report = go(
        &fs,
        moving(
            &[r"C:\src\a.txt", r"C:\src\b.txt", r"C:\src\sub"],
            r"C:\dest",
        ),
        None,
    );
    assert_eq!(report.done(), 2);
    assert_eq!(
        report.outcomes[1],
        Outcome::Failed {
            error: FsError::AccessDenied,
            leftover: None
        }
    );
    assert_eq!(
        size(&fs, r"C:\src\b.txt"),
        Some(2),
        "the failed item stays put"
    );
}

/// A writer that makes a clash appear just as it starts (another program saving a file).
struct Sneaky<'a>(&'a FakeFs);

impl Writer for Sneaky<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        for target in actions.iter().filter_map(Action::target) {
            self.0.add_file(target, 77);
        }
        self.0.perform(actions, progress)
    }
}

/// When the writer itself has to pick a free name, the record follows where the item went.
#[test]
fn a_last_moment_clash_keeps_both_and_is_recorded() {
    let fs = sandbox();
    fs.rename_on_collision(true);
    let plan = plan(&copy(&[r"C:\src\a.txt"], r"C:\dest"), &fs).unwrap_or_else(|e| panic!("{e}"));
    let report = run(&plan, &fs, &Sneaky(&fs), &quiet());
    assert_eq!(report.outcomes, [Outcome::Done(p(r"C:\dest\a (2).txt"))]);
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(77));
    assert_eq!(
        report.record.changes,
        [Change::Created(p(r"C:\dest\a (2).txt"))]
    );

    // Without that, the writer refuses: still nothing overwritten.
    let fs2 = sandbox();
    let plan2 = super::plan::plan(&copy(&[r"C:\src\a.txt"], r"C:\dest"), &fs2)
        .unwrap_or_else(|e| panic!("{e}"));
    let report2 = run(&plan2, &fs2, &Sneaky(&fs2), &quiet());
    assert_eq!(
        report2.outcomes,
        [Outcome::Failed {
            error: FsError::AlreadyExists,
            leftover: None
        }]
    );
    assert_eq!(size(&fs2, r"C:\dest\a.txt"), Some(77));
}

/// S1: recycling keeps items in the Bin; only a confirmed permanent delete removes them for good.
#[test]
fn recycle_keeps_and_delete_removes() {
    let fs = sandbox();
    let recycled = go(
        &fs,
        Request::Recycle {
            items: vec![p(r"C:\src\sub")],
        },
        None,
    );
    assert!(recycled.all_done());
    assert!(!fs.exists(r"C:\src\sub"));
    assert_eq!(fs.recycle_bin().len(), 1);
    assert!(recycled.record.can_undo());

    let deleted = go(
        &fs,
        Request::Delete {
            items: vec![p(r"C:\src\a.txt")],
        },
        None,
    );
    assert!(deleted.all_done());
    assert!(!fs.exists(r"C:\src\a.txt"));
    assert_eq!(
        fs.recycle_bin().len(),
        1,
        "a permanent delete skips the Bin"
    );
    assert_eq!(
        deleted.record.changes,
        [Change::Deleted(p(r"C:\src\a.txt"))]
    );
    assert!(!deleted.record.can_undo());
}

/// Where there's no Recycle Bin (a network share), Windows asks and then deletes: recorded as
/// gone for good, so undo doesn't pretend it can bring it back.
#[test]
fn recycling_without_a_bin_is_recorded_as_deleted() {
    let fs = sandbox();
    fs.no_recycle_bin(r"C:\src");
    let report = go(
        &fs,
        Request::Recycle {
            items: vec![p(r"C:\src\a.txt")],
        },
        None,
    );
    assert_eq!(report.record.changes, [Change::Deleted(p(r"C:\src\a.txt"))]);
    assert!(!report.record.can_undo());
}

#[test]
fn new_folder_and_file_are_created_empty() {
    let fs = sandbox();
    let folder = go(
        &fs,
        Request::NewFolder {
            parent: p(r"C:\dest"),
            name: "Photos".to_owned(),
        },
        None,
    );
    let file = go(
        &fs,
        Request::NewFile {
            parent: p(r"C:\dest"),
            name: "notes.txt".to_owned(),
        },
        None,
    );
    assert!(folder.all_done() && file.all_done());
    assert!(
        fs.read_dir(Path::new(r"C:\dest\Photos"))
            .is_ok_and(|v| v.is_empty())
    );
    assert_eq!(size(&fs, r"C:\dest\notes.txt"), Some(0));
}

/// A writer whose renames fail (step 3 of a replacement).
struct NoRenames<'a>(&'a FakeFs);

impl Writer for NoRenames<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        if actions.iter().any(|a| matches!(a, Action::Rename { .. })) {
            return vec![Err(FsError::InUse); actions.len()];
        }
        self.0.perform(actions, progress)
    }
}

/// S4: if the new item can't take the real name, the old one comes back from the Bin and the new
/// one is reported where it waits.
#[test]
fn replace_whose_last_step_fails_puts_the_old_item_back() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 99);
    let mut plan =
        plan(&copy(&[r"C:\src\a.txt"], r"C:\dest"), &fs).unwrap_or_else(|e| panic!("{e}"));
    plan.choose_rest(Choice::Replace);
    let report = run(&plan, &fs, &NoRenames(&fs), &quiet());
    let temp = p(r"C:\dest\~shile-replacing-1.txt");
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::InUse,
            leftover: Some(temp.clone())
        }]
    );
    assert_eq!(
        size(&fs, r"C:\dest\a.txt"),
        Some(99),
        "the old item is back"
    );
    assert_eq!(size(&fs, r"C:\dest\~shile-replacing-1.txt"), Some(1));
    assert!(fs.recycle_bin().is_empty());
    assert_eq!(report.record.changes, [Change::Created(temp)]);
}

/// S4: stopping once the new copy is in, before the old item is touched, reverses the copy.
#[test]
fn stopping_a_replace_part_way_changes_nothing() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 99);
    let before = fs.snapshot();
    let mut plan =
        plan(&copy(&[r"C:\src\a.txt"], r"C:\dest"), &fs).unwrap_or_else(|e| panic!("{e}"));
    plan.choose_rest(Choice::Replace);
    let progress: Arc<dyn Progress> = Arc::new(StopAfter {
        after: 1,
        started: AtomicUsize::new(0),
    });
    let report = run(&plan, &fs, &fs, &progress);
    assert_eq!(report.outcomes, [Outcome::NotStarted]);
    assert_eq!(fs.snapshot(), before);
    assert!(report.record.changes.is_empty());
}

/// Paused, then stopped while paused (the user pressed Cancel on a paused operation).
struct StoppedWhilePaused {
    holds: AtomicUsize,
    stopped: std::sync::atomic::AtomicBool,
}

impl Progress for StoppedWhilePaused {
    fn hold(&self) {
        self.holds.fetch_add(1, Ordering::Relaxed);
        self.stopped.store(true, Ordering::Relaxed);
    }
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

#[test]
fn work_waits_while_paused_and_nothing_starts_if_stopped_meanwhile() {
    let fs = sandbox();
    let plan = plan(&copy(&[r"C:\src\a.txt", r"C:\src\b.txt"], r"C:\dest"), &fs).unwrap();
    let progress = Arc::new(StoppedWhilePaused {
        holds: AtomicUsize::new(0),
        stopped: std::sync::atomic::AtomicBool::new(false),
    });
    let shared: Arc<dyn Progress> = progress.clone();
    let report = run(&plan, &fs, &fs, &shared);
    assert_eq!(progress.holds.load(Ordering::Relaxed), 1);
    assert_eq!(
        report.outcomes,
        vec![Outcome::NotStarted, Outcome::NotStarted]
    );
    assert!(report.record.changes.is_empty());
    assert_eq!(size(&fs, r"C:\dest\a.txt"), None);
}
