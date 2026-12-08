//! Bringing a list up to date from the change journal ("Quiet index" task 3) instead of reading the
//! whole drive again.
//!
//! The journal only says *where* something changed ([`Touched`]), so:
//!
//! 1. Each folder in which something changed is listed again and compared with the list; whatever
//!    differs is looked at.
//! 2. Each folder made, moved or renamed is looked at afresh with everything inside it. The listing
//!    alone isn't enough: a folder that took over another's name looks the same in it.
//!
//! The result is a [`ChangeBatch`], applied like changes the watch reports: by looking at the disk,
//! so a change taken in twice does no harm. Anything that can't be placed safely is an error, and
//! the drive is read instead. Folders the list doesn't cover ([`super::build::NOT_READ`]) and
//! online-only ones aren't listed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use super::Facts;
use super::batch::ChangeBatch;
use super::build::{is_inside_not_read, is_not_read_below};
use super::journal::{JournalError, Touched};
use super::live::LiveIndex;
use crate::changes::RawChange;
use crate::entry::{Entry, EntryKind};
use crate::fs::{Fs, FsError};

/// The most journal notes followed: past about this many, reading the drive is as quick (measured,
/// docs/PLAN.md "Quiet index" task 2).
pub const MOST_RECORDS: usize = 100_000;

/// Brings `live` up to date with what was `touched`, as it is on the disk now (read through `fs`).
/// After any error but [`JournalError::Stopped`], `live` is as it was; after that one it may be
/// half done and mustn't be saved.
pub fn catch_up(
    live: &mut LiveIndex,
    touched: &Touched,
    fs: &dyn Fs,
    stop: &AtomicBool,
) -> Result<(), JournalError> {
    let batch = differences(live, touched, fs, stop)?;
    live.apply(&batch, fs, stop);
    if stop.load(Ordering::Relaxed) {
        return Err(JournalError::Stopped);
    }
    Ok(())
}

/// What has to be looked at in `live` after `touched`.
fn differences(
    live: &LiveIndex,
    touched: &Touched,
    fs: &dyn Fs,
    stop: &AtomicBool,
) -> Result<ChangeBatch, JournalError> {
    let mut batch = ChangeBatch::default();
    batch.add(touched.made.iter().cloned().map(RawChange::Added));
    for folder in &touched.folders {
        if stop.load(Ordering::Relaxed) {
            return Err(JournalError::Stopped);
        }
        if batch.overflowed() {
            break;
        }
        batch.add(folder_differences(live, folder, fs)?);
    }
    if batch.overflowed() {
        return Err(JournalError::TooMuch);
    }
    Ok(batch)
}

/// What differs between `folder` (below the root) on the disk and in `live`.
fn folder_differences(
    live: &LiveIndex,
    folder: &str,
    fs: &dyn Fs,
) -> Result<Vec<RawChange>, JournalError> {
    if is_inside_not_read(folder) {
        return Ok(Vec::new());
    }
    let full = live.root().join(folder);
    let mut found = Vec::new();
    if !folder.is_empty() {
        let entry = match fs.metadata(&full) {
            Ok(entry) => entry,
            Err(e) => return cant_look(folder, e),
        };
        match live.known(folder) {
            Some(known) if known.is_dir() && entry.kind == EntryKind::Dir => {
                // Its own date changes with its contents.
                if !same(&entry, known) {
                    found.push(RawChange::Modified(folder.to_owned()));
                }
            }
            // Not known as a folder: looked at with everything inside.
            _ => return Ok(vec![RawChange::Added(folder.to_owned())]),
        }
        if entry.attributes.online_only || is_not_read_below(folder) {
            return Ok(found);
        }
    }
    let listed = match fs.read_dir(&full) {
        Ok(listed) => listed,
        Err(e) => return cant_look(folder, e),
    };
    let at = |name: &str| match folder {
        "" => name.to_owned(),
        _ => format!("{folder}\\{name}"),
    };
    let mut known: HashMap<String, (&str, Facts)> = live
        .contents_of(folder)
        .into_iter()
        .map(|(name, facts)| (name.to_lowercase(), (name, facts)))
        .collect();
    for entry in listed.iter().filter(|e| e.has_exact_name()) {
        match known.remove(&entry.name.to_lowercase()) {
            Some((name, facts)) if name == entry.name => {
                if !same(entry, facts) {
                    found.push(RawChange::Modified(at(name)));
                }
            }
            // New, or only its capitals changed.
            _ => found.push(RawChange::Added(at(&entry.name))),
        }
    }
    found.extend(
        known
            .into_values()
            .map(|(name, _)| RawChange::Removed(at(name))),
    );
    Ok(found)
}

/// Whether the list already has `entry` as it is.
fn same(entry: &Entry, known: Facts) -> bool {
    Facts::of(entry, known.flags.inherited()) == known
}

/// What to do about a `folder` that can't be looked at.
fn cant_look(folder: &str, error: FsError) -> Result<Vec<RawChange>, JournalError> {
    match error {
        // The root not answering doesn't mean everything is gone.
        e if folder.is_empty() => Err(JournalError::Unclear(e.to_string())),
        // Gone or moved just now.
        FsError::NotFound | FsError::NotADirectory => {
            Ok(vec![RawChange::Removed(folder.to_owned())])
        }
        // Reading the drive couldn't list it either.
        FsError::AccessDenied => Ok(Vec::new()),
        e => Err(JournalError::Unclear(e.to_string())),
    }
}

#[cfg(test)]
#[path = "catch_up_tests.rs"]
mod tests;
