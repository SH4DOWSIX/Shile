//! Tests for restoring from the Recycle Bin (Phase 3 task 11b) on the fake file system: items go
//! back where they came from, a taken name is never overwritten (S2), folders gone since are made
//! again, and undo / redo work (S3).

use std::path::{Path, PathBuf};

use super::plan::{Blocked, Choice, Kind, Request, plan};
use super::quiet;
use super::run::{Outcome, Report, Skip, run};
use super::undo::{Change, Record};
use super::{Action, plan::Plan};
use crate::entry::Entry;
use crate::fake::FakeFs;
use crate::fs::Fs;
use crate::recycle_bin::Recycled;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn size(fs: &FakeFs, path: &str) -> Option<u64> {
    fs.metadata(Path::new(path)).ok().map(|e| e.size)
}

/// Sends `paths` to the fake Recycle Bin and gives them as the Bin view lists them.
fn recycle(fs: &FakeFs, paths: &[&str]) -> Vec<Recycled> {
    let entries: Vec<Entry> = paths
        .iter()
        .map(|path| {
            fs.metadata(Path::new(path))
                .unwrap_or_else(|e| panic!("{e}"))
        })
        .collect();
    let request = Request::Recycle {
        items: paths.iter().map(|s| p(s)).collect(),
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
                stored: p(bin_id),
            }
        })
        .collect()
}

fn restore_plan(fs: &FakeFs, items: &[Recycled]) -> Plan {
    plan(
        &Request::Restore {
            items: items.to_vec(),
        },
        fs,
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

fn restore(fs: &FakeFs, items: &[Recycled], choice: Option<Choice>) -> Report {
    let mut plan = restore_plan(fs, items);
    if let Some(choice) = choice {
        plan.choose_rest(choice);
    }
    run(&plan, fs, fs, &quiet())
}

fn undo(fs: &FakeFs, record: &Record) -> Report {
    run(&record.undo_plan(), fs, fs, &quiet())
}

#[test]
fn items_go_back_where_they_came_from() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\sub\b.txt", 2)
        .add_file(r"C:\other\c.txt", 3);
    let items = recycle(&fs, &[r"C:\work\a.txt", r"C:\work\sub", r"C:\other\c.txt"]);
    assert!(!fs.exists(r"C:\work\sub"));
    let report = restore(&fs, &items, None);
    assert!(report.all_done(), "{report:?}");
    assert_eq!(report.record.kind, Kind::Restore);
    assert_eq!(size(&fs, r"C:\work\a.txt"), Some(1));
    assert_eq!(size(&fs, r"C:\work\sub\b.txt"), Some(2));
    assert_eq!(size(&fs, r"C:\other\c.txt"), Some(3));
    assert!(fs.recycle_bin().is_empty(), "nothing left in the Bin");
}

#[test]
fn a_taken_name_is_asked_about_and_never_overwritten() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1);
    let items = recycle(&fs, &[r"C:\work\a.txt"]);
    fs.add_file(r"C:\work\a.txt", 9);
    let plan = restore_plan(&fs, &items);
    assert_eq!(plan.clashes().count(), 1, "the clash is asked about");
    let step = &plan.steps[0];
    assert_eq!(step.incoming.as_ref().map(|e| e.size), Some(1));
    assert_eq!(step.existing.as_ref().map(|e| e.size), Some(9));

    // Unanswered: left alone.
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(report.outcomes, vec![Outcome::Skipped(Skip::NameTaken)]);
    assert_eq!(size(&fs, r"C:\work\a.txt"), Some(9));
    assert_eq!(fs.recycle_bin().len(), 1, "still in the Bin");
}

#[test]
fn keep_both_restores_under_a_free_name() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1);
    let items = recycle(&fs, &[r"C:\work\a.txt"]);
    fs.add_file(r"C:\work\a.txt", 9);
    let report = restore(&fs, &items, Some(Choice::KeepBoth));
    assert_eq!(
        report.outcomes,
        vec![Outcome::Done(p(r"C:\work\a (2).txt"))]
    );
    assert_eq!(size(&fs, r"C:\work\a.txt"), Some(9), "untouched");
    assert_eq!(size(&fs, r"C:\work\a (2).txt"), Some(1));
}

