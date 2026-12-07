//! What the user is told after a file operation, an undo or a redo: plain words built from the
//! plan and its report. Plain logic (no window), so the wording is tested here.
//!
//! An operation that did everything it was asked says nothing (as in Explorer: the list shows
//! it). Undo and redo always say what they did, since the item may be in a folder that isn't on
//! screen. Anything left out or failed is said, with the first item's reason.

use std::path::Path;

use shile_core::FsError;
use shile_core::file_ops::{
    Blocked, Change, Checked, Kind, Outcome, Plan, Record, Report, Skip, Step,
};

use crate::strings::file_ops as text;

/// How a notice looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Something happened as asked (undo and redo).
    Info,
    /// Something couldn't be done.
    Warning,
}

/// A notice for the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub level: Level,
    pub title: Option<String>,
    pub text: String,
}

impl Notice {
    /// A notice with just a line of text (no title).
    pub fn plain(text: &str) -> Self {
        Self::info(text.to_owned())
    }

    /// An information notice with no title.
    pub fn info(text: String) -> Self {
        Self {
            level: Level::Info,
            title: None,
            text,
        }
    }

    /// An information notice with a title.
    pub fn info_titled(title: String, text: String) -> Self {
        Self {
            level: Level::Info,
            title: Some(title),
            text,
        }
    }

    /// A warning with a title.
    pub fn warning(title: String, text: String) -> Self {
        Self {
            level: Level::Warning,
            title: Some(title),
            text,
        }
    }
}

/// Undo or redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Undo,
    Redo,
}

/// After an operation planned as `plan` ran: nothing if every item was done, else what wasn't.
pub fn after_run(plan: &Plan, report: &Report) -> Option<Notice> {
    let (step, why) = first_problem(plan, report)?;
    Some(Notice::warning(
        couldnt_title(plan.kind, step),
        summary(plan, report, step, &why),
    ))
}

/// After copying went well and the copies were checked: that they all match, since the user turned
/// the checking on to know. (Any that don't are on the operation's card.)
pub fn all_match(checked: &Checked) -> Option<Notice> {
    (checked.all_match() && checked.matching > 0)
        .then(|| Notice::info(crate::strings::checking::all_match(checked.matching)))
}

/// When nothing in `plan` could even start (every step blocked when planning).
pub fn blocked(plan: &Plan) -> Option<Notice> {
    let step = plan.steps.iter().find(|s| s.blocked.is_some())?;
    let why = step.blocked.as_ref().map(blocked_reason)?;
    Some(Notice::warning(
        couldnt_title(plan.kind, step),
        text::item_reason(&item_name(step), &why),
    ))
}

/// After undoing or redoing `record` (the operation as first recorded): what was done, or why
/// not. `plan` is what ran and `report` how it went.
pub fn after_step(direction: Direction, record: &Record, plan: &Plan, report: &Report) -> Notice {
    let noun = text::noun(record.kind);
    let what = record_name(record);
    let lost = for_good(record);
    match first_problem(plan, report) {
        // It did all it could, but not everything can come back.
        None if direction == Direction::Undo && !lost.is_empty() => {
            let one = match lost.as_slice() {
                [path] => Some(file_name(path)),
                _ => None,
            };
            Notice::warning(
                text::stepped_part(true, noun),
                text::deleted_for_good(one.as_deref(), lost.len()),
            )
        }
        None => Notice::info(text::stepped(
            direction == Direction::Undo,
            noun,
            what.as_deref(),
        )),
        Some((step, why)) => {
            let undo = direction == Direction::Undo;
            if report.done() == 0 {
                // It drops off the history (see `crate::file_ops`), so say where that leaves things.
                let text = format!(
                    "{} {}",
                    summary(plan, report, step, &why),
                    text::dropped(undo)
                );
                Notice::warning(text::couldnt_step(undo, noun), text)
            } else {
                Notice::warning(
                    text::stepped_part(undo, noun),
                    summary(plan, report, step, &why),
                )
            }
        }
    }
}

/// The items an operation deleted for good, which undo can't bring back.
pub(crate) fn for_good(record: &Record) -> Vec<&Path> {
    record
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Deleted(path) => Some(path.as_path()),
            _ => None,
        })
        .collect()
}

