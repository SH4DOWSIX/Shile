//! Renames whose names go round in a circle (a → b, b → a): no order works for those, so one item
//! waits under a temporary name while the others move along, then takes the last name.
//!
//! Found in whatever plan is run, so undoing or redoing such a rename (a circle too) works the
//! same way. A circle is done whole or not at all: when one of its items can't be renamed (it's
//! open in another program, say), those already done get their old names back. If even that
//! fails, what moved is recorded (so undo can try again) and said (rule S4). It isn't stopped
//! half-way: a stop takes effect before or after a circle.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::plan::{Plan, Step, exists};
use super::rename_many::ends;
use super::run::{Outcome, Skip, one};
use super::undo::Change;
use super::{Action, Progress, Writer, names, paths, quiet};
use crate::fs::{Fs, FsError};

/// The circles among `plan`'s renames: the steps of each (by index), every one's new name being
/// the name the next one has now.
pub(super) fn circles(plan: &Plan, fs: &dyn Fs) -> Vec<Vec<usize>> {
    let renames: Vec<usize> = (0..plan.steps.len())
        .filter(|&i| {
            let step = &plan.steps[i];
            step.blocked.is_none() && matches!(step.action, Action::Rename { .. })
        })
        .collect();
    if renames.len() < 2 {
        return Vec::new();
    }
    let keys: HashMap<usize, _> = renames.iter().map(|&i| (i, ends(&plan.steps[i]))).collect();
    let leaving: HashMap<_, usize> = renames.iter().map(|&i| (&keys[&i].0, i)).collect();
    let mut seen = vec![false; plan.steps.len()];
    let mut found = Vec::new();
    for &first in &renames {
        let mut line: Vec<usize> = Vec::new();
        let mut next = Some(first);
        while let Some(i) = next.filter(|&i| !seen[i]) {
            seen[i] = true;
            line.push(i);
            next = leaving.get(&keys[&i].1).copied();
        }
        // It's a circle from where the line came back to itself.
        let Some(start) = next.and_then(|back| line.iter().position(|&i| i == back)) else {
            continue;
        };
        let circle = line.split_off(start);
        // One item alone only changes its letter case. With an item gone since, there's no circle
        // any more: its name is simply free.
        let all_there = circle.iter().all(|&i| {
            let item = plan.steps[i].action.source();
            item.is_some_and(|item| exists(fs, item))
        });
        if circle.len() > 1 && all_there {
            found.push(circle);
        }
    }
    found
}

/// One rename made so far: whose step it is, and the item's path before and after.
struct Made {
    step: usize,
    from: PathBuf,
    to: PathBuf,
}

/// Renames the items of `circle` (indexes into `steps`). Returns what happened to each, in the
/// circle's order; adds what changed to `changes`.
pub(super) fn go_round(
    circle: &[usize],
    steps: &[Step],
    fs: &dyn Fs,
    writer: &dyn Writer,
    progress: &Arc<dyn Progress>,
    changes: &mut Vec<Change>,
) -> Vec<Outcome> {
    let action = |i: usize| &steps[i].action;
    let from = |i: usize| action(i).source().unwrap_or(Path::new(""));
    let to = |i: usize| action(i).target().unwrap_or(Path::new(""));
    let Some((&waits, others)) = circle.split_first() else {
        return Vec::new();
    };
    let Some(aside) = waiting_place(from(waits), steps[waits].is_folder(), fs) else {
        return vec![failed(FsError::AlreadyExists, None); circle.len()];
    };

    // The first steps aside; then, from the end, each takes the name just given up; and the
    // first takes the one name left.
    let mut moves: Vec<(usize, &Path, &Path)> = vec![(waits, from(waits), &aside)];
    moves.extend(others.iter().rev().map(|&i| (i, from(i), to(i))));
    moves.push((waits, &aside, to(waits)));

    let mut made: Vec<Made> = Vec::new();
    for (step, from, to) in moves {
        progress.item(from);
        let (now, error) = rename(from, to, fs, writer);
        made.extend(now.map(|now| Made {
            step,
            from: from.to_path_buf(),
            to: now,
        }));
        let Some(error) = error else {
            continue;
        };
        let stuck = put_back(made, writer, changes);
        return circle
            .iter()
            .map(|i| match stuck.get(i) {
                Some(now) => failed(error.clone(), Some(now.clone())),
                None if *i == step => failed(error.clone(), None),
                // It has its old name; the one it wanted is still in use.
                None => Outcome::Skipped(Skip::NameTaken),
            })
            .collect();
    }
    // One change per item: the temporary name is nobody's business any more.
    circle
        .iter()
        .map(|&i| {
            changes.push(Change::Moved {
                from: from(i).to_path_buf(),
                to: to(i).to_path_buf(),
            });
            Outcome::Done(to(i).to_path_buf())
        })
        .collect()
}

