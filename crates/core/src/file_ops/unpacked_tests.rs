//! Tests for bringing in what was unpacked from an archive, on the fake file system (rules S2, S3,
//! S4).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::plan::{Choice, Plan, Request, plan};
use super::run::{Outcome, Report, Skip, run};
use super::undo::{Change, Record};
use super::{CancelToken, Progress, merge, queue, quiet};
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};

const STAGED: &str = r"C:\dest\tmp";

/// `a.txt` and `photos` (b, c) unpacked; `C:\dest` already has its own `a.txt`.
fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\dest\a.txt", 100)
        .add_file(r"C:\dest\pack.zip", 7)
        .add_file(r"C:\dest\tmp\a.txt", 1)
        .add_file(r"C:\dest\tmp\photos\b.jpg", 2)
        .add_file(r"C:\dest\tmp\photos\c.jpg", 3);
    fs
}

fn request(names: &[&str], new_folder: bool) -> Request {
    Request::Extract {
        archive: PathBuf::from(r"C:\dest\pack.zip"),
        staged: PathBuf::from(STAGED),
        names: names.iter().map(OsString::from).collect(),
        dest: PathBuf::from(r"C:\dest"),
        new_folder,
    }
}

fn planned(fs: &FakeFs, names: &[&str], new_folder: bool) -> Plan {
    plan(&request(names, new_folder), fs).unwrap_or_else(|e| panic!("{e}"))
}

fn go(fs: &FakeFs, plan: &Plan) -> Report {
    run(plan, fs, fs, &quiet())
}

fn size(fs: &FakeFs, path: &str) -> Option<u64> {
    fs.metadata(Path::new(path)).ok().map(|e| e.size)
}

/// Undoes `record`; gives it as redo would find it.
fn undo(fs: &FakeFs, record: &Record) -> Record {
    let undone = go(fs, &record.undo_plan());
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    record.after_undo(&undone.record)
}

#[test]
fn a_taken_name_is_asked_about_and_left_alone_without_an_answer() {
    let fs = sandbox();
    let plan = planned(&fs, &["a.txt", "photos"], false);
    assert_eq!(plan.clashes().count(), 1);
    let report = go(&fs, &plan);
    assert_eq!(report.outcomes[0], Outcome::Skipped(Skip::NameTaken));
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(100));
    assert_eq!(size(&fs, r"C:\dest\photos\b.jpg"), Some(2));
}

#[test]
fn undo_sends_extracted_items_to_the_bin_and_redo_brings_them_back() {
    let fs = sandbox();
    let report = go(&fs, &planned(&fs, &["photos"], false));
    assert!(report.all_done());
    assert_eq!(
        report.record.changes,
        [Change::Created(PathBuf::from(r"C:\dest\photos"))]
    );
    // Shile's temporary folder is cleared before anyone presses Ctrl+Z.
    go(
        &fs,
        &plan(
            &Request::Delete {
                items: vec![PathBuf::from(STAGED)],
            },
            &fs,
        )
        .expect("planned"),
    );
    let mut record = report.record;
    for _ in 0..2 {
        let redo = undo(&fs, &record);
        assert!(!fs.exists(r"C:\dest\photos"));
        assert_eq!(fs.recycle_bin().len(), 1);
        let again = go(&fs, &redo.redo);
        assert!(again.all_done(), "{:?}", again.outcomes);
        assert_eq!(size(&fs, r"C:\dest\photos\c.jpg"), Some(3));
        record = again.record;
    }
}

#[test]
fn a_replaced_item_goes_to_the_bin_and_undo_puts_it_back() {
    let fs = sandbox();
    let mut plan = planned(&fs, &["a.txt"], false);
    plan.choose(0, Choice::Replace);
    let report = go(&fs, &plan);
    assert!(report.all_done());
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(1));
    let redo = undo(&fs, &report.record);
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(100));
    assert!(go(&fs, &redo.redo).all_done());
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(1));
}

