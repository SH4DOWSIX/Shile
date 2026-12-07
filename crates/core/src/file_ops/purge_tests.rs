//! Tests for deleting items in the Recycle Bin for good (Phase 3 task 11c) on the fake file
//! system: only the items asked about go, nothing outside the Bin is touched, and there's no undo.

use std::path::{Path, PathBuf};

use super::plan::{Kind, Request, plan};
use super::quiet;
use super::run::{Outcome, run};
use super::undo::Change;
use crate::entry::Entry;
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};
use crate::recycle_bin::Recycled;

/// Sends `paths` to the fake Recycle Bin and gives them as the Bin view lists them.
fn recycle(fs: &FakeFs, paths: &[&str]) -> Vec<Recycled> {
    let entries: Vec<Entry> = paths
        .iter()
        .map(|path| fs.metadata(Path::new(path)).unwrap())
        .collect();
    let request = Request::Recycle {
        items: paths.iter().map(PathBuf::from).collect(),
    };
    let report = run(&plan(&request, fs).unwrap(), fs, fs, &quiet());
    assert!(report.all_done(), "{report:?}");
    report
        .record
        .changes
        .iter()
        .zip(entries)
        .map(|(change, entry)| {
            let Change::Recycled { from, bin_id } = change else {
                panic!("not recycled: {change:?}");
            };
            Recycled {
                entry,
                original_folder: from.parent().unwrap().to_path_buf(),
                deleted: None,
                stored: PathBuf::from(bin_id),
            }
        })
        .collect()
}

fn purge(fs: &FakeFs, items: &[Recycled]) -> super::Report {
    let request = Request::Purge {
        items: items.to_vec(),
    };
    run(&plan(&request, fs).unwrap(), fs, fs, &quiet())
}

/// What's left in the fake Bin, by where each item came from.
fn in_bin(fs: &FakeFs) -> Vec<PathBuf> {
    fs.recycle_bin().into_iter().map(|(_, from)| from).collect()
}

#[test]
fn only_the_items_asked_about_go() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\b.txt", 2)
        .add_file(r"C:\work\sub\c.txt", 3);
    let items = recycle(&fs, &[r"C:\work\a.txt", r"C:\work\b.txt", r"C:\work\sub"]);
    let report = purge(&fs, &items[..2]);
    assert!(report.all_done(), "{report:?}");
    assert_eq!(report.record.kind, Kind::Delete);
    assert_eq!(in_bin(&fs), vec![PathBuf::from(r"C:\work\sub")]);
}

#[test]
fn emptying_removes_every_item_listed_and_touches_nothing_else() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\sub\c.txt", 3)
        .add_file(r"C:\work\keep.txt", 4);
    let items = recycle(&fs, &[r"C:\work\a.txt", r"C:\work\sub"]);
    let before = fs.snapshot();
    let report = purge(&fs, &items);
    assert!(report.all_done(), "{report:?}");
    assert!(in_bin(&fs).is_empty());
    // Nothing outside the Bin changed.
    assert_eq!(fs.snapshot(), before);
    assert!(fs.exists(r"C:\work\keep.txt"));
}

#[test]
fn something_binned_after_the_question_is_never_deleted_unseen() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\later.txt", 2);
    // The user is asked about what the Bin held then...
    let listed = recycle(&fs, &[r"C:\work\a.txt"]);
    // ...and meanwhile another item goes to the Bin.
    recycle(&fs, &[r"C:\work\later.txt"]);
    let report = purge(&fs, &listed);
    assert!(report.all_done(), "{report:?}");
    assert_eq!(in_bin(&fs), vec![PathBuf::from(r"C:\work\later.txt")]);
}

#[test]
fn an_item_gone_from_the_bin_meanwhile_fails_and_the_rest_go_ahead() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\b.txt", 2);
    let items = recycle(&fs, &[r"C:\work\a.txt", r"C:\work\b.txt"]);
    // Restored by another program meanwhile.
    purge(&fs, &items[..1]);
    let report = purge(&fs, &items);
    assert!(matches!(
        report.outcomes[0],
        Outcome::Failed {
            error: FsError::NotFound,
            ..
        }
    ));
    assert!(matches!(report.outcomes[1], Outcome::Done(_)));
    assert!(in_bin(&fs).is_empty());
}

#[test]
fn a_failure_leaves_that_item_in_the_bin() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\b.txt", 2);
    let items = recycle(&fs, &[r"C:\work\a.txt", r"C:\work\b.txt"]);
    fs.fail_writes(&items[0].stored, FsError::AccessDenied);
    let report = purge(&fs, &items);
    assert!(!report.all_done());
    assert!(matches!(report.outcomes[1], Outcome::Done(_)));
    assert_eq!(in_bin(&fs), vec![PathBuf::from(r"C:\work\a.txt")]);
}

#[test]
fn there_is_no_undo() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1);
    let items = recycle(&fs, &[r"C:\work\a.txt"]);
    let report = purge(&fs, &items);
    assert!(report.all_done(), "{report:?}");
    assert!(!report.record.can_undo());
}
