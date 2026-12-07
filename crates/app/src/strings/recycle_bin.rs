//! The Recycle Bin view's text (Phase 3 task 11; see `crate::recycle_bin`) and its sidebar button.

use shile_core::format;

/// Its name: tab, breadcrumb, Back / Forward menus.
pub const TITLE: &str = "Recycle Bin";
/// Tooltip of the button at the right of the sidebar's bottom strip.
pub const TOOLTIP_BUTTON: &str = "Recycle Bin: what was deleted, ready to bring back";
/// The same, while the Bin is empty.
pub const TOOLTIP_BUTTON_EMPTY: &str = "Recycle Bin (empty)";

// Column headings.
pub const COLUMN_NAME: &str = "Name";
pub const COLUMN_ORIGINAL_LOCATION: &str = "Original location";
pub const COLUMN_DELETED: &str = "Date deleted";
pub const COLUMN_SIZE: &str = "Size";
pub const COLUMN_TYPE: &str = "Type";
pub const COLUMN_MODIFIED: &str = "Date modified";

/// In the list while the Bin is read for the first time.
pub const READING: &str = "Reading the Recycle Bin\u{2026}";
/// In the list when the Bin has nothing in it.
pub const EMPTY: &str = "The Recycle Bin is empty.";

/// In the list when the filter matches nothing.
pub fn no_match(query: &str) -> String {
    format!("Nothing in the Recycle Bin matches \u{201c}{query}\u{201d}.")
}

/// The status bar: how many items and how much they take ("12 items, 4.2 MB"), with the selection
/// when there is one ("3 of 12 selected, 1.1 MB").
pub fn status(count: usize, size: u64, selected: Option<(usize, u64)>) -> String {
    match selected {
        Some((n, selected_size)) => format!(
            "{} of {} selected, {}",
            format::count(n),
            format::count(count),
            format::size(selected_size)
        ),
        None if count == 1 => format!("1 item, {}", format::size(size)),
        None => format!("{} items, {}", format::count(count), format::size(size)),
    }
}

/// The Restore button (the strip above the list) and menu entry: what it will bring back. With
/// nothing selected it's every item shown (all of them, or those the filter leaves).
pub fn restore_label(selected: usize, shown: usize, filtered: bool) -> String {
    match selected {
        1 => "Restore 1 item".to_owned(),
        n if n > 1 => format!("Restore {} items", format::count(n)),
        // Nothing selected: everything shown. Nothing shown (greyed out then): plain words.
        _ if !filtered || shown == 0 => "Restore all".to_owned(),
        _ => format!("Restore the {} shown", format::count(shown)),
    }
}

/// The Restore button's tooltip.
pub const RESTORE_TOOLTIP: &str =
    "Put them back where they were deleted from (Ctrl+Z sends them back to the Recycle Bin)";

/// The Empty Recycle Bin button's tooltip (task 11c).
pub const EMPTY_TOOLTIP: &str = "Delete everything in the Recycle Bin for good (asks first)";

/// Added to the status bar when some drive's Bin couldn't be read.
pub fn unreadable(drives: &str) -> String {
    format!("Couldn't read the Recycle Bin on {drives}")
}

/// Bin items pasted somewhere as a copy (task 11d).
pub const ONLY_MOVED_OUT: &str = "Items in the Recycle Bin can only be moved out of it (which \
     restores them there), not copied or linked to. Nothing was changed.";
/// Bin items pasted somewhere, but no longer in the Bin (or mixed with other items).
pub const NOT_IN_BIN: &str = "These items couldn't all be found in the Recycle Bin (restored or \
     deleted meanwhile?), so nothing was moved.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_counts_and_sizes() {
        assert_eq!(status(1, 10, None), "1 item, 10 bytes");
        assert_eq!(status(1200, 2048, None), "1,200 items, 2.0 KB");
        assert_eq!(status(12, 0, Some((3, 512))), "3 of 12 selected, 512 bytes");
    }

    #[test]
    fn restore_says_what_it_brings_back() {
        assert_eq!(restore_label(0, 12, false), "Restore all");
        assert_eq!(restore_label(0, 4, true), "Restore the 4 shown");
        assert_eq!(restore_label(0, 1, true), "Restore the 1 shown");
        assert_eq!(restore_label(0, 0, true), "Restore all");
        assert_eq!(restore_label(1, 12, false), "Restore 1 item");
        assert_eq!(restore_label(1200, 1500, true), "Restore 1,200 items");
    }
}
