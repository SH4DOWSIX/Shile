//! Tests for making shortcuts (Phase 3 task 9c) on the fake file system: Explorer's names, never
//! replacing anything (S2), the items themselves left alone, undo to the Recycle Bin (S3) and
//! redo.

use std::path::{Path, PathBuf};

use super::plan::{Blocked, Kind, Request, plan};
use super::quiet;
use super::run::{Outcome, Report, Skip, run};
use super::undo::Change;
use crate::fake::{FakeFs, SHORTCUT_SIZE};
use crate::fs::{Fs, FsError};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\src\a.txt", 1)
        .add_file(r"C:\src\sub\c.txt", 3)
        .add_dir(r"C:\dest")
        .add_dir(r"D:\");
    fs
}

fn shortcuts(items: &[&str], dest: &str) -> Request {
    Request::Shortcuts {
        items: items.iter().map(|s| p(s)).collect(),
        dest: p(dest),
    }
}

fn go(fs: &FakeFs, request: &Request) -> Report {
    let plan = plan(request, fs).unwrap_or_else(|e| panic!("{e}"));
    run(&plan, fs, fs, &quiet())
}

fn size(fs: &FakeFs, path: &str) -> Option<u64> {
    fs.metadata(Path::new(path)).ok().map(|e| e.size)
}

#[test]
fn shortcuts_get_explorers_names_and_leave_the_items_alone() {
    let fs = sandbox();
    let before: Vec<String> = fs.snapshot();
    let report = go(
        &fs,
        &shortcuts(&[r"C:\src\a.txt", r"C:\src\sub", r"D:\"], r"C:\dest"),
    );
    assert!(report.all_done(), "{report:?}");
    assert_eq!(report.record.kind, Kind::Shortcut);
    for name in [
        r"C:\dest\a.txt - Shortcut.lnk",
        r"C:\dest\sub - Shortcut.lnk",
        r"C:\dest\Drive (D) - Shortcut.lnk",
    ] {
        assert_eq!(size(&fs, name), Some(SHORTCUT_SIZE), "{name}");
    }
    // Everything that was there still is, exactly as it was.
    let after = fs.snapshot();
    assert!(before.iter().all(|item| after.contains(item)));
    assert_eq!(after.len(), before.len() + 3);
}

#[test]
fn a_taken_name_is_never_replaced_the_next_free_one_is_used() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt - Shortcut.lnk", 7);
    let report = go(&fs, &shortcuts(&[r"C:\src\a.txt"], r"C:\dest"));
    assert_eq!(
        report.outcomes,
        vec![Outcome::Done(p(r"C:\dest\a.txt - Shortcut (2).lnk"))]
    );
    assert_eq!(
        size(&fs, r"C:\dest\a.txt - Shortcut.lnk"),
        Some(7),
        "untouched"
    );
    // Two shortcuts to the same item in one go get two names.
    let twice = go(
        &fs,
        &shortcuts(&[r"C:\src\a.txt", r"C:\src\a.txt"], r"C:\dest"),
    );
    assert!(twice.all_done());
    assert!(fs.exists(r"C:\dest\a.txt - Shortcut (3).lnk"));
    assert!(fs.exists(r"C:\dest\a.txt - Shortcut (4).lnk"));
}

#[test]
fn a_name_taken_after_planning_keeps_both_rather_than_replacing() {
    let fs = sandbox();
    let plan = plan(&shortcuts(&[r"C:\src\a.txt"], r"C:\dest"), &fs).expect("plan");
    // Something else takes the name before it's made.
    fs.add_file(r"C:\dest\a.txt - Shortcut.lnk", 7);
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(
        report.outcomes,
        vec![Outcome::Done(p(r"C:\dest\a.txt - Shortcut (2).lnk"))]
    );
    assert_eq!(size(&fs, r"C:\dest\a.txt - Shortcut.lnk"), Some(7));
}

#[test]
fn a_missing_item_gets_no_shortcut() {
    let fs = sandbox();
    let request = shortcuts(&[r"C:\src\gone.txt", r"C:\src\a.txt"], r"C:\dest");
    let planned = plan(&request, &fs).expect("plan");
    assert_eq!(planned.steps[0].blocked, Some(Blocked::Missing));
    // One that goes after planning is skipped when its turn comes.
    let plan = plan(&shortcuts(&[r"C:\src\a.txt"], r"C:\dest"), &fs).expect("plan");
    fs.add_dir(r"C:\elsewhere");
    let moved = go(
        &fs,
        &Request::Move {
            sources: vec![p(r"C:\src\a.txt")],
            dest: p(r"C:\elsewhere"),
        },
    );
    assert!(moved.all_done());
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(
        report.outcomes,
        vec![Outcome::Skipped(Skip::Blocked(Blocked::Missing))]
    );
    assert!(!fs.exists(r"C:\dest\a.txt - Shortcut.lnk"));
}

#[test]
fn a_name_windows_would_refuse_is_blocked_not_cut_short() {
    let fs = sandbox();
    let long = format!(r"C:\src\{}.txt", "x".repeat(240));
    fs.add_file(&long, 1);
    let planned = plan(&shortcuts(&[&long], r"C:\dest"), &fs).expect("plan");
    assert!(matches!(
        planned.steps[0].blocked,
        Some(Blocked::BadName(_))
    ));
}

#[test]
fn undo_sends_the_shortcuts_to_the_recycle_bin_and_redo_makes_them_again() {
    let fs = sandbox();
    let report = go(
        &fs,
        &shortcuts(&[r"C:\src\a.txt", r"C:\src\sub"], r"C:\dest"),
    );
    let record = report.record;
    assert!(
        record
            .changes
            .iter()
            .all(|c| matches!(c, Change::Created(_)))
    );
    let undone = run(&record.undo_plan(), &fs, &fs, &quiet());
    assert!(undone.all_done());
    assert!(!fs.exists(r"C:\dest\a.txt - Shortcut.lnk"));
    assert_eq!(fs.recycle_bin().len(), 2, "undo recycles, never deletes");
    assert!(fs.exists(r"C:\src\a.txt") && fs.exists(r"C:\src\sub\c.txt"));
    let redone = run(&record.redo, &fs, &fs, &quiet());
    assert!(redone.all_done());
    assert!(fs.exists(r"C:\dest\a.txt - Shortcut.lnk"));
    assert!(fs.exists(r"C:\dest\sub - Shortcut.lnk"));
}

#[test]
fn a_failed_shortcut_leaves_nothing_behind() {
    let fs = sandbox();
    fs.fail_writes(r"C:\dest", FsError::AccessDenied);
    let report = go(&fs, &shortcuts(&[r"C:\src\a.txt"], r"C:\dest"));
    assert!(matches!(
        report.outcomes[0],
        Outcome::Failed { leftover: None, .. }
    ));
    assert!(report.record.changes.is_empty());
    assert!(fs.read_dir(Path::new(r"C:\dest")).expect("dest").is_empty());
    // Nothing to plan into a folder that can't be read.
    let missing = plan(&shortcuts(&[r"C:\src\a.txt"], r"C:\nowhere"), &fs);
    assert!(missing.is_err());
}
