//! Draws the settings page's groups ([`super::item`]): each a small heading over a card, with a row
//! per setting. A row's control drops under its name when the page is narrow. A changed setting
//! shows the arrow that puts it back (DESIGN.md, "Settings page").

use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::{h_flex, v_flex};
use shile_ui::components::{IconButton, key_chip, section_heading};
use shile_ui::{ActiveColors as _, icons::Icon, metrics};

use super::item::{Group, Item, Reset};
use crate::strings;

/// A heading and its card.
pub fn group(group: Group, window: &mut Window, cx: &mut App) -> AnyElement {
    let c = *cx.colors();
    let title = group.title;
    let arrow = reset_arrow(&format!("card {title}"), group.reset.as_ref(), cx);
    let rows: Vec<AnyElement> = group
        .items
        .into_iter()
        .enumerate()
        .map(|(n, item)| row(n, item, window, cx))
        .collect();
    v_flex()
        // Ids inside are the settings' names: unique within a card.
        .id(title.clone())
        .w_full()
        .flex_none()
        .child(
            h_flex()
                .h(metrics::SETTINGS_HEADING_HEIGHT)
                .px(metrics::SETTINGS_HEADING_PADDING_X)
                .mb(metrics::SETTINGS_HEADING_GAP)
                .justify_between()
                .child(section_heading(&title, &c))
                .children(arrow),
        )
        .child(
            v_flex()
                .w_full()
                .rounded(metrics::SETTINGS_CARD_RADIUS)
                .bg(c.surface)
                .border_1()
                .border_color(c.border)
                .children(rows),
        )
        .into_any_element()
}

/// One setting.
fn row(n: usize, item: Item, window: &mut Window, cx: &mut App) -> AnyElement {
    let c = *cx.colors();
    let keys = item.written_keys(cx);
    let arrow = reset_arrow(&item.title, item.reset.as_ref(), cx);
    let name = match &item.name {
        Some(draw) => draw(window, cx),
        None => div()
            .min_w_0()
            .font_weight(FontWeight::MEDIUM)
            .text_color(c.text)
            .child(item.title.clone())
            .into_any_element(),
    };
    let lead = item.lead.map(|draw| draw(window, cx));
    let control = item.control.map(|draw| draw(window, cx));
    let below = item.below.map(|draw| draw(window, cx));
    v_flex()
        .id(("row", n))
        .w_full()
        .px(metrics::SETTINGS_ROW_PADDING_X)
        .py(metrics::SETTINGS_ROW_PADDING_Y)
        .gap(metrics::SETTINGS_ROW_INNER_GAP)
        .when(n > 0, |this| this.border_t_1().border_color(c.border))
        .child(
            h_flex()
                .w_full()
                .flex_wrap()
                .min_h(metrics::SETTINGS_ROW_MIN_HEIGHT)
                .gap_x(metrics::SETTINGS_ROW_GAP)
                .gap_y(metrics::SETTINGS_ROW_INNER_GAP)
                .children(lead)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(metrics::SETTINGS_NAME_MIN_WIDTH)
                        .child(
                            h_flex()
                                .flex_wrap()
                                .gap(metrics::SETTINGS_KEY_GAP)
                                .child(name)
                                .children(keys.into_iter().map(|key| key_chip(key.into(), cx))),
                        )
                        .when(!item.about.is_empty(), |this| {
                            this.child(
                                div()
                                    .mt(metrics::SETTINGS_ABOUT_GAP)
                                    .text_size(metrics::TEXT_SMALL)
                                    .line_height(metrics::SETTINGS_ABOUT_LINE)
                                    .text_color(c.muted)
                                    .child(item.about.clone()),
                            )
                        }),
                )
                .when(control.is_some() || arrow.is_some(), |this| {
                    this.child(
                        h_flex()
                            .flex_none()
                            .max_w_full()
                            .gap(metrics::SETTINGS_KEY_GAP)
                            .children(arrow)
                            .children(control),
                    )
                }),
        )
        .children(below)
        .into_any_element()
}

/// The arrow that puts something back, while it's changed.
fn reset_arrow(of: &str, reset: Option<&Reset>, cx: &App) -> Option<IconButton> {
    let reset = reset.filter(|reset| reset.arrow && (reset.changed)(cx))?;
    let put_back = reset.put_back.clone();
    let face = Icon::Restore.render(metrics::SETTINGS_RESET_ICON, cx.colors().accent);
    let id = ElementId::Name(SharedString::from(format!("reset {of}")));
    Some(
        IconButton::with_face(id, face, strings::SETTING_RESET)
            .size(metrics::SETTINGS_RESET_SIZE)
            .on_click(move |_, _, cx| put_back(cx)),
    )
}
