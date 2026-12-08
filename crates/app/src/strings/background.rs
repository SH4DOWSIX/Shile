//! Text about Shile running with no window open (`crate::background`): its setting, and its icon in
//! the system tray.

/// Group in Start-up.
pub const GROUP: &str = "When Shile closes";
pub const SETTING: &str = "Keep running in the background";
pub const SETTING_ABOUT: &str = "Closing the last window leaves Shile running, with an icon in the \
     system tray. Whole-PC search stays up to date, and Shile opens faster. To quit, right-click the icon.";
/// Extra words the settings search finds it by.
pub const SETTING_KEYWORDS: [&str; 7] = [
    "tray",
    "system tray",
    "icon",
    "clock",
    "notification area",
    "quit",
    "close",
];

/// The icon's menu.
pub const OPEN: &str = "Open Shile";
pub const QUIT: &str = "Quit Shile";

/// Said once, the first time the last window closes and Shile stays.
pub const STILL_RUNNING: &str = "Shile is still running";
pub const HOW_TO_QUIT: &str =
    "Click its icon in the system tray to open it. Right-click the icon to quit.";
