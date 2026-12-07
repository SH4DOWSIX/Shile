//! The collection tray, app-wide (Phase 6 task 4, mockup Y1): every window's shelf
//! ([`crate::explorer`]'s `tray`) shows the same one, and it's still there after a restart.
//!
//! The rules live in [`shile_core::tray`], and the file (`tray.json`) is kept by the shared
//! [`crate::kept_file`]. Gathering changes nothing on the disk. Copying, moving and recycling go
//! through the app's file operations ([`crate::file_ops`]) like a paste or Del: names already
//! taken are asked about (S2) and one Ctrl+Z takes it back (S3). They're seen through here, not in
//! the view they were started from, so the tray is right even if that tab closes meanwhile.

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Context, Global, Subscription, WeakEntity, Window};
use shile_core::file_ops::{Change, Request};
use shile_core::tray::{self, Item, Tray};

use crate::explorer::ExplorerView;
use crate::file_ops::{self, Performed, notices::Notice};
use crate::kept_file::{self, Loaded};
use crate::strings::tray as text;

/// Whether the tray's items are being moved or recycled (nothing else may be started with them).
#[derive(Default)]
struct Leaving(bool);

impl Global for Leaving {}

/// Starts reading `tray.json` on a helper thread, overlapping GPUI's own start-up.
pub fn start_loading() -> std::io::Result<std::thread::JoinHandle<Loaded<Tray>>> {
    kept_file::start_loading(tray::default_store)
}

/// Waits for [`start_loading`] and makes the result the app's.
pub fn init(loading: std::io::Result<std::thread::JoinHandle<Loaded<Tray>>>, cx: &mut App) {
    kept_file::init(kept_file::finish_loading(loading, tray::default_store), cx);
    cx.set_global(Leaving::default());
}

/// What's gathered.
pub fn current(cx: &App) -> &Tray {
    kept_file::current(cx)
}

/// Redraws whenever the tray may have changed.
pub fn observe<V: 'static>(cx: &mut Context<V>) -> [Subscription; 2] {
    [
        kept_file::observe::<Tray, V>(cx, |_, cx| cx.notify()),
        cx.observe_global::<Leaving>(|_, cx| cx.notify()),
    ]
}

/// Whether the tray's items are being moved or recycled.
pub fn is_leaving(cx: &App) -> bool {
    cx.global::<Leaving>().0
}

/// Whether every one of `paths` is gathered (not for none).
pub fn holds_all(paths: &[PathBuf], cx: &App) -> bool {
    let tray = current(cx);
    !tray.is_empty() && !paths.is_empty() && paths.iter().all(|path| tray.contains(path))
}

/// Adds `items` (each with whether it's a folder), saying so if some couldn't be.
pub fn add(items: &[(PathBuf, bool)], window: &mut Window, cx: &mut App) {
    let usable: Vec<Item> = items
        .iter()
        .filter_map(|(path, folder)| Item::new(path, *folder))
        .collect();
    let unusable = usable.len() < items.len();
    let mut no_room = 0;
    kept_file::change(cx, |tray: &mut Tray| no_room = tray.add(usable));
    if no_room > 0 {
        file_ops::tell(&Notice::info(text::full(no_room)), window, cx);
    } else if unusable {
        file_ops::tell(&Notice::plain(text::NOT_ADDED), window, cx);
    }
}

/// Adds what was dropped on the shelf, once a helper thread has found which are folders.
pub fn add_dropped(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    // Taken out of an archive for this drag: those copies go when Shile closes.
    if paths
        .iter()
        .any(|path| crate::archives::take_out::is_passing(path))
    {
        file_ops::tell(&Notice::plain(text::PACKED), window, cx);
        return;
    }
    let finding = cx.background_spawn(async move {
        let with_kind = |path: PathBuf| {
            let folder = path.is_dir();
            (path, folder)
        };
        paths.into_iter().map(with_kind).collect::<Vec<_>>()
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let items = finding.await;
        let added = cx.update_window(handle, |_, window, cx| add(&items, window, cx));
        if added.is_err() {
            log::debug!("items were dropped on the tray of a window that closed");
        }
    })
    .detach();
}

/// Takes the items at `paths` out of the tray.
pub fn take_out<'p>(paths: impl IntoIterator<Item = &'p Path>, cx: &mut App) {
    kept_file::change(cx, |tray: &mut Tray| tray.take_out(paths));
}

