//! Real-disk tests for Windows' engine, in a throwaway temporary folder.
//!
//! Tests that use the real Recycle Bin are `#[ignore]`d so a normal test run never adds to it;
//! run them with `cargo test -p shile-platform file_ops -- --ignored`. They restore or remove
//! what they recycle.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use shile_core::FsError;
use shile_core::file_ops::{
    Action, Change, Choice, Outcome, Progress, Report, Request, Skip, Writer, plan, quiet, run,
};

use super::{Engine, ShellWriter};
use crate::WindowsFs;
use crate::windows_drop::{Spelling, respelled};

fn sandbox() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let root = dir.path();
    fs::create_dir_all(root.join("src").join("sub")).unwrap_or_else(|e| panic!("{e}"));
    fs::create_dir_all(root.join("dest")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(root.join("src").join("a.txt"), "aaa").unwrap_or_else(|e| panic!("{e}"));
    fs::write(root.join("src").join("b.txt"), "bb").unwrap_or_else(|e| panic!("{e}"));
    fs::write(root.join("src").join("sub").join("c.txt"), "c").unwrap_or_else(|e| panic!("{e}"));
    dir
}

fn text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn go(request: Request, choice: Option<Choice>) -> Report {
    let mut plan = plan(&request, &WindowsFs).unwrap_or_else(|e| panic!("{e}"));
    if let Some(choice) = choice {
        plan.choose_rest(choice);
    }
    run(&plan, &WindowsFs, &ShellWriter::default(), &quiet())
}

