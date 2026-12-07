//! The settings page's Sidebar category (Phase 2 task 7): the sidebar's sections in their order
//! ([`super::section_list`]), the drives and network places hidden from it (each with a Show
//! button), and the folder tree's "open to the current folder" switch.
//!
//! The same arrangement is changed from the sidebar's own right-click menus
//! (`crate::sidebar::sections`); both go through the settings, so they always agree.

use gpui::{App, Window};
use shile_core::sidebar_layout::{Section, SidebarLayout};

use super::controls::{button, switch};
use super::item::{Group, Item, Reset};
use super::section_list::section_list;
use crate::sidebar::change_layout;
use crate::{settings, strings};

/// The category's cards.
pub fn groups(_: &Window, cx: &App) -> Vec<Group> {
    vec![
        section_list::<Section>(&strings::SETTING_SECTIONS_KEYWORDS, cx),
        hidden_places(cx),
        Group::new(
            strings::SETTINGS_FOLDER_TREE,
            vec![
                // Stored as "keep closed", shown as "open" (see `Settings::keep_tree_closed`).
                switch(
                    strings::SETTING_TREE_FOLLOWS,
                    |s| !s.keep_tree_closed,
                    |s, on| s.keep_tree_closed = !on,
                    true,
                )
                .about(strings::SETTING_TREE_FOLLOWS_ABOUT)
                .keywords(&strings::SETTING_TREE_FOLLOWS_KEYWORDS),
            ],
        ),
    ]
}

/// The drives and network places hidden from the sidebar, each with a Show button, or a note that
/// nothing is.
fn hidden_places(cx: &App) -> Group {
    let places = settings::current(cx).sidebar.hidden_places();
    let items = if places.is_empty() {
        vec![
            Item::new(strings::SETTING_NOTHING_HIDDEN)
                .about(strings::SETTING_NOTHING_HIDDEN_ABOUT)
                .keywords(&strings::SETTING_HIDDEN_PLACES_KEYWORDS),
        ]
    } else {
        places.iter().map(|path| hidden_place(path)).collect()
    };
    Group::new(strings::SETTINGS_HIDDEN_PLACES, items).reset(Reset::new(
        |cx| !settings::current(cx).sidebar.hidden_places().is_empty(),
        |cx| change_layout(cx, show_every_place),
    ))
}

fn hidden_place(path: &str) -> Item {
    let path = path.to_owned();
    Item::new(path.clone())
        .keywords(&strings::SETTING_HIDDEN_PLACES_KEYWORDS)
        .control(move |_, _| {
            let path = path.clone();
            button("show-place", strings::SETTING_SHOW_PLACE, move |_, cx| {
                change_layout(cx, |layout| layout.show_place(&path));
            })
        })
}

/// Shows every hidden place again, leaving the sections as they are.
fn show_every_place(layout: &mut SidebarLayout) {
    for path in layout.hidden_places().to_vec() {
        layout.show_place(&path);
    }
}
