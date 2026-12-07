//! Running a plan: does each step through a [`Writer`], reports what happened to every item
//! ([`Report`]) and records the changes for undo ([`Record`]).
//!
//! Names are checked again just before starting, since things may have changed since planning:
//! a name taken in the meantime is a clash like any other (skipped unless the user chose), and an
//! item that's gone is skipped. Plain steps go to the writer as one batch; replacements follow
//! one by one ([`super::replace`]), then renames whose names go round in a circle
//! ([`super::swap`]). Once the user stops the work, nothing new is started, and
//! anything stopped part-way through is tidied up or reported ([`after_failure`]).

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::plan::{Blocked, Choice, Plan, Step, exists};
use super::undo::{Change, Record};
use super::{
    Action, Binned, Done, Progress, Writer, marks, names, paths, quiet, replace, swap, unpacked,
};
use crate::fs::{Fs, FsError};

/// What happened to one step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Done; the item is now at this path.
    Done(PathBuf),
    /// Left out, and why.
    Skipped(Skip),
    /// Tried and failed, or stopped part-way through. Nothing changed for this item, unless
    /// `leftover` says where part of it now is: a part-moved folder at its new place (the rest is
    /// still in the old one), a part-emptied folder being deleted, or a replacement's new item
    /// waiting under a temporary name. The user is told about it.
    Failed {
        error: FsError,
        leftover: Option<PathBuf>,
    },
    /// Not started, because the user stopped the operation first.
    NotStarted,
}

/// Why a step was left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    /// It couldn't be done (found when planning or just before starting).
    Blocked(Blocked),
    /// Its name was taken and the user chose to skip it.
    Chosen,
    /// Its name was taken and nobody chose what to do, so it was left alone.
    NameTaken,
}

/// The result of running a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// One outcome per step, in the plan's order.
    pub outcomes: Vec<Outcome>,
    /// What changed, for undo and redo.
    pub record: Record,
}

impl Report {
    /// How many items were done.
    pub fn done(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|o| matches!(o, Outcome::Done(_)))
            .count()
    }

    /// Whether every step was done.
    pub fn all_done(&self) -> bool {
        self.done() == self.outcomes.len()
    }
}

/// What the runner decided for one step just before starting.
enum Decision {
    /// Settled already (skipped).
    Settled(Outcome),
    /// Goes in the batch with this action (perhaps aimed at a "keep both" name).
    Plain(Action),
    /// Replace what's at the target.
    Replace,
}