#[test]
fn copy_move_rename_and_create() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    let copied = go(
        Request::Copy {
            sources: vec![src.join("a.txt"), src.join("sub")],
            dest: dest.clone(),
        },
        None,
    );
    assert!(copied.all_done(), "{:?}", copied.outcomes);
    assert_eq!(text(&dest.join("a.txt")).as_deref(), Some("aaa"));
    assert_eq!(text(&dest.join("sub").join("c.txt")).as_deref(), Some("c"));
    assert_eq!(text(&src.join("a.txt")).as_deref(), Some("aaa"));
    assert_eq!(
        copied.record.changes,
        [
            Change::Created(dest.join("a.txt")),
            Change::Created(dest.join("sub"))
        ]
    );

    let moved = go(
        Request::Move {
            sources: vec![src.join("b.txt")],
            dest: dest.clone(),
        },
        None,
    );
    assert!(moved.all_done(), "{:?}", moved.outcomes);
    assert!(!src.join("b.txt").exists());
    assert_eq!(text(&dest.join("b.txt")).as_deref(), Some("bb"));

    let renamed = go(
        Request::Rename {
            item: dest.join("b.txt"),
            name: "B.TXT".to_owned(),
        },
        None,
    );
    assert_eq!(renamed.outcomes, [Outcome::Done(dest.join("B.TXT"))]);
    let names: Vec<String> = fs::read_dir(&dest)
        .map(|d| {
            d.filter_map(|e| e.ok()?.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        names.contains(&"B.TXT".to_owned()),
        "letter case changed: {names:?}"
    );

    let folder = go(
        Request::NewFolder {
            parent: dest.clone(),
            name: "Photos".to_owned(),
        },
        None,
    );
    let file = go(
        Request::NewFile {
            parent: dest.clone(),
            name: "notes.txt".to_owned(),
        },
        None,
    );
    assert!(folder.all_done() && file.all_done(), "{folder:?} {file:?}");
    assert!(dest.join("Photos").is_dir());
    assert_eq!(text(&dest.join("notes.txt")).as_deref(), Some(""));
}

/// Batch rename: names handed along a line (each waits until the one before has really moved)
/// and round in a circle (through a temporary name), then back with one undo.
#[test]
fn rename_many_items_that_take_each_others_names() {
    use std::os::windows::fs::OpenOptionsExt as _;

    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let at = |name: &str| dir.path().join(name);
    let names = ["1", "2", "3", "4", "a", "b", "c"];
    for name in names {
        fs::write(at(name), name).unwrap_or_else(|e| panic!("{e}"));
    }
    let request = || Request::RenameMany {
        items: [
            ("1", "2"),
            ("2", "3"),
            ("3", "4"),
            ("4", "5"),
            ("a", "B"),
            ("b", "c"),
            ("c", "a"),
        ]
        .map(|(old, new)| (at(old), new.to_owned()))
        .to_vec(),
    };
    let untouched = || names.iter().all(|n| text(&at(n)).as_deref() == Some(*n));
    let count = || fs::read_dir(dir.path()).map_or(0, Iterator::count);

    let renamed = go(request(), None);
    assert!(renamed.all_done(), "{:?}", renamed.outcomes);
    for (now, was) in [
        ("2", "1"),
        ("3", "2"),
        ("4", "3"),
        ("5", "4"),
        ("B", "a"),
        ("c", "b"),
        ("a", "c"),
    ] {
        assert_eq!(text(&at(now)).as_deref(), Some(was), "{now}");
    }
    let undone = run(
        &renamed.record.undo_plan(),
        &WindowsFs,
        &ShellWriter::default(),
        &quiet(),
    );
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert!(untouched());

    // The line's last item and one of the circle's are open in another program, which allows
    // nothing to be done to them: every name stays.
    let hold = |name| {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(at(name))
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let held = [hold("4"), hold("b")];
    let refused = go(request(), None);
    drop(held);
    assert_eq!(refused.done(), 0, "{:?}", refused.outcomes);
    assert!(refused.record.changes.is_empty());
    assert!(untouched());
    assert_eq!(count(), names.len(), "no temporary name is left behind");
}

/// Names going round in a circle, in a folder reached by its short name: Windows reports the items
/// under the folder's full name, which mustn't be taken for another place.
#[test]
fn names_swap_in_a_folder_reached_by_its_short_name() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let full = dir.path().join("A folder with a long name");
    fs::create_dir(&full).unwrap_or_else(|e| panic!("{e}"));
    let short = respelled(&full, Spelling::Short).unwrap_or_else(|| full.clone());
    if short.file_name() == full.file_name() {
        eprintln!("skipped: this drive has no short names");
        return;
    }
    for name in ["a", "b", "1", "2"] {
        fs::write(full.join(name), name).unwrap_or_else(|e| panic!("{e}"));
    }
    let items = vec![
        (short.join("a"), "b".to_owned()),
        (short.join("b"), "a".to_owned()),
        // A line too: undoing it needs each name freed by the one before.
        (short.join("1"), "2".to_owned()),
        (short.join("2"), "3".to_owned()),
    ];
    let swapped = go(Request::RenameMany { items }, None);
    assert!(swapped.all_done(), "{:?}", swapped.outcomes);
    assert_eq!(text(&full.join("a")).as_deref(), Some("b"));
    assert_eq!(text(&full.join("b")).as_deref(), Some("a"));
    assert_eq!(text(&full.join("3")).as_deref(), Some("2"));
    let back = swapped.record.undo_plan();
    let undone = run(&back, &WindowsFs, &ShellWriter::default(), &quiet());
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    for name in ["a", "b", "1", "2"] {
        assert_eq!(text(&full.join(name)).as_deref(), Some(name));
    }
    assert_eq!(fs::read_dir(&full).map_or(0, Iterator::count), 4);
}

/// "Move to new folder": Windows makes the folder, then the items go into it (a separate run,
/// since Windows looks up every destination before it starts). Undoing the moves (no Recycle
/// Bin needed) puts the items back.
#[test]
fn move_to_new_folder() {
    let dir = sandbox();
    let src = dir.path().join("src");
    let bundle = src.join("Bundle");
    let moved = go(
        Request::MoveToNewFolder {
            sources: vec![src.join("a.txt"), src.join("sub")],
            parent: src.clone(),
            name: "Bundle".to_owned(),
        },
        None,
    );
    assert!(moved.all_done(), "{:?}", moved.outcomes);
    assert_eq!(text(&bundle.join("a.txt")).as_deref(), Some("aaa"));
    assert_eq!(
        text(&bundle.join("sub").join("c.txt")).as_deref(),
        Some("c")
    );
    assert!(!src.join("a.txt").exists() && !src.join("sub").exists());
    assert_eq!(moved.record.changes[0], Change::Holder(bundle.clone()));

    // The moves back, without the folder's tidy-up (which uses the Recycle Bin).
    let mut back = moved.record.undo_plan();
    back.tidy.clear();
    let undone = run(&back, &WindowsFs, &ShellWriter::default(), &quiet());
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert_eq!(text(&src.join("a.txt")).as_deref(), Some("aaa"));
    assert_eq!(text(&src.join("sub").join("c.txt")).as_deref(), Some("c"));
    assert!(bundle.is_dir(), "left for the tidy-up");

    // A taken name: nothing moves.
    let taken = go(
        Request::MoveToNewFolder {
            sources: vec![src.join("a.txt")],
            parent: src.clone(),
            name: "Bundle".to_owned(),
        },
        None,
    );
    assert_eq!(taken.done(), 0);
    assert!(src.join("a.txt").exists());
}

/// S2 at Windows' level: even asked straight to copy onto a taken name, the engine keeps both.
#[test]
fn a_clash_is_never_overwritten() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    fs::write(dest.join("a.txt"), "old").unwrap_or_else(|e| panic!("{e}"));

    let skipped = go(
        Request::Copy {
            sources: vec![src.join("a.txt")],
            dest: dest.clone(),
        },
        None,
    );
    assert_eq!(skipped.outcomes, [Outcome::Skipped(Skip::NameTaken)]);

    let both = go(
        Request::Copy {
            sources: vec![src.join("a.txt")],
            dest: dest.clone(),
        },
        Some(Choice::KeepBoth),
    );
    assert_eq!(both.outcomes, [Outcome::Done(dest.join("a (2).txt"))]);

    let direct = ShellWriter::default().perform(
        &[
            Action::Copy {
                from: src.join("a.txt"),
                to: dest.join("a.txt"),
            },
            Action::Move {
                from: src.join("sub"),
                to: dest.join("a.txt"),
            },
        ],
        &quiet(),
    );
    // Asked directly to use a taken name, the writer refuses before Windows sees it.
    assert_eq!(
        direct,
        [Err(FsError::AlreadyExists), Err(FsError::AlreadyExists)]
    );
    assert_eq!(text(&dest.join("a.txt")).as_deref(), Some("old"));
    assert!(src.join("sub").exists(), "the refused move left it alone");
}

