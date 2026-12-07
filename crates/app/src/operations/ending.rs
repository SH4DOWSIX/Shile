//! What a finished operation's card says when it didn't do everything (design O2): a title with
//! the counts, a line for what was done, a line per item that wasn't (with Windows' reason
//! under it, worded as the notices word it), the items never started, and a button to try the
//! rest again. Plain logic, tested here.

use std::path::PathBuf;

use shile_core::FsError;
use shile_core::file_ops::{Kind, Outcome, Plan, Report, Request, paths};

use crate::file_ops::notices::{counts, file_name, for_good, item_name, outcome_reason};
use crate::strings::operations as text;

/// The most items named one by one; the rest are counted.
pub(super) const MAX_NAMED: usize = 3;

/// A finished operation's card.
#[derive(Clone, Debug, PartialEq)]
pub struct Ending {
    pub title: String,
    /// The user stopped it (rather than something failing).
    pub stopped: bool,
    pub lines: Vec<Line>,
    /// What "try again" would do, if it can be offered.
    pub retry: Option<Retry>,
}

/// One line of the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Done (a tick) or not done (a cross).
    pub done: bool,
    pub text: String,
    /// A second, quieter line: why.
    pub detail: Option<String>,
}

/// The button that tries again: its label and the operation it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retry {
    pub label: String,
    pub request: Request,
    /// Copies already there that were checked and don't match ([`super::checking`]).
    pub wrong: Vec<PathBuf>,
}

/// The card for `plan`, which ran as `report`; `stopped` if the user cancelled it.
pub fn ending(plan: &Plan, report: &Report, stopped: bool) -> Ending {
    let kind = plan.kind;
    let pairs: Vec<_> = plan.steps.iter().zip(&report.outcomes).collect();
    let (done, total) = counts(plan, report);
    // The folder they went into, or the one holding all of those.
    let folders = plan
        .steps
        .iter()
        .filter(|s| plan.is_item(s))
        .filter_map(|s| s.action.target()?.parent());
    let dest = paths::common(folders).map(file_name);
    // Meant for the Recycle Bin but too big for it: Windows asked, and deleted them for good.
    let gone = if kind == Kind::Recycle {
        for_good(&report.record).len().min(done)
    } else {
        0
    };
    // Then the title doesn't speak of the Recycle Bin.
    let partly = kind == Kind::Recycle && report.outcomes.iter().any(is_partly_deleted);
    let title_kind = if gone > 0 || partly {
        Kind::Delete
    } else {
        kind
    };
    let title = if stopped {
        text::stopped_title(title_kind, done, total)
    } else {
        text::finished_title(title_kind, done, total, dest.as_deref())
    };

    let mut lines = Vec::new();
    let mut tick = |text| {
        lines.push(Line {
            done: true,
            text,
            detail: None,
        });
    };
    if done > gone {
        tick(text::count_done(kind, done - gone));
    }
    if gone > 0 {
        tick(text::count_for_good(gone));
    }
    let problems: Vec<_> = pairs
        .iter()
        .filter(|(_, o)| !matches!(o, Outcome::NotStarted))
        .filter_map(|(step, o)| outcome_reason(o).map(|why| (*step, *o, why)))
        .collect();
    for (step, outcome, why) in problems.iter().take(MAX_NAMED) {
        let name = item_name(step);
        lines.push(Line {
            done: false,
            text: if is_partly_deleted(outcome) {
                text::item_partly_deleted(&name)
            } else if is_gone(outcome) {
                text::item_gone(&name)
            } else {
                text::item_not_done(kind, &name)
            },
            detail: Some(why.clone()),
        });
    }
    if problems.len() > MAX_NAMED {
        lines.push(Line {
            done: false,
            text: text::more_not_done(kind, problems.len() - MAX_NAMED),
            detail: None,
        });
    }
    let never = plan
        .items_with(&report.outcomes)
        .filter(|(_, o)| matches!(o, Outcome::NotStarted))
        .count();
    if never > 0 {
        lines.push(Line {
            done: false,
            text: text::stopped_count(kind, never),
            detail: Some(
                if matches!(kind, Kind::Move | Kind::Recycle | Kind::Delete) {
                    text::NOT_STARTED_STAY
                } else {
                    text::NOT_STARTED_NOTHING_LEFT
                }
                .to_owned(),
            ),
        });
    }

    Ending {
        title,
        stopped,
        lines,
        retry: retry(plan, report),
    }
}

