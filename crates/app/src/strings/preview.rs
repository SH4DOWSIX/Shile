//! Text for the contents shown in the preview pane (Phase 4 task 3).

use shile_core::FsError;

/// Under a text preview that shows only the start of the file.
pub const START_ONLY: &str = "Showing the start of the file";
/// In the preview box for an empty file.
pub const EMPTY_FILE: &str = "This file is empty";
/// In the preview box for an online-only file (OneDrive and the like).
pub const NOT_HERE: &str = "Online-only file: not downloaded for a preview";
/// In the preview box for a file too big to preview.
pub const TOO_BIG: &str = "Too big to preview";
/// In the preview box while Windows' previewer opens a file (PDF, Office…).
pub const OPENING: &str = "Opening the preview…";
/// In the preview box when Windows' previewer couldn't show the file.
pub const PREVIEWER_FAILED: &str = "Windows' previewer couldn't show this file";
/// In the preview box for a file downloaded from the internet, which Windows' previewers don't
/// get (as in Explorer) until it's unblocked.
pub const DOWNLOADED: &str =
    "Downloaded from the internet: not previewed until it's unblocked (Windows' safety rule)";
/// In the preview box for a file packed in a downloaded archive, which Windows' previewers don't get.
pub const PACKED_DOWNLOADED: &str = "This archive was downloaded from the internet: not previewed until it's unblocked (Windows' \
     safety rule)";
/// In the preview box for an archive with nothing in it.
pub const EMPTY_ARCHIVE: &str = "This archive is empty";
/// In the preview box for a locked archive, or a file locked in one.
pub const LOCKED: &str = "Locked with a password: open it to type the password";
/// In the preview box for a picture or document in an archive whose password was typed.
pub const KEPT_LOCKED: &str = "From a locked archive: open it to see it";
/// In the preview box for an archive that takes long to read.
pub const ARCHIVE_TOO_LONG: &str = "This is a big archive: open it to see what's inside";
/// In the preview box for a packed file that takes long to unpack.
pub const PACKED_TOO_LONG: &str = "This takes a while to unpack: open it to see it";
/// The "Language" detail of a coloured text preview.
pub const DETAIL_LANGUAGE: &str = "Language";
/// The "Contains" detail while a selected folder is being counted.
pub const COUNTING: &str = "Counting…";

/// In the preview box when a file couldn't be read.
pub fn couldnt_read(e: &FsError) -> String {
    format!("Couldn't read this file: {e}")
}

/// Under an archive's contents when there are more than are listed.
pub fn more_items(count: usize) -> String {
    let word = if count == 1 { "item" } else { "items" };
    format!("and {} more {word}", shile_core::format::count(count))
}

/// The "Contains" detail when a selected folder couldn't be listed.
pub fn couldnt_list(e: &FsError) -> String {
    format!("Couldn't look inside: {e}")
}

/// "Contains" when counting stopped early: "100,000+ items".
pub fn at_least_items(count: u64) -> String {
    format!("{}+ items", shile_core::format::count(count as usize))
}