#[test]
fn a_confirmed_permanent_delete_removes_items() {
    let dir = sandbox();
    let src = dir.path().join("src");
    let report = go(
        Request::Delete {
            items: vec![src.join("a.txt"), src.join("sub")],
        },
        None,
    );
    assert!(report.all_done(), "{:?}", report.outcomes);
    assert!(!src.join("a.txt").exists() && !src.join("sub").exists());
    assert!(!report.record.can_undo());
}

/// S4: failures are reported per item, and the rest still happen.
#[test]
fn failures_are_reported_per_item() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    let results = ShellWriter::default().perform(
        &[
            Action::Copy {
                from: src.join("missing.txt"),
                to: dest.join("missing.txt"),
            },
            Action::Copy {
                from: src.join("a.txt"),
                to: dir.path().join("nowhere").join("a.txt"),
            },
            Action::Copy {
                from: src.join("b.txt"),
                to: dest.join("b.txt"),
            },
        ],
        &quiet(),
    );
    assert!(results[0].is_err(), "{results:?}");
    assert!(results[1].is_err(), "{results:?}");
    assert_eq!(
        results[2].as_ref().map(|d| d.path.clone()),
        Ok(dest.join("b.txt"))
    );
    assert!(!dir.path().join("nowhere").exists());
}

/// A file another program holds open isn't deleted, and says why.
#[test]
fn a_file_in_use_is_left_alone() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let dir = sandbox();
    let path = dir.path().join("src").join("a.txt");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap_or_else(|e| panic!("{e}"));
    let results =
        ShellWriter::default().perform(&[Action::Delete { item: path.clone() }], &quiet());
    assert_eq!(results, [Err(FsError::InUse)]);
    drop(held);
    assert_eq!(text(&path).as_deref(), Some("aaa"));
}

/// Stops once `after` items have started.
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

