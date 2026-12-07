//! Text for the Properties card (Phase 4 task 6; owner's pick P1).

use shile_core::format;

/// The card's title, in its top strip.
pub const TITLE: &str = "Properties";
/// The close button's tooltip.
pub const CLOSE: &str = "Close (Esc)";
/// The footer's Close button.
pub const CLOSE_BUTTON: &str = "Close";
/// The button that opens Windows' own Properties window, and its tooltip.
pub const WINDOWS_PROPERTIES: &str = "Windows’ Properties…";
pub const WINDOWS_PROPERTIES_TIP: &str =
    "Open Windows’ own Properties window (security, sharing, previous versions, details…)";
/// Said when Windows' menu had no Properties entry for the item.
pub const NO_WINDOWS_PROPERTIES: &str = "Windows has no Properties window for this item.";
/// The key hint in the footer.
pub const KEY_HINT: (&str, &str) = ("↑ ↓", "next item");

// ─── The facts
pub const LOCATION: &str = "Location";
pub const SIZE: &str = "Size";
pub const SIZE_ON_DISK: &str = "Size on disk";
pub const CONTAINS: &str = "Contains";
pub const CREATED: &str = "Created";
pub const MODIFIED: &str = "Modified";
pub const OPENED: &str = "Opened";
pub const ATTRIBUTES: &str = "Attributes";
/// Shown while a value is still being read or counted.
pub const READING: &str = "…";
pub const COUNTING: &str = "Counting…";
/// No attributes worth naming.
pub const NO_ATTRIBUTES: &str = "None";
/// The attributes, in Explorer's order.
pub const READ_ONLY: &str = "Read-only";
pub const HIDDEN: &str = "Hidden";
pub const SYSTEM: &str = "System";
pub const ARCHIVE: &str = "Archive";
pub const COMPRESSED: &str = "Compressed";
pub const ENCRYPTED: &str = "Encrypted";

// ─── Unblock and the ticks (task 6b)
/// The box under a downloaded file's name.
pub const DOWNLOADED: &str = "Downloaded from the internet. Windows may stop it opening or running fully, and the preview stays off, until it’s unblocked.";
pub const UNBLOCK: &str = "Unblock";
/// What Unblock does, on hover.
pub const UNBLOCK_TIP: &str =
    "Take away Windows’ “downloaded from the internet” note (the file itself isn’t changed)";
/// After Unblock, until it's blocked again.
pub const UNBLOCKED: &str = "Unblocked. Ctrl+Z blocks it again.";

/// A folder's size while it's still being counted ("at least 1.2 GB so far").
pub fn size_so_far(bytes: u64) -> String {
    format!("{} so far", format::size(bytes))
}

/// A folder's size once counted, "at least" when some folders inside couldn't be read.
pub fn folder_size(bytes: u64, unreadable: bool) -> String {
    if unreadable {
        format!("at least {}", format::size_exact(bytes))
    } else {
        format::size_exact(bytes)
    }
}

/// What a folder holds: "1,284 files, 96 folders".
pub fn contains(files: u64, folders: u64) -> String {
    let n = |count: u64| format::count(usize::try_from(count).unwrap_or(usize::MAX));
    let files = match files {
        1 => "1 file".to_owned(),
        _ => format!("{} files", n(files)),
    };
    let folders = match folders {
        1 => "1 folder".to_owned(),
        _ => format!("{} folders", n(folders)),
    };
    format!("{files}, {folders}")
}

/// Couldn't read the item at all.
pub fn couldnt_read(why: &str) -> String {
    format!("Couldn’t read it: {why}")
}

// ─── Where the space goes (folders)
pub const SPACE_HEADING: &str = "Where the space goes";
pub const SPACE_HINT: &str = "Click a folder to open it.";
pub const SPACE_EMPTY: &str = "This folder is empty.";
/// How many folders inside are still to count.
pub fn space_waiting(waiting: usize) -> String {
    match waiting {
        1 => "Counting… 1 folder to go".to_owned(),
        n => format!("Counting… {} folders to go", format::count(n)),
    }
}
/// Some folders inside couldn't be read, so the numbers leave them out.
pub const SPACE_UNREADABLE: &str = "Some folders inside couldn’t be read, so they aren’t counted.";
/// The row grouping the smaller folders.
pub fn other_folders(count: usize) -> String {
    match count {
        1 => "1 other folder".to_owned(),
        n => format!("{} other folders", format::count(n)),
    }
}
/// The row for the files lying directly in the folder.
pub fn loose_files(count: u64) -> String {
    match count {
        1 => "1 file directly in here".to_owned(),
        n => format!(
            "{} files directly in here",
            format::count(usize::try_from(n).unwrap_or(usize::MAX))
        ),
    }
}

// ─── The fingerprint (files)
pub const FINGERPRINT_HEADING: &str = "Check it’s the right file";
pub const FINGERPRINT_EXPLAINED: &str =
    "Compare its fingerprint with the one a website gives for its download.";
pub const FINGERPRINT_LABEL: &str = "SHA-256";
pub const WORK_IT_OUT: &str = "Work it out";
pub const COPY_FINGERPRINT: &str = "Copy the fingerprint";
pub const FINGERPRINT_COPIED: &str = "Fingerprint copied";
pub const FINGERPRINT_NOT_HERE: &str =
    "Online-only file: open it once to download it, then try again.";
/// While it's worked out: "Working it out… 45 %".
pub fn working(done: u64, total: u64) -> String {
    if total == 0 {
        return "Working it out…".to_owned();
    }
    let percent = (done.min(total) as f64 / total as f64 * 100.0).floor();
    format!("Working it out… {percent:.0} %")
}
pub fn fingerprint_failed(why: &str) -> String {
    format!("Couldn’t work it out: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_naturally() {
        assert_eq!(contains(1, 1), "1 file, 1 folder");
        assert_eq!(contains(1284, 96), "1,284 files, 96 folders");
        assert_eq!(other_folders(1), "1 other folder");
        assert_eq!(loose_files(2), "2 files directly in here");
        assert_eq!(space_waiting(1), "Counting… 1 folder to go");
    }

    #[test]
    fn progress_never_passes_a_hundred() {
        assert_eq!(working(0, 0), "Working it out…");
        assert_eq!(working(45, 100), "Working it out… 45 %");
        assert_eq!(working(200, 100), "Working it out… 100 %");
    }

    #[test]
    fn unreadable_folders_make_the_size_a_minimum() {
        assert_eq!(folder_size(500, false), "500 bytes");
        assert_eq!(folder_size(500, true), "at least 500 bytes");
    }
}
