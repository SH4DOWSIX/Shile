//! File operations: how Shile changes files, safely (docs/PLAN.md §3, rules S1–S4).
//!
//! Every change goes through the same three stages, all plain logic tested on the fake file
//! system:
//!
//! 1. [`plan`]: a [`Request`] (copy these here, rename this…) becomes a [`Plan`], one [`Step`] per
//!    item, with anything that can't be done ([`Blocked`]) and every name that's already taken
//!    found in advance, so the user can choose replace / skip / keep both ([`Choice`]).
//! 2. [`run`]: carries out the plan through a [`Writer`] (Windows' own engine in the app, the
//!    fake file system in tests). It **never overwrites**: "replace" puts the new item in place
//!    under a temporary name, sends the old one to the Recycle Bin, then renames. It reports what
//!    happened to every item ([`Report`]) and records the changes for undo.
//! 3. [`undo`]: turns that record back into a plan that reverses it, and keeps the undo / redo
//!    [`History`].
//!
//! - Shortcuts ([`Request::Shortcuts`]) are planned like new items: each gets a free name
//!   ("report.pdf - Shortcut.lnk"), and undo sends them to the Recycle Bin.
//! - [`marks`]: plans turning an item's Read-only / Hidden marks on or off, and unblocking
//!   downloaded files (taking away Windows' "downloaded from the internet" note). These change an
//!   item where it is; undo turns the mark back, or puts back exactly the note it had.
//! - [`restore`]: plans bringing items back from the Recycle Bin (folders gone since made again).
//! - [`purge`]: plans deleting items in the Recycle Bin for good (emptying it, too).
//! - [`rename_many`]: plans a batch rename (names the items take from each other included);
//!   [`swap`] carries out names going round in a circle.
//! - [`unpacked`]: brings in what was unpacked from an archive, as new items.
//! - [`copy_each`]: plans copies that go into a folder each (comparing two folders).
//! - [`verify`]: compares finished copies with their originals (a setting, off at first).
//! - [`merge`]: opens up a folder answered "merge" into steps for what's inside it.
//! - [`queue`]: which operations may run now (one queue per destination drive).
//! - [`pace`]: how far along an operation is, its speed and the time it has left.
//! - [`names`]: valid Windows names, "keep both" names and free names.
//! - [`paths`]: comparing paths the way Windows does.

mod copy_each;
pub mod marks;
pub mod merge;
pub mod names;
pub mod pace;
pub mod paths;
pub mod plan;
mod purge;
pub mod queue;
mod rename_many;
mod replace;
mod restore;
pub mod run;
mod swap;
pub mod undo;
pub mod unpacked;
pub mod verify;

#[cfg(test)]
mod copy_each_tests;
#[cfg(test)]
mod marks_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod new_folder_tests;
#[cfg(test)]
mod partial_tests;
#[cfg(test)]
mod plan_tests;
#[cfg(test)]
mod purge_tests;
#[cfg(test)]
mod rename_many_tests;
#[cfg(test)]
mod restore_tests;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod shortcut_tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod unpacked_tests;
#[cfg(test)]
mod verify_tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::fs::FsError;
use crate::measure::Measured;

pub use marks::Mark;
pub use merge::merge;
pub use plan::{Blocked, Choice, Kind, Plan, Request, Step, plan};
pub use run::{Outcome, Report, Skip, run};
pub use undo::{Change, History, Record};
pub use verify::{Checked, verify};

/// One change a [`Writer`] makes. Every target is a full path; none of them may replace an item
/// that's already there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Copy the item at `from` (a folder with everything in it) to `to`.
    Copy { from: PathBuf, to: PathBuf },
    /// Move the item at `from` to `to` (a different folder, perhaps on another drive).
    Move { from: PathBuf, to: PathBuf },
    /// Give the item at `from` the name at the end of `to` (same folder).
    Rename { from: PathBuf, to: PathBuf },
    /// Create an empty folder at `at`.
    NewFolder { at: PathBuf },
    /// Create an empty file at `at`.
    NewFile { at: PathBuf },
    /// Send the item to the Recycle Bin.
    Recycle { item: PathBuf },
    /// Delete the item for good (only ever from an explicit, confirmed "Delete permanently",
    /// rule S1).
    Delete { item: PathBuf },
    /// Bring an item back from the Recycle Bin to `to`.
    Restore { bin_id: String, to: PathBuf },
    /// Delete an item that's in the Recycle Bin for good, with Windows' record of it (only ever
    /// after the user confirmed it, rule S1).
    Purge { bin_id: String },
    /// Make a shortcut (a `.lnk` file) at `at` that leads to the item at `leads_to`, which is
    /// only read, never changed.
    NewShortcut { at: PathBuf, leads_to: PathBuf },
    /// Turn one of the item's marks on or off, leaving its other attributes and its contents
    /// exactly as they are.
    SetMark { item: PathBuf, mark: Mark, on: bool },
    /// Take away the file's "downloaded from the internet" note (unblock it). `note` is the note
    /// as planned, kept so undo can put it back; the file's contents are never touched.
    Unblock { item: PathBuf, note: Vec<u8> },
    /// Give the file this "downloaded from the internet" note again (undoing an unblock). Never
    /// replaces a note that's there.
    Block { item: PathBuf, note: Vec<u8> },
}

impl Action {
    /// The path this action creates, if it creates one (what a clash is checked against).
    pub fn target(&self) -> Option<&Path> {
        match self {
            Self::Copy { to, .. }
            | Self::Move { to, .. }
            | Self::Rename { to, .. }
            | Self::Restore { to, .. } => Some(to),
            Self::NewFolder { at } | Self::NewFile { at } | Self::NewShortcut { at, .. } => {
                Some(at)
            }
            Self::Recycle { .. }
            | Self::Delete { .. }
            | Self::Purge { .. }
            | Self::SetMark { .. }
            | Self::Unblock { .. }
            | Self::Block { .. } => None,
        }
    }