/// S4: stopping leaves what wasn't started untouched, and says so item by item.
#[test]
fn stopping_reports_what_was_and_wasnt_done() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    let actions: Vec<Action> = ["a.txt", "b.txt", "sub"]
        .iter()
        .map(|n| Action::Copy {
            from: src.join(n),
            to: dest.join(n),
        })
        .collect();

    let at_once: Arc<dyn Progress> = Arc::new(StopAfter {
        after: 0,
        started: AtomicUsize::new(0),
    });
    let none = ShellWriter::default().perform(&actions, &at_once);
    assert!(
        none.iter().all(|r| *r == Err(FsError::Cancelled)),
        "{none:?}"
    );
    assert_eq!(fs::read_dir(&dest).map(Iterator::count).ok(), Some(0));

    // Windows asks "stop?" during a copy too, so this stops as the second item starts.
    let after_one: Arc<dyn Progress> = Arc::new(StopAfter {
        after: 2,
        started: AtomicUsize::new(0),
    });
    let some = ShellWriter::default().perform(&actions, &after_one);
    let done: Vec<bool> = some.iter().map(Result::is_ok).collect();
    assert_eq!(done, [true, false, false], "{some:?}");
    assert!(dest.join("a.txt").exists() && !dest.join("b.txt").exists());
    assert_eq!(some[1], Err(FsError::Cancelled));
}

/// An action aimed at a name an earlier action of the same batch frees waits until that's
/// really happened; if the earlier one fails, the name is still taken and it's refused (the item
/// in the way is never touched or mistaken for the new one).
#[test]
fn a_name_freed_in_the_same_batch_is_checked_again() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    fs::write(dest.join("a.txt"), "old").unwrap_or_else(|e| panic!("{e}"));
    let swap = |out: &Path| {
        ShellWriter::default().perform(
            &[
                Action::Move {
                    from: dest.join("a.txt"),
                    to: out.to_path_buf(),
                },
                Action::Copy {
                    from: src.join("a.txt"),
                    to: dest.join("a.txt"),
                },
            ],
            &quiet(),
        )
    };

    // The way out is blocked (that name is taken too): both refused, nothing touched.
    let blocked = swap(&src.join("b.txt"));
    assert_eq!(
        blocked,
        [Err(FsError::AlreadyExists), Err(FsError::AlreadyExists)]
    );
    assert_eq!(text(&dest.join("a.txt")).as_deref(), Some("old"));

    // The way out is free: the old item moves, then the copy takes its name.
    let done = swap(&src.join("old.txt"));
    assert!(done.iter().all(Result::is_ok), "{done:?}");
    assert_eq!(text(&src.join("old.txt")).as_deref(), Some("old"));
    assert_eq!(text(&dest.join("a.txt")).as_deref(), Some("aaa"));
}

/// A folder of five files in `src`, for stopping a copy part-way through.
fn big_folder(src: &Path) -> PathBuf {
    let big = src.join("big");
    fs::create_dir_all(&big).unwrap_or_else(|e| panic!("{e}"));
    for n in 1..=5 {
        fs::write(big.join(format!("{n}.txt")), "x").unwrap_or_else(|e| panic!("{e}"));
    }
    big
}

/// S4: a folder copy stopped after some of its files is reported as stopped part-way through,
/// with the part-made folder at the target. (Windows itself calls the folder done as soon as
/// it's made, before its files: found by this test.)
#[test]
fn a_folder_copy_stopped_part_way_says_so() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    let big = big_folder(&src);
    // Reports: the folder, its first file, its second file (stopped there).
    let progress: Arc<dyn Progress> = Arc::new(StopAfter {
        after: 3,
        started: AtomicUsize::new(0),
    });
    let result = ShellWriter::default().perform(
        &[Action::Copy {
            from: big,
            to: dest.join("big"),
        }],
        &progress,
    );
    assert_eq!(result, [Err(FsError::Interrupted)]);
    assert!(dest.join("big").exists());
}

