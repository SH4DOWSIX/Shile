//! Text about changing files: rename, new items, undo and redo, and why an item couldn't be done
//! (`crate::file_ops`, `crate::explorer::renaming`).

use shile_core::file_ops::Kind;

/// An operation's name, and the palette's "Undo …" / "Redo …" built from it (written once).
struct Names {
    noun: &'static str,
    undo: &'static str,
    redo: &'static str,
}

macro_rules! named {
    ($noun:literal) => {
        Names {
            noun: $noun,
            undo: concat!("Undo ", $noun),
            redo: concat!("Redo ", $noun),
        }
    };
}

fn names(kind: Kind) -> Names {
    match kind {
        Kind::Copy => named!("copy"),
        Kind::Move => named!("move"),
        Kind::Rename => named!("rename"),
        Kind::NewFolder => named!("new folder"),
        Kind::NewFile => named!("new file"),
        Kind::Shortcut => named!("new shortcut"),
        Kind::Recycle => named!("delete"),
        Kind::Delete => named!("permanent delete"),
        Kind::Restore => named!("restore"),
        Kind::Mark => named!("attribute change"),
        Kind::Unblock => named!("unblock"),
        Kind::Extract => named!("extraction"),
        Kind::Compress => named!("new archive"),
        Kind::Undo => named!("undo"),
    }
}

/// What an operation is called in "Undid the rename".
pub fn noun(kind: Kind) -> &'static str {
    names(kind).noun
}

/// The palette's "Undo rename" (`undo`) or "Redo rename".
pub fn step_label(undo: bool, kind: Kind) -> &'static str {
    let names = names(kind);
    if undo { names.undo } else { names.redo }
}

/// The title when part or all of an operation couldn't be done.
pub fn couldnt(kind: Kind) -> &'static str {
    match kind {
        Kind::Copy => "Couldn't copy everything",
        Kind::Move => "Couldn't move everything",
        Kind::Rename => "Couldn't rename",
        Kind::NewFolder => "Couldn't create the folder",
        Kind::NewFile => "Couldn't create the file",
        Kind::Shortcut => "Couldn't create every shortcut",
        Kind::Recycle | Kind::Delete => "Couldn't delete everything",
        Kind::Restore => "Couldn't restore everything",
        Kind::Mark => "Couldn't change the attribute",
        Kind::Unblock => "Couldn't unblock",
        Kind::Extract => "Couldn't extract everything",
        Kind::Compress => "Couldn't make the archive",
        Kind::Undo => "Couldn't undo everything",
    }
}

/// The title when a rename couldn't be done.
pub fn couldnt_rename(old: &str, new: &str) -> String {
    format!("Couldn't rename “{old}” to “{new}”")
}

/// An item and why it wasn't done: "“a.txt”: it's open in another program."
pub fn item_reason(item: &str, why: &str) -> String {
    format!("“{item}”: {why}.")
}

/// How much of an operation with several items was done.
pub fn done_of(done: usize, total: usize) -> String {
    format!("{done} of {total} items done.")
}

/// After an undo or redo that did everything: "Undid the rename of “a.txt”." (`item` when it
/// was about one item), "Undid the new folder “a”.".
pub fn stepped(undo: bool, noun: &str, item: Option<&str>) -> String {
    let verb = if undo { "Undid" } else { "Redid" };
    match item {
        Some(item) if noun.starts_with("new ") => format!("{verb} the {noun} “{item}”."),
        Some(item) => format!("{verb} the {noun} of “{item}”."),
        None => format!("{verb} the {noun}."),
    }
}

/// The title when an undo or redo changed nothing.
pub fn couldnt_step(undo: bool, noun: &str) -> String {
    let verb = if undo { "undo" } else { "redo" };
    format!("Couldn't {verb} the {noun}")
}

/// After an undo or redo that changed nothing, which then drops off the history.
pub fn dropped(undo: bool) -> &'static str {
    if undo {
        "It's been taken off the undo list, so Ctrl+Z goes on to the change before it."
    } else {
        "It's been taken off the redo list."
    }
}

/// The title when an undo or redo did only part of its work.
pub fn stepped_part(undo: bool, noun: &str) -> String {
    let verb = if undo { "Undid" } else { "Redid" };
    format!("{verb} part of the {noun}")
}

