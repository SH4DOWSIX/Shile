//! The operations panel's words (Phase 3 task 8, design O2): the cards in the window's corner
//! while copies and moves run, and what a finished one says.

use std::time::Duration;

use shile_core::file_ops::Kind;
use shile_core::format;

/// "Copying “Holiday photos”" / "Copying 3 items": a running or waiting operation's title.
pub fn doing(kind: Kind, name: &str) -> String {
    let verb = match kind {
        Kind::Copy => "Copying",
        Kind::Move => "Moving",
        Kind::Rename => "Renaming",
        Kind::NewFolder | Kind::NewFile => "Creating",
        Kind::Shortcut => "Creating shortcuts to",
        Kind::Recycle => "Sending to the Recycle Bin:",
        Kind::Delete => "Deleting",
        Kind::Restore => "Restoring",
        Kind::Mark => "Changing the attributes of",
        Kind::Unblock => "Unblocking",
        Kind::Extract => "Extracting",
        Kind::Compress => "Making",
        Kind::Undo => "Undoing",
    };
    format!("{verb} {name}")
}

/// An item's name as a title shows it: “Holiday photos”.
pub fn quoted(name: &str) -> String {
    format!("\u{201c}{name}\u{201d}")
}

/// Several items, in a title: "3 items".
pub fn items(n: usize) -> String {
    if n == 1 {
        "1 item".to_owned()
    } else {
        format!("{} items", shile_core::format::count(n))
    }
}

/// Under the title: where the items go ("into E:\Backup") or, for removals, where they are.
pub fn place(kind: Kind, folder: &str) -> String {
    match kind {
        Kind::Copy | Kind::Move | Kind::Extract => format!("into {folder}"),
        _ => format!("in {folder}"),
    }
}

/// Waiting behind the operation above it, going to the same drive.
pub const WAITS_SAME_DRIVE: &str = "Waiting: starts once the one above is done (same drive)";

/// Waiting for an operation that uses some of the same items.
pub fn waits_same_items(other: &str) -> String {
    format!("Waiting: starts once {other} is done (it uses some of the same items)")
}

/// While the size is still being added up.
pub const COUNTING: &str = "Counting\u{2026}";
/// "1.5 of 3.2 GB · 214/412 files" (the unit given once when both sizes share it).
pub fn bytes_and_files(done: u64, total: u64, files: u64, all_files: u64) -> String {
    let (done, total) = (format::size(done), format::size(total));
    let done = match (done.rsplit_once(' '), total.rsplit_once(' ')) {
        (Some((number, unit)), Some((_, same))) if unit == same => number.to_owned(),
        _ => done,
    };
    format!("{done} of {total} \u{b7} {files}/{all_files} files")
}
/// For work told in items rather than bytes: "40 %".
pub fn percent(fraction: f64) -> String {
    #[expect(clippy::cast_possible_truncation, reason = "0 to 100")]
    #[expect(clippy::cast_sign_loss, reason = "0 to 100")]
    let pct = (fraction * 100.0).floor().clamp(0.0, 100.0) as u32;
    format!("{pct} %")
}
/// "38 MB/s".
pub fn speed(per_second: &str) -> String {
    format!("{per_second}/s")
}
/// The speed and the time left: "38 MB/s · about 1 min".
pub fn speed_and_left(speed: &str, left: &str) -> String {
    format!("{speed} \u{b7} {left}")
}
/// Shown instead of the speed while paused.
pub const PAUSED: &str = "Paused";
/// Shown once stopping was asked for, until the engine has stopped.
pub const STOPPING: &str = "Stopping\u{2026}";

/// Roughly how long is left: "under 10 s", "about 40 s", "about 3 min", "about 2 h" (short, so
/// it fits beside the counts).
pub fn time_left(left: Duration) -> String {
    let secs = left.as_secs();
    match secs {
        0..10 => "under 10 s".to_owned(),
        10..60 => format!("about {} s", secs.div_ceil(5) * 5),
        60..5400 => format!("about {} min", (secs + 30) / 60),
        _ => format!("about {} h", (secs + 1800) / 3600),
    }
}

// Buttons and their tooltips.
pub const PAUSE: &str = "Pause";
pub const RESUME: &str = "Resume";
pub const CANCEL: &str = "Cancel";
pub const DISMISS: &str = "Dismiss";
/// Under the cards: hides them (the status bar's button brings them back).
pub const HIDE: &str = "Hide";

/// "1 waiting": beside a drive's heading, and in the status bar's button.
pub fn waiting(n: usize) -> String {
    format!("{n} waiting")
}

/// While a job whose turn has come is being looked over (and may be asking a question).
pub const GETTING_READY: &str = "Getting ready\u{2026}";

/// The status bar's button while operations run: "2 running · 1 waiting".
pub fn summary(running: usize, waiting_count: usize, finished: usize) -> String {
    let mut parts = Vec::new();
    if running > 0 {
        parts.push(format!("{running} running"));
    }
    if waiting_count > 0 {
        parts.push(waiting(waiting_count));
    }
    if finished > 0 {
        parts.push(format!("{finished} finished"));
    }
    parts.join(" \u{b7} ")
}
/// The status bar button's tooltip.
pub const SUMMARY_TOOLTIP: &str = "Show or hide copies and moves in progress";

// ─── A finished operation that didn't do everything (`crate::operations::ending`)