/// Runs `plan`: reads through `fs`, writes through `writer`, reports to `progress`.
pub fn run(plan: &Plan, fs: &dyn Fs, writer: &dyn Writer, progress: &Arc<dyn Progress>) -> Report {
    let mut outcomes = vec![Outcome::NotStarted; plan.steps.len()];
    let mut changes: Vec<Change> = Vec::new();
    let mut redo: Vec<Step> = Vec::new();

    // Decide every step against the disk as it is now, and as the steps before it will leave it
    // (an undo may recycle an item and then put the old one back under its name). A "keep both"
    // name also stays clear of the names later steps will use.
    let mut names = Names {
        claimed: HashSet::new(),
        freed: HashSet::new(),
        later: HashMap::new(),
    };
    for step in plan.steps.iter().filter(|s| s.blocked.is_none()) {
        if let Some(target) = step.action.target() {
            *names.later.entry(paths::key(target)).or_default() += 1;
        }
    }
    // Each batch action, and whether its target was there before (an earlier step was to free
    // it): such an item is never taken for this action's work.
    let mut batch: Vec<(usize, Action, bool)> = Vec::new();
    let mut replacements: Vec<usize> = Vec::new();
    let circles = swap::circles(plan, fs);
    let in_circle: HashSet<usize> = circles.iter().flatten().copied().collect();
    for (i, step) in plan.steps.iter().enumerate() {
        if step.blocked.is_none()
            && let Some(target) = step.action.target()
        {
            names.no_longer_later(target);
        }
        // A circle's names stay in use until it moves, all at once: nobody else gets them.
        if in_circle.contains(&i) {
            names.claimed.extend(step.action.target().map(paths::key));
            continue;
        }
        match decide(step, fs, &names) {
            Decision::Settled(outcome) => outcomes[i] = outcome,
            Decision::Plain(action) => {
                let was_there = action
                    .target()
                    .is_some_and(|t| names.freed.contains(&paths::key(t)));
                names.claimed.extend(action.target().map(paths::key));
                if !matches!(action, Action::Copy { .. }) {
                    names.freed.extend(action.source().map(paths::key));
                }
                batch.push((i, action, was_there));
            }
            Decision::Replace => {
                names.claimed.extend(step.action.target().map(paths::key));
                replacements.push(i);
            }
        }
    }

    // New folders this plan was to make and didn't (failed below; or for "Move to new folder",
    // skipped now): nothing goes into them, not even into a folder someone else has made under
    // that name meanwhile. (An undo that makes an emptied folder again and finds one there
    // still moves the items back into it: it's where they came from.)
    let in_batch: HashSet<usize> = batch.iter().map(|(i, _, _)| *i).collect();
    let mut unmade: Vec<PathBuf> = plan
        .steps
        .iter()
        .enumerate()
        .filter(|(i, s)| !plan.is_item(s) && !in_batch.contains(i))
        .filter_map(|(_, s)| s.action.target().map(Path::to_path_buf))
        .collect();
    let mut rest = batch.as_slice();
    while !rest.is_empty() {
        let (round, after) = rest.split_at(round_len(rest));
        rest = after;
        progress.hold();
        if progress.stopped() {
            break;
        }
        let (cut, round): (Vec<_>, Vec<_>) = round.iter().partition(|(_, action, _)| {
            let into = action.target().and_then(Path::parent);
            into.is_some_and(|into| unmade.iter().any(|f| paths::is_within(into, f)))
        });
        for (i, _, _) in cut {
            outcomes[*i] = Outcome::Skipped(Skip::Blocked(Blocked::NoFolder));
        }
        if round.is_empty() {
            continue;
        }
        let actions: Vec<Action> = round.iter().map(|(_, a, _)| a.clone()).collect();
        let results = writer.perform(&actions, progress);
        for (n, (i, action, was_there)) in round.into_iter().enumerate() {
            let result = results.get(n).cloned().unwrap_or(Err(FsError::Cancelled));
            outcomes[*i] = match result {
                Ok(done) => {
                    changes.push(change_for(action, &done));
                    // A recycle that became a delete for good (after asking) can't be undone, so
                    // it's not done again either: whatever has its name by then is another item.
                    let for_good =
                        matches!(action, Action::Recycle { .. }) && done.bin == Binned::No;
                    if !for_good {
                        redo.push(redo_step(&plan.steps[*i], action, &done, false));
                    }
                    Outcome::Done(done.path)
                }
                Err(error) => {
                    if let Action::NewFolder { at } = action {
                        unmade.push(at.clone());
                    }
                    after_failure(fs, writer, action, *was_there, error, &mut changes)
                }
            };
        }
    }

    for i in replacements {
        progress.hold();
        if progress.stopped() {
            break;
        }
        let step = &plan.steps[i];
        let mut step_changes = Vec::new();
        let outcome = replace::replace(step, fs, writer, progress, &mut step_changes);
        if let Outcome::Done(path) = &outcome {
            redo.push(redo_step(step, &step.action, &Done::at(path.clone()), true));
        }
        changes.extend(step_changes);
        outcomes[i] = outcome;
    }

    for circle in &circles {
        progress.hold();
        if progress.stopped() {
            break;
        }
        let went = swap::go_round(circle, &plan.steps, fs, writer, progress, &mut changes);
        for (&i, outcome) in circle.iter().zip(went) {
            let step = &plan.steps[i];
            if let Outcome::Done(path) = &outcome {
                let done = Done::at(path.clone());
                redo.push(redo_step(step, &step.action, &done, false));
            }
            outcomes[i] = outcome;
        }
    }

    let tidied = tidy(plan, fs, writer, progress, &mut changes);
    if plan.steps.iter().any(|s| !plan.is_item(s)) {
        mark_holders(&mut changes);
    }
    let mut record = Record {
        kind: plan.kind,
        changes,
        redo: Plan {
            kind: plan.kind,
            steps: redo,
            tidy: tidied,
        },
    };
    if plan.kind.brings_in() {
        unpacked::as_new_items(&mut record);
    }
    Report { outcomes, record }
}

