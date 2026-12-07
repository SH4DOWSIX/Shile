//! Live folder watching for the whole app (Phase 1 task 11).
//!
//! Two watcher threads, made at start-up: one for local folders and one for network folders, so a
//! slow or vanished server can only ever delay other network folders, never local ones
//! (docs/PLAN.md §5.2). Views ask [`watch`] for the folder they show and keep the handle; dropping
//! it stops watching.
//!
//! If a watcher can't start, the app still works: views just don't update on their own (F5 still
//! refreshes).

use gpui::{App, Global};
use shile_core::Location;
use shile_core::changes::WatchEvent;
use shile_platform::{WatchHandle, Watcher};

use crate::places::Places;

/// The app's two watchers.
struct Watching {
    local: Option<Watcher>,
    network: Option<Watcher>,
}

impl Global for Watching {}

/// Starts the watcher threads.
pub fn init(cx: &mut App) {
    cx.set_global(Watching {
        local: start("watch-local"),
        network: start("watch-network"),
    });
}

fn start(name: &str) -> Option<Watcher> {
    Watcher::new(name)
        .inspect_err(|e| log::error!("folder watcher {name} didn't start: {e}"))
        .ok()
}

/// Starts watching `location`; `sink` gets its events on a watcher thread. `None` if watching
/// isn't available. A computer on the network (`\\server`) isn't a folder Windows can watch: its
/// list of shares is only re-read with F5.
pub fn watch(
    location: &Location,
    cx: &App,
    sink: impl Fn(WatchEvent) + Send + 'static,
) -> Option<WatchHandle> {
    // Nor is the inside of an archive.
    if location.is_server() || crate::archives::inside(&location.path()) {
        return None;
    }
    let watching = cx.global::<Watching>();
    let watcher = if Places::global(cx).read(cx).is_network(location) {
        watching.network.as_ref()
    } else {
        watching.local.as_ref()
    }?;
    Some(watcher.watch(location.path(), sink))
}

/// Starts watching `path`, a folder on a local drive that isn't one a tab can show (the Recycle
/// Bin's own folders); `sink` gets its events on the local watcher's thread. `None` if watching
/// isn't available.
pub fn watch_local(
    path: std::path::PathBuf,
    cx: &App,
    sink: impl Fn(WatchEvent) + Send + 'static,
) -> Option<WatchHandle> {
    let watcher = cx.global::<Watching>().local.as_ref()?;
    Some(watcher.watch(path, sink))
}
