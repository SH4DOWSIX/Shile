//! Per-folder view memory (Phase 2 task 9), app-wide: which sort order, columns, layout, picture
//! size and grouping each folder is shown with. A folder the user sorted, whose columns they
//! resized or moved, that they switched to icons or zoomed (Phase 4 task 2), or grouped (task 8),
//! keeps its own; every other folder uses the defaults in the settings (`sort`, `columns`,
//! `layout`, `icon_size`, `group_by`).
//!
//! The rules live in [`shile_core::folder_views`]; the file (`folder_views.json`) is kept by the
//! shared [`crate::kept_file`]. Folder views follow changes through [`observe`], so two tabs on
//! the same folder always agree.

use gpui::{App, Context, Subscription};
use shile_core::Location;
use shile_core::columns::ColumnLayout;
use shile_core::folder_views::FolderViews;
use shile_core::grouping::GroupBy;
use shile_core::sort::SortOrder;
use shile_core::view_layout::{IconSize, Layout};

use crate::kept_file::{self, Loaded};
use crate::settings;

/// Starts reading `folder_views.json` on a helper thread, overlapping GPUI's own start-up.
pub fn start_loading() -> std::io::Result<std::thread::JoinHandle<Loaded<FolderViews>>> {
    kept_file::start_loading(shile_core::folder_views::default_store)
}

/// Waits for [`start_loading`] and makes the result the app's.
pub fn init(loading: std::io::Result<std::thread::JoinHandle<Loaded<FolderViews>>>, cx: &mut App) {
    let loaded = kept_file::finish_loading(loading, shile_core::folder_views::default_store);
    kept_file::init(loaded, cx);
}

fn views(cx: &App) -> &FolderViews {
    kept_file::current::<FolderViews>(cx)
}

/// The sort order `folder` is shown in.
pub fn sort_for(folder: &Location, cx: &App) -> SortOrder {
    views(cx).sort_for(folder, settings::current(cx).sort)
}

/// The columns `folder` is shown with.
pub fn columns_for(folder: &Location, cx: &App) -> ColumnLayout {
    views(cx)
        .columns_for(folder, &settings::current(cx).columns)
        .clone()
}

/// The layout `folder` is shown in. A default of Columns (kept by an older Shile) counts as
/// Details: the column view is only ever a folder's own choice.
pub fn layout_for(folder: &Location, cx: &App) -> Layout {
    let default = match settings::current(cx).layout {
        Layout::Columns => Layout::Details,
        layout => layout,
    };
    views(cx).layout_for(folder, default)
}

/// The picture size of `folder`'s icons view.
pub fn icon_size_for(folder: &Location, cx: &App) -> IconSize {
    views(cx).icon_size_for(folder, settings::current(cx).icon_size)
}

/// What `folder`'s details list is grouped by.
pub fn group_for(folder: &Location, cx: &App) -> GroupBy {
    views(cx).group_for(folder, settings::current(cx).group_by)
}

/// Whether `folder` has a view of its own (sort or columns).
pub fn has_own(folder: &Location, cx: &App) -> bool {
    views(cx).get(folder).is_some()
}

/// How many folders have a view of their own.
pub fn count(cx: &App) -> usize {
    views(cx).len()
}

/// Remembers the sort order the user chose in `folder`.
pub fn remember_sort(folder: &Location, order: SortOrder, cx: &mut App) {
    let default = settings::current(cx).sort;
    kept_file::change(cx, |views: &mut FolderViews| {
        views.set_sort(folder, order, default);
    });
}

/// Remembers the columns the user arranged in `folder`.
pub fn remember_columns(folder: &Location, layout: ColumnLayout, cx: &mut App) {
    let default = settings::current(cx).columns.clone();
    kept_file::change(cx, |views: &mut FolderViews| {
        views.set_columns(folder, layout, &default);
    });
}

/// Remembers the layout the user chose in `folder`.
pub fn remember_layout(folder: &Location, layout: Layout, cx: &mut App) {
    let default = settings::current(cx).layout;
    kept_file::change(cx, |views: &mut FolderViews| {
        views.set_layout(folder, layout, default);
    });
}

/// Remembers the picture size the user chose in `folder`.
pub fn remember_icon_size(folder: &Location, size: IconSize, cx: &mut App) {
    let default = settings::current(cx).icon_size;
    kept_file::change(cx, |views: &mut FolderViews| {
        views.set_icon_size(folder, size, default);
    });
}

/// Remembers the grouping the user chose in `folder`.
pub fn remember_group(folder: &Location, group: GroupBy, cx: &mut App) {
    let default = settings::current(cx).group_by;
    kept_file::change(cx, |views: &mut FolderViews| {
        views.set_group(folder, group, default);
    });
}

/// Forgets `layout` in every folder that remembers it (they follow the default layout again).
pub fn forget_layout(layout: Layout, cx: &mut App) {
    kept_file::change(cx, |views: &mut FolderViews| views.forget_layout(layout));
}

/// Puts `folder` back to the defaults.
pub fn forget(folder: &Location, cx: &mut App) {
    kept_file::change(cx, |views: &mut FolderViews| views.forget(folder));
}

/// Puts every folder back to the defaults.
pub fn forget_all(cx: &mut App) {
    kept_file::change(cx, FolderViews::clear);
}

/// "Use this view for every folder": `folder`'s sort, columns, layout, picture size and grouping
/// become the defaults, and every folder's own view is forgotten (as Explorer's "Apply to folders" does).
/// The column view never becomes the default (it's a tab mode, left by choosing another layout,
/// and no folder goes back into it by itself), so from there the default layout is kept.
pub fn use_everywhere(folder: &Location, cx: &mut App) {
    let (sort, columns) = (sort_for(folder, cx), columns_for(folder, cx));
    let layout = match layout_for(folder, cx) {
        Layout::Columns => settings::current(cx).layout,
        layout => layout,
    };
    let icon_size = icon_size_for(folder, cx);
    let group_by = group_for(folder, cx);
    settings::update(cx, |s| {
        s.group_by = group_by;
        s.sort = sort;
        s.columns = columns;
        s.layout = layout;
        s.icon_size = icon_size;
    });
    forget_all(cx);
}

/// Calls `on_change` on `view` whenever the folder views may have changed.
pub fn observe<V: 'static>(
    cx: &mut Context<V>,
    on_change: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    kept_file::observe::<FolderViews, V>(cx, on_change)
}