#[test]
fn replace_sends_the_item_there_to_the_bin_and_undo_swaps_them_back() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1);
    let items = recycle(&fs, &[r"C:\work\a.txt"]);
    fs.add_file(r"C:\work\a.txt", 9);
    let report = restore(&fs, &items, Some(Choice::Replace));
    assert!(report.all_done(), "{report:?}");
    assert_eq!(size(&fs, r"C:\work\a.txt"), Some(1));
    let binned: Vec<PathBuf> = fs.recycle_bin().into_iter().map(|(_, from)| from).collect();
    assert_eq!(
        binned,
        vec![p(r"C:\work\a.txt")],
        "the replaced one is in the Bin"
    );

    assert!(undo(&fs, &report.record).all_done());
    assert_eq!(
        size(&fs, r"C:\work\a.txt"),
        Some(9),
        "the one replaced is back"
    );
    assert_eq!(
        fs.recycle_bin().len(),
        1,
        "the restored one went back to the Bin"
    );
}

#[test]
fn skip_leaves_the_item_in_the_bin() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1);
    let items = recycle(&fs, &[r"C:\work\a.txt"]);
    fs.add_file(r"C:\work\a.txt", 9);
    let report = restore(&fs, &items, Some(Choice::Skip));
    assert_eq!(report.outcomes, vec![Outcome::Skipped(Skip::Chosen)]);
    assert_eq!(fs.recycle_bin().len(), 1);
}

#[test]
fn two_items_from_the_same_place_keep_both() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1);
    let first = recycle(&fs, &[r"C:\work\a.txt"]);
    fs.add_file(r"C:\work\a.txt", 2);
    let second = recycle(&fs, &[r"C:\work\a.txt"]);
    let items = [first, second].concat();
    let plan = restore_plan(&fs, &items);
    assert_eq!(plan.clashes().count(), 0, "nothing there to ask about");
    let report = run(&plan, &fs, &fs, &quiet());
    assert!(report.all_done(), "{report:?}");
    assert_eq!(size(&fs, r"C:\work\a.txt"), Some(1));
    assert_eq!(size(&fs, r"C:\work\a (2).txt"), Some(2));
}

#[test]
fn a_folder_gone_since_is_made_again() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\deep\er\a.txt", 1)
        .add_file(r"C:\work\deep\er\b.txt", 2);
    let items = recycle(&fs, &[r"C:\work\deep\er\a.txt", r"C:\work\deep\er\b.txt"]);
    recycle(&fs, &[r"C:\work\deep"]);
    assert!(!fs.exists(r"C:\work\deep"));

    let plan = restore_plan(&fs, &items);
    let made: Vec<&Action> = plan
        .steps
        .iter()
        .filter(|s| !plan.is_item(s))
        .map(|s| &s.action)
        .collect();
    assert_eq!(
        made,
        vec![
            &Action::NewFolder {
                at: p(r"C:\work\deep")
            },
            &Action::NewFolder {
                at: p(r"C:\work\deep\er")
            },
        ],
        "each missing level once, outermost first"
    );
    let report = run(&plan, &fs, &fs, &quiet());
    assert!(report.all_done(), "{report:?}");
    assert_eq!(size(&fs, r"C:\work\deep\er\a.txt"), Some(1));
    assert_eq!(size(&fs, r"C:\work\deep\er\b.txt"), Some(2));
    let holders = report
        .record
        .changes
        .iter()
        .filter(|c| matches!(c, Change::Holder(_)))
        .count();
    assert_eq!(
        holders, 2,
        "both folders are taken away on undo only if empty"
    );

    // Undo: the items back to the Bin, the made folders (empty again) after them.
    assert!(undo(&fs, &report.record).all_done());
    assert!(!fs.exists(r"C:\work\deep"));
    assert!(fs.exists(r"C:\work"));
}

#[test]
fn undo_keeps_a_made_folder_holding_something_new() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\gone\a.txt", 1);
    let items = recycle(&fs, &[r"C:\work\gone\a.txt"]);
    recycle(&fs, &[r"C:\work\gone"]);
    let report = restore(&fs, &items, None);
    assert!(report.all_done(), "{report:?}");
    fs.add_file(r"C:\work\gone\new.txt", 5);
    undo(&fs, &report.record);
    assert!(!fs.exists(r"C:\work\gone\a.txt"), "back in the Bin");
    assert_eq!(
        size(&fs, r"C:\work\gone\new.txt"),
        Some(5),
        "never binned by surprise"
    );
}

