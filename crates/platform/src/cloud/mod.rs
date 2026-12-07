//! What Windows says about items a cloud service keeps (OneDrive, Proton Drive, iCloud…; Phase 7
//! task 4), read from a folder's listing alone: no file is opened, and the service isn't asked.
//!
//! Windows hides most of this from ordinary programs, so that they treat online files as any other.
//! [`Seen`] lifts that for one thread while it reads a listing ([`crate::listing`]), and puts it
//! back after. What a listing record then means is worked out by Windows' own function.

#[cfg(test)]
#[path = "../../tests/support/pretend_cloud.rs"]
mod pretend;
#[cfg(test)]
mod tests;

use shile_core::cloud::CloudStatus;
use windows::Wdk::Storage::FileSystem::RtlSetThreadPlaceholderCompatibilityMode;
use windows::Win32::Storage::CloudFilters::{
    CF_PLACEHOLDER_STATE, CF_PLACEHOLDER_STATE_IN_SYNC, CF_PLACEHOLDER_STATE_INVALID,
    CF_PLACEHOLDER_STATE_PARTIAL, CF_PLACEHOLDER_STATE_PLACEHOLDER, CF_PLACEHOLDER_STATE_SYNC_ROOT,
    CfGetPlaceholderStateFromAttributeTag,
};

/// `FILE_ATTRIBUTE_OFFLINE`: the data was moved to offline storage.
const OFFLINE: u32 = 0x0000_1000;
/// `FILE_ATTRIBUTE_RECALL_ON_OPEN`: opening it fetches it from elsewhere.
const RECALL_ON_OPEN: u32 = 0x0004_0000;
/// `FILE_ATTRIBUTE_PINNED`: always kept on this PC.
const PINNED: u32 = 0x0008_0000;
/// `FILE_ATTRIBUTE_UNPINNED`: its space may be freed (with [`PINNED`]: left out of the cloud).
const UNPINNED: u32 = 0x0010_0000;
/// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`: reading it fetches it (cloud online-only files).
const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
/// `PHCM_EXPOSE_PLACEHOLDERS`: a program is told everything about cloud items.
const EXPOSE: i8 = 2;

/// While this lives, Windows tells this thread everything about the cloud items it lists.
pub(crate) struct Seen {
    before: i8,
    /// It's about this thread, so it can't move to another.
    _here: std::marker::PhantomData<*const ()>,
}

impl Seen {
    pub(crate) fn new() -> Self {
        // SAFETY: changes only what this thread is told; there are no pointers.
        let before = unsafe { RtlSetThreadPlaceholderCompatibilityMode(EXPOSE) };
        Self {
            before,
            _here: std::marker::PhantomData,
        }
    }
}

impl Drop for Seen {
    fn drop(&mut self) {
        // A negative answer was an error: nothing was changed.
        if self.before >= 0 {
            // SAFETY: as in `new`; the value is the one Windows gave there.
            unsafe { RtlSetThreadPlaceholderCompatibilityMode(self.before) };
        }
    }
}

/// Whether an item with these attributes has its contents elsewhere, so reading it fetches them.
pub(crate) fn is_online_only(attributes: u32) -> bool {
    attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

/// Where the item with these attributes and reparse `tag` (0 without one) stands; `None` if no cloud
/// service keeps it, and for a cloud drive itself (it has no state of its own).
pub(crate) fn status(attributes: u32, tag: u32) -> Option<CloudStatus> {
    if tag == 0 {
        return None; // Nearly everything.
    }
    // SAFETY: works on the two numbers alone.
    let state = unsafe { CfGetPlaceholderStateFromAttributeTag(attributes, tag) };
    let has = |flag: CF_PLACEHOLDER_STATE| state.0 & flag.0 != 0;
    if state == CF_PLACEHOLDER_STATE_INVALID
        || !has(CF_PLACEHOLDER_STATE_PLACEHOLDER)
        || has(CF_PLACEHOLDER_STATE_SYNC_ROOT)
        || attributes & (PINNED | UNPINNED) == PINNED | UNPINNED
    {
        return None;
    }
    let online = is_online_only(attributes) || has(CF_PLACEHOLDER_STATE_PARTIAL);
    let kept = attributes & PINNED != 0;
    Some(match (has(CF_PLACEHOLDER_STATE_IN_SYNC), online, kept) {
        (false, _, _) => CloudStatus::Waiting,
        // To be kept here, but not here yet.
        (true, true, true) => CloudStatus::Waiting,
        (true, true, false) => CloudStatus::OnlineOnly,
        (true, false, true) => CloudStatus::AlwaysKept,
        (true, false, false) => CloudStatus::OnThisPc,
    })
}