/// The past tense the counts use: "copied", "moved"…
pub fn done_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Copy => "copied",
        Kind::Move => "moved",
        Kind::Recycle => "sent to the Recycle Bin",
        Kind::Delete => "deleted",
        Kind::Rename => "renamed",
        Kind::NewFolder | Kind::NewFile => "created",
        Kind::Shortcut => "given shortcuts",
        Kind::Restore => "restored",
        Kind::Mark => "changed",
        Kind::Unblock => "unblocked",
        Kind::Extract => "extracted",
        Kind::Compress => "made",
        Kind::Undo => "undone",
    }
}

/// "Copied 10 of 12 items into “Backups”" / "Sent 3 of 5 items to the Recycle Bin".
pub fn finished_title(kind: Kind, done: usize, total: usize, dest: Option<&str>) -> String {
    let of = format!("{done} of {total} items");
    match (kind, dest) {
        (Kind::Copy, Some(dest)) => format!("Copied {of} into {}", quoted(dest)),
        (Kind::Move, Some(dest)) => format!("Moved {of} into {}", quoted(dest)),
        (Kind::Extract, Some(dest)) => format!("Extracted {of} into {}", quoted(dest)),
        (Kind::Recycle, _) => format!("Sent {of} to the Recycle Bin"),
        (Kind::Delete, _) => format!("Deleted {of}"),
        _ => format!("{} of {total} items {}", done, done_word(kind)),
    }
}

/// "Copy stopped: 3 of 8 copied".
pub fn stopped_title(kind: Kind, done: usize, total: usize) -> String {
    let noun = match kind {
        Kind::Copy => "Copy",
        Kind::Move => "Move",
        Kind::Recycle => "Sending to the Recycle Bin",
        Kind::Delete => "Deleting",
        Kind::Extract => "Extracting",
        Kind::Compress => "Compressing",
        _ => "Work",
    };
    format!("{noun} stopped: {done} of {total} {}", done_word(kind))
}

/// "10 copied".
pub fn count_done(kind: Kind, n: usize) -> String {
    format!("{n} {}", done_word(kind))
}

/// "budget.xlsx: not copied".
pub fn item_not_done(kind: Kind, name: &str) -> String {
    format!("{name}: not {}", done_word(kind))
}

/// "2 deleted for good": they were too big for the Recycle Bin.
pub fn count_for_good(n: usize) -> String {
    format!("{n} deleted for good")
}

/// "Photos: only partly deleted".
pub fn item_partly_deleted(name: &str) -> String {
    format!("{name}: only partly deleted")
}

/// "Photos: gone": it left its place, but Windows didn't say where it went.
pub fn item_gone(name: &str) -> String {
    format!("{name}: gone")
}

/// "and 4 more not copied".
pub fn more_not_done(kind: Kind, n: usize) -> String {
    format!("and {n} more not {}", done_word(kind))
}

/// "5 not copied": the items the user stopped before they were done.
pub fn stopped_count(kind: Kind, n: usize) -> String {
    format!("{n} not {}", done_word(kind))
}
/// Under that line for a move or a delete: nothing happened to them.
pub const NOT_STARTED_STAY: &str = "They're still where they were, untouched.";
/// Under that line otherwise: a part-made copy was taken away again.
pub const NOT_STARTED_NOTHING_LEFT: &str =
    "Stopped before they were done; nothing of them was left behind.";

/// The button that tries the items that weren't done again: "Try again", "Try the 2 again".
pub fn try_again(n: usize) -> String {
    if n == 1 {
        "Try again".to_owned()
    } else {
        format!("Try the {n} again")
    }
}

/// The button that carries on with items never started: "Copy the other 5".
pub fn do_the_rest(kind: Kind, n: usize) -> String {
    let verb = match kind {
        Kind::Copy => "Copy",
        Kind::Move => "Move",
        _ => "Recycle",
    };
    if n == 1 {
        format!("{verb} the other one")
    } else {
        format!("{verb} the other {n}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_left_is_rough_on_purpose() {
        let s = Duration::from_secs;
        assert_eq!(time_left(s(3)), "under 10 s");
        assert_eq!(time_left(s(41)), "about 45 s");
        assert_eq!(time_left(s(70)), "about 1 min");
        assert_eq!(time_left(s(95)), "about 2 min");
        assert_eq!(time_left(s(3 * 3600 + 100)), "about 3 h");
    }

    #[test]
    fn titles_read_naturally() {
        assert_eq!(
            finished_title(Kind::Copy, 10, 12, Some("Backups")),
            "Copied 10 of 12 items into \u{201c}Backups\u{201d}"
        );
        assert_eq!(
            stopped_title(Kind::Move, 3, 8),
            "Move stopped: 3 of 8 moved"
        );
        assert_eq!(summary(2, 1, 0), "2 running \u{b7} 1 waiting");
        assert_eq!(percent(0.409), "40 %");
        let gb = 1024 * 1024 * 1024;
        assert_eq!(
            bytes_and_files(gb * 3 / 2, gb * 11, 0, 7),
            "1.5 of 11 GB \u{b7} 0/7 files"
        );
        assert_eq!(
            bytes_and_files(5 * 1024 * 1024, gb * 2, 1, 2),
            "5.0 MB of 2.0 GB \u{b7} 1/2 files"
        );
    }
}
