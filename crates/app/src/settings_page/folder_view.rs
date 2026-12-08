//! The settings page's "Folders" card (in Files and folders): opening folders inside the list, and
//! the view every folder starts with: its layout, picture size, sort order, grouping and columns.
//! Folders the user changed themselves keep their own view ([`crate::folder_views`]); the last row counts them and
//! can forget them all.

use gpui::{App, ParentElement as _, Styled as _};
use gpui_component::{Disableable as _, h_flex};
use shile_core::columns::ColumnLayout;
use shile_core::grouping::GroupBy;
use shile_core::sort::{SortKey, SortOrder};
use shile_core::view_layout::{IconSize, Layout};

use super::controls::{Choice, button, note, switch};
use super::item::{Item, Reset};
use crate::{folder_views, keymap, settings, strings};

/// The sort orders offered, each with its wording.
const SORT_CHOICES: [(SortKey, bool, &str); 14] = [
    (SortKey::Name, false, strings::SORT_NAME_UP),
    (SortKey::Name, true, strings::SORT_NAME_DOWN),
    (SortKey::Modified, true, strings::SORT_MODIFIED_DOWN),
    (SortKey::Modified, false, strings::SORT_MODIFIED_UP),
    (SortKey::Created, true, strings::SORT_CREATED_DOWN),
    (SortKey::Created, false, strings::SORT_CREATED_UP),
    (SortKey::Type, false, strings::SORT_TYPE_UP),
    (SortKey::Type, true, strings::SORT_TYPE_DOWN),
    (SortKey::Extension, false, strings::SORT_EXTENSION_UP),
    (SortKey::Extension, true, strings::SORT_EXTENSION_DOWN),
    (SortKey::Size, true, strings::SORT_SIZE_DOWN),
    (SortKey::Size, false, strings::SORT_SIZE_UP),
    (SortKey::Attributes, false, strings::SORT_ATTRIBUTES_UP),
    (SortKey::Attributes, true, strings::SORT_ATTRIBUTES_DOWN),
];

/// The default sort order.
fn sort_item() -> Item {
    let sort = Choice {
        title: strings::SETTING_SORT,
        choices: SORT_CHOICES
            .iter()
            .map(|&(key, descending, label)| (SortOrder::new(key, descending), label.into()))
            .collect(),
        // Only its first column is chosen here: one with a second column reads as its first.
        get: |s| SortOrder::new(s.sort.key, s.sort.descending),
        set: |s, order| s.sort = order,
    };
    sort.drop_down()
        .about(strings::SETTING_SORT_ABOUT)
        .keywords(&strings::SETTING_SORT_KEYWORDS)
        .reset(Reset::new(
            |cx| settings::current(cx).sort != SortOrder::default(),
            |cx| settings::update(cx, |s| s.sort = SortOrder::default()),
        ))
}

/// The group's settings.
pub(super) fn items() -> Vec<Item> {
    let layout = Choice {
        title: strings::SETTING_LAYOUT,
        choices: vec![
            (Layout::Details, strings::LAYOUT_DETAILS.into()),
            (Layout::Icons, strings::LAYOUT_ICONS.into()),
        ],
        // The column view is never the default (see `folder_views::layout_for`).
        get: |s| match s.layout {
            Layout::Icons => Layout::Icons,
            Layout::Details | Layout::Columns => Layout::Details,
        },
        set: |s, layout| s.layout = layout,
    };
    let icon_size = Choice {
        title: strings::SETTING_ICON_SIZE,
        choices: IconSize::NAMED
            .map(|(size, name)| (size, name.into()))
            .to_vec(),
        // A size between two named ones reads as the nearest, as in the View menu.
        get: |s| s.icon_size.nearest_named(),
        set: |s, size| s.icon_size = size,
    };
    let group_by = Choice {
        title: strings::SETTING_GROUP,
        choices: GroupBy::ALL.map(|g| (g, g.label().into())).to_vec(),
        get: |s| s.group_by,
        set: |s, group| s.group_by = group,
    };
    vec![
        layout
            .side_by_side()
            .about(strings::SETTING_LAYOUT_ABOUT)
            .keywords(&strings::SETTING_LAYOUT_KEYWORDS),
        icon_size
            .drop_down()
            .about(strings::SETTING_ICON_SIZE_ABOUT)
            .keywords(&strings::SETTING_ICON_SIZE_KEYWORDS),
        sort_item(),
        group_by
            .drop_down()
            .about(strings::SETTING_GROUP_ABOUT)
            .keywords(&strings::SETTING_GROUP_KEYWORDS),
        switch(
            strings::EXPAND_FOLDERS_IN_LIST,
            |s| s.expand_folders_in_list,
            |s, on| s.expand_folders_in_list = on,
            false,
        )
        .about(strings::SETTING_EXPAND_FOLDERS_ABOUT)
        .keywords(&strings::SETTING_EXPAND_FOLDERS_KEYWORDS)
        .key(keymap::ToggleExpandFolders),
        Item::new(strings::SETTING_COLUMNS)
            .about(strings::SETTING_COLUMNS_ABOUT)
            .control(|_, cx| {
                button("reset-columns", strings::SETTING_COLUMNS_RESET, |_, cx| {
                    reset_columns(cx);
                })
                .disabled(!columns_changed(cx))
            })
            .reset(Reset::new(columns_changed, reset_columns).without_arrow()),
        Item::new(strings::SETTING_OWN_VIEWS)
            .about(strings::SETTING_OWN_VIEWS_ABOUT)
            .keywords(&strings::SETTING_OWN_VIEWS_KEYWORDS)
            .control(|_, cx| {
                let count = folder_views::count(cx);
                h_flex()
                    .gap_2()
                    .child(note(strings::own_view_count(count), cx))
                    .child(
                        button(
                            "forget-folder-views",
                            strings::SETTING_OWN_VIEWS_FORGET,
                            |_, cx| folder_views::forget_all(cx),
                        )
                        .disabled(count == 0),
                    )
            }),
    ]
}

fn columns_changed(cx: &App) -> bool {
    settings::current(cx).columns != ColumnLayout::default()
}

fn reset_columns(cx: &mut App) {
    settings::update(cx, |s| s.columns = ColumnLayout::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_order_has_one_choice() {
        for key in SortKey::ALL {
            for descending in [false, true] {
                let found = SORT_CHOICES
                    .iter()
                    .filter(|(k, d, _)| *k == key && *d == descending);
                assert_eq!(found.count(), 1, "{key:?}, descending: {descending}");
            }
        }
    }
}