// Why an item wasn't done (after "“a.txt”: ").
pub const MISSING: &str = "it isn't there any more";
pub const INTO_ITSELF: &str = "a folder can't go inside itself";
pub const ALREADY_THERE: &str = "it's already there";
/// An item already as asked (the mark already on or off, the file not blocked).
pub const ALREADY_SO: &str = "it's already that way";
pub const NO_FOLDER: &str = "the new folder couldn't be made, so it stayed where it was";
pub const NAME_TAKEN: &str = "something else already has that name";
pub const FOLDER_RENAMED: &str = "its folder was being renamed too";
pub const NOT_STARTED: &str = "stopped before it began";
/// The item couldn't be read, with Windows' reason.
pub fn unreadable(reason: &str) -> String {
    format!("Shile couldn't read it ({reason})")
}
/// The folder it was going into couldn't be read, with Windows' reason.
pub fn no_place(reason: &str) -> String {
    format!("the folder it was going into couldn't be opened ({reason})")
}
/// It failed part-way, and part of it is now at `path`.
pub fn failed_with_leftover(reason: &str, path: &str) -> String {
    format!("{reason}; part of it is now at {path}")
}
/// Part of it was deleted for good (`reason` says so); what's left is at `path`.
pub fn partly_deleted(reason: &str, path: &str) -> String {
    format!("{reason}; what's left is at {path}")
}
/// After an undo that couldn't bring back what was deleted for good: the one item, or how many.
pub fn deleted_for_good(one: Option<&str>, n: usize) -> String {
    match one {
        Some(name) => format!("“{name}” was deleted for good, so it can't come back."),
        None => format!("{n} items were deleted for good, so they can't come back."),
    }
}

// New items (Ctrl+Shift+N, Ctrl+K, F): the names offered, ready to type over.
pub const NEW_FOLDER_NAME: &str = "New folder";
pub const NEW_FILE_NAME: &str = "New text document.txt";
/// Ctrl+Shift+N in a computer's list of shared folders.
pub const CANT_MAKE_HERE: &str =
    "New folders and files can't be made here. Open one of the shared folders first.";

// Deleting (Del).
/// Del in a computer's list of shared folders.
pub const CANT_DELETE_HERE: &str = "Shared folders can't be deleted from here.";

// Deleting for good (Shift+Del): the question first.
/// The question's title: "Delete “report.pdf” for good?" / "Delete 4 items for good?".
pub fn delete_for_good_title(one: Option<&str>, count: usize) -> String {
    match one {
        Some(name) => format!("Delete “{name}” for good?"),
        None => format!(
            "Delete {} items for good?",
            shile_core::format::count(count)
        ),
    }
}
/// Under the list: why it matters.
pub fn delete_for_good_warning(several: bool) -> &'static str {
    if several {
        "They won't go to the Recycle Bin, so they can't be brought back, not even with Ctrl+Z."
    } else {
        "It won't go to the Recycle Bin, so it can't be brought back, not even with Ctrl+Z."
    }
}
/// Under the list, for items in the Recycle Bin (Phase 3 task 11c).
pub fn delete_from_bin_warning(several: bool) -> &'static str {
    if several {
        "They'll be gone for good: this can't be undone, not even with Ctrl+Z."
    } else {
        "It'll be gone for good: this can't be undone, not even with Ctrl+Z."
    }
}
/// The question's title before the Recycle Bin is emptied.
pub const EMPTY_BIN_TITLE: &str = "Empty the Recycle Bin?";
/// Its go-ahead button (and the strip's button, and the menu entry).
pub const EMPTY_BIN: &str = "Empty Recycle Bin";
/// The last line of the list when it doesn't show every item: "and 12 more".
pub fn and_more(n: usize) -> String {
    format!("and {} more", shile_core::format::count(n))
}
/// While what's inside the folders is being added up.
pub const COUNTING: &str = "Counting what's inside…";
/// A folder's size, before it has been added up.
pub const NOT_COUNTED_YET: &str = "…";
/// What's inside couldn't be added up at all.
pub const COULDNT_COUNT: &str = "Couldn't count what's inside";
/// A link's row: only the link goes, not what it points to.
pub const LINK_ONLY: &str = "link only";
/// Everything, once counted: "In all: 3 folders, 182 files".
pub fn in_all(what: &str) -> String {
    format!("In all: {what}")
}
/// A total that leaves out folders that couldn't be read: "at least 2.1 GB".
pub fn at_least(size: &str) -> String {
    format!("at least {size}")
}
pub const RECYCLE_INSTEAD: &str = "Recycle Bin instead";
pub const CANCEL: &str = "Cancel";
pub const DELETE_FOR_GOOD: &str = "Delete permanently";

// Undo and redo (Ctrl+Z / Ctrl+Y).
pub const NOTHING_TO_UNDO: &str = "There's nothing to undo.";
pub const NOTHING_TO_REDO: &str = "There's nothing to redo.";
pub const BUSY: &str = "Shile is still busy with the last change. Try again once it's done.";
/// The background worker that changes files couldn't start or has stopped.
pub const ENGINE_GONE: &str =
    "Shile's file worker isn't running, so files can't be changed. Restart Shile and try again.";
/// The title of a notice that nothing could be changed (worker gone, folder unreadable).
pub const NOTHING_CHANGED_TITLE: &str = "Nothing was changed";