/// S4: run through the planner, the part-made copy goes to the Recycle Bin: as it was before.
#[test]
#[ignore = "uses the real Recycle Bin"]
fn a_folder_copy_stopped_part_way_is_tidied_away() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    let big = big_folder(&src);
    let plan = plan(
        &Request::Copy {
            sources: vec![big],
            dest: dest.clone(),
        },
        &WindowsFs,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let progress: Arc<dyn Progress> = Arc::new(StopAfter {
        after: 3,
        started: AtomicUsize::new(0),
    });
    let report = run(&plan, &WindowsFs, &ShellWriter::default(), &progress);
    assert_eq!(report.outcomes, [Outcome::NotStarted]);
    assert!(!dest.join("big").exists());
    assert!(report.record.changes.is_empty());

    // Take the part-made copy out of the Bin again, so the test leaves nothing there.
    let tidied = crate::recycle_bin::read()
        .items
        .into_iter()
        .filter(|item| item.original_path() == dest.join("big"));
    for (n, item) in tidied.enumerate() {
        let back = ShellWriter::default().perform(
            &[Action::Restore {
                bin_id: item.stored.to_string_lossy().into_owned(),
                to: dir.path().join(format!("tidied {n}")),
            }],
            &quiet(),
        );
        assert!(back[0].is_ok(), "{back:?}");
    }
}

#[test]
fn the_engine_plans_and_runs_on_its_own_thread() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    let engine = Engine::start().unwrap_or_else(|e| panic!("{e}"));
    let (tx, rx) = std::sync::mpsc::channel();
    let request = Request::Copy {
        sources: vec![src.join("a.txt")],
        dest: dest.clone(),
    };
    let planned = engine.plan(request, Box::new(move |plan| drop(tx.send(plan))));
    assert_eq!(planned, Ok(()));
    let plan = rx
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|e| panic!("{e}"));

    let (tx, rx) = std::sync::mpsc::channel();
    let ran = engine.run(
        plan,
        None,
        true,
        quiet(),
        Box::new(move |report, checked| drop(tx.send((report, checked)))),
    );
    assert_eq!(ran, Ok(()));
    let (report, checked) = rx
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(report.all_done(), "{:?}", report.outcomes);
    assert_eq!(text(&dest.join("a.txt")).as_deref(), Some("aaa"));
    let checked = checked.unwrap_or_default();
    assert!(checked.all_match() && checked.matching > 0, "{checked:?}");
}

/// S1 + S3 with the real Recycle Bin: recycling keeps the item, undo brings it back exactly.
#[test]
#[ignore = "uses the real Recycle Bin"]
fn recycle_and_undo_round_trip() {
    let dir = sandbox();
    let src = dir.path().join("src");
    let report = go(
        Request::Recycle {
            items: vec![src.join("a.txt"), src.join("sub")],
        },
        None,
    );
    assert!(report.all_done(), "{:?}", report.outcomes);
    assert!(!src.join("a.txt").exists() && !src.join("sub").exists());
    assert!(
        report
            .record
            .changes
            .iter()
            .all(|c| matches!(c, Change::Recycled { .. })),
        "{:?}",
        report.record.changes
    );
    let undone = run(
        &report.record.undo_plan(),
        &WindowsFs,
        &ShellWriter::default(),
        &quiet(),
    );
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert_eq!(text(&src.join("a.txt")).as_deref(), Some("aaa"));
    assert_eq!(text(&src.join("sub").join("c.txt")).as_deref(), Some("c"));
}

/// Replace end to end with the real Recycle Bin, then undo it.
#[test]
#[ignore = "uses the real Recycle Bin"]
fn replace_and_undo_with_the_real_bin() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    fs::write(dest.join("a.txt"), "old").unwrap_or_else(|e| panic!("{e}"));
    let report = go(
        Request::Copy {
            sources: vec![src.join("a.txt")],
            dest: dest.clone(),
        },
        Some(Choice::Replace),
    );
    assert_eq!(report.outcomes, [Outcome::Done(dest.join("a.txt"))]);
    assert_eq!(text(&dest.join("a.txt")).as_deref(), Some("aaa"));
    assert_eq!(fs::read_dir(&dest).map(Iterator::count).ok(), Some(1));

    let undone = run(
        &report.record.undo_plan(),
        &WindowsFs,
        &ShellWriter::default(),
        &quiet(),
    );
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert_eq!(text(&dest.join("a.txt")).as_deref(), Some("old"));

    // The undone copy is in the Recycle Bin: take it out again so the test leaves nothing.
    let copy_bin_id = undone.record.changes.iter().find_map(|c| match c {
        Change::Recycled { bin_id, .. } => Some(bin_id.clone()),
        _ => None,
    });
    if let Some(bin_id) = copy_bin_id {
        let back = ShellWriter::default().perform(
            &[Action::Restore {
                bin_id,
                to: dest.join("restored.txt"),
            }],
            &quiet(),
        );
        assert!(back[0].is_ok(), "{back:?}");
    }
}

