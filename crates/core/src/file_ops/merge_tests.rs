//! Tests for merging folders on the fake file system (rules S2, S3, S4).

use std::path::{Path, PathBuf};

use super::plan::{Choice, Plan, Request, plan};
use super::run::{Outcome, Report, Skip, run};
use super::{merge, quiet};
use crate::fake::FakeFs;
use crate::fs::Fs;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

/// `C:\src\photos` (a, b, inner\x) pasted onto `C:\dest\photos` (b, c, inner\y).
fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\src\photos\a.jpg", 1)
        .add_file(r"C:\src\photos\b.jpg", 2)
        .add_file(r"C:\src\photos\inner\x.txt", 3)
        .add_file(r"C:\dest\photos\b.jpg", 20)
        .add_file(r"C:\dest\photos\c.jpg", 30)
        .add_file(r"C:\dest\photos\inner\y.txt", 40);
    fs
}

fn size(fs: &FakeFs, path: &str) -> Option<u64> {
    fs.metadata(Path::new(path)).ok().map(|e| e.size)
}

fn request(moving: bool) -> Request {
    let sources = vec![p(r"C:\src\photos")];
    let dest = p(r"C:\dest");
    if moving {
        Request::Move { sources, dest }
    } else {
        Request::Copy { sources, dest }
    }
}