/// Whether anything in `plan` wasn't done (items the user chose to skip don't count).
pub fn has_problem(plan: &Plan, report: &Report) -> bool {
    first_problem(plan, report).is_some()
}

/// The first step that wasn't done, and why.
fn first_problem<'p>(plan: &'p Plan, report: &Report) -> Option<(&'p Step, String)> {
    plan.steps
        .iter()
        .zip(&report.outcomes)
        .find_map(|(step, outcome)| outcome_reason(outcome).map(|why| (step, why)))
}

/// "2 of 5 items were done. “a.txt”: it's open in another program." (just the item's reason
/// when there was only one).
fn summary(plan: &Plan, report: &Report, step: &Step, why: &str) -> String {
    let item = text::item_reason(&item_name(step), why);
    let (done, total) = counts(plan, report);
    if total > 1 {
        format!("{} {item}", text::done_of(done, total))
    } else {
        item
    }
}

/// How many items were done, of how many asked for. Items the user chose to skip weren't asked
/// for, and the folder "Move to new folder" makes isn't one of the items: they don't count.
pub(crate) fn counts(plan: &Plan, report: &Report) -> (usize, usize) {
    let asked: Vec<&Outcome> = plan
        .items_with(&report.outcomes)
        .map(|(_, o)| o)
        .filter(|o| !matches!(o, Outcome::Skipped(Skip::Chosen)))
        .collect();
    let done = asked
        .iter()
        .filter(|o| matches!(o, Outcome::Done(_)))
        .count();
    (done, asked.len())
}

/// "Couldn't rename “a.txt” to “b.txt”", or "Couldn't copy" for other kinds.
fn couldnt_title(kind: Kind, step: &Step) -> String {
    match (kind, &step.action) {
        (Kind::Rename, shile_core::file_ops::Action::Rename { from, to }) => {
            text::couldnt_rename(&file_name(from), &file_name(to))
        }
        // "Move to new folder" whose folder couldn't be made.
        (_, shile_core::file_ops::Action::NewFolder { .. }) => {
            text::couldnt(Kind::NewFolder).to_owned()
        }
        _ => text::couldnt(kind).to_owned(),
    }
}

/// Why an outcome isn't "done", or `None` when it is (or was skipped because the user chose
/// so in the "name already exists" question: nothing to tell them).
pub(crate) fn outcome_reason(outcome: &Outcome) -> Option<String> {
    Some(match outcome {
        Outcome::Done(_) | Outcome::Skipped(Skip::Chosen) => return None,
        Outcome::Skipped(Skip::Blocked(why)) => blocked_reason(why),
        Outcome::Skipped(Skip::NameTaken) => text::NAME_TAKEN.to_owned(),
        Outcome::Failed { error, leftover } => match leftover {
            Some(path) if matches!(error, FsError::PartlyDeleted(_)) => {
                text::partly_deleted(&error.to_string(), &path.display().to_string())
            }
            Some(path) => {
                text::failed_with_leftover(&error.to_string(), &path.display().to_string())
            }
            None => error.to_string(),
        },
        Outcome::NotStarted => text::NOT_STARTED.to_owned(),
    })
}

fn blocked_reason(why: &Blocked) -> String {
    match why {
        Blocked::Missing => text::MISSING.to_owned(),
        Blocked::Unreadable(e) => text::unreadable(&e.to_string()),
        Blocked::NoPlace(e) => text::no_place(&e.to_string()),
        Blocked::IntoItself => text::INTO_ITSELF.to_owned(),
        Blocked::AlreadyThere => text::ALREADY_THERE.to_owned(),
        Blocked::BadName(bad) => bad.to_string(),
        Blocked::NameTaken => text::NAME_TAKEN.to_owned(),
        Blocked::NoFolder => text::NO_FOLDER.to_owned(),
        Blocked::FolderRenamed => text::FOLDER_RENAMED.to_owned(),
        Blocked::AlreadySo => text::ALREADY_SO.to_owned(),
    }
}

