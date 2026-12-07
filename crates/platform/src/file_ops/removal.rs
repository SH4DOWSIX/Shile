//! What became of an item that was to be removed (sent to the Recycle Bin, or deleted for good),
//! from what Windows reported and what's on the disk.
//!
//! Windows' reports alone don't say it. It deletes a folder for good by emptying it: it reports
//! the folder once, as "not handled yet", then each item inside, and never the folder again. That
//! happens for a recycle too: where an item is too big for the Recycle Bin, Windows asks, and
//! deletes it for good if the user says yes. So the disk is asked whether the item is gone.

use std::io::ErrorKind;
use std::path::Path;

use shile_core::FsError;
use shile_core::file_ops::Done;

use super::sink::Slot;

/// How removing `item` ended; `None` if Windows never began on it. `recycling`: it was to go to
/// the Recycle Bin. `stopped`: the user stopped the work. `run_error`: what the run ended with.
pub(super) fn ended(
    slot: &Slot,
    item: &Path,
    recycling: bool,
    stopped: bool,
    run_error: Option<&FsError>,
) -> Option<Result<Done, FsError>> {
    if let Some(Ok(_)) = &slot.result {
        return slot.result.clone();
    }
    let began = slot.started || slot.inner || slot.result.is_some();
    if !began {
        // Never reported, so the disk decides first (`shell::evident`).
        return (stopped && !is_gone(item)).then_some(Err(FsError::Cancelled));
    }
    if is_gone(item) {
        if slot.emptying {
            // Emptied where it was, so deleted for good, never in the Recycle Bin.
            return Some(Ok(Done::at(item)));
        }
        if slot.result.is_none() {
            return Some(if recycling {
                Err(FsError::GoneUnconfirmed)
            } else {
                Ok(Done::at(item))
            });
        }
    }
    let reported = match &slot.result {
        Some(Err(e)) => Some(e.clone()),
        _ => slot.inner_error.clone(),
    };
    let why = reported
        .or_else(|| stopped.then_some(FsError::Cancelled))
        .or_else(|| run_error.cloned())
        .unwrap_or_else(|| FsError::Other("Windows didn't finish it".to_owned()));
    Some(Err(if slot.removed_inside {
        FsError::PartlyDeleted(Box::new(why))
    } else if why == FsError::Cancelled && slot.inner {
        FsError::Interrupted
    } else {
        why
    }))
}

/// Whether the item is really gone: it isn't found, though its drive is still there (a drive
/// pulled out mid-way takes its items out of sight, not away).
pub(super) fn is_gone(item: &Path) -> bool {
    let missing = matches!(item.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound);
    missing
        && item
            .ancestors()
            .last()
            .is_some_and(|root| root.metadata().is_ok())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shile_core::file_ops::Binned;

    use super::*;

    /// A folder still there, and the path of one that isn't.
    fn places() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let gone = dir.path().join("gone");
        (dir, gone)
    }

    /// A folder Windows took on to empty.
    fn emptying() -> Slot {
        Slot {
            started: true,
            emptying: true,
            inner: true,
            ..Slot::default()
        }
    }

    /// The owner's report (2026-12-07): too big for the Bin, deleted for good after a yes.
    #[test]
    fn an_emptied_folder_thats_gone_was_deleted_for_good() {
        let (_dir, gone) = places();
        let result = ended(&emptying(), &gone, true, false, None);
        let Some(Ok(done)) = result else {
            panic!("{result:?}");
        };
        assert_eq!(done.bin, Binned::No);
    }

    #[test]
    fn a_part_emptied_folder_says_so_and_why() {
        let (dir, _) = places();
        let mut slot = emptying();
        slot.removed_inside = true;
        slot.inner_error = Some(FsError::InUse);
        assert_eq!(
            ended(&slot, dir.path(), true, false, None),
            Some(Err(FsError::PartlyDeleted(Box::new(FsError::InUse))))
        );
        // Stopped by the user part-way.
        slot.inner_error = None;
        assert_eq!(
            ended(&slot, dir.path(), false, true, None),
            Some(Err(FsError::PartlyDeleted(Box::new(FsError::Cancelled))))
        );
        // Nothing inside it went: just the reason.
        slot.removed_inside = false;
        slot.inner_error = Some(FsError::InUse);
        assert_eq!(
            ended(&slot, dir.path(), true, false, None),
            Some(Err(FsError::InUse))
        );
    }

    #[test]
    fn a_silent_recycle_is_never_called_recycled_or_deleted() {
        let (dir, gone) = places();
        let slot = Slot {
            started: true,
            ..Slot::default()
        };
        assert_eq!(
            ended(&slot, &gone, true, false, None),
            Some(Err(FsError::GoneUnconfirmed))
        );
        assert_eq!(
            ended(&slot, &gone, false, false, None),
            Some(Ok(Done::at(&gone)))
        );
        assert!(matches!(
            ended(&slot, dir.path(), true, false, None),
            Some(Err(FsError::Other(_)))
        ));
    }

    #[test]
    fn one_never_begun_can_be_tried_again() {
        let (dir, _) = places();
        let slot = Slot::default();
        assert_eq!(ended(&slot, dir.path(), true, false, None), None);
        assert_eq!(
            ended(&slot, dir.path(), true, true, None),
            Some(Err(FsError::Cancelled))
        );
    }

    #[test]
    fn a_drive_that_went_away_didnt_lose_its_items() {
        let free = ('A'..='Z')
            .map(|letter| PathBuf::from(format!(r"{letter}:\")))
            .find(|root| root.metadata().is_err());
        if let Some(root) = free {
            assert!(!is_gone(&root.join("folder")));
        }
    }
}
