//! Text about Shile's version and newer ones (Settings ▸ About; `crate::updates`).

use std::io::{self, ErrorKind};

use shile_core::format;
use shile_core::update::Version;
use shile_platform::web::WebError;

/// The settings category.
pub const CATEGORY: &str = "About";
pub const GROUP: &str = "Updates";
/// Extra words the settings search finds it by.
pub const KEYWORDS: [&str; 6] = ["update", "version", "new", "upgrade", "about", "download"];

/// The row's name.
pub fn title() -> String {
    format!("Shile {}", env!("CARGO_PKG_VERSION"))
}

pub const IDLE: &str = "Shile never goes online by itself: it only looks for a newer version on \
     GitHub when you click the button.";
pub const CHECKING: &str = "Looking for a newer version…";
pub const NEWEST: &str = "You have the newest version.";
pub const STOPPING: &str = "Stopping…";
pub const INSTALLING: &str = "Starting the installer. Shile closes, then opens again.";
/// The update is ready, but files are being copied or changed.
pub const MUST_WAIT: &str = "Ready to install once Shile has finished working on your files.";

pub const CHECK: &str = "Check for updates";
pub const TRY_AGAIN: &str = "Try again";
/// Opens the version's web page.
pub const ON_GITHUB: &str = "See it on GitHub";
/// What the settings search finds the list of changes by.
pub const WHATS_CHANGED: &str = "What's changed";
pub const CHANGES_KEYWORDS: [&str; 4] = ["changelog", "changes", "new", "release notes"];

/// Heading over a version's list of changes.
pub fn whats_new_in(version: Version) -> String {
    format!("What's new in Shile {version}")
}
pub const DOWNLOAD: &str = "Download";
pub const OPEN_PAGE: &str = "Open the download page";
pub const CANCEL: &str = "Cancel";
pub const INSTALL: &str = "Close Shile and install";

pub fn found(version: Version, size: u64) -> String {
    format!("Shile {version} is available ({}).", format::size(size))
}

pub fn on_page(version: Version) -> String {
    format!("Shile {version} is available. This copy can't update itself, so get it from its page.")
}

pub fn downloading(version: Version, done: u64, size: u64) -> String {
    format!(
        "Downloading Shile {version}: {} of {}",
        format::size(done),
        format::size(size)
    )
}

pub fn ready(version: Version) -> String {
    format!("Shile {version} is ready. Your tabs and settings are kept, and Shile opens again.")
}

pub const COULDNT_START: &str = "That couldn't be started. Try again in a moment.";

pub fn couldnt_check(why: &WebError) -> String {
    match why {
        WebError::Refused(404) => "No version has been published yet.".to_owned(),
        _ => format!("Couldn't look for a newer version. {}", reason(why)),
    }
}

pub fn couldnt_download(why: &WebError) -> String {
    format!("The download didn't work. {}", reason(why))
}

pub fn couldnt_install(why: &io::Error) -> String {
    format!("The update wasn't installed. {}", file_reason(why))
}

fn reason(why: &WebError) -> String {
    match why {
        WebError::Unreachable(_) => {
            "GitHub can't be reached: check your internet connection.".to_owned()
        }
        WebError::NotSecure => {
            "The connection to GitHub isn't secure, so it wasn't used.".to_owned()
        }
        WebError::Refused(403 | 429) => {
            "GitHub was asked too often. Try again in an hour.".to_owned()
        }
        WebError::Refused(number) => format!("GitHub answered with error {number}."),
        WebError::TooLong => WRONG_FILE.to_owned(),
        WebError::Stopped(why) => file_reason(why),
        WebError::Other(why) => format!("The reason: {why}."),
    }
}

const WRONG_FILE: &str = "What arrived isn't the file that was published, so it won't be used.";

fn file_reason(why: &io::Error) -> String {
    match why.kind() {
        ErrorKind::InvalidData => WRONG_FILE.to_owned(),
        ErrorKind::StorageFull => "There isn't enough space on the drive.".to_owned(),
        _ => format!("Windows said: {why}."),
    }
}