/// How many of `batch`, from the first, can go to the writer together: up to (not including)
/// one going into something an earlier one makes, which waits until that's really there (and
/// is left out if it wasn't made).
fn round_len(batch: &[(usize, Action, bool)]) -> usize {
    let mut made: HashSet<Vec<OsString>> = HashSet::new();
    batch
        .iter()
        .take_while(|(_, action, _)| {
            let into_made = action
                .target()
                .is_some_and(|target| paths::inside_any(target, &made));
            made.extend(action.target().map(paths::key));
            !into_made
        })
        .count()
        .max(1)
}

/// The new folder of "Move to new folder" (or one a restore made again), once items went into
/// it, is a [`Change::Holder`]: undo moves the items out (or back to the Bin), then sends the
/// folder to the Recycle Bin only if it's empty by then. A folder made again around another one
/// counts too (a restore may make several levels).
fn mark_holders(changes: &mut [Change]) {
    let arrived: Vec<PathBuf> = changes
        .iter()
        .filter_map(|c| match c {
            Change::Moved { to, .. } | Change::Restored(to) => to.parent().map(Path::to_path_buf),
            _ => None,
        })
        .collect();
    for change in changes.iter_mut() {
        if let Change::Created(folder) = change
            && arrived.iter().any(|into| paths::is_within(into, folder))
        {
            *change = Change::Holder(folder.clone());
        }
    }
}

/// After a merging move: each folder it emptied goes to the Recycle Bin (innermost first), if
/// it's really empty now. One that isn't (an item skipped or failed) stays, with what's left in
/// it. Gives the folders that went, for redo.
fn tidy(
    plan: &Plan,
    fs: &dyn Fs,
    writer: &dyn Writer,
    progress: &Arc<dyn Progress>,
    changes: &mut Vec<Change>,
) -> Vec<PathBuf> {
    let mut tidied = Vec::new();
    for folder in plan.tidy.iter().rev() {
        if progress.stopped() {
            break;
        }
        let empty = fs.read_dir(folder).is_ok_and(|items| items.is_empty());
        if !empty {
            continue;
        }
        let recycle = Action::Recycle {
            item: folder.clone(),
        };
        match one(writer, recycle.clone(), &quiet()) {
            Ok(done) => {
                changes.push(match &done.bin {
                    Binned::Id(_) => change_for(&recycle, &done),
                    // Shile couldn't bring it back from the Bin: undo makes it again instead.
                    Binned::Unknown | Binned::No => Change::EmptyFolderGone(folder.clone()),
                });
                tidied.push(folder.clone());
            }
            Err(e) => log::debug!("an emptied folder stays: {e}"),
        }
    }
    tidied.reverse();
    tidied
}

/// The names the runner keeps track of while deciding, as [`paths::key`]s.
struct Names {
    /// Targets of steps already decided.
    claimed: HashSet<Vec<OsString>>,
    /// Items that steps already decided will move away or remove.
    freed: HashSet<Vec<OsString>>,
    /// Targets of steps not decided yet (how many of each).
    later: HashMap<Vec<OsString>, usize>,
}