/// Takes everything out of the tray.
pub fn clear(cx: &mut App) {
    kept_file::change(cx, Tray::clear);
}

/// Keeps up with the items after a change Shile made.
pub fn follow(changes: &[Change], cx: &mut App) {
    if !changes.is_empty() && !current(cx).is_empty() {
        kept_file::change(cx, |tray: &mut Tray| tray.follow(changes));
    }
}

/// Says why nothing can be done with the tray now, if so.
fn refused(window: &mut Window, cx: &mut App) -> bool {
    let why = if is_leaving(cx) {
        text::BUSY
    } else if current(cx).is_empty() {
        text::NOTHING_IN_IT
    } else {
        return false;
    };
    file_ops::tell(&Notice::plain(why), window, cx);
    true
}

/// Copies the tray's items into `dest` (they stay gathered), or moves them there (those that
/// went leave the tray). `view` then selects what arrived, if it still shows `dest`.
pub fn bring(
    moving: bool,
    dest: PathBuf,
    view: WeakEntity<ExplorerView>,
    window: &mut Window,
    cx: &mut App,
) {
    if refused(window, cx) {
        return;
    }
    let tray = current(cx);
    let gathered = tray.paths();
    let sources = if moving {
        tray.for_moving(&dest)
    } else {
        tray.for_copying(&dest)
    };
    if sources.is_empty() {
        file_ops::tell(&Notice::plain(text::ALL_HERE), window, cx);
        return;
    }
    let into = dest.clone();
    let request = if moving {
        Request::Move { sources, dest }
    } else {
        Request::Copy { sources, dest }
    };
    run(request, moving, window, cx, move |performed, window, cx| {
        if moving && let Performed::Ran { report, .. } = performed {
            let changes = &report.record.changes;
            kept_file::change(cx, |tray: &mut Tray| {
                tray.after_move(&gathered, &into, changes);
            });
        }
        let Some(window) = window else { return };
        // Says what went wrong, if anything, and selects what arrived.
        let heard = view.update(cx, |view, cx| {
            view.pasted(performed, None, into, window, cx);
        });
        if heard.is_err()
            && let Some(notice) = performed.notice()
        {
            file_ops::tell(&notice, window, cx);
        }
    });
}

/// Sends the tray's items to the Recycle Bin, as Del does (no question; one Ctrl+Z brings them all
/// back; where there's no Bin, Windows asks first). [`follow`] takes those that went out of the
/// tray.
pub fn recycle(window: &mut Window, cx: &mut App) {
    if refused(window, cx) {
        return;
    }
    let items = current(cx).for_recycling();
    let request = Request::Recycle { items };
    run(request, true, window, cx, |performed, window, cx| {
        let Some(window) = window else { return };
        if let Some(notice) = performed.notice() {
            file_ops::tell(&notice, window, cx);
            return;
        }
        // The items may be in folders that don't show, so it's said that it worked.
        if let Performed::Ran { report, .. } = performed {
            let changes = report.record.changes.iter();
            let binned = changes.filter(|c| matches!(c, Change::Recycled { .. }));
            let count = binned.count();
            if count > 0 && count == report.outcomes.len() {
                file_ops::tell(&Notice::info(text::recycled(count)), window, cx);
            }
        }
    });
}

/// Carries out `request` (`leaving`: its items leave the tray, so nothing else may be started with
/// them meanwhile), then calls `then`, with the window if it's still open.
fn run(
    request: Request,
    leaving: bool,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&Performed, Option<&mut Window>, &mut App) + 'static,
) {
    if leaving {
        cx.set_global(Leaving(true));
    }
    let owner = crate::shell::native_window(window);
    let asker = file_ops::asking_in(window);
    let result = file_ops::perform_asking(request, owner, Some(asker), cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let performed = result.await;
        cx.update(|cx| {
            if leaving {
                cx.set_global(Leaving(false));
            }
            // Gone only if the app is closing.
            let Ok(performed) = performed else { return };
            let mut then = Some(then);
            let shown = handle.update(cx, |_, window, cx| {
                if let Some(then) = then.take() {
                    then(&performed, Some(window), cx);
                }
            });
            if shown.is_err()
                && let Some(then) = then.take()
            {
                then(&performed, None, cx);
            }
        });
    })
    .detach();
}
