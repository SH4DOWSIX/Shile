//! Planning a delete for good of items in the Recycle Bin (Phase 3 task 11c): the selected ones
//! (Del or Shift+Del in the Bin), or every one (Empty Recycle Bin).
//!
//! Only ever planned after the user confirmed it (rule S1), and only for the items the user saw
//! listed: emptying is never "whatever is in the Bin now", so something another program sends to
//! the Bin while the question is open is never deleted unseen. An item that has left the Bin
//! since (restored, or emptied by another program) fails with "not found" when its turn comes;
//! the rest go ahead. There's no undo: nothing is left to bring back.

use super::Action;
use super::plan::Step;
use crate::recycle_bin::Recycled;

/// One step per item, each deleting it from the Bin for good (with Windows' record of it).
pub(super) fn purge(items: &[Recycled]) -> Vec<Step> {
    items
        .iter()
        .map(|item| {
            let action = Action::Purge {
                bin_id: item.stored.to_string_lossy().into_owned(),
            };
            Step::ready(action, Some(item.entry.clone()))
        })
        .collect()
}
