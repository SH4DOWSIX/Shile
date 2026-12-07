//! Text for colour tags (Phase 6 task 3; see `crate::tags`).

use shile_core::format;
use shile_core::tags::Tag;

/// The toolbar's button, and the right-click menu's submenu.
pub const TAG: &str = "Tag";
/// The sidebar's section.
pub const SIDEBAR: &str = "Tags";
/// Takes every tag off the selected items.
pub const CLEAR: &str = "Take all tags off";

/// The name each tag has.
pub fn name(tag: Tag) -> &'static str {
    match tag {
        Tag::Red => "Urgent",
        Tag::Orange => "To do",
        Tag::Yellow => "Waiting",
        Tag::Green => "Done",
        Tag::Blue => "Work",
        Tag::Purple => "Personal",
    }
}

/// The heading of the toolbar button's menu.
pub fn menu_heading(selected: usize) -> String {
    match selected {
        1 => "Tag this item".to_owned(),
        n => format!("Tag {} items", format::count(n)),
    }
}

/// A tag's items as a place (their browser tab, the path field).
pub fn place(name: &str) -> String {
    format!("Tagged “{name}”")
}

/// Hovering a tag in the sidebar.
pub fn sidebar_tooltip(name: &str) -> String {
    format!("Everything tagged “{name}”, from every folder")
}

/// The status bar while a tag's items show; `missing` couldn't be found.
pub fn status(items: usize, missing: usize, still_looking: bool) -> String {
    let mut text = match items {
        0 => "0 items".to_owned(),
        1 => "1 item".to_owned(),
        n => format!("{} items, from every folder", format::count(n)),
    };
    if still_looking {
        text.push_str(" · looking on the network…");
    }
    match missing {
        0 => {}
        1 => text.push_str(" · 1 not found (deleted, or its drive isn't connected)"),
        n => {
            let n = format::count(n);
            text.push_str(&format!(
                " · {n} not found (deleted, or on a drive that isn't connected)"
            ));
        }
    }
    text
}

/// The status bar while only the items matching the filter show.
pub fn filtered(shown: usize, items: usize) -> String {
    format!("{} of {} items", format::count(shown), format::count(items))
}

/// The list while a tag's items are being looked for.
pub const LOOKING: &str = "Looking for the tagged items…";

/// The list when nothing has the tag.
pub fn nothing_tagged(name: &str) -> String {
    format!(
        "Nothing is tagged “{name}”. Select files or folders anywhere, then use the Tag button."
    )
}

/// The list when none of the items with the tag could be found.
pub const NONE_FOUND: &str =
    "None of the tagged items could be found. They may be on a drive that isn't connected.";

/// Paste, or a new item, while a tag's items show.
pub const NOT_A_FOLDER: &str = "These items come from different folders. Open a folder first.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_counts_items_and_those_missing() {
        assert_eq!(status(1, 0, false), "1 item");
        assert_eq!(status(1200, 0, false), "1,200 items, from every folder");
        assert!(status(2, 1, false).contains("1 not found"));
        assert!(status(2, 3, true).contains("looking"));
        assert!(status(2, 3, true).contains("3 not found"));
    }
}
