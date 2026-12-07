//! The sidebar's FAVORITES section (Phase 2 task 6): the user's favorites, in their order.
//!
//! - Click goes there, middle-click opens a new tab; hovering shows the folder's full path.
//! - Drag a favorite onto another to move it there (an accent line shows where it lands), onto
//!   the heading to make it first, or onto the space below the section to make it last.
//! - Files dragged from anywhere ([`crate::drag_drop`]), Shile's own list and tree included: onto the middle of a favorite, they're
//!   copied or moved into that folder (outlined); onto its top or bottom edge, the heading, or
//!   the space below, the folders among them become favorites there (an accent line shows
//!   where), as with Explorer's Quick access.
//! - Right-click: Windows' menu for the folder, with Shile's entries on top (open in a new tab or
//!   on the other side, rename the favorite in place, remove it, restore Windows' main folders;
//!   see `explorer::context_menu::sidebar`). The heading has the restore item too, so it's
//!   reachable after every favorite was removed; an empty section shows a hint instead of rows.
//!
//! The list and its changes live in [`crate::favorites`]; nothing here touches a folder.

use shile_ui::metrics::dp;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Entity, EntityId, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_component::menu::{ContextMenuExt as _, PopupMenuItem};
use shile_core::Location;
use shile_core::sidebar_layout::Section;
use shile_ui::components::{DragChip, note_menu_opened, text_tooltip};
use shile_ui::{Colors, icons::Icon, metrics};

use super::{
    MenuFor, OnMenu, OnNavigate, drop_id, folder_icon, goes_to, headings, item, label, opens_menu,
};
use crate::drag_drop::zones::{self, Depth, Target, Zone};
use crate::name_field::NameField;
use crate::{keymap, shortcut_list, strings};

/// Height of the space under the section, where a drop adds or moves a favorite to the end.
const END_ZONE_HEIGHT: gpui::Rems = dp(12.);

/// A favorite being dragged to a new place.
struct FavoriteDrag {
    /// Its position in the list.
    index: usize,
    name: SharedString,
    icon: Icon,
}

/// Starts renaming the favorite at this position.
pub type OnRename = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// What the window lends the section for editing: the rename field while one is open, and how
/// to open one.
#[derive(Clone)]
pub struct Editing {
    /// The open rename field, if any, and the position of the favorite it renames.
    pub renaming: Option<(usize, Entity<NameField>)>,
    /// Opens a rename field.
    pub on_rename: OnRename,
}

/// The section's items for the sidebar's list: heading, favorites (or a hint; neither while it's
/// collapsed) and the space below.
pub fn render(
    current: Option<&Location>,
    editing: &Editing,
    on_navigate: &OnNavigate,
    on_menu: &OnMenu,
    scope: EntityId,
    c: &Colors,
    cx: &App,
) -> Vec<AnyElement> {
    if headings::is_collapsed(Section::Favorites, cx) {
        return vec![section_heading(scope, c, cx), end_zone(scope, c, cx)];
    }
    let shown = crate::favorites::shown(cx);
    let renaming = editing
        .renaming
        .as_ref()
        .filter(|(index, _)| shown.iter().any(|f| f.index == *index));
    let mut items = vec![section_heading(scope, c, cx)];
    if shown.is_empty() {
        items.push(empty_hint(scope, c, cx));
    }
    for favorite in shown {
        let index = favorite.index;
        let here = current.is_some_and(|current| favorite.location.same_folder(current));
        let icon = favorite.known.map_or(Icon::Folder, folder_icon);
        let row = item(("favorite", index), here, c).h(metrics::SIDEBAR_ITEM_HEIGHT);
        if let Some((_, field)) = renaming.filter(|(renamed, _)| *renamed == index) {
            let icon = icon.render(metrics::ICON_SIZE, if here { c.accent } else { c.muted });
            items.push(row.child(icon).child(field.clone()).into_any_element());
            continue;
        }
        let row = drop_zones(row, index, &favorite.location, &favorite.label, scope, cx)
            .child(icon.render(metrics::ICON_SIZE, if here { c.accent } else { c.muted }));
        let drag = FavoriteDrag {
            index,
            name: favorite.label.clone().into(),
            icon,
        };
        let accent = c.accent;
        let row = row
            .child(label(&favorite.label, c))
            .tooltip(text_tooltip(favorite.location.to_string()))
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|cx| DragChip::new(drag.icon, drag.name.clone(), cx))
            })
            // The line shows where the dragged favorite would land: below this one when it comes
            // from above, above it when it comes from below.
            .drag_over::<FavoriteDrag>(move |style, drag, _, _| {
                if drag.index < index {
                    style.border_b_2().border_color(accent)
                } else if drag.index > index {
                    style.border_t_2().border_color(accent)
                } else {
                    style
                }
            })
            .on_drop(move |drag: &FavoriteDrag, _, cx| {
                crate::favorites::move_to(drag.index, index, cx);
            });
        let row = opens_menu(
            row,
            MenuFor::Favorite(index, favorite.location.clone()),
            on_menu,
        );
        items.push(goes_to(row, favorite.location, on_navigate).into_any_element());
    }
    items.push(end_zone(scope, c, cx));
    items
}

