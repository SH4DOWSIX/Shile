//! The settings page's Shortcuts category (Phase 2 task 12, F1; changing them, Phase 6 task 8):
//! every command that has a shortcut, in groups, with its keys as chips. Notes on top say how to
//! change them and how to read "Ctrl+K, P".
//!
//! A click on a key waits for the new one ([`super::key_capture`]), with what to do and any trouble
//! written under the command. The + adds a key. What's listed is [`crate::shortcut_list`]; the keys
//! are the ones that work now ([`crate::custom_keys`]). The page's search finds a command by its
//! name, its keys and the extra words the palette knows it by.

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::h_flex;
use shile_ui::components::{IconButton, key_button, key_chip};
use shile_ui::{ActiveColors as _, icons::Icon, metrics};

use super::controls::button;
use super::item::{Group, Item, Reset};
use super::key_capture::{self, Trouble};
use crate::strings::shortcuts as text;
use crate::{custom_keys, settings, shortcut_list};

/// The category's cards: the notes first, then the list's own groups.
pub fn groups(window: &Window, cx: &App) -> Vec<Group> {
    let notes = vec![
        Item::new(text::CHANGING).about(text::CHANGING_ABOUT),
        Item::new(text::KEYS_IN_A_ROW).about(text::HOW_TO_READ_ABOUT),
    ];
    let mut groups = vec![Group::new(text::HOW_TO, notes)];
    groups.extend(shortcut_list::groups().into_iter().map(|group| {
        let items = group
            .rows
            .into_iter()
            .map(|row| command(&row, window, cx))
            .collect();
        Group::new(group.title, items)
    }));
    groups
}

/// A command and its keys.
fn command(row: &shortcut_list::Row, window: &Window, cx: &App) -> Item {
    let keys = shortcut_list::row_keys(&cx.key_bindings().borrow(), &row.keys);
    let words = [row.text.keywords, &keys.join(" ")].join(" ");
    let item = Item::new(row.text.label).keywords(&[&words]);
    let changeable = custom_keys::index_of(row.action(), cx)
        .filter(|&index| custom_keys::all(cx).get(index).is_some_and(|c| !c.fixed));
    let Some(index) = changeable else {
        return item.control(move |_, cx| {
            h_flex()
                .gap(metrics::SETTINGS_KEY_GAP)
                .children(keys.iter().map(|key| key_chip(key.clone().into(), cx)))
                // In line with the keys that have a + after them.
                .child(div().flex_none().w(metrics::SETTINGS_RESET_SIZE))
        });
    };
    let item = item
        .control(move |window, cx| its_keys(index, window, cx))
        .reset(Reset::new(
            move |cx| {
                custom_keys::all(cx)
                    .get(index)
                    .is_some_and(|command| command.defaults != custom_keys::keys(index, cx))
            },
            move |cx| {
                let all = custom_keys::all(cx).to_vec();
                settings::update(cx, |s| s.shortcuts.reset(&all, index));
            },
        ));
    if key_capture::of(index, window, cx).is_some() {
        item.below(move |window, cx| waiting(index, window, cx))
    } else {
        item
    }
}

/// A command's keys to click, and the + after them.
fn its_keys(index: usize, window: &Window, cx: &App) -> AnyElement {
    let capture = key_capture::of(index, window, cx);
    let wait: SharedString = match capture {
        Some(capture) if capture.after_lead => text::PRESS_SECOND.into(),
        _ => text::PRESS_KEYS.into(),
    };
    let adding = capture.is_some_and(|capture| capture.replacing.is_none());
    let keys = custom_keys::keys(index, cx);
    h_flex()
        .flex_wrap()
        .justify_end()
        .gap(metrics::SETTINGS_KEY_GAP)
        .children(keys.iter().map(|key| {
            let waiting = capture.is_some_and(|capture| capture.replacing.as_ref() == Some(key));
            let shown = if waiting {
                wait.clone()
            } else {
                shortcut_list::write_key(key).into()
            };
            let id = SharedString::from(format!("key {index} {key}"));
            let key = key.clone();
            key_button(id, shown, waiting, text::CHANGE.into(), cx).on_click(
                move |_, window, cx| {
                    key_capture::start(index, Some(key.clone()), window, cx);
                },
            )
        }))
        .when(keys.is_empty() && !adding, |this| {
            this.child(
                div()
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(cx.colors().faint)
                    .child(text::NO_KEY),
            )
        })
        .when(adding, |this| {
            this.child(key_button(
                "new-key",
                wait,
                true,
                SharedString::default(),
                cx,
            ))
        })
        .child(
            IconButton::with_face(
                SharedString::from(format!("add key {index}")),
                Icon::Plus.render(metrics::SETTINGS_RESET_ICON, cx.colors().faint),
                text::ADD,
            )
            .size(metrics::SETTINGS_RESET_SIZE)
            .on_click(move |_, window, cx| key_capture::start(index, None, window, cx)),
        )
        .into_any_element()
}

/// Under a command that waits for new keys: what to press, or what was wrong with the last ones.
fn waiting(index: usize, window: &Window, cx: &App) -> AnyElement {
    let Some(capture) = key_capture::of(index, window, cx) else {
        return div().into_any_element();
    };
    let c = cx.colors();
    let (says, colour, taken) = match &capture.trouble {
        None => (text::WAITING.to_owned(), c.muted, None),
        Some(Trouble::No(says)) => (says.clone(), c.text, None),
        Some(Trouble::Taken { key, says }) => (says.clone(), c.text, Some(key.clone())),
    };
    let removable = capture.replacing.is_some() && taken.is_none();
    h_flex()
        .id("waiting-for-keys")
        .w_full()
        .flex_wrap()
        .gap(metrics::SETTINGS_KEY_GAP)
        .on_mouse_down_out(|_, _, cx| key_capture::stop(cx))
        .child(
            div()
                .flex_1()
                .min_w(metrics::SETTINGS_NAME_MIN_WIDTH)
                .text_size(metrics::TEXT_SMALL)
                .line_height(metrics::SETTINGS_ABOUT_LINE)
                .text_color(colour)
                .child(says),
        )
        .when_some(taken, |this, key| {
            this.child(button("use-key-here", text::USE_HERE, move |_, cx| {
                key_capture::take(&key, cx);
            }))
        })
        .when(removable, |this| {
            this.child(button("remove-key", text::REMOVE, |_, cx| {
                key_capture::remove(cx);
            }))
        })
        .child(button("cancel-key", text::CANCEL, |_, cx| {
            key_capture::stop(cx);
        }))
        .into_any_element()
}
