//! One drive's two saved files as the [`super::keeper`] uses them ("Quiet index" tasks 1 and 3): the
//! whole list ([`store`]) and the changes beside it ([`changes_file`]), always as a pair that fits.
//!
//! A new list goes first, then its changes file: what's kept beside it and up to where both are
//! complete ([`Complete`]). If Shile ends in between, the old changes no longer fit and are ignored,
//! and nothing says the new list is complete, so the drive is read. A list that can't be saved
//! leaves the old pair as it was.

use std::path::{Path, PathBuf};

use super::changes_file::{self, Complete};
use super::live::LiveIndex;
use super::saved_file::{Fingerprint, Flush, Saved};
use super::store;

/// A drive's saved list and changes.
pub(super) struct Saver {
    /// The list's file (`None`: nothing is ever saved).
    file: Option<PathBuf>,
    /// What it's called in the log (`C:\`).
    drive: String,
    /// The saved list's fingerprint, if the list in use is the one saved (changes only fit that
    /// one).
    list: Option<Fingerprint>,
    /// The fingerprint of the changes saved beside it since the start, if any.
    changes: Option<Fingerprint>,
    /// Up to where the saved pair is complete.
    complete: Option<Complete>,
    /// How many bytes were written since the start.
    written: u64,
}

impl Saver {
    /// For the list of the drive at `root`, saved at `file`.
    pub fn new(root: &Path, file: Option<PathBuf>) -> Self {
        Self {
            file,
            drive: root.display().to_string(),
            list: None,
            changes: None,
            complete: None,
            written: 0,
        }
    }

    /// The list in use is the one saved, with this fingerprint, complete up to there.
    pub fn loaded(&mut self, list: Fingerprint, complete: Option<Complete>) {
        self.list = Some(list);
        self.complete = complete;
    }

    /// Whether anything is ever saved.
    pub fn saves(&self) -> bool {
        self.file.is_some()
    }

    /// Whether the list in use is the one saved.
    pub fn has_list(&self) -> bool {
        self.list.is_some()
    }

    /// Up to where the saved pair is complete.
    pub fn complete(&self) -> Option<Complete> {
        self.complete
    }

    /// Saves `live`'s list, then what's kept beside it. Gives whether all of it is saved.
    pub fn save_list(&mut self, live: &LiveIndex, complete: Option<Complete>) -> bool {
        let Some(file) = self.file.clone() else {
            return true;
        };
        self.list = None;
        self.changes = None;
        self.complete = None;
        match store::save(live.list(), &file) {
            Ok(saved) => {
                self.list = Some(saved.fingerprint);
                self.count("the whole list", saved);
            }
            Err(e) => {
                log::warn!("index {}: not saved: {e}", self.drive);
                return false;
            }
        }
        if live.changes() > 0 || complete.is_some() {
            return self.save_changes(live, complete, Flush::Wait);
        }
        if let Err(e) = changes_file::remove(&changes_file::file_for(&file)) {
            // They no longer fit the list, so they're ignored if they stay.
            log::warn!("index {}: old changes not removed: {e}", self.drive);
        }
        true
    }

    /// Saves what's kept beside the list in `live`, the saved one, unless the same is saved
    /// already. Gives whether it's saved.
    pub fn save_changes(
        &mut self,
        live: &LiveIndex,
        complete: Option<Complete>,
        flush: Flush,
    ) -> bool {
        let (Some(file), Some(list)) = (&self.file, self.list) else {
            return false;
        };
        let saved = changes_file::encode(live, list, complete).and_then(|bytes| {
            if self.changes == Some(Fingerprint::of(&bytes)) {
                return Ok(None);
            }
            changes_file::save(&bytes, &changes_file::file_for(file), flush).map(Some)
        });
        match saved {
            Ok(None) => true,
            Ok(Some(saved)) => {
                self.changes = Some(saved.fingerprint);
                self.complete = complete;
                self.count(&format!("{} changes", live.changes()), saved);
                true
            }
            Err(e) => {
                log::warn!("index {}: changes not saved: {e}", self.drive);
                false
            }
        }
    }

    fn count(&mut self, what: &str, saved: Saved) {
        self.written += saved.bytes;
        log::info!(
            "index {}: {what} saved ({} bytes; {} since the start)",
            self.drive,
            saved.bytes,
            self.written
        );
    }
}
