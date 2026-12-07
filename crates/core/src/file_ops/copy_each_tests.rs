//! Tests for copying each item into its own folder, on the fake file system.

use std::path::{Path, PathBuf};

use super::plan::{Blocked, Choice, Kind, Plan, Request, plan};
use super::quiet;
use super::run::{Outcome, Skip, run};
use crate::fake::FakeFs;
use crate::fs::Fs;

fn across(items: &[(&str, &str)]) -> Request {
    Request::CopyEach {
        items: items
            .iter()
            .map(|(item, into)| (PathBuf::from(item), PathBuf::from(into)))
            .collect(),
    }
}

/// Two folders with differences right in them and deeper.
fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\left\new.txt", 1)
        .add_file(r"C:\left\sub\deep\note.txt", 2)
        .add_file(r"C:\left\sub\same name.txt", 3)
        .add_file(r"C:\left\same name.txt", 4)
        .add_file(r"E:\right\sub\deep\note.txt", 20)
        .add_dir(r"E:\right\sub");
    fs
}

fn everything() -> Request {
    across(&[
        (r"C:\left\new.txt", r"E:\right"),
        (r"C:\left\sub\deep\note.txt", r"E:\right\sub\deep"),
        (r"C:\left\sub\same name.txt", r"E:\right\sub"),
        (r"C:\left\same name.txt", r"E:\RIGHT"),
    ])
}

fn planned(fs: &FakeFs, request: &Request) -> Plan {
    plan(request, fs).unwrap_or_else(|e| panic!("{e}"))
}

fn size(fs: &FakeFs, path: &str) -> Option<u64> {
    fs.metadata(Path::new(path)).ok().map(|e| e.size)
}

#[test]
fn each_goes_into_its_own_folder_and_one_undo_takes_all_back() {
    let fs = sandbox();
    let mut plan = planned(&fs, &everything());
    assert_eq!(plan.kind, Kind::Copy);
    // Only the name really taken is asked about: the same name in two folders is no clash.
    let clashes: Vec<usize> = plan.clashes().map(|(i, _)| i).collect();
    assert_eq!(clashes.len(), 1);
    plan.choose(clashes[0], Choice::Replace);
    let report = run(&plan, &fs, &fs, &quiet());
    assert!(report.all_done());
    assert_eq!(size(&fs, r"E:\right\new.txt"), Some(1));
    assert_eq!(size(&fs, r"E:\right\sub\deep\note.txt"), Some(2));
    assert_eq!(size(&fs, r"E:\right\sub\same name.txt"), Some(3));
    assert_eq!(size(&fs, r"E:\right\same name.txt"), Some(4));
    assert_eq!(size(&fs, r"C:\left\new.txt"), Some(1), "only copied");

    let undone = run(&report.record.undo_plan(), &fs, &fs, &quiet());
    assert!(undone.all_done());
    assert_eq!(size(&fs, r"E:\right\sub\deep\note.txt"), Some(20));
    for gone in [r"new.txt", r"same name.txt", r"sub\same name.txt"] {
        assert!(!fs.exists(Path::new(r"E:\right").join(gone)));
    }
    assert_eq!(size(&fs, r"C:\left\sub\deep\note.txt"), Some(2));
}

#[test]
fn a_taken_name_nobody_answered_is_left_alone() {
    let fs = sandbox();
    let report = run(&planned(&fs, &everything()), &fs, &fs, &quiet());
    assert_eq!(report.done(), 3);
    assert!(report.outcomes.contains(&Outcome::Skipped(Skip::NameTaken)));
    assert_eq!(size(&fs, r"E:\right\sub\deep\note.txt"), Some(20));
}

#[test]
fn a_folder_gone_since_holds_up_only_its_own_items_and_is_not_made() {
    let fs = sandbox();
    let plan = planned(
        &fs,
        &across(&[
            (r"C:\left\sub\same name.txt", r"E:\right\gone"),
            (r"C:\left\missing.txt", r"E:\right"),
            (r"C:\left\new.txt", r"E:\right"),
        ]),
    );
    assert!(matches!(plan.steps[0].blocked, Some(Blocked::NoPlace(_))));
    assert_eq!(plan.steps[1].blocked, Some(Blocked::Missing));
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(report.done(), 1);
    assert!(!fs.exists(r"E:\right\gone"));
    assert_eq!(size(&fs, r"E:\right\new.txt"), Some(1));
}