    /// The item this action changes where it is (its marks or its download note), if that's
    /// what it does. Such an item stays put: it's neither a [`Self::source`] (nothing leaves it)
    /// nor a [`Self::target`] (nothing new appears).
    pub fn in_place(&self) -> Option<&Path> {
        match self {
            Self::SetMark { item, .. } | Self::Unblock { item, .. } | Self::Block { item, .. } => {
                Some(item)
            }
            _ => None,
        }
    }

    /// The existing item this action works on (copies, moves, renames or removes), if any. A
    /// shortcut's item isn't one: it's left exactly as it is.
    pub fn source(&self) -> Option<&Path> {
        match self {
            Self::Copy { from, .. } | Self::Move { from, .. } | Self::Rename { from, .. } => {
                Some(from)
            }
            Self::Recycle { item } | Self::Delete { item } => Some(item),
            Self::NewFolder { .. }
            | Self::NewFile { .. }
            | Self::Restore { .. }
            | Self::Purge { .. }
            | Self::NewShortcut { .. }
            | Self::SetMark { .. }
            | Self::Unblock { .. }
            | Self::Block { .. } => None,
        }
    }

    /// The same action aimed at `target` instead (for "keep both" names and temporary names).
    /// Actions without a target are returned unchanged.
    #[must_use]
    pub fn retarget(&self, target: PathBuf) -> Self {
        match self.clone() {
            Self::Copy { from, .. } => Self::Copy { from, to: target },
            Self::Move { from, .. } => Self::Move { from, to: target },
            Self::Rename { from, .. } => Self::Rename { from, to: target },
            Self::NewFolder { .. } => Self::NewFolder { at: target },
            Self::NewFile { .. } => Self::NewFile { at: target },
            Self::Restore { bin_id, .. } => Self::Restore { bin_id, to: target },
            Self::NewShortcut { leads_to, .. } => Self::NewShortcut {
                at: target,
                leads_to,
            },
            other @ (Self::Recycle { .. }
            | Self::Delete { .. }
            | Self::Purge { .. }
            | Self::SetMark { .. }
            | Self::Unblock { .. }
            | Self::Block { .. }) => other,
        }
    }
}

/// What a [`Writer`] did with one action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// Where the item is now: the target (which may carry a different name if the writer had to
    /// pick a free one), or, for a recycle or delete, where it was.
    pub path: PathBuf,
    /// For a recycle: where the item went.
    pub bin: Binned,
}

impl Done {
    /// Done, with the item now at `path` (nothing went to the Recycle Bin).
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            bin: Binned::No,
        }
    }
}

/// Where a recycled item went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Binned {
    /// Nothing went to the Recycle Bin: not a recycle, or the item couldn't go there (too big for
    /// it, or no Bin there) and was deleted for good instead (only ever after asking the user).
    #[default]
    No,
    /// In the Recycle Bin, found again by this id.
    Id(String),
    /// In the Recycle Bin, but Windows didn't say where, so Shile can't bring it back by itself
    /// (the user still can, from the Recycle Bin).
    Unknown,
}

/// Carries out actions: Windows' own engine in the app, the fake file system in tests.
///
/// The contract every writer keeps:
/// - It **never replaces** an existing item. If a target is taken, it either fails that action
///   with [`FsError::AlreadyExists`] or picks a free name and reports it in [`Done::path`].
/// - It returns one result per action, in order. Actions it didn't get to because the user
///   stopped the work are [`FsError::Cancelled`].
/// - An action stopped or failed after it began may have done part of its work (a folder half
///   copied): whatever it made is at the action's own target, never under another name, and an
///   item stopped part-way through is [`FsError::Interrupted`] (or the error that stopped it). A
///   folder only part deleted for good is [`FsError::PartlyDeleted`].
///   The runner looks at the disk afterwards and tidies up or reports it ([`run`]).
pub trait Writer: Send + Sync {
    /// Carries out `actions`, in order, as one batch.
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>>;
}

/// Hears how the work is going and says whether to stop. Called from the worker thread. Passed
/// around shared (`Arc`), because Windows' engine keeps hold of what reports to it.
pub trait Progress: Send + Sync {
    /// Work started on the item at `path` (shown as "Copying report.pdf").
    fn item(&self, _path: &Path) {}
    /// How much of the current batch is done, in the writer's own units (bytes for copies).
    fn amount(&self, _done: u64, _total: u64) {}
    /// Whether the user asked to stop.
    fn stopped(&self) -> bool {
        false
    }
    /// Waits here for as long as the user has paused the work (returns at once otherwise, and
    /// as soon as they stop it). Called between items and while one is being copied.
    fn hold(&self) {}
    /// The copying is over and checking the copies begins ([`verify`]): this much to go through.
    fn checking(&self, _total: Measured) {}
    /// Checking began on a file of `size` bytes.
    fn check_file(&self, _size: u64) {}
    /// This much of that file is checked.
    fn check_in_file(&self, _bytes: u64) {}
}

/// A [`Progress`] that ignores everything and never stops, ready to pass along.
pub fn quiet() -> Arc<dyn Progress> {
    Arc::new(Quiet)
}

/// A [`Progress`] that ignores everything and never stops.
#[derive(Clone, Copy, Debug, Default)]
pub struct Quiet;

impl Progress for Quiet {}

/// A shared "stop" switch for one operation: the UI sets it, the worker checks it.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A switch that isn't set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the operation to stop as soon as it safely can.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether stopping was asked for.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Progress for CancelToken {
    fn stopped(&self) -> bool {
        self.is_cancelled()
    }
}
