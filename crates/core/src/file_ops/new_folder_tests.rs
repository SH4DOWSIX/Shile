//! Tests for "Move to new folder" (Phase 3 task 10d) on the fake file system: the folder and the
//! moves as one operation, nothing moved unless the folder was really made (S4), never
//! replacing anything (S2), and undo putting everything back and taking the folder away only
//! once it's empty (S3).

use std::path::PathBuf;

use super::plan::{Blocked, Kind, Request, plan};
use super::quiet;
use super::run::{Outcome, Report, Skip, run};
use super::undo::{Change, Record};
use crate::fake::FakeFs;
use crate::fs::FsError;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\b.txt", 2)
        .add_file(r"C:\work\sub\c.txt", 3)
        .add_file(r"C:\other\a.txt", 4);
    fs
}

fn into_new(sources: &[&str], name: &str) -> Request {
    Request::MoveToNewFolder {
        sources: sources.iter().map(|s| p(s)).collect(),
        parent: p(r"C:\work"),
        name: name.to_owned(),
    }
}

fn go(fs: &FakeFs, request: &Request) -> Report {
    let plan = plan(request, fs).unwrap_or_else(|e| panic!("{e}"));
    run(&plan, fs, fs, &quiet())
}

fn undo(fs: &FakeFs, record: &Record) -> Report {
    run(&record.undo_plan(), fs, fs, &quiet())
}

#[test]
fn the_items_move_into_the_new_folder_as_one_move() {
    let fs = sandbox();
    let report = go(
        &fs,
        &into_new(&[r"C:\work\a.txt", r"C:\work\sub"], "Bundle"),
    );
    assert!(report.all_done(), "{report:?}");
    assert_eq!(report.record.kind, Kind::Move);
    assert_eq!(
        report.outcomes,
        vec![
            Outcome::Done(p(r"C:\work\Bundle")),
            Outcome::Done(p(r"C:\work\Bundle\a.txt")),
            Outcome::Done(p(r"C:\work\Bundle\sub")),
        ]
    );
    assert!(fs.exists(r"C:\work\Bundle\sub\c.txt"));
    assert!(!fs.exists(r"C:\work\a.txt"));
    assert!(fs.exists(r"C:\work\b.txt"), "not chosen, left alone");
    // The folder is a holder: undo empties it before taking it away.
    assert_eq!(
        report.record.changes[0],
        Change::Holder(p(r"C:\work\Bundle"))
    );
}

#[test]
fn a_taken_name_moves_nothing_and_replaces_nothing() {
    let fs = sandbox();
    fs.add_file(r"C:\work\Bundle", 9);
    let before = fs.snapshot();
    let plan = plan(&into_new(&[r"C:\work\a.txt"], "Bundle"), &fs).unwrap();
    assert_eq!(plan.steps[0].blocked, Some(Blocked::NameTaken));
    assert_eq!(plan.steps[1].blocked, Some(Blocked::NoFolder));
    assert!(!plan.steps.iter().any(super::plan::Step::will_run));
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(report.done(), 0);
    assert_eq!(fs.snapshot(), before);
    // A name Windows won't take is the same.
    let bad = plan_of(&fs, &into_new(&[r"C:\work\a.txt"], "a?b"));
    assert!(matches!(bad.steps[0].blocked, Some(Blocked::BadName(_))));
    assert_eq!(bad.steps[1].blocked, Some(Blocked::NoFolder));
}