impl Names {
    fn no_longer_later(&mut self, target: &Path) {
        let key = paths::key(target);
        if let Some(count) = self.later.get_mut(&key) {
            *count -= 1;
            if *count == 0 {
                self.later.remove(&key);
            }
        }
    }
}

fn decide(step: &Step, fs: &dyn Fs, names: &Names) -> Decision {
    let skip = |why| Decision::Settled(Outcome::Skipped(why));
    if let Some(why) = &step.blocked {
        return skip(Skip::Blocked(why.clone()));
    }
    // The item it works on, or (for a shortcut) the one it leads to, must still be there.
    let needed = match &step.action {
        Action::NewShortcut { leads_to, .. } => Some(leads_to.as_path()),
        action => action.source().or(action.in_place()),
    };
    if let Some(needed) = needed
        && matches!(fs.metadata(needed), Err(FsError::NotFound))
    {
        return skip(Skip::Blocked(Blocked::Missing));
    }
    // A change made where the item is: only if it's still needed (and never over a note).
    if let Some(why) = marks::still_needed(&step.action, fs) {
        return skip(Skip::Blocked(why));
    }
    let Some(target) = step.action.target() else {
        return Decision::Plain(step.action.clone());
    };
    let on_disk = |path: &Path| exists(fs, path) && !names.freed.contains(&paths::key(path));
    let taken = |path: &Path| on_disk(path) || names.claimed.contains(&paths::key(path));
    if !taken(target) || is_case_change(&step.action) {
        return Decision::Plain(step.action.clone());
    }
    let replaceable = matches!(
        step.action,
        Action::Copy { .. } | Action::Move { .. } | Action::Restore { .. }
    );
    match step.choice {
        Some(Choice::Replace) if replaceable => Decision::Replace,
        Some(Choice::Skip) => skip(Skip::Chosen),
        Some(Choice::KeepBoth) => {
            let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
                return skip(Skip::NameTaken);
            };
            let in_use = |n: &OsStr| {
                let path = dir.join(n);
                taken(&path) || names.later.contains_key(&paths::key(&path))
            };
            match names::free_numbered(name, step.is_folder(), in_use) {
                Some(free) => Decision::Plain(step.action.retarget(dir.join(free))),
                None => skip(Skip::NameTaken),
            }
        }
        // A merge is opened up before running ([`super::merge`]); one left is unanswered.
        Some(Choice::Replace | Choice::Merge) | None => skip(Skip::NameTaken),
    }
}

