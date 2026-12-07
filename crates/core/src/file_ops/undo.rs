//! Undo and redo (rule S3): what an operation changed ([`Record`]), the plan that reverses it,
//! and the history of operations ([`History`]).
//!
//! Undo never loses anything either: a copy or new item is undone by sending it to the Recycle
//! Bin (not deleting it), a move or rename by moving it back (skipped if its old name has been
//! taken since: never overwritten), and a recycle by bringing the item back from the Bin. Only a
//! permanent delete can't be undone, which is why it always asks first (S1). (A recycled item
//! Windows didn't say where it put can't be brought back by Shile either; it waits in the Bin.)
//! Undo runs through the same planner checks as anything else, so an item that's gone since is
//! simply skipped.
//!
//! Marks and download notes are changed where the item is: undo turns a mark back, and puts
//! back exactly the note an unblock took away (never over a note that's there by then).
//!
//! Redo does the same as the first time, to where the items actually went ("keep both" names
//! included), replacing again where it replaced before.

use std::path::{Path, PathBuf};

use super::marks::Mark;
use super::plan::{Kind, Plan, Step};
use super::run::Outcome;
use super::{Action, paths};

/// One change an operation made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A new item appeared here (a copy, a new folder or file).
    Created(PathBuf),
    /// An item was moved or renamed.
    Moved { from: PathBuf, to: PathBuf },
    /// An item went to the Recycle Bin.
    Recycled { from: PathBuf, bin_id: String },
    /// An item went to the Recycle Bin, but Windows didn't say where: Shile can't bring it back
    /// by itself (the user can, from the Recycle Bin).
    RecycledUnfound(PathBuf),
    /// An item came back from the Recycle Bin to here.
    Restored(PathBuf),
    /// An item was deleted for good: this can't be undone.
    Deleted(PathBuf),
    /// A folder a merging move had emptied went away (to the Recycle Bin where Windows didn't
    /// say where, or deleted where there's no Bin): undo makes an empty folder there again, so
    /// the items can go back into it.
    EmptyFolderGone(PathBuf),
    /// A new folder was made and items were moved into it ("Move to new folder"): undo moves
    /// them out, then sends the folder to the Recycle Bin only if it's empty by then (anything
    /// that couldn't go back, or was put there since, stays in it).
    Holder(PathBuf),
    /// One of an item's marks was turned on (or off): undo turns it back.
    Marked { item: PathBuf, mark: Mark, on: bool },
    /// A file's "downloaded from the internet" note was taken away: undo puts back these bytes
    /// (unless it has a note again by then).
    Unblocked { item: PathBuf, note: Vec<u8> },
    /// A file's note was put back (an unblock undone): undo takes it away again.
    Reblocked { item: PathBuf, note: Vec<u8> },
}

/// What one operation changed, and how to do it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// What sort of operation it was.
    pub kind: Kind,
    /// The changes, in the order they were made.
    pub changes: Vec<Change>,
    /// The plan that does the same again (redo).
    pub redo: Plan,
}

impl Record {
    /// Whether anything in this record can be undone.
    pub fn can_undo(&self) -> bool {
        self.changes
            .iter()
            .any(|c| !matches!(c, Change::Deleted(_) | Change::RecycledUnfound(_)))
    }

    /// The plan that reverses this record: each change undone, newest first.
    pub fn undo_plan(&self) -> Plan {
        Plan {
            tidy: self.holders().cloned().collect(),
            ..Plan::new(
                Kind::Undo,
                self.changes.iter().rev().filter_map(reverse).collect(),
            )
        }
    }

    /// This record once its undo has run and made the changes in `undo` (that run's record), so
    /// redo finds things where the undo left them: an item a restore brought back and the undo
    /// sent to the Recycle Bin again is there under a new id, which its redo step now uses.
    #[must_use]
    pub fn after_undo(&self, undo: &Record) -> Self {
        let mut record = self.clone();
        for step in &mut record.redo.steps {
            let Action::Restore { bin_id, to } = &mut step.action else {
                continue;
            };
            let binned_again = undo.changes.iter().find_map(|c| match c {
                Change::Recycled { from, bin_id: now } if paths::same(from, to) => Some(now),
                _ => None,
            });
            if let Some(new_id) = binned_again {
                bin_id.clone_from(new_id);
            }
        }
        // An extracted item that isn't in the Bin (or Windows didn't say where) can't come back.
        record
            .redo
            .steps
            .retain(|s| !matches!(&s.action, Action::Restore { bin_id, .. } if bin_id.is_empty()));
        record
    }

    /// The folders of [`Change::Holder`]s.
    fn holders(&self) -> impl Iterator<Item = &PathBuf> {
        self.changes.iter().filter_map(|c| match c {
            Change::Holder(folder) => Some(folder),
            _ => None,
        })
    }

