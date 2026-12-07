//! Text for items a cloud service keeps (Phase 7 task 4): the signs at the end of their names.

use shile_core::cloud::CloudStatus;

/// The detail's label in the preview pane and the Properties card.
pub const DETAIL: &str = "Cloud";

/// A folder's "Contains" detail when its list isn't on this PC yet.
pub const NOT_LISTED: &str = "Online only: open it to see what's in it";

/// Where a file or folder stands, in a few words.
pub fn status(status: CloudStatus, folder: bool) -> &'static str {
    match (status, folder) {
        (CloudStatus::OnlineOnly, false) => "Online only",
        (CloudStatus::OnlineOnly, true) => "Not all on this PC",
        (CloudStatus::OnThisPc, _) => "On this PC",
        (CloudStatus::AlwaysKept, _) => "Always kept on this PC",
        (CloudStatus::Waiting, _) => "Waiting to sync",
    }
}

/// The same on hover, with what it means for opening it.
pub fn tip(status: CloudStatus, folder: bool) -> &'static str {
    match (status, folder) {
        (CloudStatus::OnlineOnly, false) => "Online only: opening it downloads it",
        (CloudStatus::OnlineOnly, true) => "Not everything in this folder is on this PC",
        (CloudStatus::OnThisPc, _) => "On this PC and online",
        _ => self::status(status, folder),
    }
}
