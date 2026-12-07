//! Tests for batch rename on the fake file system: names the items take from each other, circles,
//! failures half-way, and one undo for the lot (rules S2, S3, S4).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::plan::{Blocked, Plan, Request, plan};
use super::run::{Outcome, Report, Skip, run};
use super::undo::Record;
use super::{Action, CancelToken, Done, Progress, Writer, quiet};
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};

/// C:\p holding files of these names, sized 1, 2, 3… so each can be told from the others.
fn folder(names: &[&str]) -> FakeFs {
    let fs = FakeFs::new();
    for (name, size) in names.iter().zip(1..) {
        fs.add_file(at(name), size);
    }
    fs
}

fn at(name: &str) -> PathBuf {
    Path::new(r"C:\p").join(name)
}

fn size(fs: &FakeFs, name: &str) -> Option<u64> {
    fs.metadata(&at(name)).ok().map(|e| e.size)
}

fn planned(fs: &FakeFs, renames: &[(&str, &str)]) -> Plan {
    let items = renames
        .iter()
        .map(|(old, new)| (at(old), (*new).to_owned()))
        .collect();
    plan(&Request::RenameMany { items }, fs).unwrap_or_else(|e| panic!("{e}"))
}

fn rename(fs: &FakeFs, renames: &[(&str, &str)]) -> Report {
    run(&planned(fs, renames), fs, fs, &quiet())
}

fn undo(fs: &FakeFs, record: &Record) -> Report {
    run(&record.undo_plan(), fs, fs, &quiet())
}

/// Renames, undoes, does it again and undoes it: everything must be where it should each time.
fn there_and_back(names: &[&str], renames: &[(&str, &str)], after: &[(&str, u64)]) {
    let fs = folder(names);
    let before = fs.snapshot();
    let check = |report: &Report| {
        assert!(report.all_done(), "{report:?}");
        for (name, expected) in after {
            assert_eq!(size(&fs, name), Some(*expected), "{name}");
        }
        assert_eq!(fs.snapshot().len(), before.len(), "nothing lost or added");
    };
    let first = rename(&fs, renames);
    check(&first);
    let undone = undo(&fs, &first.record);
    assert!(undone.all_done(), "{undone:?}");
    assert!(first.record.not_undone(&undone.outcomes).is_none());
    assert_eq!(fs.snapshot(), before);
    let again = run(&first.record.redo, &fs, &fs, &quiet());
    check(&again);
    assert!(undo(&fs, &again.record).all_done());
    assert_eq!(fs.snapshot(), before);
    assert!(fs.recycle_bin().is_empty());
}

#[test]
fn many_items_are_renamed_and_one_undo_brings_every_name_back() {
    there_and_back(
        &["a.txt", "b.txt", "other"],
        &[("a.txt", "x.txt"), ("b.txt", "y.txt")],
        &[("x.txt", 1), ("y.txt", 2), ("other", 3)],
    );
}

#[test]
fn names_handed_along_a_line_work_in_any_order() {
    let after = [("2", 1), ("3", 2), ("4", 3), ("5", 4)];
    let names = ["1", "2", "3", "4"];
    let mut line = [("1", "2"), ("2", "3"), ("3", "4"), ("4", "5")];
    there_and_back(&names, &line, &after);
    line.swap(0, 2);
    there_and_back(&names, &line, &after);
    line.reverse();
    there_and_back(&names, &line, &after);
}

#[test]
fn names_going_round_in_a_circle_work() {
    there_and_back(
        &["a", "b"],
        &[("a", "b"), ("b", "a")],
        &[("a", 2), ("b", 1)],
    );
    // Two circles, a line and a change of letter case at once.
    there_and_back(
        &["a", "b", "c", "d", "e", "f", "g"],
        &[
            ("a", "B"),
            ("b", "c"),
            ("c", "a"),
            ("d", "e"),
            ("e", "d"),
            ("f", "h"),
            ("g", "G"),
        ],
        &[("b", 1), ("c", 2), ("a", 3), ("e", 4), ("d", 5), ("h", 6)],
    );
}

