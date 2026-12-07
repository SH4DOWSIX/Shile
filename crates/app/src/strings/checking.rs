//! Words about checking copies against their originals (Phase 6 task 7): the card while it goes on
//! and when something's wrong, the notice when all is well, and the setting.

use shile_core::file_ops::verify::Mismatch;
use shile_core::format;

/// The setting's group in Files and folders.
pub const GROUP: &str = "Copying";
/// The setting.
pub const SETTING: &str = "Check copies";
/// Its description.
pub const SETTING_ABOUT: &str = "Compares each copy with its original once it's made. Copying takes longer. Moves aren't checked.";
/// Extra words its search matches.
pub const SETTING_KEYWORDS: [&str; 6] = ["verify", "checksum", "hash", "compare", "safe", "usb"];

/// "Checking “Holiday photos”": a card's title once the copying is done.
pub fn doing(name: &str) -> String {
    format!("Checking {name}")
}

fn count(n: u64, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!(
            "{} {many}",
            format::count(usize::try_from(n).unwrap_or(usize::MAX))
        )
    }
}

/// The notice when every copy matches.
pub fn all_match(files: u64) -> String {
    match files {
        1 => "Copied and checked: the file matches its original.".to_owned(),
        n => format!(
            "Copied and checked: all {} match their originals.",
            count(n, "file", "files")
        ),
    }
}

/// A finished card's title: copies that are wrong.
pub fn bad_title(n: usize) -> String {
    count(
        n as u64,
        "copy doesn't match its original",
        "copies don't match their originals",
    )
}

/// A finished card's title: nothing is known to be wrong, but some couldn't be checked.
pub fn unsure_title(n: usize) -> String {
    count(
        n as u64,
        "copy couldn't be checked",
        "copies couldn't be checked",
    )
}

/// A finished card's title: the user stopped the checking.
pub const STOPPED_TITLE: &str = "Copied, but not all checked";

/// "412 files match their originals".
pub fn matching(files: u64) -> String {
    count(
        files,
        "file matches its original",
        "files match their originals",
    )
}

/// The line for what wasn't checked because the user stopped it.
pub fn rest_unchecked(any_checked: bool) -> &'static str {
    if any_checked {
        "The rest wasn't checked"
    } else {
        "The copies weren't checked"
    }
}
/// Under it.
pub const REST_UNCHECKED_DETAIL: &str = "They're there, but Shile hasn't compared them.";

/// "one.jpg: not the same as the original".
pub fn problem(name: &str, why: &Mismatch) -> String {
    let what = match why {
        Mismatch::Differs => "not the same as the original",
        Mismatch::Missing => "missing from the copy",
        Mismatch::AddedSince => "added while copying, so it isn't in the copy",
        Mismatch::ChangedSince => "changed after it was copied",
        Mismatch::CopyUnreadable(_) => "the copy can't be read",
        Mismatch::OriginalUnreadable(_) => "not checked, the original can't be read",
    };
    format!("{name}: {what}")
}

/// Under it: why (if an error says), and where the copy is.
pub fn problem_detail(why: &Mismatch, folder: &str) -> String {
    match why {
        Mismatch::CopyUnreadable(e) | Mismatch::OriginalUnreadable(e) => {
            format!("{e} (copied into {folder})")
        }
        _ => format!("in {folder}"),
    }
}

/// "and 4 more".
pub fn more(n: usize) -> String {
    format!("and {} more", format::count(n))
}

/// The button that copies the wrong ones again: "Copy it again", "Copy the 2 again".
pub fn copy_again(n: usize) -> String {
    if n == 1 {
        "Copy it again".to_owned()
    } else {
        format!("Copy the {} again", format::count(n))
    }
}