/// After an action failed or was stopped, looks at what it left behind (it may have begun: a
/// folder half copied) and says what happened, so the user is told exactly (rule S4).
///
/// - Nothing at the target: nothing changed, unless a moved or removed item has left its old
///   place anyway (reported as failed, never as not started).
/// - Part of a copy or a new item: sent to the Recycle Bin, so things are as they were. If even
///   that fails, it's reported and recorded (undo sends it to the Bin).
/// - A moved item at the target: recorded if it's all there (its old place is empty), so undo
///   can move it back. Part of a moved folder (some of it still in the old place) is reported
///   with where each part is, and left alone: never guessed at.
pub(super) fn after_failure(
    fs: &dyn Fs,
    writer: &dyn Writer,
    action: &Action,
    was_there: bool,
    error: FsError,
    changes: &mut Vec<Change>,
) -> Outcome {
    let stopped = matches!(error, FsError::Cancelled | FsError::Interrupted);
    let failed = |error, leftover| Outcome::Failed { error, leftover };
    // The runner checked each target was free, so anything there now came from this action. A
    // target the writer found taken was never written to, and an item that was there before
    // (one an earlier step failed to move away) is never mistaken for this action's work.
    let left = action
        .target()
        .filter(|t| {
            !was_there
                && error != FsError::AlreadyExists
                && !is_case_change(action)
                && exists(fs, t)
        })
        .map(Path::to_path_buf);
    let Some(left) = left else {
        let source_gone = action.source().is_some_and(|s| !exists(fs, s));
        let nothing_arrived = stopped && action.target().is_some();
        if !source_gone && (error == FsError::Cancelled || nothing_arrived) {
            return Outcome::NotStarted;
        }
        // A removal stopped part-way: what's still there.
        let rest = action
            .source()
            .filter(|s| {
                matches!(error, FsError::Interrupted | FsError::PartlyDeleted(_)) && exists(fs, s)
            })
            .map(Path::to_path_buf);
        return failed(error, rest);
    };
    match action {
        Action::Copy { .. }
        | Action::NewFolder { .. }
        | Action::NewFile { .. }
        | Action::NewShortcut { .. } => {
            let tidy = Action::Recycle { item: left.clone() };
            if one(writer, tidy, &quiet()).is_ok() {
                return if stopped {
                    Outcome::NotStarted
                } else {
                    failed(error, None)
                };
            }
            changes.push(Change::Created(left.clone()));
        }
        Action::Move { from, .. } | Action::Rename { from, .. } => {
            if !exists(fs, from) {
                changes.push(change_for(action, &Done::at(left.clone())));
            }
        }
        Action::Restore { .. } => changes.push(Change::Restored(left.clone())),
        // These have no target, so nothing can be left at one.
        Action::Recycle { .. }
        | Action::Delete { .. }
        | Action::Purge { .. }
        | Action::SetMark { .. }
        | Action::Unblock { .. }
        | Action::Block { .. } => {}
    }
    failed(error, Some(left))
}

/// Runs one action and gives its result.
pub(super) fn one(
    writer: &dyn Writer,
    action: Action,
    progress: &Arc<dyn Progress>,
) -> Result<Done, FsError> {
    writer
        .perform(std::slice::from_ref(&action), progress)
        .into_iter()
        .next()
        .unwrap_or(Err(FsError::Cancelled))
}

/// A rename that only changes letter case: its target is the item itself.
fn is_case_change(action: &Action) -> bool {
    match action {
        Action::Rename { from, to } => paths::same(from, to),
        _ => false,
    }
}

/// The change a finished action made, for undo.
pub(super) fn change_for(action: &Action, done: &Done) -> Change {
    match action {
        Action::Copy { .. }
        | Action::NewFolder { .. }
        | Action::NewFile { .. }
        | Action::NewShortcut { .. } => Change::Created(done.path.clone()),
        Action::Move { from, .. } | Action::Rename { from, .. } => Change::Moved {
            from: from.clone(),
            to: done.path.clone(),
        },
        Action::Recycle { item } => match &done.bin {
            Binned::Id(bin_id) => Change::Recycled {
                from: item.clone(),
                bin_id: bin_id.clone(),
            },
            Binned::Unknown => Change::RecycledUnfound(item.clone()),
            Binned::No => Change::Deleted(item.clone()),
        },
        Action::Delete { item } => Change::Deleted(item.clone()),
        Action::Purge { bin_id } => Change::Deleted(PathBuf::from(bin_id)),
        Action::Restore { .. } => Change::Restored(done.path.clone()),
        Action::SetMark { item, mark, on } => Change::Marked {
            item: item.clone(),
            mark: *mark,
            on: *on,
        },
        Action::Unblock { item, note } => Change::Unblocked {
            item: item.clone(),
            note: note.clone(),
        },
        Action::Block { item, note } => Change::Reblocked {
            item: item.clone(),
            note: note.clone(),
        },
    }
}

/// The step that does the same again (redo): aimed at where the item actually went, and
/// replacing again if it replaced the first time.
fn redo_step(step: &Step, action: &Action, done: &Done, replaced: bool) -> Step {
    let action = if action.target().is_some() {
        action.retarget(done.path.clone())
    } else {
        action.clone()
    };
    Step {
        choice: replaced.then_some(Choice::Replace),
        ..Step::ready(action, step.incoming.clone())
    }
}