    /// After [`Self::undo_plan`] ran with `outcomes` (one per step) and reversed only part of
    /// this record: the changes it couldn't reverse, as a record still to undo (`None` when
    /// every change was reversed). Redoing that record later does nothing: its changes were
    /// never undone.
    pub fn not_undone(&self, outcomes: &[Outcome]) -> Option<Self> {
        // The undo plan's steps are the reversible changes, newest first.
        let reversible = self.changes.iter().rev().filter(|c| reverse(c).is_some());
        let mut left: Vec<Change> = reversible
            .zip(outcomes)
            .filter(|(_, outcome)| !matches!(outcome, Outcome::Done(_)))
            .map(|(change, _)| change.clone())
            .collect();
        if left.is_empty() {
            return None;
        }
        left.reverse();
        // Items still in a new folder: it goes too, once they're moved out.
        left.splice(0..0, self.holders().cloned().map(Change::Holder));
        Some(Self {
            kind: self.kind,
            changes: left,
            redo: Plan::new(self.kind, Vec::new()),
        })
    }
}

fn reverse(change: &Change) -> Option<Step> {
    let action = match change {
        Change::Created(path) | Change::Restored(path) => Action::Recycle { item: path.clone() },
        Change::Moved { from, to } => back(to, from),
        Change::Recycled { from, bin_id } => Action::Restore {
            bin_id: bin_id.clone(),
            to: from.clone(),
        },
        Change::EmptyFolderGone(path) => Action::NewFolder { at: path.clone() },
        Change::Marked { item, mark, on } => Action::SetMark {
            item: item.clone(),
            mark: *mark,
            on: !on,
        },
        Change::Unblocked { item, note } => Action::Block {
            item: item.clone(),
            note: note.clone(),
        },
        Change::Reblocked { item, note } => Action::Unblock {
            item: item.clone(),
            note: note.clone(),
        },
        // Tidied away once everything else is undone ([`Record::undo_plan`]).
        Change::Deleted(_) | Change::RecycledUnfound(_) | Change::Holder(_) => return None,
    };
    Some(Step::ready(action, None))
}

/// Moves `now` back to `before`: a rename if it stayed in the same folder.
fn back(now: &Path, before: &Path) -> Action {
    let (from, to) = (now.to_path_buf(), before.to_path_buf());
    if now.parent() == before.parent() {
        Action::Rename { from, to }
    } else {
        Action::Move { from, to }
    }
}

/// The most operations the history keeps.
pub const DEFAULT_LIMIT: usize = 100;

/// Operations that can be undone (newest last) and undone ones that can be redone.
///
/// Running is the caller's job (on the worker): take a record, run its plan, then hand the
/// result back, so the history is never changed while anything is running. An undo or redo that
/// changed nothing is simply not handed back: it drops off the history, so one change that can't
/// be undone any more (its item deleted since) never stands in the way of older ones.
#[derive(Clone, Debug)]
pub struct History {
    undo: Vec<Record>,
    redo: Vec<Record>,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::new(DEFAULT_LIMIT)
    }
}

impl History {
    /// An empty history keeping at most `limit` operations.
    pub fn new(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// Adds a new operation (which ends any redo, as everywhere else). Records with nothing to
    /// undo are left out; one that changed nothing at all (every item failed) leaves the history
    /// exactly as it was.
    pub fn record(&mut self, record: Record) {
        if record.changes.is_empty() {
            return;
        }
        self.redo.clear();
        self.push_undo(record);
    }

    fn push_undo(&mut self, record: Record) {
        if record.can_undo() {
            self.undo.push(record);
            if self.undo.len() > self.limit {
                self.undo.remove(0);
            }
        }
    }

    /// What Ctrl+Z would undo now.
    pub fn next_undo(&self) -> Option<&Record> {
        self.undo.last()
    }

    /// What Ctrl+Y would redo now.
    pub fn next_redo(&self) -> Option<&Record> {
        self.redo.last()
    }

    /// Takes the newest operation to undo: run its [`Record::undo_plan`], then call
    /// [`History::undone`] with it.
    pub fn take_undo(&mut self) -> Option<Record> {
        self.undo.pop()
    }

    /// The operation `record` has been undone: it can be redone now.
    pub fn undone(&mut self, record: Record) {
        self.redo.push(record);
    }

    /// Puts back what an undo couldn't reverse ([`Record::not_undone`]), still to undo; the redo
    /// list stays as it is. Also puts back an operation whose undo never started.
    pub fn keep_undo(&mut self, record: Record) {
        self.push_undo(record);
    }

    /// Takes the newest undone operation: run its `redo` plan, then call [`History::redone`]
    /// with the new record.
    pub fn take_redo(&mut self) -> Option<Record> {
        self.redo.pop()
    }

    /// An operation was done again (redo): it can be undone again, and later redos stay.
    pub fn redone(&mut self, record: Record) {
        self.push_undo(record);
    }
}
