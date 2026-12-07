//! The folders opened most recently, app-wide (Phase 2 task 11): the command palette lists them
//! so the user can jump back.
//!
//! Every folder view reports the folder it shows ([`visited`]); the rules (newest first, no
//! repeats, at most 20) live in [`shile_core::recent_folders`], and the file
//! (`recent_folders.json`) is kept by the shared [`crate::kept_file`].

use gpui::App;
use shile_core::Location;
use shile_core::recent_folders::RecentFolders;

use crate::kept_file::{self, Loaded};

/// Starts reading `recent_folders.json` on a helper thread, overlapping GPUI's own start-up.
pub fn start_loading() -> std::io::Result<std::thread::JoinHandle<Loaded<RecentFolders>>> {
    kept_file::start_loading(shile_core::recent_folders::default_store)
}

/// Waits for [`start_loading`] and makes the result the app's.
pub fn init(
    loading: std::io::Result<std::thread::JoinHandle<Loaded<RecentFolders>>>,
    cx: &mut App,
) {
    let loaded = kept_file::finish_loading(loading, shile_core::recent_folders::default_store);
    kept_file::init(loaded, cx);
}

/// A folder view just showed `folder`: it goes to the top of the list.
pub fn visited(folder: &Location, cx: &mut App) {
    kept_file::change(cx, |recent: &mut RecentFolders| recent.visit(folder));
}

/// Forgets `folders` (full paths), until they're opened again.
pub fn forget(folders: &[String], cx: &mut App) {
    kept_file::change(cx, |recent: &mut RecentFolders| {
        for folder in recent.folders() {
            if folders.contains(&folder.to_string()) {
                recent.forget(&folder);
            }
        }
    });
}

/// The recent folders, newest first.
pub fn list(cx: &App) -> Vec<Location> {
    kept_file::current::<RecentFolders>(cx).folders()
}