fn failed(error: FsError, leftover: Option<PathBuf>) -> Outcome {
    Outcome::Failed { error, leftover }
}

/// A free temporary name beside the item at `path`.
fn waiting_place(path: &Path, is_folder: bool, fs: &dyn Fs) -> Option<PathBuf> {
    let (dir, name) = (path.parent()?, path.file_name()?);
    let free = names::first_free(
        |n| names::temporary(name, is_folder, n),
        |n| exists(fs, &dir.join(n)),
    )?;
    Some(dir.join(free))
}

/// Whether a renamed item got the name asked for. Only the name is compared: a rename never leaves
/// the folder, which Windows may spell another way than it was asked (`C:\LONGNA~1`).
fn has_name_of(now: &Path, asked: &Path) -> bool {
    match (now.file_name(), asked.file_name()) {
        (Some(now), Some(asked)) => paths::same_name(now, asked),
        _ => false,
    }
}

/// Renames one item. Gives where it is now if it moved at all, and what went wrong, if anything
/// (both, if it ended up under some other name because `to` was taken at the last moment).
fn rename(
    from: &Path,
    to: &Path,
    fs: &dyn Fs,
    writer: &dyn Writer,
) -> (Option<PathBuf>, Option<FsError>) {
    let action = Action::Rename {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
    };
    match one(writer, action, &quiet()) {
        Ok(done) if has_name_of(&done.path, to) => (Some(done.path), None),
        Ok(done) => (Some(done.path), Some(FsError::AlreadyExists)),
        // Said to have failed, yet it's there: the disk is right.
        Err(error) if error != FsError::AlreadyExists && !exists(fs, from) && exists(fs, to) => {
            log::warn!("a rename reported as failed was done: {error}");
            (Some(to.to_path_buf()), None)
        }
        Err(error) => (None, Some(error)),
    }
}

/// Gives the items in `made` their old names back, newest first. Those that can't have them are
/// recorded in `changes` and returned: whose step, and where the item is now.
fn put_back(
    made: Vec<Made>,
    writer: &dyn Writer,
    changes: &mut Vec<Change>,
) -> HashMap<usize, PathBuf> {
    let mut stuck: Vec<Made> = Vec::new();
    for done in made.into_iter().rev() {
        let back = Action::Rename {
            from: done.to.clone(),
            to: done.from.clone(),
        };
        match one(writer, back, &quiet()) {
            Ok(now) if has_name_of(&now.path, &done.from) => {}
            // Its old name was taken meanwhile: it has another one.
            Ok(now) => stuck.push(Made {
                to: now.path,
                ..done
            }),
            Err(error) => {
                log::warn!("an item couldn't have its old name back: {error}");
                stuck.push(done);
            }
        }
    }
    // In the order they were made, so undo tries the newest first.
    stuck.reverse();
    let places = stuck.iter().map(|m| (m.step, m.to.clone())).collect();
    changes.extend(stuck.into_iter().map(|m| Change::Moved {
        from: m.from,
        to: m.to,
    }));
    places
}
