//! Text of the "name already exists" question (`crate::explorer::clash_question`).

use shile_core::file_ops::Kind;

/// The question's title. `name` is the one clashing item's name (with one clash), `folder` the
/// folder the clashes are in (`None` when they're spread over several).
pub fn title(clashes: usize, total: usize, name: Option<&str>, folder: Option<&str>) -> String {
    match (clashes, name, folder) {
        (1, Some(name), Some(folder)) => format!("“{name}” is already in “{folder}”"),
        (1, Some(name), None) => format!("“{name}” is already there"),
        (_, _, Some(folder)) if clashes == total => {
            format!("All {clashes} names are already in “{folder}”")
        }
        (_, _, Some(folder)) => {
            format!("{clashes} of the {total} names are already in “{folder}”")
        }
        (_, _, None) => format!("{clashes} names are already taken, in several folders"),
    }
}

/// The line under the title (none for a single clash).
pub fn subtitle(clashes: usize, others: usize) -> Option<String> {
    let choose = "Choose for each one, or for all at once.";
    match (clashes, others) {
        (0 | 1, _) => None,
        (_, 0) => Some(choose.to_owned()),
        (_, 1) => Some(format!("{choose} The other item goes ahead as normal.")),
        (_, n) => Some(format!("{choose} The other {n} items go ahead as normal.")),
    }
}

/// "For all:" beside the switch that answers every clash at once.
pub const FOR_ALL: &str = "For all:";

/// The list's column headings.
pub const NAME_HEADING: &str = "NAME";
pub const EXISTING_HEADING: &str = "ALREADY THERE";
pub const CHOICE_HEADING: &str = "CHOICE";

/// The incoming item's column heading.
pub fn incoming_heading(kind: Kind) -> &'static str {
    match kind {
        Kind::Move => "MOVING",
        Kind::Restore => "RESTORING",
        Kind::Extract => "EXTRACTING",
        Kind::Compress => "NEW",
        _ => "COPYING",
    }
}

/// The choices, as the switch shows them.
pub const REPLACE: &str = "Replace";
pub const MERGE: &str = "Merge";
pub const KEEP_BOTH: &str = "Keep both";
pub const SKIP: &str = "Skip";
/// "For all" picks the first column: replace, or merge for folders.
pub const REPLACE_OR_MERGE: &str = "Replace / Merge";

/// What a folder shows where a file shows its size.
pub const FOLDER: &str = "Folder";
/// The tag beside the newer of the two.
pub const NEWER: &str = "Newer";

/// Notes under a row.
pub const EXISTING_IS_NEWER: &str = "The one already there is newer.";
pub const LOOKS_THE_SAME: &str = "Same size and date: most likely the same file.";
/// A note under a row: copying again what was checked and found wrong.
pub const KNOWN_WRONG: &str =
    "The one already there is the copy that went wrong. Replace puts it right.";

/// The line under the list.
pub fn footnote(any_replace: bool, any_merge: bool) -> String {
    let replace = "Replaced files go to the Recycle Bin, so Ctrl+Z can bring them back.";
    let merge = "Merge puts the two folders together and asks again about any name inside \
                 that's taken.";
    match (any_replace, any_merge) {
        (true, true) => format!("{replace} {merge}"),
        (false, true) => merge.to_owned(),
        _ => replace.to_owned(),
    }
}

pub const CANCEL: &str = "Cancel";

/// The button that goes ahead: "Copy 3 items", "Continue" while folders are still to be
/// merged (more questions may follow), "Skip all" when every item is skipped.
pub fn go_ahead(kind: Kind, items: usize, merging: bool) -> String {
    if merging {
        return "Continue".to_owned();
    }
    if items == 0 {
        return "Skip all".to_owned();
    }
    let verb = match kind {
        Kind::Move => "Move",
        Kind::Copy => "Copy",
        Kind::Restore => "Restore",
        Kind::Extract => "Extract",
        Kind::Compress => "Keep",
        _ => "Go ahead with",
    };
    let noun = if items == 1 { "item" } else { "items" };
    format!("{verb} {items} {noun}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(
            title(1, 12, Some("beach.jpg"), Some("Holiday photos")),
            "“beach.jpg” is already in “Holiday photos”"
        );
        assert_eq!(
            title(4, 12, None, Some("Holiday photos")),
            "4 of the 12 names are already in “Holiday photos”"
        );
        assert_eq!(
            title(3, 3, None, Some("Holiday photos")),
            "All 3 names are already in “Holiday photos”"
        );
        assert_eq!(
            title(2, 9, None, None),
            "2 names are already taken, in several folders"
        );
    }

    #[test]
    fn subtitles_and_buttons() {
        assert_eq!(subtitle(1, 11), None);
        assert_eq!(
            subtitle(4, 8).as_deref(),
            Some("Choose for each one, or for all at once. The other 8 items go ahead as normal.")
        );
        assert_eq!(go_ahead(Kind::Copy, 12, false), "Copy 12 items");
        assert_eq!(go_ahead(Kind::Move, 1, false), "Move 1 item");
        assert_eq!(go_ahead(Kind::Copy, 0, false), "Skip all");
        assert_eq!(go_ahead(Kind::Copy, 5, true), "Continue");
        assert_eq!(go_ahead(Kind::Restore, 2, false), "Restore 2 items");
    }
}