#[test]
fn merging_adds_to_the_folder_there_and_bins_nothing_of_shiles() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\photos\mine.jpg", 50);
    let before = fs.snapshot();
    let mut plan = planned(&fs, &["photos"], false);
    plan.choose(0, Choice::Merge);
    merge(&mut plan, &fs);
    assert!(plan.tidy.is_empty());
    let report = go(&fs, &plan);
    assert!(report.all_done());
    assert_eq!(size(&fs, r"C:\dest\photos\mine.jpg"), Some(50));
    assert_eq!(size(&fs, r"C:\dest\photos\b.jpg"), Some(2));
    assert!(fs.recycle_bin().is_empty());
    undo(&fs, &report.record);
    assert_eq!(size(&fs, r"C:\dest\photos\mine.jpg"), Some(50));
    assert!(!fs.exists(r"C:\dest\photos\b.jpg"));
    assert!(before.len() > fs.snapshot().len(), "b and c are in the Bin");
}

#[test]
fn a_new_folder_takes_a_free_name_without_asking() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\photos\mine.jpg", 50);
    let plan = planned(&fs, &["photos"], true);
    assert_eq!(plan.clashes().count(), 0);
    let report = go(&fs, &plan);
    assert_eq!(
        report.outcomes,
        [Outcome::Done(PathBuf::from(r"C:\dest\photos (2)"))]
    );
    assert_eq!(size(&fs, r"C:\dest\photos\mine.jpg"), Some(50));
    assert!(!fs.exists(r"C:\dest\photos\b.jpg"));
}

#[test]
fn stopped_or_failed_nothing_arrives() {
    let fs = sandbox();
    let plan = planned(&fs, &["photos"], false);
    let stop = CancelToken::new();
    stop.cancel();
    let stop: std::sync::Arc<dyn Progress> = std::sync::Arc::new(stop);
    let report = run(&plan, &fs, &fs, &stop);
    assert_eq!(report.outcomes, [Outcome::NotStarted]);
    assert!(report.record.changes.is_empty());
    fs.fail_writes(r"C:\dest\photos", FsError::DiskFull);
    let report = go(&fs, &plan);
    assert!(matches!(report.outcomes[0], Outcome::Failed { .. }));
    assert!(!fs.exists(r"C:\dest\photos"));
    assert!(report.record.changes.is_empty());
}

#[test]
fn it_queues_for_its_drive_and_waits_for_work_on_the_archive() {
    let request = request(&["photos"], false);
    assert_eq!(queue::queue_of(&request).as_deref(), Some("C:"));
    let touched = queue::touched(&request);
    assert!(touched.contains(&PathBuf::from(r"C:\dest\pack.zip")));
    assert!(touched.contains(&PathBuf::from(r"C:\dest\photos")));
}

#[test]
fn a_new_archive_never_replaces_one_unasked_and_undo_keeps_the_originals() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\tmp\new.zip", 9);
    let request = |name: &str| Request::Compress {
        items: vec![PathBuf::from(r"C:\dest\a.txt")],
        staged: PathBuf::from(STAGED),
        name: name.to_owned(),
        dest: PathBuf::from(r"C:\dest"),
    };
    // Someone else's took the name meanwhile.
    fs.add_file(r"C:\dest\tmp\pack.zip", 9);
    let clash = plan(&request("pack.zip"), &fs).expect("planned");
    assert_eq!(clash.clashes().count(), 1);
    assert!(!go(&fs, &clash).all_done());
    assert_eq!(size(&fs, r"C:\dest\pack.zip"), Some(7));

    let report = go(&fs, &plan(&request("new.zip"), &fs).expect("planned"));
    assert!(report.all_done());
    assert_eq!(size(&fs, r"C:\dest\new.zip"), Some(9));
    let redo = undo(&fs, &report.record);
    assert!(!fs.exists(r"C:\dest\new.zip"));
    assert_eq!(fs.recycle_bin().len(), 1);
    assert_eq!(size(&fs, r"C:\dest\a.txt"), Some(100));
    assert!(go(&fs, &redo.redo).all_done());
    assert_eq!(size(&fs, r"C:\dest\new.zip"), Some(9));

    let touched = queue::touched(&request("new.zip"));
    assert!(touched.contains(&PathBuf::from(r"C:\dest\a.txt")));
    assert_eq!(queue::queue_of(&request("new.zip")).as_deref(), Some("C:"));
}
