//! The toolbar's View button (Phase 2 task 13; it was the eye button of Phase 1 task 13) and what
//! it changes: the folder's layout (Details / Icons / Columns, Phase 4 tasks 2 and 10, remembered
//! per folder: see
//! [`super::layout`]) with the icons' picture size, the rows' density (Compact / Standard /
//! Comfortable) and shading, and what shows (hidden items, protected system files, file name
//! extensions). The button shows the layout in use.
//!
//! Density, shading and the show switches are settings, so every view follows them and they're
//! remembered. The menu stays open,
//! so several can be changed in a row; each switch shows its shortcut (Ctrl+H, Ctrl+Shift+H,
//! Ctrl+K, E, Ctrl+K, A: see [`super::view_actions`]); Ctrl+K, L goes round the densities. The
//! rules for what each show switch shows live in [`shile_core::visibility`]; the view applies
//! them before the filter (see [`super::filtering`]). In the details layout the menu also picks
//! the grouping (Phase 4 task 8, remembered per folder: see [`super::grouping`]; Ctrl+K, G goes
//! round them; the icons view too), and in the details layout "Expand folders in the list" (Phase
//! 4 task 9, a setting: see [`super::inline_folders`]). The column view ([`super::column_view`])
//! is never grouped: there the menu has only the row densities.

use gpui::{Action, Anchor, App, Context, Entity, IntoElement, ParentElement as _, Styled as _};
use gpui_component::popover::{Popover, PopoverState};
use gpui_component::v_flex;
use shile_core::grouping::GroupBy;
use shile_core::row_density::RowDensity;
use shile_core::view_layout::{IconSize, Layout};
use shile_ui::components::{IconButton, MenuItem, Segmented, menu_heading};
use shile_ui::icons::Icon;
use shile_ui::metrics::dp;

use super::ExplorerView;
use crate::{keymap, settings, shortcut_list, strings};

impl ExplorerView {
    /// Follows a settings change: re-works out the rows if it changes which items show, and
    /// redraws (other settings, like the preview pane's, change only how the view looks). The
    /// sidebar tree's own setting is passed on to it. The Home page reads the recent files if they
    /// were just switched on.
    pub(super) fn settings_changed(&mut self, cx: &mut Context<Self>) {
        if self.at_home() {
            self.want_recent_files(false, cx);
        }
        let location = self.shows_folder().then(|| self.folder.clone());
        self.tree
            .update(cx, |tree, cx| tree.settings_changed(location.as_ref(), cx));
        // The default sort order may have changed.
        self.follow_remembered_sort(cx);
        // And the default grouping.
        self.follow_grouping(cx);
        self.inline_follow_setting(cx);
        self.sizes_settings_changed(cx);
        let visibility = settings::current(cx).visibility();
        if visibility == self.visibility {
            cx.notify();
            return;
        }
        let same_items = visibility.same_items_as(&self.visibility);
        self.visibility = visibility;
        if !same_items {
            let before = self.recompute_rows();
            self.selection.remap(&before, &self.rows);
            // Search results were found with the old switches: search again, afresh.
            self.search_again(false, cx);
        }
        cx.notify();
    }
}

/// Flips "show hidden items" (Ctrl+H).
pub fn toggle_hidden(cx: &mut App) {
    settings::update(cx, |s| s.show_hidden = !s.show_hidden);
}

/// Flips "show protected system files" (Ctrl+Shift+H).
pub fn toggle_protected(cx: &mut App) {
    settings::update(cx, |s| s.show_protected_files = !s.show_protected_files);
}

/// Flips "show file extensions" (Ctrl+K, E).
pub fn toggle_extensions(cx: &mut App) {
    settings::update(cx, |s| s.hide_extensions = !s.hide_extensions);
}

/// Packs the rows as `density` says (the View menu, the palette).
pub fn set_density(density: RowDensity, cx: &mut App) {
    settings::update(cx, |s| s.row_density = density);
}

/// The next row density, going round (Ctrl+K, L).
pub fn cycle_density(cx: &mut App) {
    settings::update(cx, |s| s.row_density = s.row_density.next());
}

/// Flips "shade alternate rows" (Ctrl+K, A).
pub fn toggle_shading(cx: &mut App) {
    settings::update(cx, |s| s.shade_alternate_rows = !s.shade_alternate_rows);
}

/// Flips "expand folders in the list" (Ctrl+K, T; Phase 4 task 9).
pub fn toggle_expanding(cx: &mut App) {
    settings::update(cx, |s| s.expand_folders_in_list = !s.expand_folders_in_list);
}

/// The toolbar's View button and its menu, acting on `view` (showing `layout`).
pub fn button(view: Entity<ExplorerView>, layout: Layout) -> impl IntoElement {
    let icon = match layout {
        Layout::Details => Icon::View,
        Layout::Icons => Icon::ViewIcons,
        Layout::Columns => Icon::ViewColumns,
    };
    Popover::new("view-options")
        .anchor(Anchor::TopRight)
        .trigger(IconButton::new(
            "view-options-button",
            icon,
            strings::TOOLTIP_VIEW_OPTIONS,
        ))
        .content(move |_, _, cx| menu(&view, cx))
}