/// FAVORITES: a drop here puts the favorite or folder first; right-click to restore Windows'
/// folders, or to move or hide the section.
fn section_heading(scope: EntityId, c: &Colors, cx: &App) -> AnyElement {
    let accent = c.accent;
    let heading_zone = add_zone(drop_id(scope, "favorites-heading"), Some(0));
    let hovered = zones::is_hovered(&heading_zone.id, cx);
    let element = div()
        .id("favorites-heading")
        .flex_none()
        .when(hovered, |this| this.child(zones::insert_line(true, cx)));
    zones::zone(element, move |_, _| Some(heading_zone.clone()))
        .child(headings::heading(Section::Favorites, c, cx))
        .drag_over::<FavoriteDrag>(move |style, _, _, _| style.border_b_2().border_color(accent))
        .on_drop(|drag: &FavoriteDrag, _, cx| crate::favorites::move_to(drag.index, 0, cx))
        .context_menu(|menu, _, cx| {
            let menu = menu.item(restore_item(cx)).separator();
            crate::arrangement::heading_menu(menu, Section::Favorites, cx)
        })
        .into_any_element()
}

/// Shown instead of rows when there are no favorites; a drop here adds the folder.
fn empty_hint(scope: EntityId, c: &Colors, cx: &App) -> AnyElement {
    let key = shortcut_list::hint(&keymap::ToggleFavorite, cx);
    let hint_zone = add_zone(drop_id(scope, "favorites-empty"), None);
    let hovered = zones::is_hovered(&hint_zone.id, cx);
    let element = div().id("favorites-empty").when(hovered, |this| {
        this.child(zones::outline(metrics::SIDEBAR_ITEM_RADIUS, cx))
    });
    zones::zone(element, move |_, _| Some(hint_zone.clone()))
        .flex_none()
        .w_full()
        .h(metrics::SIDEBAR_ITEM_HEIGHT)
        .flex()
        .items_center()
        .pl(metrics::SIDEBAR_ARROW_COLUMN)
        .pr(dp(8.))
        .rounded(metrics::SIDEBAR_ITEM_RADIUS)
        .child(
            label(&strings::favorites_empty(key.as_deref()), c)
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.faint),
        )
        .context_menu(|menu, _, cx| {
            note_menu_opened();
            menu.item(restore_item(cx))
        })
        .into_any_element()
}

/// The space under the section: a drop here puts the favorite or folder last.
fn end_zone(scope: EntityId, c: &Colors, cx: &App) -> AnyElement {
    let accent = c.accent;
    let end = add_zone(drop_id(scope, "favorites-end"), None);
    let hovered = zones::is_hovered(&end.id, cx);
    let element = div()
        .id("favorites-end")
        .when(hovered, |this| this.child(zones::insert_line(false, cx)));
    zones::zone(element, move |_, _| Some(end.clone()))
        .flex_none()
        .w_full()
        .h(END_ZONE_HEIGHT)
        .drag_over::<FavoriteDrag>(move |style, _, _, _| style.border_t_2().border_color(accent))
        .on_drop(|drag: &FavoriteDrag, _, cx| {
            crate::favorites::move_to(drag.index, usize::MAX, cx);
        })
        .into_any_element()
}

/// A zone where dropped folders become favorites at `at` (`None`: at the end).
fn add_zone(id: impl Into<gpui::ElementId>, at: Option<usize>) -> Zone {
    Zone {
        id: id.into(),
        target: Target::Favorite { at },
        depth: Depth::Item,
        view: None,
        on_rest: None,
    }
}

/// A favorite's drop zones: its middle drops files into the folder (outlined), its top and
/// bottom quarters add folders as favorites before or after it (an accent line).
fn drop_zones(
    row: gpui::Stateful<gpui::Div>,
    index: usize,
    location: &Location,
    label: &str,
    scope: EntityId,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let inside = Zone::into(
        drop_id(scope, format!("favorite:{index}")),
        location.path(),
        label.to_owned(),
        Depth::Item,
    );
    let before = add_zone(
        drop_id(scope, format!("favorite-before:{index}")),
        Some(index),
    );
    let after = add_zone(
        drop_id(scope, format!("favorite-after:{index}")),
        Some(index + 1),
    );
    let row = row
        .relative()
        .when(zones::is_hovered(&inside.id, cx), |row| {
            row.child(zones::outline(metrics::SIDEBAR_ITEM_RADIUS, cx))
        })
        .when(zones::is_hovered(&before.id, cx), |row| {
            row.child(zones::insert_line(false, cx))
        })
        .when(zones::is_hovered(&after.id, cx), |row| {
            row.child(zones::insert_line(true, cx))
        });
    zones::zone(row, move |at, bounds| {
        let edge = bounds.size.height / 4.;
        Some(if at.y < bounds.top() + edge {
            before.clone()
        } else if at.y > bounds.bottom() - edge {
            after.clone()
        } else {
            inside.clone()
        })
    })
}

/// "Restore Windows folders", greyed out while none is missing.
fn restore_item(cx: &App) -> PopupMenuItem {
    PopupMenuItem::new(strings::FAVORITE_MENU_RESTORE)
        .disabled(!crate::favorites::can_restore_known(cx))
        .on_click(|_, _, cx| crate::favorites::restore_known(cx))
}
