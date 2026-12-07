//! Text about opening folders with Shile instead of File Explorer (`crate::replace_explorer`), and
//! opening one in File Explorer all the same (`crate::explorer::elsewhere`).

/// The setting (in Start-up, From other apps).
pub const SETTING: &str = "Open folders with Shile";
pub const SETTING_ABOUT: &str = "Win+E, and folders opened by shortcuts and most other apps, open in \
     Shile. So do folders double-clicked in File Explorer. Turning this off puts Windows back as it \
     was. Uninstalling Shile does that too; before deleting a portable Shile, turn this off yourself.";
/// Extra words the settings search finds it by.
pub const SETTING_KEYWORDS: [&str; 6] = [
    "default",
    "explorer",
    "replace",
    "win+e",
    "windows",
    "file manager",
];

/// Right-click menus, on a folder.
pub const OPEN_IN_EXPLORER: &str = "Open in File Explorer";
/// Title when that failed (Windows' reason follows).
pub const COULDNT_OPEN_EXPLORER: &str = "Couldn't open File Explorer";

pub const COULDNT_TITLE: &str = "Couldn't change what opens folders";

/// The setting couldn't be turned on or off; `why` is in Windows' words.
pub fn couldnt(on: bool, why: &str) -> String {
    let stands = if on {
        "Folders open as before."
    } else {
        "Some folders may still open with Shile: try turning it off again."
    };
    format!("{stands} Windows said: {why}.")
}

pub const LOST_TITLE: &str = "Folders no longer open with Shile";
pub const LOST: &str = "Something else changed what opens folders in Windows, so \"Open folders with \
     Shile\" is now off. You can turn it on again in Settings, under Start-up.";