#[test]
fn an_item_can_go_into_a_folder_made_earlier_in_the_same_batch() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    // The folder arrives first, then an item goes into it: Windows would look for the folder
    // before it's there if both went in one run.
    let results = ShellWriter::default().perform(
        &[
            Action::Move {
                from: src.join("sub"),
                to: dest.join("sub"),
            },
            Action::Move {
                from: src.join("a.txt"),
                to: dest.join("sub").join("a.txt"),
            },
        ],
        &quiet(),
    );
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(
        text(&dest.join("sub").join("a.txt")).as_deref(),
        Some("aaa")
    );
    assert_eq!(text(&dest.join("sub").join("c.txt")).as_deref(), Some("c"));
}

#[test]
#[ignore = "uses the real Recycle Bin"]
fn a_merged_move_with_a_replace_undoes_completely() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    fs::create_dir_all(dest.join("sub")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(dest.join("sub").join("c.txt"), "old c").unwrap_or_else(|e| panic!("{e}"));
    fs::write(dest.join("sub").join("d.txt"), "d").unwrap_or_else(|e| panic!("{e}"));
    fs::write(src.join("sub").join("e.txt"), "e").unwrap_or_else(|e| panic!("{e}"));

    let request = Request::Move {
        sources: vec![src.join("sub")],
        dest: dest.clone(),
    };
    let mut plan = plan(&request, &WindowsFs).unwrap_or_else(|e| panic!("{e}"));
    plan.choose_rest(Choice::Merge);
    shile_core::file_ops::merge(&mut plan, &WindowsFs);
    plan.choose_rest(Choice::Replace);
    let writer = ShellWriter::default();
    let report = run(&plan, &WindowsFs, &writer, &quiet());
    assert!(report.all_done(), "{:?}", report.outcomes);
    assert_eq!(text(&dest.join("sub").join("c.txt")).as_deref(), Some("c"));
    assert_eq!(text(&dest.join("sub").join("e.txt")).as_deref(), Some("e"));
    assert!(
        !src.join("sub").exists(),
        "the emptied folder went to the Bin"
    );

    let undone = run(&report.record.undo_plan(), &WindowsFs, &writer, &quiet());
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert_eq!(text(&src.join("sub").join("c.txt")).as_deref(), Some("c"));
    assert_eq!(text(&src.join("sub").join("e.txt")).as_deref(), Some("e"));
    assert_eq!(
        text(&dest.join("sub").join("c.txt")).as_deref(),
        Some("old c")
    );
    assert_eq!(text(&dest.join("sub").join("d.txt")).as_deref(), Some("d"));
    assert!(!dest.join("sub").join("e.txt").exists());
}

/// Paused before the first item, until another thread lets it go.
struct PausedAtFirst {
    paused: std::sync::Mutex<bool>,
    resumed: std::sync::Condvar,
    holds: AtomicUsize,
}

impl Progress for PausedAtFirst {
    fn hold(&self) {
        self.holds.fetch_add(1, Ordering::Relaxed);
        let mut paused = self.paused.lock().unwrap_or_else(|e| panic!("{e}"));
        while *paused {
            paused = self.resumed.wait(paused).unwrap_or_else(|e| panic!("{e}"));
        }
    }
}

