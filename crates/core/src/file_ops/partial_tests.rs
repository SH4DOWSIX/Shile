//! Tests for items stopped or failing part-way through (rule S4: files are left as they were, or
//! the user is told exactly what was and wasn't done), for "keep both" names, and for recycled
//! items Windows didn't say where it put.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::plan::{Choice, Request, plan};
use super::run::{Outcome, Report, run};
use super::undo::Change;
use super::{Action, Binned, Done, Progress, Writer, quiet};
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\src\a.txt", 1)
        .add_file(r"C:\src\sub\c.txt", 3)
        .add_file(r"C:\src\sub\d.txt", 4)
        .add_dir(r"C:\dest");
    fs
}

fn request(moving: bool, source: &str) -> Request {
    let (sources, dest) = (vec![p(source)], p(r"C:\dest"));
    if moving {
        Request::Move { sources, dest }
    } else {
        Request::Copy { sources, dest }
    }
}

/// Plans `request`, answers every clash with `choice`, runs it through `writer`.
fn go(fs: &FakeFs, writer: &dyn Writer, request: Request, choice: Option<Choice>) -> Report {
    let mut plan = plan(&request, fs).unwrap_or_else(|e| panic!("{e}"));
    if let Some(choice) = choice {
        plan.choose_rest(choice);
    }
    run(&plan, fs, writer, &quiet())
}

/// A writer that gets part-way through a copy or move of a folder and then stops with `error`:
/// the target folder holds one of the files. With `stuck`, the part-made folder can't be touched
/// afterwards either. Everything else goes to the fake file system as usual.
struct HalfDone<'a> {
    fs: &'a FakeFs,
    error: FsError,
    stuck: bool,
}

impl Writer for HalfDone<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        let mut results = Vec::new();
        for action in actions {
            if let Action::Copy { to, .. } | Action::Move { to, .. } = action {
                self.fs.add_file(to.join("c.txt"), 3);
                if self.stuck {
                    self.fs.fail_writes(to, FsError::InUse);
                }
                results.push(Err(self.error.clone()));
            } else {
                results.extend(self.fs.perform(std::slice::from_ref(action), progress));
            }
        }
        results
    }
}

/// A writer that does everything but then says it failed (Windows finishing a move, then
/// stumbling over something small).
struct DoneButSaysNot<'a>(&'a FakeFs);

impl Writer for DoneButSaysNot<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        self.0
            .perform(actions, progress)
            .into_iter()
            .map(|_| Err(FsError::Other("hiccup".to_owned())))
            .collect()
    }
}

/// S4: a folder copy stopped half-way doesn't leave half a folder: it goes to the Recycle Bin,
/// and the item reads as not started.
#[test]
fn a_part_made_copy_goes_to_the_bin() {
    let fs = sandbox();
    let before = fs.snapshot();
    let writer = HalfDone {
        fs: &fs,
        error: FsError::Interrupted,
        stuck: false,
    };
    let report = go(&fs, &writer, request(false, r"C:\src\sub"), None);
    assert_eq!(report.outcomes, [Outcome::NotStarted]);
    assert_eq!(fs.snapshot(), before);
    assert_eq!(fs.recycle_bin().len(), 1);
    assert!(report.record.changes.is_empty());

    // The same with the disk filling up: reported as that failure, still tidied away.
    let fs = sandbox();
    let writer = HalfDone {
        fs: &fs,
        error: FsError::DiskFull,
        stuck: false,
    };
    let report = go(&fs, &writer, request(false, r"C:\src\sub"), None);
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::DiskFull,
            leftover: None
        }]
    );
    assert!(!fs.exists(r"C:\dest\sub"));
}

/// S4: if the part-made copy can't be tidied away, the user is told where it is, and undo can
/// send it to the Bin later.
#[test]
fn a_part_made_copy_that_cant_be_tidied_is_reported_and_recorded() {
    let fs = sandbox();
    let writer = HalfDone {
        fs: &fs,
        error: FsError::Interrupted,
        stuck: true,
    };
    let report = go(&fs, &writer, request(false, r"C:\src\sub"), None);
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::Interrupted,
            leftover: Some(p(r"C:\dest\sub"))
        }]
    );
    assert_eq!(report.record.changes, [Change::Created(p(r"C:\dest\sub"))]);
}

/// S4: a folder move stopped half-way is left as it is (never guessed at) and reported: part in
/// the new place, the rest still in the old one.
#[test]
fn a_part_moved_folder_is_reported_where_it_is() {
    let fs = sandbox();
    let writer = HalfDone {
        fs: &fs,
        error: FsError::Interrupted,
        stuck: false,
    };
    let report = go(&fs, &writer, request(true, r"C:\src\sub"), None);
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::Interrupted,
            leftover: Some(p(r"C:\dest\sub"))
        }]
    );
    assert!(
        fs.exists(r"C:\src\sub\d.txt"),
        "the rest stays where it was"
    );
    assert!(fs.exists(r"C:\dest\sub\c.txt"));
    assert!(report.record.changes.is_empty());
}

