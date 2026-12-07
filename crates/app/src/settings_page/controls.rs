//! The settings page's ready-made kinds of setting: an on/off switch, a few choices side by side,
//! and a drop-down for longer lists. Each reads its value from the app's settings when drawn and
//! changes it through [`settings::update`], so the page and the rest of the app always agree.

use std::rc::Rc;

use gpui::{App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use gpui_component::button::Button;
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::switch::Switch;
use shile_core::Settings;
use shile_ui::components::Segmented;
use shile_ui::{ActiveColors as _, metrics};

use super::item::{Item, Reset};
use crate::settings;

/// An on/off setting: how to read it, how to set it, and how it starts.
pub fn switch(
    title: &'static str,
    get: fn(&Settings) -> bool,
    set: fn(&mut Settings, bool),
    default: bool,
) -> Item {
    Item::new(title)
        .control(move |_, cx| {
            Switch::new(title)
                .accessibility_label(title)
                .checked(get(settings::current(cx)))
                .on_click(move |on: &bool, _: &mut Window, cx: &mut App| {
                    let on = *on;
                    settings::update(cx, |s| set(s, on));
                })
        })
        .reset(Reset::new(
            move |cx| get(settings::current(cx)) != default,
            move |cx| settings::update(cx, |s| set(s, default)),
        ))
}

/// An on/off setting that has a place of its own to change it (more than the settings file
/// changes with it). It starts off.
pub fn switch_by(title: &'static str, get: fn(&App) -> bool, set: fn(bool, &mut App)) -> Item {
    Item::new(title)
        .control(move |_, cx| {
            Switch::new(title)
                .accessibility_label(title)
                .checked(get(cx))
                .on_click(move |on: &bool, _: &mut Window, cx: &mut App| set(*on, cx))
        })
        .reset(Reset::new(get, move |cx| set(false, cx)))
}

/// A setting that is one of several values: how to read it, how to set it; it starts as the
/// type's default.
pub struct Choice<T: 'static> {
    pub title: &'static str,
    pub choices: Vec<(T, SharedString)>,
    pub get: fn(&Settings) -> T,
    pub set: fn(&mut Settings, T),
}

impl<T: Copy + Default + PartialEq + 'static> Choice<T> {
    pub fn reset(&self) -> Reset {
        let (get, set) = (self.get, self.set);
        Reset::new(
            move |cx| get(settings::current(cx)) != T::default(),
            move |cx| settings::update(cx, |s| set(s, T::default())),
        )
    }

    /// The choices side by side: for two or three short ones.
    pub fn side_by_side(self) -> Item {
        let reset = self.reset();
        let title = self.title;
        let choices = Rc::new(self.choices);
        let (get, set) = (self.get, self.set);
        Item::new(title)
            .control(move |_, cx| {
                let now = get(settings::current(cx));
                let choices = choices.clone();
                Segmented::new(title, choices.iter().map(|(_, label)| label.clone()))
                    .tinted()
                    .picked(choices.iter().position(|(choice, _)| *choice == now))
                    .on_pick(move |&picked, _, cx| {
                        if let Some(&(choice, _)) = choices.get(picked) {
                            settings::update(cx, |s| set(s, choice));
                        }
                    })
            })
            .reset(reset)
    }

    /// The choices in a drop-down.
    pub fn drop_down(self) -> Item {
        let reset = self.reset();
        let title = self.title;
        let choices = Rc::new(self.choices);
        let (get, set) = (self.get, self.set);
        Item::new(title)
            .control(move |_, cx| {
                let now = get(settings::current(cx));
                let shown = choices
                    .iter()
                    .find(|(choice, _)| *choice == now)
                    .map(|(_, label)| label.clone())
                    .unwrap_or_default();
                let choices = choices.clone();
                Button::new(title)
                    .label(shown)
                    .outline()
                    .dropdown_caret(true)
                    .h(metrics::CARD_FIELD_HEIGHT)
                    .dropdown_menu(move |menu, _, _| {
                        choices.iter().fold(menu, |menu, (choice, label)| {
                            let choice = *choice;
                            menu.item(
                                PopupMenuItem::new(label.clone())
                                    .checked(choice == now)
                                    .on_click(move |_, _, cx| {
                                        settings::update(cx, |s| set(s, choice));
                                    }),
                            )
                        })
                    })
            })
            .reset(reset)
    }
}

/// A small button that does something at once.
pub fn button(
    id: &'static str,
    label: &'static str,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id)
        .label(label)
        .h(metrics::CARD_FIELD_HEIGHT)
        .px(metrics::SETTINGS_BUTTON_PADDING_X)
        .on_click(move |_, window: &mut Window, cx: &mut App| run(window, cx))
}

/// What a button acts on, before it ("12 folders").
pub fn note(words: String, cx: &App) -> impl IntoElement + use<> {
    div()
        .min_w_0()
        .text_size(metrics::TEXT_SMALL)
        .text_color(cx.colors().muted)
        .text_ellipsis()
        .child(words)
}