#[test]
fn a_folder_that_cant_be_made_keeps_its_items_in_the_bin() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\gone\a.txt", 1);
    let items = recycle(&fs, &[r"C:\work\gone\a.txt"]);
    recycle(&fs, &[r"C:\work\gone"]);
    fs.fail_writes(r"C:\work\gone", crate::fs::FsError::AccessDenied);
    let report = restore(&fs, &items, None);
    assert_eq!(
        report.outcomes[1],
        Outcome::Skipped(Skip::Blocked(Blocked::NoFolder))
    );
    assert!(
        fs.recycle_bin()
            .iter()
            .any(|(_, from)| from == &p(r"C:\work\gone\a.txt"))
    );
}

#[test]
fn undo_then_redo_restores_again() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1);
    let items = recycle(&fs, &[r"C:\work\a.txt"]);
    let first = restore(&fs, &items, None).record;
    let undone = undo(&fs, &first);
    assert!(undone.all_done());
    assert!(!fs.exists(r"C:\work\a.txt"));
    // The item went back to the Bin under a new id: redo must use it.
    let redo = first.after_undo(&undone.record).redo;
    let again = run(&redo, &fs, &fs, &quiet());
    assert!(again.all_done(), "{again:?}");
    assert_eq!(size(&fs, r"C:\work\a.txt"), Some(1));
    assert!(fs.recycle_bin().is_empty());
}

#[test]
fn an_item_gone_from_the_bin_fails_and_nothing_else_changes() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\b.txt", 2);
    let items = recycle(&fs, &[r"C:\work\a.txt", r"C:\work\b.txt"]);
    // Another program restores a.txt and deletes it for good.
    let gone = Recycled {
        stored: p("bin:does-not-exist"),
        ..items[0].clone()
    };
    let report = restore(&fs, &[gone, items[1].clone()], None);
    assert!(matches!(report.outcomes[0], Outcome::Failed { .. }));
    assert_eq!(report.outcomes[1], Outcome::Done(p(r"C:\work\b.txt")));
    assert!(!fs.exists(r"C:\work\a.txt"));
}

/// Cut in the Bin and pasted (or dragged) into another folder (task 11d): restored there under
/// its original name, a taken name asked about, and Ctrl+Z sends it back to the Bin.
#[test]
fn an_item_pasted_elsewhere_is_restored_there_under_its_own_name() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\work\a.txt", 1)
        .add_file(r"C:\work\b.txt", 2)
        .add_dir(r"D:\inbox")
        .add_file(r"D:\inbox\b.txt", 9);
    let items: Vec<Recycled> = recycle(&fs, &[r"C:\work\a.txt", r"C:\work\b.txt"])
        .into_iter()
        .map(|item| item.going_to(Path::new(r"D:\inbox")))
        .collect();
    let plan = restore_plan(&fs, &items);
    assert_eq!(plan.clashes().count(), 1, "b.txt is taken there: asked");
    let report = restore(&fs, &items, Some(Choice::KeepBoth));
    assert!(report.all_done(), "{report:?}");
    assert_eq!(size(&fs, r"D:\inbox\a.txt"), Some(1));
    assert_eq!(size(&fs, r"D:\inbox\b.txt"), Some(9), "never overwritten");
    assert_eq!(size(&fs, r"D:\inbox\b (2).txt"), Some(2));
    assert!(!fs.exists(r"C:\work\a.txt"), "not where it came from");
    assert!(fs.recycle_bin().is_empty());

    let back = undo(&fs, &report.record);
    assert!(back.all_done(), "{back:?}");
    assert!(!fs.exists(r"D:\inbox\a.txt"));
    assert!(!fs.exists(r"D:\inbox\b (2).txt"));
    assert_eq!(size(&fs, r"D:\inbox\b.txt"), Some(9));
    assert_eq!(fs.recycle_bin().len(), 2, "both back in the Bin");
}