/// A move Windows finished but reported as failed is recorded, so undo can move it back.
#[test]
fn a_finished_move_reported_as_failed_is_still_recorded() {
    let fs = sandbox();
    let report = go(
        &fs,
        &DoneButSaysNot(&fs),
        request(true, r"C:\src\a.txt"),
        None,
    );
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::Other("hiccup".to_owned()),
            leftover: Some(p(r"C:\dest\a.txt"))
        }]
    );
    assert_eq!(
        report.record.changes,
        [Change::Moved {
            from: p(r"C:\src\a.txt"),
            to: p(r"C:\dest\a.txt")
        }]
    );
}

/// S2/S4: a replacing move stopped half-way leaves the old item untouched and reports the part
/// that arrived under the temporary name.
#[test]
fn a_replacing_move_stopped_half_way_leaves_the_old_item() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\sub\old.txt", 9);
    let writer = HalfDone {
        fs: &fs,
        error: FsError::Interrupted,
        stuck: false,
    };
    let report = go(
        &fs,
        &writer,
        request(true, r"C:\src\sub"),
        Some(Choice::Replace),
    );
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::Interrupted,
            leftover: Some(p(r"C:\dest\~shile-replacing-1"))
        }]
    );
    assert!(
        fs.exists(r"C:\dest\sub\old.txt"),
        "the old item is untouched"
    );
    assert!(fs.exists(r"C:\src\sub\d.txt"));
}

/// "Keep both" never takes a name another item of the same operation is about to use, so that
/// item isn't skipped without the user being asked.
#[test]
fn keep_both_leaves_names_later_items_need() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\x.txt", 5)
        .add_file(r"C:\one\x.txt", 1)
        .add_file(r"C:\two\x (2).txt", 2);
    let request = Request::Copy {
        sources: vec![p(r"C:\one\x.txt"), p(r"C:\two\x (2).txt")],
        dest: p(r"C:\dest"),
    };
    let report = go(&fs, &fs, request, Some(Choice::KeepBoth));
    assert_eq!(
        report.outcomes,
        [
            Outcome::Done(p(r"C:\dest\x (3).txt")),
            Outcome::Done(p(r"C:\dest\x (2).txt"))
        ]
    );
    assert_eq!(
        fs.metadata(Path::new(r"C:\dest\x.txt")).map(|e| e.size),
        Ok(5)
    );
}

/// A writer whose recycles land in the Bin without Windows saying where.
struct NamelessBin<'a>(&'a FakeFs);

impl Writer for NamelessBin<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        self.0
            .perform(actions, progress)
            .into_iter()
            .map(|r| {
                r.map(|done| Done {
                    bin: Binned::Unknown,
                    ..done
                })
            })
            .collect()
    }
}

/// S1/S3: an item in the Recycle Bin is never recorded as deleted for good, even when Windows
/// didn't say where it put it; undo just doesn't pretend it can bring it back.
#[test]
fn a_recycled_item_without_an_id_isnt_called_deleted() {
    let fs = sandbox();
    let report = go(
        &fs,
        &NamelessBin(&fs),
        Request::Recycle {
            items: vec![p(r"C:\src\a.txt")],
        },
        None,
    );
    assert_eq!(
        report.record.changes,
        [Change::RecycledUnfound(p(r"C:\src\a.txt"))]
    );
    assert!(!report.record.can_undo());
    assert_eq!(fs.recycle_bin().len(), 1);
}

/// A writer that deletes only `one.txt` of a folder sent to the Bin (too big for it, so it's
/// being deleted for good), then meets a file it can't delete.
struct PartDeletes<'a>(&'a FakeFs);

impl Writer for PartDeletes<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        actions
            .iter()
            .flat_map(|action| match action {
                Action::Recycle { item } if item.ends_with("huge") => {
                    let inside = item.join("one.txt");
                    let gone = self.0.perform(&[Action::Delete { item: inside }], progress);
                    assert!(gone[0].is_ok(), "{gone:?}");
                    vec![Err(FsError::PartlyDeleted(Box::new(FsError::InUse)))]
                }
                _ => self.0.perform(std::slice::from_ref(action), progress),
            })
            .collect()
    }
}

/// S4: a folder too big for the Bin that's only part deleted is reported with what's left and
/// where, and never recorded as recycled.
#[test]
fn a_part_deleted_folder_is_reported_with_whats_left() {
    let fs = sandbox();
    fs.add_file(r"C:\src\huge\one.txt", 1);
    fs.add_file(r"C:\src\huge\two.txt", 2);
    let huge = p(r"C:\src\huge");
    let report = go(
        &fs,
        &PartDeletes(&fs),
        Request::Recycle {
            items: vec![huge.clone()],
        },
        None,
    );
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::PartlyDeleted(Box::new(FsError::InUse)),
            leftover: Some(huge),
        }]
    );
    assert!(report.record.changes.is_empty());
    assert!(fs.exists(r"C:\src\huge\two.txt"));
}

