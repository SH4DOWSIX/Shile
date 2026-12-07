//! The app-wide memory of folder sizes (Phase 4 task 7): every folder view's measurements go into
//! one [`SharedSizes`], so another tab on the same folder, or the folder opened again, shows its
//! sizes at once, and the loaders sort folders by them when sorting by size.
//!
//! The measuring itself is done by each view ([`crate::explorer`]'s `folder_sizing`); this is the
//! shared memory and the rule for where folders are measured: only when the setting is on, and
//! never across the network (a big share would keep the server and the network busy for minutes).

use std::sync::{Arc, Mutex, MutexGuard};

use gpui::{App, Global};
use shile_core::Location;
use shile_core::folder_sizes::{SharedSizes, SizeCache};
use shile_core::loader::FolderSizes;

use crate::places::Places;
use crate::settings;

struct GlobalSizes(SharedSizes);

impl Global for GlobalSizes {}

/// Creates the empty memory.
pub fn init(cx: &mut App) {
    cx.set_global(GlobalSizes(Arc::new(Mutex::new(SizeCache::default()))));
}

/// The shared memory, for helper threads.
pub fn shared(cx: &App) -> SharedSizes {
    cx.global::<GlobalSizes>().0.clone()
}

/// Locks `sizes` (a helper that panicked holding it leaves the sizes usable).
pub fn lock(sizes: &SharedSizes) -> MutexGuard<'_, SizeCache> {
    sizes
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Where a loader finds the measured folder sizes, to sort by them.
pub fn for_loader(cx: &App) -> FolderSizes {
    let sizes = shared(cx);
    Arc::new(move |dir| lock(&sizes).in_folder(dir))
}

/// Whether the folders in `folder` are measured: the setting is on and it isn't across the
/// network or inside an archive.
pub fn wanted(folder: &Location, cx: &App) -> bool {
    !settings::current(cx).hide_folder_sizes
        && !Places::global(cx).read(cx).is_network(folder)
        && !crate::archives::inside(&folder.path())
}