/// Plans the paste and answers its one clash "merge".
fn merged(fs: &FakeFs, moving: bool) -> Plan {
    let mut plan = plan(&request(moving), fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(plan.clashes().count(), 1);
    assert!(plan.steps[0].can_merge());
    plan.choose(0, Choice::Merge);
    assert!(plan.has_merges());
    merge(&mut plan, fs);
    assert!(!plan.has_merges());
    plan
}

fn clash_names(plan: &Plan) -> Vec<String> {
    plan.clashes()
        .filter_map(|(_, s)| s.action.target())
        .filter_map(|t| t.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .collect()
}

fn go(fs: &FakeFs, plan: &Plan) -> Report {
    run(plan, fs, fs, &quiet())
}

#[test]
fn merging_opens_the_folder_up_and_asks_about_clashes_inside() {
    let fs = sandbox();
    let plan = merged(&fs, false);
    assert_eq!(plan.steps.len(), 3, "a, b and inner");
    assert_eq!(clash_names(&plan), ["b.jpg", "inner"]);
    assert!(plan.tidy.is_empty(), "a copy leaves its folder alone");
}

#[test]
fn a_merged_copy_puts_both_folders_together_and_overwrites_nothing() {
    let fs = sandbox();
    let mut plan = merged(&fs, false);
    // b.jpg: keep both; inner: merge again, then nothing clashes.
    let b = plan
        .clashes()
        .find(|(_, s)| !s.is_folder())
        .map(|(i, _)| i)
        .unwrap_or_else(|| panic!("b.jpg clashes"));
    plan.choose(b, Choice::KeepBoth);
    plan.choose_rest(Choice::Merge);
    merge(&mut plan, &fs);
    assert_eq!(plan.clashes().count(), 0);
    let report = go(&fs, &plan);
    assert!(report.all_done(), "{:?}", report.outcomes);
    assert_eq!(size(&fs, r"C:\dest\photos\a.jpg"), Some(1));
    assert_eq!(
        size(&fs, r"C:\dest\photos\b.jpg"),
        Some(20),
        "never overwritten"
    );
    assert_eq!(size(&fs, r"C:\dest\photos\b (2).jpg"), Some(2));
    assert_eq!(size(&fs, r"C:\dest\photos\c.jpg"), Some(30));
    assert_eq!(size(&fs, r"C:\dest\photos\inner\x.txt"), Some(3));
    assert_eq!(size(&fs, r"C:\dest\photos\inner\y.txt"), Some(40));
    assert_eq!(
        size(&fs, r"C:\src\photos\a.jpg"),
        Some(1),
        "a copy leaves the original"
    );
}

#[test]
fn a_merged_move_bins_the_emptied_folders_and_undo_puts_everything_back() {
    let fs = sandbox();
    let before = fs.snapshot();
    let mut plan = merged(&fs, true);
    plan.choose_rest(Choice::Merge);
    merge(&mut plan, &fs);
    plan.choose_rest(Choice::Replace);
    assert_eq!(plan.tidy, [p(r"C:\src\photos"), p(r"C:\src\photos\inner")]);
    let report = go(&fs, &plan);
    assert!(report.all_done(), "{:?}", report.outcomes);
    assert_eq!(size(&fs, r"C:\dest\photos\b.jpg"), Some(2), "replaced");
    assert_eq!(size(&fs, r"C:\dest\photos\inner\x.txt"), Some(3));
    assert!(!fs.exists(r"C:\src\photos"), "the emptied folder went");
    let binned: Vec<PathBuf> = fs.recycle_bin().into_iter().map(|(_, from)| from).collect();
    assert!(
        binned.contains(&p(r"C:\dest\photos\b.jpg")),
        "the replaced file is in the Bin"
    );
    assert!(binned.contains(&p(r"C:\src\photos")));
    assert!(binned.contains(&p(r"C:\src\photos\inner")));

    let undone = run(&report.record.undo_plan(), &fs, &fs, &quiet());
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert_eq!(fs.snapshot(), before, "undo puts everything back as it was");

    let redone = run(&report.record.redo, &fs, &fs, &quiet());
    assert!(redone.all_done(), "{:?}", redone.outcomes);
    assert!(
        !fs.exists(r"C:\src\photos"),
        "redo bins the emptied folder again"
    );
    assert_eq!(size(&fs, r"C:\dest\photos\b.jpg"), Some(2));
}

#[test]
fn a_folder_with_something_left_in_it_stays() {
    let fs = sandbox();
    let mut plan = merged(&fs, true);
    // b.jpg skipped, inner kept both: b.jpg stays behind, so its folder does too.
    for (i, step) in plan.steps.clone().iter().enumerate() {
        if step.needs_choice() {
            let choice = if step.is_folder() {
                Choice::KeepBoth
            } else {
                Choice::Skip
            };
            plan.choose(i, choice);
        }
    }
    let report = go(&fs, &plan);
    assert_eq!(report.done(), 2);
    assert!(report.outcomes.contains(&Outcome::Skipped(Skip::Chosen)));
    assert_eq!(size(&fs, r"C:\src\photos\b.jpg"), Some(2));
    assert_eq!(size(&fs, r"C:\dest\photos\inner (2)\x.txt"), Some(3));
    assert!(fs.exists(r"C:\src\photos"), "not empty, so it stays");
    assert!(fs.recycle_bin().is_empty());
}

#[test]
fn only_a_folder_meeting_a_folder_can_merge() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\src\photos", 5)
        .add_file(r"C:\dest\photos\c.jpg", 30);
    let mut plan = plan(&request(false), &fs).unwrap_or_else(|e| panic!("{e}"));
    assert!(!plan.steps[0].can_merge());
    plan.choose(0, Choice::Merge);
    merge(&mut plan, &fs);
    assert_eq!(plan.steps.len(), 1);
    assert!(plan.steps[0].needs_choice(), "asked again");
    // Run anyway: an unanswered clash is left alone.
    let report = go(&fs, &plan);
    assert_eq!(report.outcomes, [Outcome::Skipped(Skip::NameTaken)]);
    assert_eq!(size(&fs, r"C:\dest\photos\c.jpg"), Some(30));
}

#[test]
fn merging_an_empty_folder_by_moving_just_bins_it() {
    let fs = FakeFs::new();
    fs.add_dir(r"C:\src\photos")
        .add_file(r"C:\dest\photos\c.jpg", 30);
    let plan = merged(&fs, true);
    assert!(plan.steps.is_empty());
    assert!(plan.has_work());
    let report = go(&fs, &plan);
    assert!(!fs.exists(r"C:\src\photos"));
    assert_eq!(report.record.changes.len(), 1);
}

#[test]
fn an_emptied_folder_that_cant_come_back_from_the_bin_is_made_again_by_undo() {
    let fs = sandbox();
    // No Recycle Bin for the source's drive: the emptied folder is deleted, not binned.
    fs.no_recycle_bin(r"C:\src");
    let before = fs.snapshot();
    let mut plan = merged(&fs, true);
    plan.choose_rest(Choice::Merge);
    merge(&mut plan, &fs);
    plan.choose_rest(Choice::KeepBoth);
    let report = go(&fs, &plan);
    assert!(report.all_done(), "{:?}", report.outcomes);
    assert!(!fs.exists(r"C:\src\photos"));
    assert!(
        report
            .record
            .changes
            .contains(&super::Change::EmptyFolderGone(p(r"C:\src\photos")))
    );

    let undone = run(&report.record.undo_plan(), &fs, &fs, &quiet());
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert_eq!(
        fs.snapshot(),
        before,
        "the folder is made again and its items go home"
    );
}