/// Pausing holds Windows' engine where it is; nothing more is copied until it's resumed, and then
/// it all is.
#[test]
fn pausing_holds_the_engine_until_resumed() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    let actions: Vec<Action> = ["a.txt", "b.txt", "sub"]
        .iter()
        .map(|n| Action::Copy {
            from: src.join(n),
            to: dest.join(n),
        })
        .collect();
    let progress = Arc::new(PausedAtFirst {
        paused: std::sync::Mutex::new(true),
        resumed: std::sync::Condvar::new(),
        holds: AtomicUsize::new(0),
    });
    let shared: Arc<dyn Progress> = progress.clone();
    let worker = std::thread::spawn(move || {
        crate::shell_open::com();
        ShellWriter::default().perform(&actions, &shared)
    });
    std::thread::sleep(Duration::from_millis(400));
    assert!(!worker.is_finished(), "held while paused");
    assert!(progress.holds.load(Ordering::Relaxed) > 0);
    assert!(!dest.join("b.txt").exists(), "nothing past the pause");
    *progress.paused.lock().unwrap_or_else(|e| panic!("{e}")) = false;
    progress.resumed.notify_all();
    let results = worker
        .join()
        .unwrap_or_else(|_| panic!("the copy panicked"));
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(text(&dest.join("sub").join("c.txt")).as_deref(), Some("c"));
}

#[test]
fn shortcuts_are_made_beside_other_work_and_never_replace() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    fs::write(dest.join("a.txt - Shortcut.lnk"), "mine").unwrap_or_else(|e| panic!("{e}"));
    let made = go(
        Request::Shortcuts {
            items: vec![src.join("a.txt"), src.join("sub")],
            dest: dest.clone(),
        },
        None,
    );
    assert!(made.all_done(), "{:?}", made.outcomes);
    assert_eq!(
        made.outcomes,
        vec![
            Outcome::Done(dest.join("a.txt - Shortcut (2).lnk")),
            Outcome::Done(dest.join("sub - Shortcut.lnk")),
        ]
    );
    assert_eq!(
        text(&dest.join("a.txt - Shortcut.lnk")).as_deref(),
        Some("mine")
    );
    let (target, _) = crate::shell_open::shortcut_details(&dest.join("sub - Shortcut.lnk"))
        .unwrap_or_else(|| panic!("readable"));
    assert_eq!(target, src.join("sub"));
    assert_eq!(
        text(&src.join("a.txt")).as_deref(),
        Some("aaa"),
        "untouched"
    );
}

#[test]
#[ignore = "uses the real Recycle Bin"]
fn undoing_shortcuts_recycles_them() {
    let dir = sandbox();
    let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
    let made = go(
        Request::Shortcuts {
            items: vec![src.join("a.txt")],
            dest: dest.clone(),
        },
        None,
    );
    assert!(made.all_done());
    let undone = run(
        &made.record.undo_plan(),
        &WindowsFs,
        &ShellWriter::default(),
        &quiet(),
    );
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert!(!dest.join("a.txt - Shortcut.lnk").exists());
    // Take it out of the Recycle Bin again (into the throwaway folder), leaving the Bin as it was.
    for change in &undone.record.changes {
        if let Change::Recycled { bin_id, .. } = change {
            let back = ShellWriter::default().perform(
                &[Action::Restore {
                    bin_id: bin_id.clone(),
                    to: dest.join("restored.lnk"),
                }],
                &quiet(),
            );
            assert!(back[0].is_ok(), "{back:?}");
        }
    }
}

