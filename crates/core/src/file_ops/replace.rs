//! Replacing an item without ever overwriting it (rules S1, S2, S4).
//!
//! 1. The new item is copied or moved in under a temporary name beside the old one.
//! 2. The old item goes to the Recycle Bin.
//! 3. The new item is renamed to the real name.
//!
//! If step 1 fails or is stopped, the old item was never touched (a part-done copy goes to the
//! Recycle Bin; a part-moved folder is reported, see [`after_failure`]). If step 2 fails (the old file is open in another program, say), step 1 is
//! reversed and the old item stays as it was. If step 3 fails, the old item is brought back from
//! the Recycle Bin and the new one is reported where it waits. Only step 1 (the long part) can
//! be stopped: once the old item is touched, the sequence always finishes or rolls back. At no
//! point is there a half-written file under the real name.

use std::path::Path;

use std::sync::Arc;

use super::plan::{Step, exists};
use super::run::{Outcome, after_failure, change_for, one};
use super::undo::Change;
use super::{Action, Binned, Done, Progress, Writer, names, quiet};
use crate::fs::{Fs, FsError};

/// Replaces what's at the step's target with the step's item; adds what changed to `changes`.
pub(super) fn replace(
    step: &Step,
    fs: &dyn Fs,
    writer: &dyn Writer,
    progress: &Arc<dyn Progress>,
    changes: &mut Vec<Change>,
) -> Outcome {
    let action = &step.action;
    let Some(target) = action.target() else {
        return failed(FsError::NotFound, None);
    };
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return failed(FsError::NotFound, None);
    };
    let Some(temp) = names::first_free(
        |n| names::temporary(name, step.is_folder(), n),
        |n| exists(fs, &dir.join(n)),
    ) else {
        return failed(FsError::AlreadyExists, None);
    };
    let temp = dir.join(temp);

    // 1. Bring the new item in under the temporary name.
    let bring_in = action.retarget(temp);
    let placed = match one(writer, bring_in.clone(), progress) {
        Ok(done) => done.path,
        Err(error) => return after_failure(fs, writer, &bring_in, false, error, changes),
    };

    // 2. The old item goes to the Recycle Bin (unless the user stopped the work just now).
    let recycle = Action::Recycle {
        item: target.to_path_buf(),
    };
    let recycled = if progress.stopped() {
        Err(FsError::Cancelled)
    } else {
        one(writer, recycle.clone(), &quiet())
    };
    let old = match recycled {
        Ok(done) => done,
        Err(error) => {
            let leftover = put_back(writer, action, &placed, changes);
            return match error {
                FsError::Cancelled if leftover.is_none() => Outcome::NotStarted,
                // About the old item, not the one being brought in: say which.
                error @ (FsError::PartlyDeleted(_) | FsError::GoneUnconfirmed) => failed(
                    FsError::Other(format!("trouble with the item already there: {error}")),
                    leftover,
                ),
                error => failed(error, leftover),
            };
        }
    };
    let old_change = change_for(&recycle, &old);

    // 3. The new item takes the real name.
    let rename = Action::Rename {
        from: placed.clone(),
        to: target.to_path_buf(),
    };
    match one(writer, rename, &quiet()) {
        Ok(done) => {
            changes.push(old_change);
            changes.push(arrived(action, &done.path));
            Outcome::Done(done.path)
        }
        Err(error) => {
            // The new item waits under the temporary name; bring the old one back.
            let back = if let Binned::Id(bin_id) = &old.bin {
                let restore = Action::Restore {
                    bin_id: bin_id.clone(),
                    to: target.to_path_buf(),
                };
                one(writer, restore, &quiet()).is_ok()
            } else {
                false
            };
            if !back {
                changes.push(old_change);
            }
            changes.push(arrived(action, &placed));
            failed(error, Some(placed))
        }
    }
}

fn failed(error: FsError, leftover: Option<std::path::PathBuf>) -> Outcome {
    Outcome::Failed { error, leftover }
}

/// The change of the new item arriving at `path`.
fn arrived(action: &Action, path: &Path) -> Change {
    change_for(&action.retarget(path.to_path_buf()), &Done::at(path))
}

/// After a failed step 2: reverses step 1 (a copy goes to the Recycle Bin, a moved item goes
/// back). If that doesn't work, records where the new item is for undo and returns it.
fn put_back(
    writer: &dyn Writer,
    action: &Action,
    placed: &Path,
    changes: &mut Vec<Change>,
) -> Option<std::path::PathBuf> {
    let reverse = match action {
        Action::Copy { .. } => Some(Action::Recycle {
            item: placed.to_path_buf(),
        }),
        Action::Move { from, .. } => Some(Action::Move {
            from: placed.to_path_buf(),
            to: from.clone(),
        }),
        // A restored item has no earlier place to go back to; it stays.
        _ => None,
    };
    if reverse.is_some_and(|r| one(writer, r, &quiet()).is_ok()) {
        return None;
    }
    changes.push(arrived(action, placed));
    Some(placed.to_path_buf())
}
