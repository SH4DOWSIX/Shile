//! Text about Shile starting as the user signs in (`crate::start_with_windows`).

use shile_platform::start_with_windows::Trouble;

/// Group in Start-up.
pub const GROUP: &str = "When Windows starts";
pub const SETTING: &str = "Start with Windows";
pub const SETTING_ABOUT: &str = "Shile starts when you sign in, with no window, only its icon in the \
     system tray. This also turns on \"Keep running in the background\".";
/// Extra words the settings search finds it by.
pub const SETTING_KEYWORDS: [&str; 6] = [
    "startup",
    "autostart",
    "sign in",
    "log in",
    "boot",
    "background",
];

/// The user turned it on, but Windows' own settings have it off.
pub const OFF_IN_WINDOWS_TITLE: &str = "Turned off in Windows";
pub const OFF_IN_WINDOWS: &str = "Windows' own settings stop Shile from starting. To allow it, open \
     Windows' Settings, choose Apps, then Startup, and turn on Shile there.";

pub const COULDNT_TITLE: &str = "Couldn't change \"Start with Windows\"";

/// The setting couldn't be turned on or off.
pub fn couldnt(on: bool, why: &Trouble) -> String {
    match why {
        Trouble::NameTaken => {
            "Windows' Startup folder already has something called Shile that this \
             Shile didn't make, so it was left alone. Remove it there, then try again."
                .to_owned()
        }
        why if on => format!("Shile won't start with Windows: {why}."),
        why => format!("Its shortcut is still in Windows' Startup folder: {why}."),
    }
}
