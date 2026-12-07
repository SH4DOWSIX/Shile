//! Archives opened like folders ([`crate::archives`]).

/// The strip above the list while a big archive is being read.
pub const READING: &str = "Reading the archive…";
/// The strip when the archive couldn't be read (the list says why).
pub const NOT_READ: &str = "Archive";
/// Anything that would change files, inside an archive.
pub const READ_ONLY: &str = "You're inside an archive: nothing can be changed in here.";
/// Properties of an item inside an archive, or compressing it.
pub const EXTRACT_FIRST: &str =
    "This is packed inside an archive. Take it out first, with the Extract button above the list.";
/// Opening a program or script inside an archive.
pub const PROGRAM: &str = "Programs and shortcuts usually need the files packed beside them. \
     Extract the archive first, then open it from there.";
/// The first time a file inside an archive is opened.
pub fn opened_copy(name: &str) -> String {
    format!(
        "\u{201c}{name}\u{201d} opened as a read-only copy. To change it, save it somewhere else or \
         extract it first."
    )
}
/// Ctrl+C inside an archive, when unpacking took a while.
pub const READY_TO_PASTE: &str = "Copied. You can paste it now.";
/// Ctrl+C inside an archive, when something else was copied before it was unpacked.
pub const COPIED_ELSE: &str = "Something else was copied while this was being unpacked, so the \
     clipboard was left alone. Press Ctrl+C again to copy these.";
/// A drag out of an archive that was let go before everything was unpacked.
pub const READY_TO_DRAG: &str = "Unpacked and ready. You can drag it out now.";

/// The strip: "You're inside an archive · 7 files · 14.2 MB packed, 15.7 MB unpacked".
pub fn strip(files: &str, one: bool, packed: &str, unpacked: &str) -> String {
    let word = if one { "file" } else { "files" };
    format!("You're inside an archive · {files} {word} · {packed} packed, {unpacked} unpacked")
}

/// The strip's button: "Extract all", or "Extract 2 selected".
pub fn extract(selected: usize) -> String {
    match selected {
        0 => "Extract all".to_owned(),
        n => format!("Extract {} selected", shile_core::format::count(n)),
    }
}
/// Its menu: into a new folder beside the archive.
pub fn into_new_folder(name: &str) -> String {
    format!("Into a new folder \u{201c}{name}\u{201d}")
}
/// Its menu: into the folder the archive is in.
pub fn straight_into(folder: &str) -> String {
    format!("Straight into \u{201c}{folder}\u{201d}")
}
/// Its menu: into a folder picked in Windows' own window.
pub const CHOOSE_FOLDER: &str = "Choose a folder\u{2026}";
/// That window's button.
pub const PICK_FOLDER: &str = "Extract here";
/// After it's done, when the archive doesn't show any more.
pub fn done(archive: &str, folder: &str) -> String {
    format!("Extracted \u{201c}{archive}\u{201d} into \u{201c}{folder}\u{201d}.")
}

/// The title when an extraction came to nothing.
pub const NOTHING_EXTRACTED: &str = "Nothing was extracted";
pub const EMPTY: &str = "There's nothing in there to extract.";
/// It wouldn't fit on the drive.
pub fn no_room(needs: &str, free: &str) -> String {
    format!("It needs {needs} unpacked, and the drive has only {free} free.")
}
/// A file in the archive (or the archive itself) couldn't be unpacked.
pub fn unreadable(file: Option<&str>, why: &str) -> String {
    match file {
        Some(file) => format!("\u{201c}{file}\u{201d} in the archive can't be unpacked: {why}."),
        None => format!("The archive can't be unpacked: {why}."),
    }
}
/// The folder extracted into couldn't be written to.
pub fn unwritable(why: &str) -> String {
    format!("Shile couldn't write to that folder: {why}.")
}

// Locked archives.
pub const ENTER_PASSWORD: &str = "Enter password\u{2026}";
pub fn password_title(archive: &str) -> String {
    format!("\u{201c}{archive}\u{201d} is locked with a password")
}
pub const WRONG_PASSWORD: &str = "That password didn't work. Try again.";
pub const PASSWORD_KEPT: &str = "Shile remembers it until you close Shile, and never saves it.";
pub const UNLOCK: &str = "Unlock";
pub const CANCEL: &str = "Cancel";

/// The list when an archive can't be read.
pub fn failed(reason: &str) -> String {
    format!("Shile can't open this archive: {reason}.")
}
