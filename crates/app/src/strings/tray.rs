//! Text for the collection tray (Phase 6 task 4; see `crate::tray`).

use shile_core::format;

/// The toolbar's button and the right-click menu's entry, while not every selected item is in it.
pub const ADD: &str = "Add to tray";
/// The same, while they all are.
pub const TAKE_OUT: &str = "Take out of tray";

/// The shelf's buttons, and what hovering them says.
pub const COPY_HERE: &str = "Copy here";
pub const COPY_HERE_TIP: &str =
    "Copy everything in the tray into this folder. The tray is kept, to copy it elsewhere too";
pub const MOVE_HERE: &str = "Move here";
pub const MOVE_HERE_TIP: &str = "Move everything in the tray into this folder";
pub const RECYCLE: &str = "Recycle";
pub const RECYCLE_TIP: &str = "Send everything in the tray to the Recycle Bin";
pub const EMPTY: &str = "Empty tray";
pub const EMPTY_TIP: &str = "Take everything out of the tray. The files stay where they are";
/// Hovering a button that can't be used here (and using its key).
pub const NOT_A_FOLDER: &str = "Nothing can be put here. Open a folder first.";
/// Hovering them while the tray's items are being moved or recycled (and using their keys).
pub const BUSY: &str = "The tray's items are being moved or recycled.";
/// Hovering an item's small X.
pub const TAKE_ONE_OUT: &str = "Take out of the tray (the item stays where it is)";

/// Caption while files are dragged over the shelf.
pub const DROP: &str = "Add to tray";
/// Items dragged out of an archive onto the shelf.
pub const PACKED: &str = "Items inside an archive can't go in the tray. Extract them first.";
/// Some items' names can't be held, or they're whole drives.
pub const NOT_ADDED: &str = "Some items can't go in the tray: whole drives, items in the Recycle \
     Bin, or names with characters Shile can't show.";
/// The tray's items are all in the folder already.
pub const ALL_HERE: &str = "Everything in the tray is already in this folder.";
/// Copy, move or recycle with an empty tray (from the keyboard).
pub const NOTHING_IN_IT: &str =
    "The tray is empty. Select files or folders, then choose “Add to tray”.";

/// "3 items"
fn items(n: usize) -> String {
    match n {
        1 => "1 item".to_owned(),
        n => format!("{} items", format::count(n)),
    }
}

/// The shelf's heading.
pub fn heading(n: usize) -> String {
    format!("Tray · {}", items(n))
}

/// After the items drawn, when there are too many to draw them all.
pub fn more(n: usize) -> String {
    format!("and {} more", format::count(n))
}

/// The tray is full: `left_out` items had no room.
pub fn full(left_out: usize) -> String {
    format!(
        "The tray holds {} items at most. {} had no room.",
        format::count(shile_core::tray::MAX_ITEMS),
        items(left_out)
    )
}

/// The tray's items went to the Recycle Bin.
pub fn recycled(n: usize) -> String {
    let them = if n == 1 { "it" } else { "them" };
    format!(
        "{} sent to the Recycle Bin. Ctrl+Z brings {them} back.",
        items(n)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_worded() {
        assert_eq!(heading(1), "Tray · 1 item");
        assert_eq!(heading(1200), "Tray · 1,200 items");
        assert!(recycled(1).ends_with("brings it back."));
        assert!(recycled(2).starts_with("2 items sent"));
        assert!(full(3).contains("10,000") && full(3).contains("3 items"));
    }
}
