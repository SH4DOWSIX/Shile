//! The theme as three tiles, each a tiny window in that theme and the accent in use. System's is
//! half light and half dark, since it follows Windows.

use gpui::{
    App, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, relative,
};
use gpui_component::{h_flex, v_flex};
use shile_core::{Brightness, ThemePreference};
use shile_ui::{ActiveColors as _, Colors, metrics};

use crate::settings;

/// The tiles, the theme in use outlined.
pub fn render(cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let s = settings::current(cx);
    let (now, accent) = (s.theme, s.accent);
    let light = Colors::resolve(Brightness::Light, accent);
    let dark = Colors::resolve(Brightness::Dark, accent);
    let order = [
        ThemePreference::System,
        ThemePreference::Light,
        ThemePreference::Dark,
    ];
    h_flex()
        .w_full()
        .gap(metrics::SETTINGS_TILE_GAP)
        .children(order.map(|theme| {
            // The corners follow the tile's: its outline doesn't cut off what's inside.
            let (first, last) = match theme {
                ThemePreference::Light => (&light, &light),
                ThemePreference::Dark => (&dark, &dark),
                ThemePreference::System => (&light, &dark),
            };
            let corner = metrics::SETTINGS_TILE_INNER_RADIUS;
            let picture = div()
                .flex()
                .child(sidebar(first).rounded_tl(corner))
                .when(theme == ThemePreference::System, |this| {
                    this.child(list(first))
                })
                .child(list(last).rounded_tr(corner));
            v_flex()
                .id(theme.label())
                .flex_1()
                .min_w_0()
                .rounded(metrics::SETTINGS_TILE_RADIUS)
                .border_2()
                .border_color(if theme == now { c.accent } else { c.border })
                .overflow_hidden()
                .cursor_pointer()
                .hover(move |s| s.bg(c.hover))
                .child(picture.w_full().h(metrics::SETTINGS_TILE_PICTURE_HEIGHT))
                .child(
                    div()
                        .px(metrics::SETTINGS_TILE_NAME_PADDING_X)
                        .py(metrics::SETTINGS_TILE_NAME_PADDING_Y)
                        .text_size(metrics::TEXT_SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .child(theme.label()),
                )
                .on_click(move |_, _, cx| settings::update(cx, |s| s.theme = theme))
        }))
}

/// A line standing for a name.
fn line(colour: gpui::Hsla) -> Div {
    div()
        .h(metrics::SETTINGS_TILE_LINE)
        .rounded(metrics::SETTINGS_TILE_LINE)
        .bg(colour)
}

fn sidebar(c: &Colors) -> Div {
    v_flex()
        .w(relative(0.26))
        .h_full()
        .flex_none()
        .gap(metrics::SETTINGS_TILE_LINE_GAP)
        .p(metrics::SETTINGS_TILE_LINE_GAP)
        .pt(metrics::SETTINGS_TILE_PADDING)
        .bg(c.surface)
        .border_r_1()
        .border_color(c.border)
        .child(line(c.accent))
        .child(line(c.chip))
        .child(line(c.chip))
}

fn list(c: &Colors) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .gap(metrics::SETTINGS_TILE_LINE_GAP)
        .p(metrics::SETTINGS_TILE_PADDING)
        .bg(c.bg)
        .child(
            line(c.selection)
                .h(metrics::SETTINGS_TILE_PADDING)
                .rounded(metrics::SETTINGS_TILE_LINE),
        )
        .child(line(c.chip).w(relative(0.8)))
        .child(line(c.chip).w(relative(0.6)))
}
