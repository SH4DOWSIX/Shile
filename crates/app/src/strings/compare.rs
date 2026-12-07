//! Text for comparing two folders (Phase 6 task 6; see `crate::compare`).

use shile_core::compare::Side;
use shile_core::compare::lines::Tally;
use shile_core::format;

use super::palette::{CommandText, text};

/// The command, its button in the corner and its shortcut's row, while not comparing; and while.
pub const START: CommandText = text(
    "Compare the two sides' folders",
    "difference sync missing newer match split",
);
pub const STOP: CommandText = text("Stop comparing", "difference sync split");
/// The corner button's tooltip.
pub const BUTTON_TIP: &str = "Compare the two folders, or stop comparing";

/// The strip's heading.
pub const COMPARING: &str = "Comparing";
/// The strip while a folder is being listed, and when one can't be.
pub const READING: &str = "Reading the folders\u{2026}";
pub const UNREADABLE: &str = "One of the folders couldn't be read, so they can't be compared";
/// The strip's way out, where there's little room.
pub const STOP_SHORT: &str = "Stop";

/// The strip's switch (`short`: little room).
pub fn same_label(hidden: bool, short: bool) -> &'static str {
    match (hidden, short) {
        (false, false) => "Hide matching items",
        (true, false) => "Show matching items",
        (false, true) => "Hide matching",
        (true, true) => "Show matching",
    }
}

/// The button copying away from `from`: "Copy missing and newer →".
pub fn copy_label(selected: bool, from: Side, short: bool) -> String {
    let what = match (selected, short) {
        (true, false) => "Copy selected",
        (false, false) => "Copy missing and newer",
        (true, true) => "Selected",
        (false, true) => "Copy",
    };
    match from {
        Side::Left => format!("{what} \u{2192}"),
        Side::Right => format!("\u{2190} {what}"),
    }
}

/// What hovering it says.
pub fn copy_tip(selected: bool, from: Side) -> String {
    let (here, there) = (name(from), name(from.other()));
    if selected {
        format!(
            "Copy what's selected on the {here} to the {there}. Of a folder both sides have, only \
             what's missing or newer inside"
        )
    } else {
        format!(
            "Copy everything missing or older on the {there} from the {here}, subfolders included. \
             Asks before replacing anything"
        )
    }
}

/// After it worked: "Copied 3 items to the right. Ctrl+Z undoes it."
pub fn copied(count: usize, from: Side) -> String {
    let items = super::operations::items(count);
    format!(
        "Copied {items} to the {}. Ctrl+Z undoes it.",
        name(from.other())
    )
}

/// Nothing to copy from `from`.
pub fn nothing_to_copy(selected: bool, from: Side) -> &'static str {
    match (selected, from) {
        (true, _) => {
            "Nothing to copy: what's selected is the same on the other side, or holds nothing \
             missing or newer."
        }
        (false, Side::Left) => "Nothing to copy: the right has nothing missing or older.",
        (false, Side::Right) => "Nothing to copy: the left has nothing missing or older.",
    }
}

fn name(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
    }
}

/// The status bar, after the items' count.
pub const HOW: &str = "Compared by name, size and date, subfolders included";

/// Opposite an item only the other folder has.
pub const NOT_HERE: &str = "Not here";
/// The labels in the Name column.
pub const ONLY_HERE: &str = "Only here";
pub const NEWER: &str = "Newer";
pub const OLDER: &str = "Older";
pub const DIFFERENT: &str = "Different";
pub const UNSURE: &str = "Not sure";
pub const CHECKING: &str = "Checking\u{2026}";
/// What hovering some of them says.
pub const DIFFERENT_FILE_TIP: &str = "The dates are the same, but the sizes aren't";
pub const DIFFERENT_KIND_TIP: &str = "A file on one side, a folder on the other";
pub const DIFFERENT_FOLDER_TIP: &str = "Something inside is missing, newer or different. Open the \
     folder to see what: the other side follows";
pub const UNSURE_TIP: &str = "Shile can't tell whether these are the same: it's a link, has no \
     date, or something in it couldn't be read";

/// The list when every item is left out.
pub const ALL_SAME_HIDDEN: &str = "Both folders look the same. Matching items are hidden.";
/// The list when neither folder holds anything.
pub const BOTH_EMPTY: &str = "Both folders are empty.";

/// Why comparing can't start.
pub const NEEDS_FOLDERS: &str = "Open a folder on each side first, then compare them. Archives, \
     searches and pages like Home can't be compared.";
pub const SAME_FOLDER: &str =
    "Both sides show the same folder, or one is inside the other. Open another folder on one side.";
/// Why it stopped by itself.
pub const NO_SUCH_FOLDER: &str =
    "Stopped comparing: the other side has no folder to go with this one.";

/// "3 only on the left · 2 only on the right · 2 changed"
pub fn summary(tally: &Tally) -> String {
    if tally.all_same() {
        return "Both folders look the same".to_owned();
    }
    let mut parts = vec![
        format!("{} only on the left", format::count(tally.only_left)),
        format!("{} only on the right", format::count(tally.only_right)),
        format!("{} changed", format::count(tally.changed)),
    ];
    if tally.unsure > 0 {
        parts.push(format!("{} not sure", format::count(tally.unsure)));
    }
    if tally.pending > 0 {
        parts.push(match tally.pending {
            1 => "checking 1 folder\u{2026}".to_owned(),
            n => format!("checking {} folders\u{2026}", format::count(n)),
        });
    }
    parts.join(" \u{b7} ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_never_says_the_same_too_soon() {
        let mut tally = Tally {
            same: 4,
            pending: 1,
            ..Tally::default()
        };
        assert!(summary(&tally).ends_with("0 changed \u{b7} checking 1 folder\u{2026}"));
        tally.pending = 0;
        assert_eq!(summary(&tally), "Both folders look the same");
        tally.unsure = 2;
        assert!(summary(&tally).ends_with("2 not sure"));
    }
}
