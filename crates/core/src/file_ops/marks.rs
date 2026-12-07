//! Planning changes made to an item where it is (Phase 4 task 6b, the Properties card): turning
//! its Read-only or Hidden mark on or off ([`Mark`]), and unblocking a downloaded file (taking
//! away Windows' "downloaded from the internet" note, [`crate::download_note`]).
//!
//! Nothing is copied, moved or replaced, and a file's contents are never touched. Each step
//! remembers what it needs to be undone: a mark is turned back; an unblocked file gets back
//! exactly the note it had, and only if it has none by then (a note is never replaced, S2).
//!
//! An item already that way (the mark already on, the file not blocked) gets no step's work: it's
//! [`Blocked::AlreadySo`], when planning and again just before running ([`still_needed`]).

use std::path::{Path, PathBuf};

use super::Action;
use super::plan::{Blocked, Step, look};
use crate::download_note;
use crate::entry::Attributes;
use crate::fs::{Fs, FsError};

/// A mark the user can turn on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    /// The file can't be changed until the mark is taken off.
    ReadOnly,
    /// The item isn't listed unless hidden items are shown.
    Hidden,
}

impl Mark {
    /// Whether this mark is on in `attributes`.
    pub fn is_on(self, attributes: Attributes) -> bool {
        match self {
            Self::ReadOnly => attributes.readonly,
            Self::Hidden => attributes.hidden,
        }
    }

    /// `attributes` with this mark turned `on` or off (everything else as it was).
    #[must_use]
    pub fn set(self, mut attributes: Attributes, on: bool) -> Attributes {
        match self {
            Self::ReadOnly => attributes.readonly = on,
            Self::Hidden => attributes.hidden = on,
        }
        attributes
    }
}

/// One step per item: turn `mark` on (or off).
pub(super) fn set_mark(items: &[PathBuf], mark: Mark, on: bool, fs: &dyn Fs) -> Vec<Step> {
    items
        .iter()
        .map(|item| {
            let action = Action::SetMark {
                item: item.clone(),
                mark,
                on,
            };
            let mut step = Step::ready(action, None);
            match look(fs, item) {
                Ok(entry) if mark.is_on(entry.attributes) == on => {
                    step.blocked = Some(Blocked::AlreadySo);
                }
                Ok(_) => {}
                Err(why) => step.blocked = Some(why),
            }
            step
        })
        .collect()
}

/// One step per file: take its "downloaded from the internet" note away, keeping the note in the
/// step for undo. A file without a blocking note is already unblocked.
pub(super) fn unblock(items: &[PathBuf], fs: &dyn Fs) -> Vec<Step> {
    items
        .iter()
        .map(|item| {
            let blocked = |why| {
                let action = Action::Unblock {
                    item: item.clone(),
                    note: Vec::new(),
                };
                Step {
                    blocked: Some(why),
                    ..Step::ready(action, None)
                }
            };
            if let Err(why) = look(fs, item) {
                return blocked(why);
            }
            match fs.download_note(item) {
                Ok(Some(note)) if download_note::blocks(&note) => Step::ready(
                    Action::Unblock {
                        item: item.clone(),
                        note,
                    },
                    None,
                ),
                Ok(_) => blocked(Blocked::AlreadySo),
                Err(e) => blocked(Blocked::Unreadable(e)),
            }
        })
        .collect()
}

/// For an in-place action, whether it still has something to do just before running (`None`:
/// go ahead), else why not. Things may have changed since planning: the mark turned by another
/// program, the note taken away, or (for undo) a new note given since, which is never replaced.
pub(super) fn still_needed(action: &Action, fs: &dyn Fs) -> Option<Blocked> {
    let note = |item: &Path| match fs.download_note(item) {
        Ok(note) => Ok(note),
        Err(FsError::NotFound) => Err(Blocked::Missing),
        Err(e) => Err(Blocked::Unreadable(e)),
    };
    match action {
        Action::SetMark { item, mark, on } => match look(fs, item) {
            Ok(entry) if mark.is_on(entry.attributes) == *on => Some(Blocked::AlreadySo),
            Ok(_) => None,
            Err(why) => Some(why),
        },
        // Only the note planned is taken away: it's the one undo puts back.
        Action::Unblock {
            item,
            note: planned,
        } => match note(item) {
            Ok(Some(now)) if now == *planned => None,
            Ok(Some(_)) => Some(Blocked::Unreadable(FsError::Other(
                "its download note changed meanwhile".to_owned(),
            ))),
            Ok(None) => Some(Blocked::AlreadySo),
            Err(why) => Some(why),
        },
        Action::Block { item, .. } => match note(item) {
            Ok(None) => None,
            // It has a note again (downloaded again, say): that one stays.
            Ok(Some(_)) => Some(Blocked::AlreadySo),
            Err(why) => Some(why),
        },
        _ => None,
    }
}
