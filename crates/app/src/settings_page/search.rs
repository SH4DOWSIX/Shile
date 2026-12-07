//! The settings page's Search category (Phase 5 task 5c): the whole-PC index's switch (off until
//! the user turns it on), a switch per internal drive with what its list is doing, and "Rebuild
//! now"; and what's opened (task 7): whether it's remembered and listed first, and "Clear".
//! Everything goes through the settings ([`IndexChoice`](shile_core::search::index::IndexChoice))
//! and [`SearchIndex`], which starts and stops its helpers when they change.

use gpui::{App, ParentElement as _, SharedString, Styled as _, Window};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, h_flex};

use super::controls::{button, note, switch};
use super::item::{Group, Item, Reset};
use crate::search_index::SearchIndex;
use crate::strings::search::{self as search_text, settings as text};
use crate::{keymap, opened, settings};

/// The category's cards. The drives show only while the index is on.
pub fn groups(_: &Window, cx: &App) -> Vec<Group> {
    let on = settings::current(cx).search_index.on;
    let mut index = vec![
        switch(
            text::INDEX,
            |s| s.search_index.on,
            |s, on| s.search_index.on = on,
            false,
        )
        .about(text::INDEX_ABOUT)
        .keywords(&text::INDEX_KEYWORDS)
        .key(keymap::SearchWholePc),
    ];
    if on {
        index.push(rebuild(cx));
    }
    let mut groups = vec![Group::new(text::GROUP_INDEX, index)];
    if on {
        groups.push(Group::new(text::DRIVES, drives(cx)));
    }
    groups.push(Group::new(
        text::GROUP_OPENED,
        vec![
            // Stored as "forget", shown as "put first" (see `Settings::forget_opened`).
            switch(
                text::OPENED,
                |s| !s.forget_opened,
                |s, on| s.forget_opened = !on,
                true,
            )
            .about(text::OPENED_ABOUT)
            .keywords(&text::OPENED_KEYWORDS),
            Item::new(text::OPENED_CLEAR)
                .about(text::OPENED_CLEAR_ABOUT)
                .control(|_, cx| {
                    let count = opened::count(cx);
                    h_flex()
                        .gap_2()
                        .child(note(text::opened_count(count), cx))
                        .child(
                            button("opened-clear", text::CLEAR, |_, cx| opened::clear(cx))
                                .disabled(count == 0),
                        )
                }),
        ],
    ));
    groups
}

/// The index's state in a line, and "Rebuild now".
fn rebuild(cx: &App) -> Item {
    let summary = SearchIndex::global(cx).read(cx).summary();
    Item::new(text::STATUS)
        .about(search_text::index_line(&summary))
        .control(|_, _| {
            button("index-rebuild", text::REBUILD, |_, cx| {
                SearchIndex::rebuild(cx);
            })
        })
}

/// A row per internal drive: what its list is doing, and whether it's included.
fn drives(cx: &App) -> Vec<Item> {
    let index = SearchIndex::global(cx).read(cx);
    let Some(internal) = index.internal() else {
        return vec![Item::new(text::DRIVES_FINDING)];
    };
    if internal.is_empty() {
        return vec![Item::new(text::DRIVES_NONE).about(text::DRIVES_ABOUT)];
    }
    internal
        .iter()
        .map(|&letter| {
            let line = match index.drives().get(&letter) {
                Some(drive) if is_included(letter, cx) => drive.line(),
                _ => text::DRIVE_NOT_INDEXED.to_owned(),
            };
            let name = SharedString::from(format!("{letter}:"));
            Item::new(name.clone())
                .about(line)
                .keywords(&text::INDEX_KEYWORDS)
                .control(move |_, cx| {
                    Switch::new("included")
                        .accessibility_label(name.clone())
                        .checked(is_included(letter, cx))
                        .on_click(move |now: &bool, _: &mut Window, cx: &mut App| {
                            include(letter, *now, cx);
                        })
                })
                .reset(Reset::new(
                    move |cx| !is_included(letter, cx),
                    move |cx| include(letter, true, cx),
                ))
        })
        .collect()
}

/// Whether drive `letter` is one the index keeps a list of.
fn is_included(letter: char, cx: &App) -> bool {
    let left_out = &settings::current(cx).search_index.left_out;
    !left_out.iter().any(|l| l.eq_ignore_ascii_case(&letter))
}

/// Includes drive `letter`, or leaves it out.
fn include(letter: char, on: bool, cx: &mut App) {
    let letter = letter.to_ascii_uppercase();
    settings::update(cx, |s| {
        s.search_index
            .left_out
            .retain(|l| !l.eq_ignore_ascii_case(&letter));
        if !on {
            s.search_index.left_out.push(letter);
            s.search_index.left_out.sort_unstable();
        }
    });
}
