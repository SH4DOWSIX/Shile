//! Planning a restore from the Recycle Bin (Phase 3 task 11b): each item goes back to where it was
//! deleted from, under its original name.
//!
//! - **A name already taken there** is a clash like any other ([`super::Choice`]): Replace (the
//!   item there goes to the Recycle Bin in its place), Keep both ("report (2).pdf") or Skip. It is
//!   never overwritten (rule S2).
//! - **Two items going back to the same place** (a file deleted twice): the later one keeps both.
//! - **A folder that's gone since** is made again first, as Explorer does (each missing level,
//!   outermost first), and the items go into it; if it can't be made, they stay in the Bin. Undo
//!   sends the items back to the Bin and takes such a folder away only once it's empty (it's a
//!   [`super::Change::Holder`]), so nothing put there since is binned by surprise.
//!
//! An item that has left the Bin since (restored or emptied by another program) fails when its
//! turn comes, with "not found"; nothing else is touched.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::Action;
use super::names;
use super::paths;
use super::plan::{Blocked, Step, exists};
use crate::entry::EntryKind;
use crate::fs::Fs;
use crate::recycle_bin::Recycled;

/// The steps that bring `items` back: the folders to make again first, then one restore per item.
pub(super) fn restore(items: &[Recycled], fs: &dyn Fs) -> Vec<Step> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for item in items {
        for missing in missing_levels(&item.original_folder, fs) {
            if !folders.iter().any(|f| paths::same(f, &missing)) {
                folders.push(missing);
            }
        }
    }
    // Outermost first, so each is made inside one that's there by then.
    folders.sort_by_key(|f| f.components().count());

    let mut steps: Vec<Step> = folders
        .iter()
        .map(|at| Step::ready(Action::NewFolder { at: at.clone() }, None))
        .collect();
    // Names this plan will use, so two items can't be given the same one.
    let mut claimed: HashSet<Vec<OsString>> = HashSet::new();
    for item in items {
        let to = item.original_path();
        let action = Action::Restore {
            bin_id: item.stored.to_string_lossy().into_owned(),
            to: to.clone(),
        };
        let mut step = Step::ready(action, Some(item.entry.clone()));
        let folder_is_new = folders
            .iter()
            .any(|f| paths::same(f, &item.original_folder));
        if claimed.contains(&paths::key(&to)) {
            let is_folder = item.entry.kind != EntryKind::File;
            let dir = item.original_folder.as_path();
            let taken = |n: &std::ffi::OsStr| {
                let path = dir.join(n);
                claimed.contains(&paths::key(&path)) || (!folder_is_new && exists(fs, &path))
            };
            match to
                .file_name()
                .and_then(|name| names::free_numbered(name, is_folder, taken))
            {
                Some(other) => step.action = step.action.retarget(dir.join(other)),
                None => step.blocked = Some(Blocked::NameTaken),
            }
        } else if !folder_is_new && exists(fs, &to) {
            step.existing = fs.metadata(&to).ok();
        }
        if let Some(target) = step.action.target() {
            claimed.insert(paths::key(target));
        }
        steps.push(step);
    }
    steps
}

/// The levels of `folder` that aren't there, outermost first (none if it's there). A level Shile
/// can't tell about counts as there (it's never made over something).
fn missing_levels(folder: &Path, fs: &dyn Fs) -> Vec<PathBuf> {
    let mut missing = Vec::new();
    let mut at = Some(folder);
    while let Some(level) = at {
        // A drive's root is never made (its Bin is on that drive, so it's there).
        if level.parent().is_none() || exists(fs, level) {
            break;
        }
        missing.push(level.to_path_buf());
        at = level.parent();
    }
    missing.reverse();
    missing
}