#[test]
fn nothing_is_ever_replaced() {
    let fs = folder(&["a", "b", "c", "kept"]);
    let before = fs.snapshot();
    // "b" can't go, so "a" can't have its name; "c" is after a name "a" already asked for.
    let plan = planned(&fs, &[("a", "b"), ("b", "KEPT"), ("c", "B")]);
    let blocked: Vec<_> = plan.steps.iter().map(|s| s.blocked.clone()).collect();
    assert_eq!(blocked, vec![Some(Blocked::NameTaken); 3]);
    assert!(!plan.has_work());
    run(&plan, &fs, &fs, &quiet());
    assert_eq!(fs.snapshot(), before);
}

#[test]
fn a_name_taken_since_planning_is_left_alone() {
    let fs = folder(&["a", "b"]);
    let plan = planned(&fs, &[("a", "x"), ("b", "y")]);
    fs.add_file(at("x"), 50);
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(report.outcomes[0], Outcome::Skipped(Skip::NameTaken));
    assert_eq!((size(&fs, "x"), size(&fs, "a")), (Some(50), Some(1)));
    assert_eq!(size(&fs, "y"), Some(2));
    assert!(undo(&fs, &report.record).all_done());
    assert_eq!((size(&fs, "a"), size(&fs, "b")), (Some(1), Some(2)));
}

#[test]
fn unchanged_bad_and_missing_ones_dont_stop_the_rest() {
    let fs = folder(&["a", "b", "same"]);
    let plan = planned(
        &fs,
        &[("same", "same"), ("a", "what?"), ("gone", "g"), ("b", "c")],
    );
    assert_eq!(plan.steps.len(), 3, "an unchanged name is no step");
    assert!(matches!(plan.steps[0].blocked, Some(Blocked::BadName(_))));
    assert_eq!(plan.steps[1].blocked, Some(Blocked::Missing));
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(report.done(), 1);
    assert_eq!((size(&fs, "a"), size(&fs, "c")), (Some(1), Some(2)));
}

#[test]
fn an_item_inside_a_renamed_folder_waits_for_another_time() {
    let fs = folder(&[r"sub\in\a.txt", "b"]);
    let items = vec![
        (at("sub"), "new".to_owned()),
        (at(r"sub\in\a.txt"), "x.txt".to_owned()),
    ];
    let plan = plan(&Request::RenameMany { items }, &fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(plan.steps[0].blocked, None);
    assert_eq!(plan.steps[1].blocked, Some(Blocked::FolderRenamed));
    run(&plan, &fs, &fs, &quiet());
    assert!(fs.exists(at(r"new\in\a.txt")));
}

#[test]
fn a_line_whose_end_fails_keeps_the_names_before_it() {
    let fs = folder(&["1", "2", "3"]);
    let before = fs.snapshot();
    let plan = planned(&fs, &[("1", "2"), ("2", "3"), ("3", "4")]);
    fs.fail_writes(at("3"), FsError::InUse);
    let report = run(&plan, &fs, &fs, &quiet());
    assert_eq!(report.done(), 0, "{report:?}");
    assert_eq!(fs.snapshot(), before);
}

#[test]
fn a_circle_with_an_item_in_use_changes_nothing() {
    for stuck in ["a", "b", "c"] {
        let fs = folder(&["a", "b", "c"]);
        let before = fs.snapshot();
        let plan = planned(&fs, &[("a", "b"), ("b", "c"), ("c", "a")]);
        fs.fail_writes(at(stuck), FsError::InUse);
        let report = run(&plan, &fs, &fs, &quiet());
        assert_eq!(report.done(), 0);
        assert!(
            report.outcomes.iter().any(|o| matches!(
                o,
                Outcome::Failed {
                    error: FsError::InUse,
                    ..
                }
            )),
            "{report:?}"
        );
        // The fake disk refuses everything at the stuck name, perhaps even putting an item back
        // there; whatever did move is said and recorded, and undo finishes the job.
        fs.allow_writes(at(stuck));
        if report.record.can_undo() {
            assert!(undo(&fs, &report.record).all_done(), "{report:?}");
        }
        assert_eq!(fs.snapshot(), before, "{stuck}");
    }
}

/// A writer that refuses to rename one item (by its path then), as when it's open elsewhere.
struct Refusing<'a> {
    fs: &'a FakeFs,
    item: PathBuf,
}

impl Writer for Refusing<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        actions
            .iter()
            .map(|action| {
                if action.source() == Some(self.item.as_path()) {
                    return Err(FsError::InUse);
                }
                self.fs
                    .perform(std::slice::from_ref(action), progress)
                    .remove(0)
            })
            .collect()
    }
}