/// S1/S3: of two items sent to the Bin, the one deleted for good instead isn't undone, and redo
/// leaves whatever has its name by then alone.
#[test]
fn an_item_deleted_for_good_is_neither_undone_nor_redone() {
    let fs = sandbox();
    fs.add_file(r"C:\src\big\x.txt", 2);
    fs.no_recycle_bin(r"C:\src\big");
    let report = go(
        &fs,
        &fs,
        Request::Recycle {
            items: vec![p(r"C:\src\a.txt"), p(r"C:\src\big")],
        },
        None,
    );
    assert!(report.all_done(), "{:?}", report.outcomes);
    let undone = run(&report.record.undo_plan(), &fs, &fs, &quiet());
    assert!(undone.all_done(), "{:?}", undone.outcomes);
    assert!(fs.exists(r"C:\src\a.txt") && !fs.exists(r"C:\src\big"));
    fs.add_file(r"C:\src\big\new.txt", 3);
    let redone = run(&report.record.redo, &fs, &fs, &quiet());
    assert!(redone.all_done(), "{:?}", redone.outcomes);
    assert!(!fs.exists(r"C:\src\a.txt") && fs.exists(r"C:\src\big\new.txt"));
}

/// The fake file system keeps its own promises: a move to a folder that's gone fails and keeps
/// the item, and "no Recycle Bin" covers only that folder and what's inside it.
#[test]
fn the_fake_writer_keeps_its_promises() {
    let fs = sandbox();
    let moved = fs.perform(
        &[Action::Move {
            from: p(r"C:\src\a.txt"),
            to: p(r"C:\gone\a.txt"),
        }],
        &quiet(),
    );
    assert_eq!(moved, [Err(FsError::NotFound)]);
    assert!(fs.exists(r"C:\src\a.txt"));

    fs.add_file(r"C:\src2\e.txt", 1);
    fs.no_recycle_bin(r"C:\src");
    let recycled = fs.perform(
        &[Action::Recycle {
            item: p(r"C:\src2\e.txt"),
        }],
        &quiet(),
    );
    assert!(matches!(
        &recycled[..],
        [Ok(Done {
            bin: Binned::Id(_),
            ..
        })]
    ));
}

/// A writer whose copies fail without doing anything, and whose moves lose the item (it leaves
/// its old place but never arrives).
struct Troubled<'a>(&'a FakeFs);

impl Writer for Troubled<'_> {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        let mut results = Vec::new();
        for action in actions {
            match action {
                Action::Copy { .. } => results.push(Err(FsError::Other("broke".to_owned()))),
                Action::Move { from, .. } => {
                    let gone = Action::Delete { item: from.clone() };
                    let _deleted = self.0.perform(&[gone], progress);
                    results.push(Err(FsError::Interrupted));
                }
                _ => results.extend(self.0.perform(std::slice::from_ref(action), progress)),
            }
        }
        results
    }
}

/// S2/S4: when an earlier step fails to move an item out of the way, a later step's failure
/// never mistakes that item for its own work: it's neither tidied away nor recorded.
#[test]
fn an_item_still_in_the_way_is_never_taken_for_new_work() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\a.txt", 9);
    fs.fail_writes(r"C:\dest\a.txt", FsError::InUse);
    let plan = super::plan::Plan {
        kind: super::plan::Kind::Undo,
        steps: vec![
            super::plan::Step::ready(
                Action::Move {
                    from: p(r"C:\dest\a.txt"),
                    to: p(r"C:\elsewhere\a.txt"),
                },
                None,
            ),
            super::plan::Step::ready(
                Action::Copy {
                    from: p(r"C:\src\a.txt"),
                    to: p(r"C:\dest\a.txt"),
                },
                None,
            ),
        ],
        tidy: Vec::new(),
    };
    let report = run(&plan, &fs, &Troubled(&fs), &quiet());
    assert_eq!(
        report.outcomes[1],
        Outcome::Failed {
            error: FsError::Other("broke".to_owned()),
            leftover: None
        }
    );
    assert_eq!(
        fs.metadata(Path::new(r"C:\dest\a.txt")).map(|e| e.size),
        Ok(9)
    );
    assert!(fs.recycle_bin().is_empty());
    assert!(report.record.changes.is_empty());
}

/// S4: a move whose item left its old place without arriving is a failure the user hears
/// about, never "not started".
#[test]
fn a_move_that_lost_its_item_is_never_not_started() {
    let fs = sandbox();
    let report = go(&fs, &Troubled(&fs), request(true, r"C:\src\a.txt"), None);
    assert_eq!(
        report.outcomes,
        [Outcome::Failed {
            error: FsError::Interrupted,
            leftover: None
        }]
    );
}