/// The name of the item a step works on (the one it creates, for new items; for a shortcut,
/// the item it leads to).
pub(crate) fn item_name(step: &Step) -> String {
    let leads_to = match &step.action {
        shile_core::file_ops::Action::NewShortcut { leads_to, .. } => Some(leads_to.as_path()),
        _ => None,
    };
    leads_to
        .or_else(|| step.action.source())
        .or_else(|| step.action.target())
        .or_else(|| step.action.in_place())
        .map(file_name)
        // An item in the Recycle Bin has no path of its own to show: its original name.
        .or_else(|| step.incoming.as_ref().map(|e| e.name.to_string()))
        .unwrap_or_default()
}

/// The item a one-item record is about, as it was first called; `None` for several items.
fn record_name(record: &Record) -> Option<String> {
    // The new folder of "Move to new folder" isn't one of the items.
    let items: Vec<&Change> = record
        .changes
        .iter()
        .filter(|c| !matches!(c, Change::Holder(_)))
        .collect();
    let [change] = items.as_slice() else {
        return None;
    };
    let path = match change {
        Change::Moved { from, .. } => from,
        Change::Recycled { from, .. } => from,
        Change::Created(path)
        | Change::RecycledUnfound(path)
        | Change::Restored(path)
        | Change::Deleted(path)
        | Change::EmptyFolderGone(path)
        | Change::Holder(path) => path,
        Change::Marked { item, .. }
        | Change::Unblocked { item, .. }
        | Change::Reblocked { item, .. } => item,
    };
    Some(file_name(path))
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shile_core::file_ops::Action;
    use shile_core::file_ops::names::BadName;

    use super::*;

    fn rename_plan(blocked: Option<Blocked>) -> Plan {
        let mut step = Step::ready(
            Action::Rename {
                from: PathBuf::from(r"C:\sandbox\a.txt"),
                to: PathBuf::from(r"C:\sandbox\b.txt"),
            },
            None,
        );
        step.blocked = blocked;
        Plan::new(Kind::Rename, vec![step])
    }

    #[test]
    fn move_to_new_folder_counts_only_the_items() {
        let w = |n: &str| PathBuf::from(r"C:\work").join(n);
        let mv = |n: &str| Action::Move {
            from: w(n),
            to: w("Bundle").join(n),
        };
        let plan = Plan::new(
            Kind::Move,
            vec![
                Step::ready(Action::NewFolder { at: w("Bundle") }, None),
                Step::ready(mv("a.txt"), None),
                Step::ready(mv("b.txt"), None),
            ],
        );
        let report = Report {
            outcomes: vec![
                Outcome::Done(w("Bundle")),
                Outcome::Done(w("Bundle").join("a.txt")),
                Outcome::Failed {
                    error: FsError::AccessDenied,
                    leftover: None,
                },
            ],
            record: Record {
                kind: Kind::Move,
                changes: vec![
                    Change::Holder(w("Bundle")),
                    Change::Moved {
                        from: w("a.txt"),
                        to: w("Bundle").join("a.txt"),
                    },
                ],
                redo: Plan::new(Kind::Move, Vec::new()),
            },
        };
        assert_eq!(counts(&plan, &report), (1, 2));
        let notice = after_run(&plan, &report).expect("b wasn't moved");
        assert!(
            notice.text.starts_with("1 of 2 items done."),
            "{}",
            notice.text
        );
        // One item moved: undo names it, as for a plain move.
        assert_eq!(record_name(&report.record).as_deref(), Some("a.txt"));
    }

    fn rename_record() -> Record {
        Record {
            kind: Kind::Rename,
            changes: vec![Change::Moved {
                from: PathBuf::from(r"C:\sandbox\a.txt"),
                to: PathBuf::from(r"C:\sandbox\b.txt"),
            }],
            redo: rename_plan(None),
        }
    }

    fn report(outcomes: Vec<Outcome>) -> Report {
        Report {
            outcomes,
            record: rename_record(),
        }
    }

    #[test]
    fn a_rename_that_worked_says_nothing() {
        let done = report(vec![Outcome::Done(PathBuf::from(r"C:\sandbox\b.txt"))]);
        assert_eq!(after_run(&rename_plan(None), &done), None);
    }

    #[test]
    fn only_a_complete_check_says_everything_matches() {
        let mut checked = Checked {
            matching: 1200,
            ..Checked::default()
        };
        let notice = all_match(&checked).expect("a notice");
        assert_eq!(
            notice.text,
            "Copied and checked: all 1,200 files match their originals."
        );
        checked.stopped = true;
        assert_eq!(all_match(&checked), None);
        assert_eq!(all_match(&Checked::default()), None, "no files in it");
    }

    #[test]
    fn a_failed_rename_names_both_names_and_the_reason() {
        let failed = report(vec![Outcome::Failed {
            error: FsError::InUse,
            leftover: None,
        }]);
        let notice = after_run(&rename_plan(None), &failed).expect("a notice");
        assert_eq!(notice.level, Level::Warning);
        assert_eq!(
            notice.title.as_deref(),
            Some("Couldn't rename “a.txt” to “b.txt”")
        );
        assert_eq!(notice.text, "“a.txt”: it's open in another program.");
    }

    #[test]
    fn a_blocked_rename_says_why() {
        let plan = rename_plan(Some(Blocked::BadName(BadName::BadCharacter('?'))));
        let notice = blocked(&plan).expect("a notice");
        assert_eq!(notice.text, "“a.txt”: a name can't contain ?.");
        let taken = blocked(&rename_plan(Some(Blocked::NameTaken))).expect("a notice");
        assert_eq!(taken.text, "“a.txt”: something else already has that name.");
    }

    #[test]
    fn undo_and_redo_say_what_they_did() {
        let record = rename_record();
        let undo_plan = record.undo_plan();
        let done = report(vec![Outcome::Done(PathBuf::from(r"C:\sandbox\a.txt"))]);
        let notice = after_step(Direction::Undo, &record, &undo_plan, &done);
        assert_eq!(notice.level, Level::Info);
        assert_eq!(notice.text, "Undid the rename of “a.txt”.");
        let notice = after_step(Direction::Redo, &record, &record.redo, &done);
        assert_eq!(notice.text, "Redid the rename of “a.txt”.");
    }

    /// An item too big for the Bin, deleted for good among others that could be undone.
    #[test]
    fn an_undo_says_what_cant_come_back() {
        let mut record = rename_record();
        record.kind = Kind::Recycle;
        let huge = PathBuf::from(r"C:\sandbox\Huge");
        record.changes.push(Change::Deleted(huge));
        let plan = record.undo_plan();
        let done = report(vec![Outcome::Done(PathBuf::from(r"C:\sandbox\a.txt"))]);
        let notice = after_step(Direction::Undo, &record, &plan, &done);
        assert_eq!(notice.title.as_deref(), Some("Undid part of the delete"));
        assert_eq!(
            notice.text,
            "“Huge” was deleted for good, so it can't come back."
        );
    }

    #[test]
    fn an_undo_that_changed_nothing_says_why() {
        let record = rename_record();
        let skipped = report(vec![Outcome::Skipped(Skip::NameTaken)]);
        let notice = after_step(Direction::Undo, &record, &record.undo_plan(), &skipped);
        assert_eq!(notice.level, Level::Warning);
        assert_eq!(notice.title.as_deref(), Some("Couldn't undo the rename"));
        assert_eq!(
            notice.text,
            "“b.txt”: something else already has that name. It's been taken off the undo \
             list, so Ctrl+Z goes on to the change before it."
        );
    }

    #[test]
    fn several_items_say_how_many_were_done() {
        let mut plan = rename_plan(None);
        plan.kind = Kind::Copy;
        plan.steps.push(plan.steps[0].clone());
        let partial = report(vec![
            Outcome::Done(PathBuf::from(r"C:\x")),
            Outcome::Skipped(Skip::Blocked(Blocked::Missing)),
        ]);
        let notice = after_run(&plan, &partial).expect("a notice");
        assert_eq!(notice.title.as_deref(), Some("Couldn't copy everything"));
        assert_eq!(
            notice.text,
            "1 of 2 items done. “a.txt”: it isn't there any more."
        );
    }
}