fn menu(view: &Entity<ExplorerView>, cx: &mut Context<PopoverState>) -> impl IntoElement + use<> {
    let s = settings::current(cx);
    let (hidden, protected, extensions) =
        (s.show_hidden, s.show_protected_files, !s.hide_extensions);
    let (current, shaded) = (s.row_density, s.shade_alternate_rows);
    let expanding = s.expand_folders_in_list;
    let (layout, icon_size, grouped_by) = {
        let view = view.read(cx);
        (view.layout(cx), view.icon_size(cx), view.group_by())
    };
    let picker = view.clone();
    let layouts = Segmented::new(
        "view-layout",
        [
            strings::LAYOUT_DETAILS,
            strings::LAYOUT_ICONS,
            strings::LAYOUT_COLUMNS,
        ],
    )
    .picked(Some(match layout {
        Layout::Details => 0,
        Layout::Icons => 1,
        Layout::Columns => 2,
    }))
    .on_pick(move |&picked, window, cx| {
        let layout = match picked {
            0 => Layout::Details,
            1 => Layout::Icons,
            _ => Layout::Columns,
        };
        picker.update(cx, |view, cx| view.set_layout(layout, cx));
        window.refresh();
    });
    // Group by, in the details list and the icons view (Phase 4 task 8).
    let groupings = GroupBy::ALL.map(|by| {
        let view = view.clone();
        let item = MenuItem::new(("group-by", by as usize), by.label())
            .checked(grouped_by == by)
            .on_click(move |_, window, cx| {
                view.update(cx, |view, cx| view.set_group_by(by, cx));
                window.refresh();
            });
        match shortcut_list::hint(&keymap::SetGroupBy(by), cx) {
            Some(hint) => item.hint(hint),
            None => item,
        }
    });
    let mut list = v_flex()
        .w(dp(280.))
        .gap(dp(2.))
        .child(menu_heading(strings::VIEW_MENU_LAYOUT, cx))
        .child(gpui::div().px(dp(8.)).py(dp(2.)).child(layouts))
        .child(gpui::div().h(dp(4.)));
    if layout != Layout::Columns {
        list = list
            .child(menu_heading(strings::VIEW_MENU_GROUP_BY, cx))
            .children(groupings)
            .child(gpui::div().h(dp(4.)));
    }
    if layout == Layout::Icons {
        let named = icon_size.name();
        let sizes = IconSize::NAMED.map(|(size, name)| {
            let view = view.clone();
            let item = MenuItem::new(("picture-size", usize::from(size.px())), name)
                .checked(name == named)
                .on_click(move |_, window, cx| {
                    view.update(cx, |view, cx| view.use_icons(size, cx));
                    window.refresh();
                });
            match shortcut_list::hint(&keymap::UseIcons(size.px()), cx) {
                Some(hint) => item.hint(hint),
                None => item,
            }
        });
        list = list
            .child(menu_heading(strings::VIEW_MENU_PICTURE_SIZE, cx))
            .children(sizes);
    } else {
        let densities = RowDensity::ALL.map(|density| {
            MenuItem::new(("row-density", density as usize), density.label())
                .checked(current == density)
                .on_click(move |_, window, cx| {
                    set_density(density, cx);
                    window.refresh();
                })
        });
        list = list
            .child(menu_heading(strings::VIEW_MENU_ROWS, cx))
            .children(densities);
    }
    if layout == Layout::Details {
        list = list
            .child(switch(
                "shade-rows",
                strings::SHADE_ALTERNATE_ROWS,
                shaded,
                &keymap::ToggleRowShading,
                toggle_shading,
                cx,
            ))
            .child(switch(
                "expand-folders",
                strings::EXPAND_FOLDERS_IN_LIST,
                expanding,
                &keymap::ToggleExpandFolders,
                toggle_expanding,
                cx,
            ));
    }
    list.child(gpui::div().h(dp(4.)))
        .child(menu_heading(strings::VIEW_OPTIONS_HEADING, cx))
        .child(switch(
            "show-hidden",
            strings::SHOW_HIDDEN,
            hidden,
            &keymap::ToggleHidden,
            toggle_hidden,
            cx,
        ))
        .child(switch(
            "show-protected",
            strings::SHOW_PROTECTED,
            protected,
            &keymap::ToggleProtected,
            toggle_protected,
            cx,
        ))
        .child(switch(
            "show-extensions",
            strings::SHOW_EXTENSIONS,
            extensions,
            &keymap::ToggleExtensions,
            toggle_extensions,
            cx,
        ))
}

/// A menu row that flips one setting, with the shortcut that does the same. The menu stays open
/// and redraws with the new tick.
fn switch(
    id: &'static str,
    label: &'static str,
    on: bool,
    action: &dyn Action,
    flip: fn(&mut App),
    cx: &App,
) -> MenuItem {
    let item = MenuItem::new(id, label)
        .checked(on)
        .on_click(move |_, window, cx| {
            flip(cx);
            window.refresh();
        });
    match shortcut_list::hint(action, cx) {
        Some(hint) => item.hint(hint),
        None => item,
    }
}
