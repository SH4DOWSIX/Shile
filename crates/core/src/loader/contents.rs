//! What a folder view holds: the current folder's entries and loading status, updated only by events
//! from the job it is waiting for.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{LoadEvent, Tagged};
use crate::entry::Entry;
use crate::fs::FsError;
use crate::sort::SortOrder;

/// Where loading stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Still reading (entries so far may already show).
    Loading,
    /// Fully read.
    Ready,
    /// Nothing could be read.
    Failed(FsError),
    /// Reading stopped part-way: the entries shown are incomplete.
    Partial(FsError),
}

/// A folder's entries and status, as shown on screen.
#[derive(Clone, Debug)]
pub struct FolderContents {
    dir: PathBuf,
    order: SortOrder,
    /// The job whose events are accepted; others are stale and ignored.
    generation: u64,
    entries: Arc<[Entry]>,
    status: Status,
    /// Re-reading the same folder: keep showing the old entries until the new listing is complete
    /// (no half-filled list flashing up).
    reloading: bool,
    /// No job is running: the entries are final until something new starts.
    settled: bool,
    /// Grows on every change, so the screen can tell cheaply whether to redraw (docs/PLAN.md §5.3).
    revision: u64,
}

impl FolderContents {
    /// Empty contents, waiting for the job `generation` listing `dir`.
    pub fn start(dir: PathBuf, order: SortOrder, generation: u64) -> Self {
        Self {
            dir,
            order,
            generation,
            entries: Arc::new([]),
            status: Status::Loading,
            reloading: false,
            settled: false,
            revision: 0,
        }
    }

    /// Switches to waiting for a re-sort (job `generation`) in `order`. The current entries stay on
    /// screen until the sorted ones arrive.
    pub fn resorting(&mut self, order: SortOrder, generation: u64) {
        self.order = order;
        self.generation = generation;
        self.settled = false;
        self.revision += 1;
    }

    /// Switches to waiting for live changes to be merged in (job `generation`). The current entries
    /// and status stay on screen until the merged ones arrive.
    pub fn updating(&mut self, generation: u64) {
        self.generation = generation;
        self.settled = false;
    }

    /// Switches to waiting for a re-read of the same folder (job `generation`). The current entries
    /// stay on screen until the complete new listing arrives.
    pub fn reloading(&mut self, generation: u64) {
        self.generation = generation;
        self.status = Status::Loading;
        self.reloading = true;
        self.settled = false;
        self.revision += 1;
    }

    /// Applies an event. Returns whether anything changed; events from other jobs, and anything
    /// arriving after the job finished or was given up on ([`Self::time_out`]), are ignored.
    pub fn apply(&mut self, tagged: Tagged) -> bool {
        if tagged.generation != self.generation || self.settled {
            return false;
        }
        match tagged.event {
            LoadEvent::Progress(entries) => {
                // A late snapshot never replaces a finished result, and a re-read keeps the old
                // entries until it is complete.
                if self.status != Status::Loading || self.reloading {
                    return false;
                }
                self.entries = entries;
            }
            LoadEvent::Done { entries, error } => {
                self.reloading = false;
                self.settled = true;
                self.status = match error {
                    None => Status::Ready,
                    Some(e) if entries.is_empty() => Status::Failed(e),
                    Some(e) => Status::Partial(e),
                };
                self.entries = entries;
            }
        }
        self.revision += 1;
        true
    }

    /// Gives up waiting for job `generation` because it stopped answering (a network share that
    /// went quiet, say). Returns whether anything changed: nothing does if that job already
    /// finished or another one has started.
    ///
    /// - A listing that had sent part of the folder keeps it, marked incomplete (`Partial`).
    /// - A listing with nothing yet, or a re-read of the folder (whose old entries may no longer be
    ///   true), shows as `Failed`, with nothing listed.
    /// - A re-sort or a merge of live changes keeps the list as it was.
    ///
    /// The job itself should be cancelled too (`Loader::cancel`), so it ends when it next can.
    pub fn time_out(&mut self, generation: u64) -> bool {
        if generation != self.generation || self.settled {
            return false;
        }
        self.settled = true;
        if self.status == Status::Loading {
            if self.entries.is_empty() || self.reloading {
                self.entries = Arc::new([]);
                self.status = Status::Failed(FsError::TimedOut);
            } else {
                self.status = Status::Partial(FsError::TimedOut);
            }
        }
        self.reloading = false;
        self.revision += 1;
        true
    }

    /// The folder being shown.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The current sort order.
    pub fn order(&self) -> SortOrder {
        self.order
    }

    /// The entries, sorted. Cheap to clone and hand to the list view.
    pub fn entries(&self) -> &Arc<[Entry]> {
        &self.entries
    }

    /// Where loading stands.
    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Changes whenever the contents change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether no job is running, so the entries are final (live changes are only merged into
    /// settled contents; a merge started earlier would make any running job's result stale).
    pub fn is_settled(&self) -> bool {
        self.settled
    }

    /// The job generation these contents are waiting for.
    pub fn generation(&self) -> u64 {
        self.generation
    }
}
