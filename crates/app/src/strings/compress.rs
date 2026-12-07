//! Text for the card that makes an archive (Phase 6 task 2c; see `crate::explorer`'s `compressing`).

use shile_core::archive::Kind;
use shile_core::archive::packing::{Effort, NameProblem};

use super::operations::items;

/// "Compress 4 items": the card's title.
pub fn title(n: usize) -> String {
    format!("Compress {}", items(n))
}
pub const CLOSE: &str = "Close (Esc)";
pub const CANCEL: &str = "Cancel";
pub const CREATE: &str = "Create archive";

// The left column's headings (drawn in capitals) and choices.
pub const NAME: &str = "Name";
pub const KIND: &str = "Kind";
pub const KIND_CHOICES: &[(Kind, &str)] = &[
    (Kind::Zip, "ZIP: opens on any computer"),
    (Kind::SevenZip, "7z: smaller, needs an app on older PCs"),
    (Kind::TarGz, "tar.gz: for Linux and Mac"),
];
pub const EFFORT: &str = "Size or speed";
pub const EFFORT_CHOICES: &[(Effort, &str)] = &[
    (Effort::Faster, "Faster"),
    (Effort::Normal, "Normal"),
    (Effort::Smallest, "Smallest"),
];
pub const PASSWORD: &str = "Password";
pub const NO_PASSWORD: &str = "none";
/// Under the password, once one is typed.
pub fn lock_note(kind: Kind) -> &'static str {
    match kind {
        Kind::Zip => {
            "Opens in Shile or 7-Zip, not in File Explorer. File names can still be seen. A lost \
             password can't be recovered."
        }
        _ => "A lost password can't be recovered.",
    }
}

// The list.
pub const GOES_IN: &str = "Goes in";
pub const SIZE: &str = "Size";
/// A link, which isn't packed.
pub const LEFT_OUT: &str = "left out (a link)";

// The line at the bottom.
pub const ORIGINALS_STAY: &str = "The originals stay where they are";
pub const CHECKING: &str = "Checking the names already here\u{2026}";
/// What's wrong with the name typed (`name`: with its ending).
pub fn problem(problem: &NameProblem, name: &str) -> String {
    match problem {
        NameProblem::Bad(bad) => {
            let why = bad.to_string();
            let mut letters = why.chars();
            let first = letters.next().map(|c| c.to_uppercase().to_string());
            format!("{}{}", first.unwrap_or_default(), letters.as_str())
        }
        NameProblem::Taken => format!("There's already a \u{201c}{name}\u{201d} there"),
    }
}

/// The name offered for several items on a drive itself.
pub const ARCHIVE: &str = "Archive";

/// After it's made, when its folder doesn't show.
pub fn made(name: &str, folder: &str) -> String {
    format!("Made \u{201c}{name}\u{201d} in {folder}.")
}
/// After it's made without some links.
pub fn links_left_out(n: usize) -> String {
    let links = if n == 1 {
        "1 link to another place was".to_owned()
    } else {
        let n = shile_core::format::count(n);
        format!("{n} links to other places were")
    };
    format!("{links} left out of the archive. What they point to isn't in there.")
}

// When there's no archive.
pub const NOTHING_MADE: &str = "No archive was made";
pub const ONLY_LINKS: &str = "There are only links to other places here, and those aren't packed.";
pub fn unreadable(item: &str, why: &str) -> String {
    format!("\u{201c}{item}\u{201d} can't be read: {why}. The originals are as they were.")
}
pub fn online_only(item: &str) -> String {
    format!(
        "\u{201c}{item}\u{201d} is only online, not on this PC. Choose \u{201c}Always keep on this \
         device\u{201d} for it in its right-click menu, then try again."
    )
}
pub fn unnameable(item: &str) -> String {
    format!("\u{201c}{item}\u{201d} has a name that can't be kept in an archive. Rename it first.")
}
pub fn unwritable(why: &str) -> String {
    format!("Shile couldn't write the archive: {why}. The originals are as they were.")
}

/// On a computer's shared folders.
pub const CANT_HERE: &str =
    "Shared folders can't be compressed from here. Open one of them to compress what's inside.";

#[cfg(test)]
mod tests {
    use super::*;
    use shile_core::file_ops::names::BadName;

    #[test]
    fn sentences_read_naturally() {
        assert_eq!(title(1), "Compress 1 item");
        let empty = NameProblem::Bad(BadName::Empty);
        assert_eq!(problem(&empty, ""), "A name can't be empty");
        assert!(links_left_out(1).starts_with("1 link to another place was left out"));
        assert!(links_left_out(2).starts_with("2 links to other places were left out"));
    }
}