fn plan_of(fs: &FakeFs, request: &Request) -> super::plan::Plan {
    plan(request, fs).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_folder_made_by_someone_else_meanwhile_gets_nothing() {
    let fs = sandbox();
    let plan = plan_of(&fs, &into_new(&[r"C:\work\a.txt"], "Bundle"));
    // Another program makes a "Bundle" folder after planning, before running.
    fs.add_file(r"C:\work\Bundle\theirs.txt", 5);
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(report.done(), 0, "{report:?}");
    assert_eq!(
        report.outcomes[1],
        Outcome::Skipped(Skip::Blocked(Blocked::NoFolder))
    );
    assert!(fs.exists(r"C:\work\a.txt"), "stayed where it was");
    assert!(!fs.exists(r"C:\work\Bundle\a.txt"));
}

#[test]
fn a_folder_that_fails_to_be_made_moves_nothing() {
    let fs = sandbox();
    fs.fail_writes(r"C:\work\Bundle", FsError::AccessDenied);
    let report = go(
        &fs,
        &into_new(&[r"C:\work\a.txt", r"C:\work\b.txt"], "Bundle"),
    );
    assert!(
        matches!(report.outcomes[0], Outcome::Failed { .. }),
        "{report:?}"
    );
    for outcome in &report.outcomes[1..] {
        assert_eq!(*outcome, Outcome::Skipped(Skip::Blocked(Blocked::NoFolder)));
    }
    assert!(fs.exists(r"C:\work\a.txt") && fs.exists(r"C:\work\b.txt"));
}

#[test]
fn items_of_the_same_name_from_two_folders_keep_both() {
    let fs = sandbox();
    let report = go(
        &fs,
        &into_new(&[r"C:\work\a.txt", r"C:\other\a.txt"], "Bundle"),
    );
    assert!(report.all_done(), "{report:?}");
    assert!(fs.exists(r"C:\work\Bundle\a.txt"));
    assert!(fs.exists(r"C:\work\Bundle\a (2).txt"));
}

#[test]
fn a_gone_item_is_skipped_and_the_rest_still_move() {
    let fs = sandbox();
    let report = go(
        &fs,
        &into_new(&[r"C:\work\gone.txt", r"C:\work\b.txt"], "Bundle"),
    );
    assert_eq!(
        report.outcomes[1],
        Outcome::Skipped(Skip::Blocked(Blocked::Missing))
    );
    assert_eq!(
        report.outcomes[2],
        Outcome::Done(p(r"C:\work\Bundle\b.txt"))
    );
}

#[test]
fn undo_puts_everything_back_and_takes_the_folder_away_and_redo_does_it_again() {
    let fs = sandbox();
    let before = fs.snapshot();
    let report = go(
        &fs,
        &into_new(&[r"C:\work\a.txt", r"C:\work\sub"], "Bundle"),
    );
    let undone = undo(&fs, &report.record);
    assert!(undone.all_done(), "{undone:?}");
    assert!(!fs.exists(r"C:\work\Bundle"));
    assert_eq!(fs.snapshot(), before);
    assert_eq!(
        fs.recycle_bin().len(),
        1,
        "the empty folder went to the Bin"
    );
    let redone = run(&report.record.redo, &fs, &fs, &quiet());
    assert!(redone.all_done(), "{redone:?}");
    assert!(fs.exists(r"C:\work\Bundle\a.txt") && fs.exists(r"C:\work\Bundle\sub\c.txt"));
    assert_eq!(
        redone.record.changes[0],
        Change::Holder(p(r"C:\work\Bundle"))
    );
}

#[test]
fn undo_leaves_the_folder_with_whatever_couldnt_go_back() {
    let fs = sandbox();
    let report = go(
        &fs,
        &into_new(&[r"C:\work\a.txt", r"C:\work\b.txt"], "Bundle"),
    );
    // Since then: a new "a.txt" took the old place, and something new was put in the folder.
    fs.add_file(r"C:\work\a.txt", 8);
    fs.add_file(r"C:\work\Bundle\new.txt", 6);
    let undone = undo(&fs, &report.record);
    assert!(fs.exists(r"C:\work\b.txt"), "b went back");
    assert!(
        fs.exists(r"C:\work\Bundle\a.txt"),
        "a's old name was taken: it stays"
    );
    assert!(
        fs.exists(r"C:\work\Bundle\new.txt"),
        "never sent to the Bin with the folder"
    );
    assert!(fs.recycle_bin().is_empty());
    // What wasn't undone stays to undo, the folder with it.
    let left = report
        .record
        .not_undone(&undone.outcomes)
        .expect("a is left");
    assert_eq!(left.changes[0], Change::Holder(p(r"C:\work\Bundle")));
    assert!(left.undo_plan().tidy.contains(&p(r"C:\work\Bundle")));
}

#[test]
fn an_undo_making_a_folder_again_still_moves_items_back_into_one_found_there() {
    use super::Action;
    use super::plan::{Plan, Step};
    let fs = sandbox();
    // Undoing a merge whose emptied folder was made again since: the items go home into it.
    fs.add_dir(r"C:\home");
    let undo = Plan::new(
        Kind::Undo,
        vec![
            Step::ready(Action::NewFolder { at: p(r"C:\home") }, None),
            Step::ready(
                Action::Move {
                    from: p(r"C:\work\a.txt"),
                    to: p(r"C:\home\a.txt"),
                },
                None,
            ),
        ],
    );
    let report = run(&undo, &fs, &fs, &quiet());
    assert_eq!(report.outcomes[1], Outcome::Done(p(r"C:\home\a.txt")));
    assert!(
        !report
            .record
            .changes
            .iter()
            .any(|c| matches!(c, Change::Holder(_)))
    );
}

#[test]
fn the_new_folder_is_not_counted_as_an_item() {
    let fs = sandbox();
    let plan = plan_of(
        &fs,
        &into_new(&[r"C:\work\a.txt", r"C:\work\b.txt"], "Bundle"),
    );
    assert!(!plan.is_item(&plan.steps[0]));
    assert_eq!(plan.items_with(&plan.steps).count(), 2);
    // A plain new folder is its own item.
    let alone = plan_of(
        &fs,
        &Request::NewFolder {
            parent: p(r"C:\work"),
            name: "Bundle".to_owned(),
        },
    );
    assert!(alone.is_item(&alone.steps[0]));
}
