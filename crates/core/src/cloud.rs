//! Items kept by a cloud service (OneDrive, Proton Drive, iCloud…): where each one stands (Phase 7
//! task 4). Windows says so with the folder's listing, so nothing is opened to find out.
//!
//! A **folder** is only said to be "on this PC" once everything in it has been looked at: Windows
//! keeps no such word for a folder, and one whose files are all online looks the same as one whose
//! files are all here. Measuring it for the Size column ([`crate::folder_sizes`]) finds out.

use crate::folder_sizes::FolderSize;

/// Where an item in a cloud folder stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CloudStatus {
    /// Its contents aren't on this PC: opening it downloads them. (A folder: not all of it is here.)
    OnlineOnly,
    /// On this PC and online; the service may free up its space.
    OnThisPc,
    /// "Always keep on this device".
    AlwaysKept,
    /// Waiting to be sent or fetched.
    Waiting,
}

/// What to show for an item Windows gives as `status`. `measured`: what measuring found, for a
/// folder.
pub fn shown(
    status: Option<CloudStatus>,
    folder: bool,
    measured: Option<FolderSize>,
) -> Option<CloudStatus> {
    let status = status?;
    if !folder {
        return Some(status);
    }
    let some_online = measured.is_some_and(|m| m.some_online);
    match status {
        CloudStatus::OnThisPc if some_online => Some(CloudStatus::OnlineOnly),
        // Kept on this PC, but not all of it has arrived yet.
        CloudStatus::AlwaysKept if some_online => Some(CloudStatus::Waiting),
        CloudStatus::OnThisPc if measured.is_none_or(|m| m.partial) => None,
        status => Some(status),
    }
}

#[cfg(test)]
mod tests {
    use super::CloudStatus::{AlwaysKept, OnThisPc, OnlineOnly, Waiting};
    use super::*;

    fn measured(some_online: bool, partial: bool) -> Option<FolderSize> {
        Some(FolderSize {
            bytes: 1,
            partial,
            some_online,
        })
    }

    #[test]
    fn files_show_what_windows_says() {
        for status in [OnlineOnly, OnThisPc, AlwaysKept, Waiting] {
            assert_eq!(shown(Some(status), false, None), Some(status));
        }
        assert_eq!(shown(None, false, None), None);
        assert_eq!(shown(None, true, measured(false, false)), None);
    }

    #[test]
    fn a_folder_is_on_this_pc_only_once_everything_in_it_is_seen_to_be() {
        let folder = |status, measured| shown(Some(status), true, measured);
        assert_eq!(folder(OnThisPc, None), None);
        assert_eq!(folder(OnThisPc, measured(false, true)), None);
        assert_eq!(folder(OnThisPc, measured(false, false)), Some(OnThisPc));
        assert_eq!(folder(OnThisPc, measured(true, false)), Some(OnlineOnly));
        assert_eq!(folder(OnlineOnly, None), Some(OnlineOnly));
    }

    #[test]
    fn a_kept_folder_still_arriving_is_waiting() {
        let folder = |measured| shown(Some(AlwaysKept), true, measured);
        assert_eq!(folder(None), Some(AlwaysKept));
        assert_eq!(folder(measured(true, false)), Some(Waiting));
    }
}
