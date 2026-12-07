//! Text for the batch rename card (Phase 6 task 1; see `crate::explorer`'s `batch_rename`).

use shile_core::batch_rename::{Ending, Letters, Placing, Problem};

use super::operations::items;

/// "Rename 8 items": the card's title, and its button once names change.
pub fn rename(n: usize) -> String {
    format!("Rename {}", items(n))
}
/// The button while there's nothing to rename.
pub const RENAME: &str = "Rename";
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close (Esc)";

// The left column's headings (drawn in capitals) and fields.
pub const REPLACE: &str = "Replace";
pub const FIND: &str = "Find";
pub const WITH: &str = "With";
pub const WITH_NOTHING: &str = "nothing (takes it out)";
pub const MATCH_CASE: &str = "Match case";
pub const PATTERN: &str = "Pattern (regex)";
pub const LETTERS: &str = "Letters";
pub const NUMBER: &str = "Number";
pub const START_AT: &str = "Start at";
pub const DIGITS: &str = "Digits";
pub const DATE: &str = "Date modified";
pub const ENDING: &str = "Ending";

/// What each drop-down offers.
pub const LETTERS_CHOICES: &[(Letters, &str)] = &[
    (Letters::Keep, "Letters as they are"),
    (Letters::Small, "all small letters"),
    (Letters::Capitals, "ALL CAPITALS"),
    (Letters::EachWord, "Each Word Capital"),
    (Letters::FirstWord, "First word capital"),
];
/// Where the number or the date goes.
pub const PLACING_CHOICES: &[(Placing, &str)] = &[
    (Placing::Nowhere, "None"),
    (Placing::Before, "Before the name"),
    (Placing::After, "After the name"),
];
pub const ENDING_CHOICES: &[(Ending, &str)] = &[
    (Ending::Keep, "Ending as it is"),
    (Ending::Small, "small letters (.jpg)"),
    (Ending::Capitals, "CAPITALS (.JPG)"),
];

// The names, before and after.
pub const NOW: &str = "Now";
pub const AFTER: &str = "After";

/// Why a new name can't be used, at its right.
pub fn problem(problem: &Problem) -> String {
    match problem {
        Problem::BadName(bad) => bad.to_string(),
        Problem::SameTwice => "same name twice".to_owned(),
        Problem::Taken => "name already taken".to_owned(),
        Problem::FolderToo => "its folder is being renamed too".to_owned(),
    }
}

/// A row's tooltip: both names whole, one under the other.
pub fn before_and_after(now: &str, after: &str) -> String {
    format!("{now}\n→ {after}")
}
/// The same for a name that can't be used, with why.
pub fn with_problem(now: &str, after: &str, why: &Problem) -> String {
    format!("{}\n({})", before_and_after(now, after), problem(why))
}

// The line at the bottom.
pub const NOTHING_YET: &str = "Nothing changes yet";
pub const CHECKING: &str = "Checking the names already here…";
pub const BAD_PATTERN: &str = "That pattern isn't finished, or has a mistake in it";
/// "4 of 8 will change · Ctrl+Z puts them all back".
pub fn will_change(changing: usize, all: usize) -> String {
    let count = shile_core::format::count;
    format!(
        "{} of {} will change · Ctrl+Z puts them all back",
        count(changing),
        count(all)
    )
}
/// "2 names need fixing first".
pub fn need_fixing(n: usize) -> String {
    if n == 1 {
        "1 name needs fixing first".to_owned()
    } else {
        format!("{} names need fixing first", shile_core::format::count(n))
    }
}

/// F2 on several of a computer's shared folders.
pub const CANT_RENAME_HERE: &str =
    "Shared folders can't be renamed from here. Open one of them to rename what's inside.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_naturally() {
        assert_eq!(rename(8), "Rename 8 items");
        assert_eq!(need_fixing(1), "1 name needs fixing first");
        assert_eq!(need_fixing(2), "2 names need fixing first");
        assert_eq!(
            will_change(4, 1200),
            "4 of 1,200 will change · Ctrl+Z puts them all back"
        );
    }
}
