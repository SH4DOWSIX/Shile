//! Planning a batch rename: many items, each with its own new name, as one operation (one undo).
//!
//! A name may be one another of the items is giving up (1 → 2 while 2 → 3): the steps are put in
//! an order where each name is free by the time it's wanted. Names going round in a circle
//! (1 → 2, 2 → 1) have no such order; the runner does those through a temporary name
//! ([`super::swap`]). A name held by anything that isn't moving away is refused, never replaced
//! (rule S2), and so is everything that was counting on an item which can't be renamed itself.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::plan::{Blocked, Step, exists, look};
use super::{Action, names, paths};
use crate::fs::Fs;

/// A path ready to compare.
type Key = Vec<OsString>;

/// One step per item whose name changes, in an order they can be done in.
pub(super) fn rename_many(items: &[(PathBuf, String)], fs: &dyn Fs) -> Vec<Step> {
    let mut steps: Vec<Step> = items
        .iter()
        .filter(|(item, name)| item.file_name() != Some(OsStr::new(name)))
        .map(|(item, name)| look_at(item, name, fs))
        .collect();
    let keys: Vec<(Key, Key)> = steps.iter().map(ends).collect();

    // An item inside a folder that's being renamed too would be somewhere else by its turn (or
    // by the time it's undone).
    let folders: HashSet<Key> = steps
        .iter()
        .zip(&keys)
        .filter(|(step, _)| step.blocked.is_none() && step.is_folder())
        .map(|(_, (from, _))| from.clone())
        .collect();
    for step in steps.iter_mut().filter(|s| s.blocked.is_none()) {
        if step
            .action
            .source()
            .is_some_and(|s| paths::inside_any(s, &folders))
        {
            step.blocked = Some(Blocked::FolderRenamed);
        }
    }

    // Two items after one name (or one item given two): the first has it.
    let mut wanted: HashSet<&Key> = HashSet::new();
    let mut moving: HashSet<&Key> = HashSet::new();
    for (step, (from, to)) in steps.iter_mut().zip(&keys) {
        if step.blocked.is_none() && !(moving.insert(from) && wanted.insert(to)) {
            step.blocked = Some(Blocked::NameTaken);
        }
    }

    refuse_taken(&mut steps, &keys, fs);
    in_order(steps, &keys)
}

/// The step for one item, blocked if its new name or the item itself is no good.
fn look_at(item: &Path, name: &str, fs: &dyn Fs) -> Step {
    let action = Action::Rename {
        from: item.to_path_buf(),
        to: item.parent().unwrap_or(item).join(name),
    };
    let seen = names::check(name)
        .map_err(Blocked::BadName)
        .and_then(|()| look(fs, item));
    match seen {
        Ok(entry) => Step::ready(action, Some(entry)),
        Err(why) => Step {
            blocked: Some(why),
            ..Step::ready(action, None)
        },
    }
}

/// Where a step's item is and where it goes, ready to compare.
pub(super) fn ends(step: &Step) -> (Key, Key) {
    let key = |path: Option<&Path>| path.map(paths::key).unwrap_or_default();
    (key(step.action.source()), key(step.action.target()))
}

/// Blocks every step whose name is held by something that stays where it is. Blocking one keeps
/// its own name in use, which may block another in turn.
fn refuse_taken(steps: &mut [Step], keys: &[(Key, Key)], fs: &dyn Fs) {
    // The steps that give a name up (one changing only its letter case doesn't).
    let moving: Vec<usize> = (0..steps.len())
        .filter(|&i| steps[i].blocked.is_none() && keys[i].0 != keys[i].1)
        .collect();
    let given_up: HashSet<&Key> = moving.iter().map(|&i| &keys[i].0).collect();
    let wanting: HashMap<&Key, usize> = moving.iter().map(|&i| (&keys[i].1, i)).collect();
    let mut refused: Vec<usize> = moving
        .iter()
        .copied()
        .filter(|&i| {
            let target = steps[i].action.target();
            !given_up.contains(&keys[i].1) && target.is_some_and(|t| exists(fs, t))
        })
        .collect();
    while let Some(i) = refused.pop() {
        let step = &mut steps[i];
        if step.blocked.is_some() {
            continue;
        }
        step.blocked = Some(Blocked::NameTaken);
        step.existing = step.action.target().and_then(|t| fs.metadata(t).ok());
        refused.extend(wanting.get(&keys[i].0));
    }
}

/// `steps` with each one after the step that frees its name; otherwise in the order given.
fn in_order(steps: Vec<Step>, keys: &[(Key, Key)]) -> Vec<Step> {
    let leaving: HashMap<&Key, usize> = (0..steps.len())
        .filter(|&i| steps[i].blocked.is_none())
        .map(|i| (&keys[i].0, i))
        .collect();
    let mut order: Vec<usize> = Vec::with_capacity(steps.len());
    let mut seen = vec![false; steps.len()];
    for first in 0..steps.len() {
        // Follow the names: the item that has this one's new name now, and so on…
        let mut line = Vec::new();
        let mut next = Some(first);
        while let Some(i) = next.filter(|&i| !seen[i]) {
            seen[i] = true;
            line.push(i);
            next = match steps[i].blocked {
                None => leaving.get(&keys[i].1).copied(),
                Some(_) => None,
            };
        }
        // … and do the last of them first.
        order.extend(line.into_iter().rev());
    }
    let mut steps: Vec<Option<Step>> = steps.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| steps[i].take()).collect()
}
