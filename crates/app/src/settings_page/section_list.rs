//! The settings page's card of a page's sections, shared by the Sidebar and Home page categories: a
//! row per section, top to bottom, each with arrows to move it and a switch to show it, and an
//! arrow by the heading that puts them all back. Changes go through [`crate::arrangement`], like
//! the pages' own right-click menus, so both always agree.

use gpui::{App, ElementId, ParentElement as _, Styled as _, Window};
use gpui_component::h_flex;
use gpui_component::switch::Switch;
use shile_core::section_order::{SectionOrder, Step};
use shile_ui::components::IconButton;
use shile_ui::{icons::Icon, metrics};

use super::item::{Group, Item, Reset};
use crate::arrangement::{self, Arranged};
use crate::strings;

/// The card of every section of `S`, found in the search by `keywords` too.
pub fn section_list<S: Arranged>(keywords: &[&str], cx: &App) -> Group {
    let items = arrangement::order::<S>(cx)
        .sections()
        .iter()
        .map(|&section| {
            Item::new(section.name())
                .about(section.about())
                .keywords(keywords)
                .control(move |_, cx| controls(section, cx))
        })
        .collect();
    Group::new(strings::SETTINGS_SECTIONS, items).reset(Reset::new(
        |cx| *arrangement::order::<S>(cx) != SectionOrder::default(),
        |cx| arrangement::change::<S>(cx, |order| *order = SectionOrder::default()),
    ))
}

/// A section's arrows and switch.
fn controls<S: Arranged>(section: S, cx: &App) -> gpui::Div {
    let order = arrangement::order::<S>(cx);
    let id = |what: &str| {
        ElementId::NamedInteger(format!("{}-{what}", S::KEY).into(), section.number() as u64)
    };
    let arrow = |what: &str, icon: Icon, tip: &'static str, step: Step| {
        IconButton::new(id(what), icon, tip)
            .size(metrics::SETTINGS_RESET_SIZE)
            .disabled(!order.can_move(section, step))
            .on_click(move |_, _, cx| {
                arrangement::change::<S>(cx, |o| o.move_section(section, step));
            })
    };
    h_flex()
        .gap(metrics::SETTINGS_KEY_GAP)
        .child(arrow(
            "up",
            Icon::SortUp,
            strings::SETTING_SECTION_UP,
            Step::Up,
        ))
        .child(arrow(
            "down",
            Icon::SortDown,
            strings::SETTING_SECTION_DOWN,
            Step::Down,
        ))
        .child(
            Switch::new(id("shown"))
                .accessibility_label(section.name())
                .checked(order.is_shown(section))
                .on_click(move |on: &bool, _: &mut Window, cx: &mut App| {
                    let on = *on;
                    arrangement::change::<S>(cx, |o| o.set_shown(section, on));
                }),
        )
}
