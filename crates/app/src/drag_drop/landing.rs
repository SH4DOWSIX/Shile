//! What a drop does, once let go ([`land`]), after Windows' drag loop is over.
//!
//! - **Into a folder**: the items are copied or moved there, or shortcuts to them made there, as
//!   one change (the same way as a paste: names already taken are asked about, a long one gets a
//!   card in the corner, one Ctrl+Z takes it back). Dropped on a folder view's own list, what
//!   arrived is selected.
//! - **Onto FAVORITES**: the dragged folders become favorites there; files are left out (which
//!   is which is found out on a helper thread). Nothing happens to the items themselves.
//! - **Onto the tray's shelf**: they're gathered ([`crate::tray`]); nothing happens to them either.

use std::path::PathBuf;

use gpui::{App, AppContext as _, Window};
use shile_core::Location;
use shile_core::drop_effect::{self, Effect};
use shile_core::file_ops::Request;

use super::zones::{Target, Zone};
use crate::file_ops::{self, notices::Notice};
use crate::strings::drag_drop as text;

/// Does what dropping `sources` in `zone` with `effect` means.
pub(super) fn land(
    zone: Zone,
    sources: Vec<PathBuf>,
    effect: Effect,
    window: &mut Window,
    cx: &mut App,
) {
    match zone.target {
        Target::Into { folder, .. } => match zone.view.and_then(|view| view.upgrade()) {
            Some(view) => view.update(cx, |view, cx| {
                view.bring_in(effect, sources, folder, None, window, cx);
            }),
            None => {
                if let Some(request) = drop_effect::request(effect, sources, folder) {
                    transfer(request, window, cx);
                }
            }
        },
        Target::Favorite { at } => add_favorites(sources, at, window, cx),
        Target::Tray => crate::tray::add_dropped(sources, window, cx),
    }
}

/// Does a drop's `request` (no view to select what arrived in), then says what went wrong, if
/// anything.
fn transfer(request: Request, window: &mut Window, cx: &mut App) {
    let owner = crate::shell::native_window(window);
    let asker = file_ops::asking_in(window);
    let result = file_ops::perform_asking(request, owner, Some(asker), cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        // Gone only if the app is closing.
        let Ok(performed) = result.await else {
            return;
        };
        if let Some(notice) = performed.notice() {
            let told =
                cx.update_window(handle, |_, window, cx| file_ops::tell(&notice, window, cx));
            if told.is_err() {
                log::debug!("a drop finished after its window closed");
            }
        }
    })
    .detach();
}

/// Adds the folders among `sources` to the favorites at `at` (in their order), once a helper
/// thread has found which they are. Says so if none was a folder, or if some folders couldn't
/// be added (a name that isn't valid Unicode can't be shown in the sidebar).
fn add_favorites(sources: Vec<PathBuf>, at: Option<usize>, window: &mut Window, cx: &mut App) {
    // Taken out of an archive for this drag: those copies go when Shile closes.
    if sources
        .iter()
        .any(|p| crate::archives::take_out::is_passing(p))
    {
        file_ops::tell(&Notice::plain(text::PACKED_FAVORITE), window, cx);
        return;
    }
    let finding = cx.background_spawn(async move {
        sources
            .into_iter()
            .filter(|path| path.is_dir())
            .collect::<Vec<_>>()
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let folders = finding.await;
        let locations: Vec<Location> = folders
            .iter()
            .filter_map(|path| path.to_str())
            .filter_map(|text| Location::parse(text, None).ok())
            .collect();
        cx.update(|cx| crate::favorites::add_all_at(&locations, at, cx));
        let problem = if folders.is_empty() {
            Some(text::ONLY_FOLDERS)
        } else if locations.len() < folders.len() {
            Some(text::SOME_FOLDERS_NOT_ADDED)
        } else {
            None
        };
        if let Some(problem) = problem {
            let told = cx.update_window(handle, |_, window, cx| {
                file_ops::tell(&Notice::plain(problem), window, cx);
            });
            if told.is_err() {
                log::debug!("a favorites drop finished after its window closed");
            }
        }
    })
    .detach();
}
