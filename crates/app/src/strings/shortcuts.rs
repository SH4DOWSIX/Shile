//! The list of keyboard shortcuts' text (see `crate::shortcut_list`): its category, groups, the
//! names of switches (said both ways, where the palette says what they'd do now) and the note on
//! reading "Ctrl+K, P".

use shile_core::shortcuts::key::Refusal;

use super::palette::CommandText;

const fn text(label: &'static str, keywords: &'static str) -> CommandText {
    CommandText { label, keywords }
}

/// The settings page category.
pub const CATEGORY: &str = "Shortcuts";
/// The notes above the list: their group, and each one's title and what it says.
pub const HOW_TO: &str = "How it works";
pub const CHANGING: &str = "Changing a shortcut";
pub const CHANGING_ABOUT: &str = "Click its keys, then press the new ones. The + adds another key. \
     Windows' own keys (undo, redo, cut, copy, paste, select all) and keys in a run, such as Ctrl+1 \
     to Ctrl+8, stay as they are.";
pub const KEYS_IN_A_ROW: &str = "Keys one after the other";
pub const HOW_TO_READ_ABOUT: &str = "\"Ctrl+K, P\" means: press Ctrl+K, let go, then press P. \
     Where a command has two keys, either works.";

// ─── Changing one
/// A key's tooltip, and the + button's.
pub const CHANGE: &str = "Click to change";
pub const ADD: &str = "Add a key";
/// In place of the keys of a command that has none.
pub const NO_KEY: &str = "None";
/// In the chip that waits for the new keys; after Ctrl+K, for the second one.
pub const PRESS_KEYS: &str = "Press the new keys";
pub const PRESS_SECOND: &str = "Ctrl+K, then\u{2026}";
/// Under the command, while waiting.
pub const WAITING: &str = "Hold Ctrl, Alt or both and press a key, or press a function key. \
     For two keys in a row, start with Ctrl+K. Esc leaves it as it was.";
/// The buttons under it.
pub const REMOVE: &str = "Remove this key";
pub const CANCEL: &str = "Cancel";
pub const USE_HERE: &str = "Use it here";

/// The keys pressed belong to a command that can give them up.
pub fn taken(key: &str, by: &str) -> String {
    format!(
        "{key} is already used for \u{201c}{by}\u{201d}. Use it here instead, or press other keys."
    )
}

/// The keys pressed belong to a command that always keeps them.
pub fn taken_for_good(key: &str, by: Option<&str>) -> String {
    match by {
        Some(by) => format!(
            "{key} always does \u{201c}{by}\u{201d} and can't be changed. Press other keys."
        ),
        None => format!("{key} always has another job in Shile. Press other keys."),
    }
}

/// The keys pressed can't be a shortcut.
pub fn refused(key: &str, why: Refusal) -> String {
    let why = match why {
        Refusal::Types => {
            "types text, and typing finds items in the list. Hold Ctrl or Alt with it"
        }
        Refusal::Moves => "moves around in the list. Hold Ctrl or Alt with it",
        Refusal::Windows => "belongs to Windows",
        Refusal::Escape => "has Esc in it, which always cancels",
        Refusal::LeadAlone => "starts the shortcuts with two keys in a row. Press a second key",
        Refusal::SecondHeld => {
            "has Shift, Alt or the Windows key on its second key, which must be \
             pressed on its own"
        }
        Refusal::Unreadable => "isn't a key Shile can use",
    };
    format!("{key} {why}. Press other keys.")
}

// ─── Groups
pub const GROUP_MOVING: &str = "Moving around";
pub const GROUP_LIST: &str = "The list";
pub const GROUP_SHOWS: &str = "What shows";
pub const GROUP_SORTING: &str = "Sorting";
pub const GROUP_TABS: &str = "Tabs";
pub const GROUP_WINDOW: &str = "The window";
pub const GROUP_FILES: &str = "Changing files";

// ─── Names said both ways
pub const TOGGLE_HIDDEN: CommandText = text("Show or hide hidden items", "files folders");
pub const TOGGLE_PROTECTED: CommandText = text("Show or hide protected system files", "hidden");
pub const TOGGLE_EXTENSIONS: CommandText = text("Show or hide file extensions", "names type");
pub const TOGGLE_PREVIEW: CommandText = text("Show or hide the preview pane", "details panel");
pub const TOGGLE_SHADING: CommandText =
    text("Shade alternate rows, or stop", "stripes zebra lines");
pub const TOGGLE_EXPAND_FOLDERS: CommandText = text(
    "Expand folders in the list, or stop",
    "tree nested inline arrows",
);
pub const TOGGLE_FAVORITE: CommandText = text(
    "Add this folder to favorites, or remove it",
    "star pin bookmark",
);
pub const CONTEXT_MENU: CommandText = text(
    "Open the right-click menu",
    "context menu shift+f10 options",
);
pub const UNDO: CommandText = text("Undo the last change to files", "revert back");
pub const REDO: CommandText = text("Redo the last undone change", "again");
pub const TOGGLE_PIN: CommandText = text("Pin or unpin the tab", "keep");
pub const TOGGLE_SPLIT: CommandText = text(
    "Split the window, or go back to one side",
    "split view dual pane",
);
pub const USE_ICONS: CommandText = text(
    "Show as icons, extra large to small",
    "layout grid thumbnails pictures view size",
);
pub const TOGGLE_TAGS: CommandText = text(
    "Put a tag on or take it off (Urgent to Personal)",
    "colour label mark",
);
pub const GO_TO_TAB: CommandText = text("Go to tab 1 to 8", "switch number");
pub const LAST_TAB: CommandText = text("Go to the last tab", "switch number");
pub const PALETTE: CommandText = text("Command palette", "search commands actions");

/// How a range of keys is written: "Ctrl+1 to Ctrl+8".
pub fn key_range(first: &str, last: &str) -> String {
    format!("{first} to {last}")
}
