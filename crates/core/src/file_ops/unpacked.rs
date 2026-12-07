//! Bringing in what was unpacked from an archive (Phase 6 task 2b), or a newly made archive (2c).
//!
//! Shile unpacks (or packs) into a temporary folder of its own inside the folder the items go into
//! ([`staging_name`], [`packing_name`]), so nothing half-written is ever under a real name (rule S4). Once all of it
//! is there, this moves the items in like any other move: a name already taken is asked about
//! (rule S2), and a replaced item goes to the Recycle Bin.
//!
//! To the user they're **new items**, not moved ones ([`as_new_items`]): undo sends them to the
//! Recycle Bin (rule S3), never back to the temporary folder, which is gone by then. Redo brings
//! them back from the Bin.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::Action;
use super::plan::{Choice, Step, transfer};
use super::undo::{Change, Record};
use crate::fs::{Fs, FsError};

/// The name of a temporary folder to unpack into; `unique` tells it from any other. It's plain
/// about what it is, in case a power cut ever leaves one behind.
pub fn staging_name(unique: u64) -> String {
    format!("Shile is extracting (temporary {unique:x})")
}

/// The same, for making an archive in.
pub fn packing_name(unique: u64) -> String {
    format!("Shile is compressing (temporary {unique:x})")
}

/// One move per item in `staged`.
pub(super) fn bring_in(
    staged: &Path,
    names: &[OsString],
    dest: &Path,
    new_folder: bool,
    fs: &dyn Fs,
) -> Result<Vec<Step>, FsError> {
    let items: Vec<PathBuf> = names.iter().map(|name| staged.join(name)).collect();
    let mut steps = transfer(&items, dest, true, fs)?;
    if new_folder {
        for step in &mut steps {
            step.choice = Some(Choice::KeepBoth);
        }
    }
    Ok(steps)
}

/// Words the record of these moves as new items. Their redo steps bring them back from
/// the Recycle Bin, once undo has put them there ([`Record::after_undo`] fills in where).
pub(super) fn as_new_items(record: &mut Record) {
    for change in &mut record.changes {
        if let Change::Moved { to, .. } = change {
            *change = Change::Created(to.clone());
        }
    }
    for step in &mut record.redo.steps {
        if let Action::Move { to, .. } = &step.action {
            step.action = Action::Restore {
                bin_id: String::new(),
                to: to.clone(),
            };
        }
    }
}