#[test]
fn a_circle_is_put_back_exactly_when_one_item_wont_move() {
    for stuck in ["a", "b", "c"] {
        let fs = folder(&["a", "b", "c"]);
        let before = fs.snapshot();
        let plan = planned(&fs, &[("a", "b"), ("b", "c"), ("c", "a")]);
        let writer = Refusing {
            fs: &fs,
            item: at(stuck),
        };
        let report = run(&plan, &fs, &writer, &quiet());
        assert_eq!(fs.snapshot(), before, "{stuck}");
        assert!(report.record.changes.is_empty(), "nothing to undo");
        let failed = report
            .outcomes
            .iter()
            .zip(&plan.steps)
            .filter(|(o, _)| matches!(o, Outcome::Failed { leftover: None, .. }));
        let failed: Vec<_> = failed.filter_map(|(_, s)| s.action.source()).collect();
        assert_eq!(failed, [at(stuck)], "the one that wouldn't move is named");
    }
}

/// A writer that spells the folder another way in what it reports, as Windows does for a folder
/// reached by its short name (`C:\LONGNA~1` comes back as `C:\Long name`). Both spellings work.
struct Respelling<'a>(Refusing<'a>);

impl Writer for Respelling<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        let as_asked = |path: &Path| at(&path.file_name().unwrap_or_default().to_string_lossy());
        let asked: Vec<Action> = actions
            .iter()
            .map(|action| match action {
                Action::Rename { from, to } => Action::Rename {
                    from: as_asked(from),
                    to: as_asked(to),
                },
                other => other.clone(),
            })
            .collect();
        let mut results = self.0.perform(&asked, progress);
        for done in results.iter_mut().flatten() {
            let name = done.path.file_name().unwrap_or_default().to_owned();
            done.path = Path::new(r"C:\p in full").join(name);
        }
        results
    }
}

#[test]
fn a_circle_works_in_a_folder_windows_spells_another_way() {
    let circle = [("a", "b"), ("b", "c"), ("c", "a")];
    for stuck in [None, Some("a"), Some("b"), Some("c")] {
        let fs = folder(&["a", "b", "c"]);
        let before = fs.snapshot();
        let writer = Respelling(Refusing {
            fs: &fs,
            item: at(stuck.unwrap_or("nothing")),
        });
        let report = run(&planned(&fs, &circle), &fs, &writer, &quiet());
        if stuck.is_some() {
            assert_eq!(fs.snapshot(), before, "{stuck:?}");
            assert!(report.record.changes.is_empty(), "nothing to undo");
            let left = |o: &Outcome| {
                matches!(
                    o,
                    Outcome::Failed {
                        leftover: Some(_),
                        ..
                    }
                )
            };
            assert!(!report.outcomes.iter().any(left), "{:?}", report.outcomes);
        } else {
            assert!(report.all_done(), "{:?}", report.outcomes);
            assert_eq!(size(&fs, "b"), Some(1));
            let undone = run(&report.record.undo_plan(), &fs, &writer, &quiet());
            assert!(undone.all_done(), "{:?}", undone.outcomes);
            assert_eq!(fs.snapshot(), before);
        }
    }
}

#[test]
fn a_stop_before_it_starts_changes_nothing() {
    let fs = folder(&["a", "b", "c"]);
    let before = fs.snapshot();
    let stop = CancelToken::new();
    stop.cancel();
    let stop: Arc<dyn Progress> = Arc::new(stop);
    let plan = planned(&fs, &[("a", "b"), ("b", "a"), ("c", "d")]);
    let report = run(&plan, &fs, &fs, &stop);
    assert_eq!(report.outcomes, vec![Outcome::NotStarted; 3]);
    assert_eq!(fs.snapshot(), before);
}

#[test]
fn a_long_line_is_quick() {
    let names: Vec<String> = (0..3_001).map(|n| format!("{n:04}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let fs = folder(&refs[..3_000]);
    let renames: Vec<(&str, &str)> = refs.windows(2).map(|w| (w[0], w[1])).collect();
    let report = rename(&fs, &renames);
    assert!(report.all_done());
    assert_eq!(size(&fs, "3000"), Some(3_000));
}