/// Some of it was deleted for good, the rest is still there. (Only a removal ends like this: a
/// replacement's trouble with the old item is worded by [`shile_core::file_ops`].)
fn is_partly_deleted(outcome: &Outcome) -> bool {
    matches!(
        outcome,
        Outcome::Failed {
            error: FsError::PartlyDeleted(_),
            ..
        }
    )
}

/// Nothing of it is left where it was, so there's nothing to try again.
fn is_gone(outcome: &Outcome) -> bool {
    matches!(
        outcome,
        Outcome::Failed {
            error: FsError::GoneUnconfirmed,
            ..
        }
    )
}

/// Trying again what failed or never started (and is still there): offered for copies, moves and
/// the Recycle Bin (never a permanent delete, which is only ever done straight after asking), and for moves
/// only when every item to try goes to the same folder.
fn retry(plan: &Plan, report: &Report) -> Option<Retry> {
    let kind = plan.kind;
    if !matches!(kind, Kind::Copy | Kind::Move | Kind::Recycle) {
        return None;
    }
    let again: Vec<_> = plan
        .steps
        .iter()
        .zip(&report.outcomes)
        .filter(|(_, o)| matches!(o, Outcome::Failed { .. } | Outcome::NotStarted))
        .filter(|(_, o)| !is_gone(o))
        .collect();
    let first = again.first()?.0;
    let sources: Vec<PathBuf> = again
        .iter()
        .filter_map(|(s, _)| s.action.source().map(PathBuf::from))
        .collect();
    if sources.len() != again.len() {
        return None;
    }
    let request = match kind {
        Kind::Recycle => Request::Recycle { items: sources },
        _ => {
            let dest = first.action.target()?.parent()?.to_path_buf();
            let same = again.iter().all(|(s, _)| {
                s.action
                    .target()
                    .and_then(std::path::Path::parent)
                    .is_some_and(|d| paths::same(d, &dest))
            });
            if !same {
                if kind != Kind::Copy {
                    return None;
                }
                let into = |s: &shile_core::file_ops::Step| {
                    let folder = s.action.target()?.parent()?;
                    Some((s.action.source()?.to_path_buf(), folder.to_path_buf()))
                };
                let items: Option<Vec<_>> = again.iter().map(|(s, _)| into(s)).collect();
                Request::CopyEach { items: items? }
            } else if kind == Kind::Copy {
                Request::Copy { sources, dest }
            } else {
                Request::Move { sources, dest }
            }
        }
    };
    // "Copy the other 5" once some were done; with none done, "try again".
    let only_unstarted = again.iter().all(|(_, o)| matches!(o, Outcome::NotStarted));
    let label = if only_unstarted && report.done() > 0 {
        text::do_the_rest(kind, again.len())
    } else {
        text::try_again(again.len())
    };
    Some(Retry {
        label,
        request,
        wrong: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use shile_core::file_ops::{Action, Change, Record, Skip, Step};

    fn copy_plan(kind: Kind, names: &[&str]) -> Plan {
        let steps = names
            .iter()
            .map(|n| {
                let (from, to) = (
                    PathBuf::from(r"C:\src").join(n),
                    PathBuf::from(r"E:\Backups").join(n),
                );
                let action = match kind {
                    Kind::Move => Action::Move { from, to },
                    _ => Action::Copy { from, to },
                };
                Step::ready(action, None)
            })
            .collect();
        Plan::new(kind, steps)
    }

    fn report(plan: &Plan, outcomes: Vec<Outcome>) -> Report {
        Report {
            outcomes,
            record: Record {
                kind: plan.kind,
                changes: Vec::new(),
                redo: Plan::new(plan.kind, Vec::new()),
            },
        }
    }

    fn done() -> Outcome {
        Outcome::Done(PathBuf::from(r"E:\Backups\x"))
    }

    fn failed(error: FsError) -> Outcome {
        Outcome::Failed {
            error,
            leftover: None,
        }
    }

    #[test]
    fn failures_are_named_with_their_reasons_and_can_be_tried_again() {
        let plan = copy_plan(
            Kind::Copy,
            &["a.jpg", "budget.xlsx", "b.jpg", "Old projects"],
        );
        let r = report(
            &plan,
            vec![
                done(),
                failed(FsError::InUse),
                done(),
                failed(FsError::AccessDenied),
            ],
        );
        let end = ending(&plan, &r, false);
        assert_eq!(
            end.title,
            "Copied 2 of 4 items into \u{201c}Backups\u{201d}"
        );
        assert_eq!(end.lines[0].text, "2 copied");
        assert!(end.lines[0].done);
        assert_eq!(end.lines[1].text, "budget.xlsx: not copied");
        assert_eq!(end.lines[1].detail, Some(FsError::InUse.to_string()));
        assert_eq!(end.lines[2].text, "Old projects: not copied");
        let retry = end.retry.unwrap();
        assert_eq!(retry.label, "Try the 2 again");
        assert_eq!(
            retry.request,
            Request::Copy {
                sources: vec![
                    PathBuf::from(r"C:\src\budget.xlsx"),
                    PathBuf::from(r"C:\src\Old projects")
                ],
                dest: PathBuf::from(r"E:\Backups"),
            }
        );
    }

    #[test]
    fn copies_into_several_folders_are_tried_again_each_into_its_own() {
        let step = |from: &str, to: &str| {
            let (from, to) = (PathBuf::from(from), PathBuf::from(to));
            Step::ready(Action::Copy { from, to }, None)
        };
        let steps = vec![
            step(r"C:\src\a", r"E:\Backups\a"),
            step(r"C:\src\sub\b", r"E:\Backups\sub\b"),
        ];
        let plan = Plan::new(Kind::Copy, steps);
        let r = report(&plan, vec![failed(FsError::InUse), Outcome::NotStarted]);
        let end = ending(&plan, &r, false);
        assert!(end.title.ends_with("into \u{201c}Backups\u{201d}"));
        let items = vec![
            (PathBuf::from(r"C:\src\a"), PathBuf::from(r"E:\Backups")),
            (
                PathBuf::from(r"C:\src\sub\b"),
                PathBuf::from(r"E:\Backups\sub"),
            ),
        ];
        assert_eq!(end.retry.unwrap().request, Request::CopyEach { items });
    }

    #[test]
    fn a_stopped_move_says_what_moved_and_what_never_started() {
        let plan = copy_plan(Kind::Move, &["a", "b", "c", "d"]);
        let r = report(
            &plan,
            vec![
                done(),
                Outcome::NotStarted,
                Outcome::NotStarted,
                Outcome::NotStarted,
            ],
        );
        let end = ending(&plan, &r, true);
        assert!(end.stopped);
        assert_eq!(end.title, "Move stopped: 1 of 4 moved");
        assert_eq!(end.lines.len(), 2);
        assert_eq!(end.lines[1].text, "3 not moved");
        assert_eq!(end.lines[1].detail.as_deref(), Some(text::NOT_STARTED_STAY));
        assert_eq!(end.retry.unwrap().label, "Move the other 3");

        // Stopped before anything was done: "try again", not "the other".
        let copy = copy_plan(Kind::Copy, &["a", "b"]);
        let none = report(&copy, vec![Outcome::NotStarted, Outcome::NotStarted]);
        let end = ending(&copy, &none, true);
        assert_eq!(end.title, "Copy stopped: 0 of 2 copied");
        assert_eq!(end.lines[0].text, "2 not copied");
        assert_eq!(
            end.lines[0].detail.as_deref(),
            Some(text::NOT_STARTED_NOTHING_LEFT)
        );
        assert_eq!(end.retry.unwrap().label, "Try the 2 again");
    }

    #[test]
    fn long_lists_are_counted_and_chosen_skips_left_out() {
        let names = ["a", "b", "c", "d", "e", "f"];
        let plan = copy_plan(Kind::Copy, &names);
        let mut outcomes = vec![failed(FsError::DiskFull); 5];
        outcomes.push(Outcome::Skipped(Skip::Chosen));
        let end = ending(&plan, &report(&plan, outcomes), false);
        assert_eq!(
            end.title,
            "Copied 0 of 5 items into \u{201c}Backups\u{201d}"
        );
        // No "0 copied" line; three named, then the rest counted.
        assert_eq!(end.lines.len(), 4);
        assert_eq!(end.lines[3].text, "and 2 more not copied");
    }

    #[test]
    fn permanent_deletes_are_never_offered_again() {
        let plan = Plan::new(
            Kind::Delete,
            vec![Step::ready(
                Action::Delete {
                    item: PathBuf::from(r"C:\a"),
                },
                None,
            )],
        );
        let r = report(&plan, vec![failed(FsError::InUse)]);
        assert_eq!(ending(&plan, &r, false).retry, None);
    }

    fn recycle_plan(names: &[&str]) -> Plan {
        let steps = names.iter().map(|n| {
            let item = PathBuf::from(r"C:\src").join(n);
            Step::ready(Action::Recycle { item }, None)
        });
        Plan::new(Kind::Recycle, steps.collect())
    }

    #[test]
    fn items_too_big_for_the_bin_arent_called_recycled() {
        let plan = recycle_plan(&["a", "Huge", "b"]);
        let mut r = report(&plan, vec![done(), done(), failed(FsError::InUse)]);
        r.record.changes = vec![Change::Deleted(PathBuf::from(r"C:\src\Huge"))];
        let end = ending(&plan, &r, false);
        assert_eq!(end.title, "Deleted 2 of 3 items");
        assert_eq!(end.lines[0].text, "1 sent to the Recycle Bin");
        assert_eq!(end.lines[1].text, "1 deleted for good");
        assert_eq!(end.lines[2].text, "b: not sent to the Recycle Bin");
    }

    #[test]
    fn a_partly_deleted_folder_says_whats_left_and_can_be_tried_again() {
        let plan = recycle_plan(&["Huge"]);
        let huge = PathBuf::from(r"C:\src\Huge");
        let outcome = Outcome::Failed {
            error: FsError::PartlyDeleted(Box::new(FsError::InUse)),
            leftover: Some(huge.clone()),
        };
        let end = ending(&plan, &report(&plan, vec![outcome]), false);
        assert_eq!(end.title, "Deleted 0 of 1 items");
        assert_eq!(end.lines[0].text, "Huge: only partly deleted");
        assert_eq!(
            end.lines[0].detail.as_deref(),
            Some(
                "part of it was deleted for good, but not the rest (it's open in another \
                 program); what's left is at C:\\src\\Huge"
            )
        );
        assert_eq!(
            end.retry.unwrap().request,
            Request::Recycle { items: vec![huge] }
        );
    }

    #[test]
    fn an_item_thats_gone_isnt_tried_again() {
        let plan = recycle_plan(&["x"]);
        let r = report(&plan, vec![failed(FsError::GoneUnconfirmed)]);
        let end = ending(&plan, &r, false);
        assert_eq!(end.lines[0].text, "x: gone");
        assert_eq!(end.retry, None);
    }

    /// "No" to Windows' question: the item is still there, and the card says so.
    #[test]
    fn a_recycle_answered_no_leaves_the_item() {
        let plan = recycle_plan(&["x"]);
        let end = ending(&plan, &report(&plan, vec![Outcome::NotStarted]), false);
        assert_eq!(end.lines[0].detail.as_deref(), Some(text::NOT_STARTED_STAY));
    }

    #[test]
    fn items_moving_to_different_folders_are_not_retried_together() {
        let mut plan = copy_plan(Kind::Move, &["a", "b"]);
        plan.steps[1].action = Action::Move {
            from: PathBuf::from(r"C:\src\b"),
            to: PathBuf::from(r"E:\Other\b"),
        };
        let r = report(&plan, vec![failed(FsError::InUse), failed(FsError::InUse)]);
        assert_eq!(ending(&plan, &r, false).retry, None);
    }
}
