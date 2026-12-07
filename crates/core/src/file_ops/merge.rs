//! Merging two folders (the "name already exists" question's **Merge**, Phase 3 task 7).
//!
//! A folder pasted onto a folder of the same name, answered [`Choice::Merge`], is opened up: its
//! step is replaced by one step per item inside it, each going into the folder already there.
//! Those are planned like any other copy or move, so a name clashing inside is a new clash to ask
//! about (and a folder inside can be merged in turn). Nothing is ever overwritten by a merge
//! itself (rule S2).
//!
//! A merging **move** leaves the folder it came from behind, empty; it's added to [`Plan::tidy`]
//! and goes to the Recycle Bin after the steps are done, as long as it's empty by then (an item
//! skipped or failed keeps it there). Undo brings it back before moving its items home (S3).
//!
//! Reads the disk: runs on the worker thread.

use super::plan::{Blocked, Choice, Plan, transfer};
use crate::fs::{Fs, FsError};

/// Opens up every step of `plan` answered "merge". A step that can't be merged (not a folder
/// meeting a folder) is left unanswered, to be asked again; one whose folder can't be read is
/// blocked. The new steps take its place, in the order its folder lists them, unanswered.
pub fn merge(plan: &mut Plan, fs: &dyn Fs) {
    let mut i = 0;
    while i < plan.steps.len() {
        let step = &mut plan.steps[i];
        if step.choice != Some(Choice::Merge) {
            i += 1;
            continue;
        }
        if !step.can_merge() {
            step.choice = None;
            i += 1;
            continue;
        }
        let (Some(from), Some(into)) = (step.action.source(), step.action.target()) else {
            step.choice = None;
            i += 1;
            continue;
        };
        let (from, into) = (from.to_path_buf(), into.to_path_buf());
        let moving = matches!(step.action, super::Action::Move { .. });
        let inside = match fs.read_dir(&from) {
            Ok(entries) => entries.iter().map(|e| e.path_in(&from)).collect::<Vec<_>>(),
            Err(FsError::NotFound) => {
                step.blocked = Some(Blocked::Missing);
                i += 1;
                continue;
            }
            Err(e) => {
                step.blocked = Some(Blocked::Unreadable(e));
                i += 1;
                continue;
            }
        };
        match transfer(&inside, &into, moving, fs) {
            Ok(steps) => {
                let count = steps.len();
                plan.steps.splice(i..=i, steps);
                // What's left of an extraction is Shile's own temporary folder, cleared by Shile.
                if moving && !plan.kind.brings_in() {
                    plan.tidy.push(from);
                }
                // The new steps are unanswered: none of them is merged in this pass.
                i += count;
            }
            // The folder already there couldn't be read (or has gone since).
            Err(e) => {
                plan.steps[i].blocked = Some(Blocked::Unreadable(e));
                i += 1;
            }
        }
    }
}
