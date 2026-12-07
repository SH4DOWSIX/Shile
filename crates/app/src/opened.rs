//! What the user opens, app-wide (Phase 5 task 7), so searches can list it first.
//!
//! Folder views report each folder shown ([`visited`]) and each file opened ([`opened_file`]); a
//! search asks for what to put first ([`most`]). The rules (weights that fade, at most 500 items)
//! live in [`shile_core::search::opened`], and the file (`opened.json`) is kept by the shared
//! [`crate::kept_file`]. With "Put what you open most first" off in Settings ▸ Search nothing is
//! remembered and nothing is put first; [`clear`] forgets it all.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::App;
use shile_core::Location;
use shile_core::search::OpenedMost;
use shile_core::search::opened::{self, Opened};

use crate::kept_file::{self, Loaded};
use crate::settings;

/// Starts reading `opened.json` on a helper thread, overlapping GPUI's own start-up.
pub fn start_loading() -> std::io::Result<std::thread::JoinHandle<Loaded<Opened>>> {
    kept_file::start_loading(opened::default_store)
}

/// Waits for [`start_loading`] and makes the result the app's.
pub fn init(loading: std::io::Result<std::thread::JoinHandle<Loaded<Opened>>>, cx: &mut App) {
    let loaded = kept_file::finish_loading(loading, opened::default_store);
    kept_file::init(loaded, cx);
}

/// A folder view just showed `folder`.
pub fn visited(folder: &Location, cx: &mut App) {
    remember(&folder.to_string(), cx);
}

/// The file at `path` was just opened with its program.
pub fn opened_file(path: &Path, cx: &mut App) {
    // A path that can't be held exactly as text couldn't be recognised again.
    if let Some(path) = path.to_str() {
        remember(path, cx);
    }
}

fn remember(path: &str, cx: &mut App) {
    if is_on(cx) {
        kept_file::change(cx, |opened: &mut Opened| opened.open(path, now()));
    }
}

/// What to put first in a search of `root`, if there's anything.
pub fn most(root: &Path, cx: &App) -> Option<OpenedMost> {
    if !is_on(cx) {
        return None;
    }
    OpenedMost::new(kept_file::current(cx), root, now())
}

/// How many files and folders are remembered.
pub fn count(cx: &App) -> usize {
    kept_file::current::<Opened>(cx).len()
}

/// Forgets everything opened so far.
pub fn clear(cx: &mut App) {
    kept_file::change(cx, Opened::clear);
    // The settings page shows how many there are.
    cx.refresh_windows();
}

fn is_on(cx: &App) -> bool {
    !settings::current(cx).forget_opened
}

/// Seconds since 1970.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