/// Restoring from the real Recycle Bin, as the Bin view does (Phase 3 task 11b): the item is
/// found as the view lists it, its folder (recycled too) is made again, undo sends it back and
/// takes the emptied folder away, and redo brings it back again.
#[test]
#[ignore = "uses the real Recycle Bin"]
fn restore_from_the_bin_into_a_folder_made_again() {
    let dir = sandbox();
    let src = dir.path().join("src");
    let bin_id_of = |report: &Report, path: &Path| {
        report.record.changes.iter().find_map(|c| match c {
            Change::Recycled { from, bin_id } if from == path => Some(bin_id.clone()),
            _ => None,
        })
    };
    let a = src.join("a.txt");
    let first = go(
        Request::Recycle {
            items: vec![a.clone()],
        },
        None,
    );
    let a_id = bin_id_of(&first, &a).unwrap_or_else(|| panic!("{first:?}"));
    let second = go(
        Request::Recycle {
            items: vec![src.clone()],
        },
        None,
    );
    let src_id = bin_id_of(&second, &src).unwrap_or_else(|| panic!("{second:?}"));
    assert!(!src.exists());

    // The item as the Bin view lists it.
    let bin_folder = Path::new(&a_id)
        .parent()
        .unwrap_or_else(|| panic!("{a_id}"));
    let listed = crate::recycle_bin::read_folder(bin_folder).unwrap_or_else(|e| panic!("{e}"));
    let item = listed
        .into_iter()
        .find(|i| shile_core::file_ops::paths::same(&i.stored, Path::new(&a_id)))
        .unwrap_or_else(|| panic!("{a_id} isn't listed"));
    assert_eq!(item.original_path(), a);

    let restored = go(Request::Restore { items: vec![item] }, None);
    assert!(restored.all_done(), "{:?}", restored.outcomes);
    assert_eq!(text(&a).as_deref(), Some("aaa"));

    let undone = run(
        &restored.record.undo_plan(),
        &WindowsFs,
        &ShellWriter::default(),
        &quiet(),
    );
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert!(
        !a.exists() && !src.exists(),
        "the item and the emptied folder went"
    );

    let redo = restored.record.after_undo(&undone.record).redo;
    let again = run(&redo, &WindowsFs, &ShellWriter::default(), &quiet());
    assert!(again.all_done(), "{:?}", again.outcomes);
    assert_eq!(text(&a).as_deref(), Some("aaa"));

    // Take out of the Bin what this test put there: the folder recycled whole, and the emptied
    // folder undo took away.
    let mut leftovers = vec![src_id];
    leftovers.extend(bin_id_of(&undone, &src));
    for (n, bin_id) in leftovers.into_iter().enumerate() {
        let back = ShellWriter::default().perform(
            &[Action::Restore {
                bin_id,
                to: dir.path().join(format!("leftover {n}")),
            }],
            &quiet(),
        );
        assert!(back[0].is_ok(), "{back:?}");
    }
}

/// Deleting items in the real Recycle Bin for good (task 11c): the item and Windows' record of it
/// both go (and a restored item's record too), the other item stays, and one that left the Bin meanwhile is "not found".
#[test]
#[ignore = "uses the real Recycle Bin"]
fn purging_from_the_bin_removes_the_item_and_its_record() {
    let dir = sandbox();
    let src = dir.path().join("src");
    let (a, b) = (src.join("a.txt"), src.join("b.txt"));
    let recycled = go(
        Request::Recycle {
            items: vec![a.clone(), b.clone()],
        },
        None,
    );
    assert!(recycled.all_done(), "{:?}", recycled.outcomes);
    let ids: Vec<String> = recycled
        .record
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Recycled { bin_id, .. } => Some(bin_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(ids.len(), 2, "{:?}", recycled.record.changes);

    // As the Bin view lists the first.
    let a_id = Path::new(&ids[0]);
    let bin_folder = a_id.parent().unwrap_or_else(|| panic!("{a_id:?}"));
    let listed = crate::recycle_bin::read_folder(bin_folder).unwrap_or_else(|e| panic!("{e}"));
    let item = listed
        .into_iter()
        .find(|i| shile_core::file_ops::paths::same(&i.stored, a_id))
        .unwrap_or_else(|| panic!("{a_id:?} isn't listed"));

    let purged = go(
        Request::Purge {
            items: vec![item.clone()],
        },
        None,
    );
    assert!(purged.all_done(), "{:?}", purged.outcomes);
    assert!(!a_id.exists(), "the stored item went");
    let record = shile_core::recycle_bin::record_of(a_id).unwrap_or_else(|| panic!("{a_id:?}"));
    assert!(!record.exists(), "Windows' record of it went too");
    assert!(Path::new(&ids[1]).exists(), "the other item stayed");

    // Gone already: "not found", nothing else happens.
    let again = go(Request::Purge { items: vec![item] }, None);
    assert!(
        matches!(
            again.outcomes[0],
            Outcome::Failed {
                error: FsError::NotFound,
                ..
            }
        ),
        "{:?}",
        again.outcomes
    );

    // Take out of the Bin what this test put there.
    let back = ShellWriter::default().perform(
        &[Action::Restore {
            bin_id: ids[1].clone(),
            to: dir.path().join("leftover"),
        }],
        &quiet(),
    );
    assert!(back[0].is_ok(), "{back:?}");
    // A restore takes the record away too.
    let restored = Path::new(&ids[1]);
    let record = shile_core::recycle_bin::record_of(restored).unwrap_or_default();
    assert!(!record.exists(), "the restored item's record went too");
}
