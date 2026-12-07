//! Tests for marks (Read-only, Hidden) and unblocking on the fake file system (rules S2–S4):
//! only the asked-for mark or note changes, nothing else does, and Ctrl+Z puts things back.

use std::path::{Path, PathBuf};

use super::marks::Mark;
use super::plan::{Blocked, Kind, Request, plan};
use super::quiet;
use super::run::{Outcome, Report, Skip, run};
use super::undo::{Change, History};
use crate::entry::Attributes;
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};

const NOTE: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/setup.exe\r\n";

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\dl\setup.exe", 10)
        .add_file(r"C:\dl\notes.txt", 4)
        .add_file(r"C:\dl\sub\inner.txt", 2)
        .add_download_note(r"C:\dl\setup.exe", NOTE);
    fs
}

fn attributes(fs: &FakeFs, path: &str) -> Attributes {
    fs.metadata(Path::new(path))
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .attributes
}

fn note(fs: &FakeFs, path: &str) -> Option<Vec<u8>> {
    fs.download_note(Path::new(path)).unwrap_or_default()
}

fn go(fs: &FakeFs, request: &Request) -> Report {
    let plan = plan(request, fs).unwrap_or_else(|e| panic!("{e}"));
    run(&plan, fs, fs, &quiet())
}

fn set(items: &[&str], mark: Mark, on: bool) -> Request {
    Request::SetMark {
        items: items.iter().map(|i| p(i)).collect(),
        mark,
        on,
    }
}

fn unblock(items: &[&str]) -> Request {
    Request::Unblock {
        items: items.iter().map(|i| p(i)).collect(),
    }
}

#[test]
fn a_mark_turns_on_and_off_leaving_everything_else_alone() {
    let fs = sandbox();
    let before = fs.snapshot();
    let report = go(&fs, &set(&[r"C:\dl\notes.txt"], Mark::ReadOnly, true));
    assert!(report.all_done());
    assert_eq!(report.record.kind, Kind::Mark);
    let now = attributes(&fs, r"C:\dl\notes.txt");
    assert!(now.readonly);
    assert!(!now.hidden, "only the mark asked for");
    assert_eq!(fs.snapshot(), before, "no item added, moved or resized");
    assert_eq!(note(&fs, r"C:\dl\setup.exe"), Some(NOTE.to_vec()));

    let off = go(&fs, &set(&[r"C:\dl\notes.txt"], Mark::ReadOnly, false));
    assert!(off.all_done());
    assert!(!attributes(&fs, r"C:\dl\notes.txt").readonly);
}

#[test]
fn hidden_works_on_folders_too() {
    let fs = sandbox();
    let report = go(&fs, &set(&[r"C:\dl\sub"], Mark::Hidden, true));
    assert!(report.all_done());
    assert!(attributes(&fs, r"C:\dl\sub").hidden);
    assert!(
        !attributes(&fs, r"C:\dl\sub\inner.txt").hidden,
        "not what's inside"
    );
}

#[test]
fn undo_turns_a_mark_back_and_redo_turns_it_on_again() {
    let fs = sandbox();
    let record = go(&fs, &set(&[r"C:\dl\notes.txt"], Mark::Hidden, true)).record;
    assert_eq!(
        record.changes,
        [Change::Marked {
            item: p(r"C:\dl\notes.txt"),
            mark: Mark::Hidden,
            on: true
        }]
    );
    let undone = run(&record.undo_plan(), &fs, &fs, &quiet());
    assert!(undone.all_done());
    assert!(!attributes(&fs, r"C:\dl\notes.txt").hidden);
    let redone = run(&record.redo, &fs, &fs, &quiet());
    assert!(redone.all_done());
    assert!(attributes(&fs, r"C:\dl\notes.txt").hidden);
}

#[test]
fn a_mark_already_that_way_changes_nothing_and_isnt_recorded() {
    let fs = sandbox();
    let planned = plan(&set(&[r"C:\dl\notes.txt"], Mark::ReadOnly, false), &fs)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(planned.steps[0].blocked, Some(Blocked::AlreadySo));
    assert!(!planned.has_work());
    let report = run(&planned, &fs, &fs, &quiet());
    assert!(report.record.changes.is_empty());
    let mut history = History::default();
    history.record(report.record);
    assert!(history.next_undo().is_none(), "nothing to undo");
}

#[test]
fn a_mark_turned_by_someone_else_before_the_undo_is_left_as_it_is() {
    let fs = sandbox();
    let record = go(&fs, &set(&[r"C:\dl\notes.txt"], Mark::ReadOnly, true)).record;
    // Another program takes it off again.
    go(&fs, &set(&[r"C:\dl\notes.txt"], Mark::ReadOnly, false));
    let undone = run(&record.undo_plan(), &fs, &fs, &quiet());
    assert_eq!(
        undone.outcomes,
        [Outcome::Skipped(Skip::Blocked(Blocked::AlreadySo))]
    );
    assert!(!attributes(&fs, r"C:\dl\notes.txt").readonly);
}

#[test]
fn marks_on_missing_items_are_skipped() {
    let fs = sandbox();
    let planned =
        plan(&set(&[r"C:\dl\gone.txt"], Mark::Hidden, true), &fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(planned.steps[0].blocked, Some(Blocked::Missing));
}

#[test]
fn a_failed_mark_reports_the_error_and_records_nothing() {
    let fs = sandbox();
    fs.fail_writes(r"C:\dl\notes.txt", FsError::AccessDenied);
    let report = go(&fs, &set(&[r"C:\dl\notes.txt"], Mark::ReadOnly, true));
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::AccessDenied,
            leftover: None
        }]
    );
    assert!(report.record.changes.is_empty());
    assert!(!attributes(&fs, r"C:\dl\notes.txt").readonly);
}

