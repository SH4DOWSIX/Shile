//! The settings page's "Folders" card (in Files and folders): opening folders inside the list, and
//! the view every folder starts with: its sort order and columns. Folders the user sorted or whose
//! columns they changed keep their own view ([`crate::folder_views`]); the last row counts them and
//! can forget them all.

use gpui::{App, ParentElement as _, Styled as _};
use gpui_component::{Disableable as _, h_flex};
use shile_core::columns::ColumnLayout;
use shile_core::sort::{SortKey, SortOrder};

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

/// The group's settings.
pub(super) fn items() -> Vec<Item> {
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
    vec![
        switch(
            strings::EXPAND_FOLDERS_IN_LIST,
            |s| s.expand_folders_in_list,
            |s, on| s.expand_folders_in_list = on,
            false,
        )
        .about(strings::SETTING_EXPAND_FOLDERS_ABOUT)
        .keywords(&strings::SETTING_EXPAND_FOLDERS_KEYWORDS)
        .key(keymap::ToggleExpandFolders),
        sort.drop_down()
            .about(strings::SETTING_SORT_ABOUT)
            .keywords(&strings::SETTING_SORT_KEYWORDS)
            .reset(Reset::new(
                |cx| settings::current(cx).sort != SortOrder::default(),
                |cx| settings::update(cx, |s| s.sort = SortOrder::default()),
            )),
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
