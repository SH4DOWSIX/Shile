//! The folder view's keyboard commands about how the folder looks (Phase 2 task 12): the show
//! switches (hidden items, protected files, extensions, the preview pane), the rows' density and
//! shading, the layout (details or icons at a size, Phase 4 task 2), grouping (task 8), sorting by a column or
//! turning the order round, and resetting this folder's view or making it every folder's.
//!
//! Each does what the matching button or menu item does (the View button, the sort button, the
//! column headings' right-click menu); the keys are in [`crate::keymap`]. They're only listened
//! for while a folder shows, not on the Home page.

use gpui::{Context, Div, InteractiveElement as _, Stateful};
use shile_core::view_layout::{IconSize, Layout};

use super::{ExplorerView, preview_pane, view_options};
use crate::{folder_views, keymap};

/// Adds the commands to the folder view's element.
pub(super) fn listen(view: Stateful<Div>, cx: &mut Context<ExplorerView>) -> Stateful<Div> {
    view.on_action(|_: &keymap::ToggleHidden, _, cx| view_options::toggle_hidden(cx))
        .on_action(|_: &keymap::ToggleProtected, _, cx| view_options::toggle_protected(cx))
        .on_action(|_: &keymap::ToggleExtensions, _, cx| view_options::toggle_extensions(cx))
        .on_action(|_: &keymap::TogglePreviewPane, _, cx| preview_pane::toggle(cx))
        .on_action(|_: &keymap::CycleRowDensity, _, cx| view_options::cycle_density(cx))
        .on_action(|a: &keymap::SetRowDensity, _, cx| view_options::set_density(a.0, cx))
        .on_action(|_: &keymap::ToggleRowShading, _, cx| view_options::toggle_shading(cx))
        .on_action(|_: &keymap::ToggleExpandFolders, _, cx| {
            view_options::toggle_expanding(cx);
        })
        .on_action(cx.listener(|v, action: &keymap::SortBy, _, cx| {
            let order = v.list_order().chosen(action.0);
            v.set_sort(order, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::ReverseSort, _, cx| {
            let order = v.list_order();
            v.set_sort(order.with_descending(!order.descending), cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::ResetFolderView, _, cx| {
            if let Some(folder) = v.place().folder().cloned() {
                folder_views::forget(&folder, cx);
            }
        }))
        .on_action(cx.listener(|v, _: &keymap::UseDetails, _, cx| {
            v.set_layout(Layout::Details, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::UseColumns, _, cx| {
            v.set_layout(Layout::Columns, cx);
        }))
        .on_action(cx.listener(|v, action: &keymap::UseIcons, _, cx| {
            v.use_icons(IconSize::new(action.0), cx);
        }))
        .on_action(cx.listener(|v, action: &keymap::SetGroupBy, _, cx| {
            v.set_group_by(action.0, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::CycleGroupBy, _, cx| v.cycle_group_by(cx)))
        .on_action(cx.listener(|v, _: &keymap::CollapseAllGroups, _, cx| {
            v.set_all_groups(true, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::ExpandAllGroups, _, cx| {
            v.set_all_groups(false, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::UseViewEverywhere, _, cx| {
            if let Some(folder) = v.place().folder().cloned() {
                folder_views::use_everywhere(&folder, cx);
            }
        }))
}