#[test]
fn unblocking_takes_only_the_note_away_and_keeps_it_for_undo() {
    let fs = sandbox();
    let before = fs.snapshot();
    let report = go(&fs, &unblock(&[r"C:\dl\setup.exe"]));
    assert!(report.all_done());
    assert_eq!(report.record.kind, Kind::Unblock);
    assert_eq!(note(&fs, r"C:\dl\setup.exe"), None);
    assert_eq!(fs.snapshot(), before, "the file itself is untouched");
    assert_eq!(
        report.record.changes,
        [Change::Unblocked {
            item: p(r"C:\dl\setup.exe"),
            note: NOTE.to_vec()
        }]
    );
}

#[test]
fn undoing_an_unblock_puts_back_the_very_same_note() {
    let fs = sandbox();
    let record = go(&fs, &unblock(&[r"C:\dl\setup.exe"])).record;
    let undone = run(&record.undo_plan(), &fs, &fs, &quiet());
    assert!(undone.all_done());
    assert_eq!(note(&fs, r"C:\dl\setup.exe"), Some(NOTE.to_vec()));
    // Redo takes it away again, and undoing the redo puts it back again.
    let redone = run(&record.redo, &fs, &fs, &quiet());
    assert!(redone.all_done());
    assert_eq!(note(&fs, r"C:\dl\setup.exe"), None);
    let undone_again = run(&redone.record.undo_plan(), &fs, &fs, &quiet());
    assert!(undone_again.all_done());
    assert_eq!(note(&fs, r"C:\dl\setup.exe"), Some(NOTE.to_vec()));
}

#[test]
fn undo_never_replaces_a_note_given_since() {
    let fs = sandbox();
    let record = go(&fs, &unblock(&[r"C:\dl\setup.exe"])).record;
    // Downloaded again meanwhile: a new note.
    let newer = b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/v2\r\n";
    fs.add_download_note(r"C:\dl\setup.exe", newer);
    let undone = run(&record.undo_plan(), &fs, &fs, &quiet());
    assert_eq!(
        undone.outcomes,
        [Outcome::Skipped(Skip::Blocked(Blocked::AlreadySo))]
    );
    assert_eq!(note(&fs, r"C:\dl\setup.exe"), Some(newer.to_vec()));
}

#[test]
fn files_that_arent_blocked_need_no_unblocking() {
    let fs = sandbox();
    // No note at all, and a note from a trusted place (zone 2), which Windows doesn't warn about.
    fs.add_download_note(r"C:\dl\notes.txt", b"[ZoneTransfer]\r\nZoneId=2\r\n");
    let planned = plan(&unblock(&[r"C:\dl\sub\inner.txt", r"C:\dl\notes.txt"]), &fs)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        planned
            .steps
            .iter()
            .all(|s| s.blocked == Some(Blocked::AlreadySo))
    );
    assert!(!planned.has_work());
    assert!(note(&fs, r"C:\dl\notes.txt").is_some(), "left alone");
}

#[test]
fn a_note_changed_after_planning_isnt_taken_away() {
    let fs = sandbox();
    let planned = plan(&unblock(&[r"C:\dl\setup.exe"]), &fs).unwrap_or_else(|e| panic!("{e}"));
    let other = b"[ZoneTransfer]\r\nZoneId=4\r\n";
    fs.add_download_note(r"C:\dl\setup.exe", other);
    let report = run(&planned, &fs, &fs, &quiet());
    assert!(matches!(
        report.outcomes[..],
        [Outcome::Skipped(Skip::Blocked(Blocked::Unreadable(_)))]
    ));
    assert_eq!(note(&fs, r"C:\dl\setup.exe"), Some(other.to_vec()));
    assert!(report.record.changes.is_empty());
}

#[test]
fn a_note_already_gone_before_running_is_skipped() {
    let fs = sandbox();
    let planned = plan(&unblock(&[r"C:\dl\setup.exe"]), &fs).unwrap_or_else(|e| panic!("{e}"));
    go(&fs, &unblock(&[r"C:\dl\setup.exe"]));
    let report = run(&planned, &fs, &fs, &quiet());
    assert_eq!(
        report.outcomes,
        [Outcome::Skipped(Skip::Blocked(Blocked::AlreadySo))]
    );
}

#[test]
fn a_failed_unblock_keeps_the_note_and_records_nothing() {
    let fs = sandbox();
    fs.fail_writes(r"C:\dl\setup.exe", FsError::InUse);
    let report = go(&fs, &unblock(&[r"C:\dl\setup.exe"]));
    assert!(matches!(
        report.outcomes[..],
        [Outcome::Failed {
            error: FsError::InUse,
            leftover: None
        }]
    ));
    assert_eq!(note(&fs, r"C:\dl\setup.exe"), Some(NOTE.to_vec()));
    assert!(report.record.changes.is_empty());
}

#[test]
fn undoing_a_mark_on_an_item_renamed_since_skips_it() {
    let fs = sandbox();
    let record = go(&fs, &set(&[r"C:\dl\notes.txt"], Mark::Hidden, true)).record;
    go(
        &fs,
        &Request::Rename {
            item: p(r"C:\dl\notes.txt"),
            name: "renamed.txt".to_owned(),
        },
    );
    let undone = run(&record.undo_plan(), &fs, &fs, &quiet());
    assert_eq!(
        undone.outcomes,
        [Outcome::Skipped(Skip::Blocked(Blocked::Missing))]
    );
    assert!(attributes(&fs, r"C:\dl\renamed.txt").hidden, "left alone");
}
