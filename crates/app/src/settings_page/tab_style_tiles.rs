//! The tab styles as tiles, each a small title bar with an open tab and an inactive one in that
//! style, in the theme and accent in use.

use gpui::{
    App, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div,
};
use gpui_component::{h_flex, v_flex};
use shile_core::tab_style::{InactiveFill, TabStyle};
use shile_ui::tab_look::TabLook;
use shile_ui::{ActiveColors as _, Colors, metrics};

use super::tab_picture;
use crate::settings;

/// The tiles, the style in use outlined.
pub fn render(cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let s = settings::current(cx);
    let (now, inactive) = (s.tab_style, s.inactive_tab_fill);
    h_flex()
        .w_full()
        .flex_wrap()
        .gap(metrics::SETTINGS_TILE_GAP)
        .children(TabStyle::ALL.map(|style| {
            v_flex()
                .id(style.label())
                .flex_none()
                .w(metrics::SETTINGS_TAB_TILE_WIDTH)
                .rounded(metrics::SETTINGS_TILE_RADIUS)
                .border_2()
                .border_color(if style == now { c.accent } else { c.border })
                .overflow_hidden()
                .cursor_pointer()
                .hover(move |s| s.bg(c.hover))
                .child(picture(style, inactive, &c))
                .child(
                    div()
                        .px(metrics::SETTINGS_TILE_NAME_PADDING_X)
                        .py(metrics::SETTINGS_TILE_NAME_PADDING_Y)
                        .text_size(metrics::TEXT_SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .child(style.label()),
                )
                .on_click(move |_, _, cx| settings::update(cx, |s| s.tab_style = style))
        }))
}

/// The title bar with its tabs, and the top of the toolbar some of them join.
fn picture(style: TabStyle, inactive: InactiveFill, c: &Colors) -> Div {
    let bar = metrics::SETTINGS_TAB_TILE_BAR_HEIGHT;
    let width = metrics::SETTINGS_TAB_TILE_TAB_WIDTH;
    v_flex()
        .child(
            // The corners follow the tile's: its outline doesn't cut off what's inside.
            tab_picture::title_bar((style, inactive), bar, width, [&name, &name], c)
                .rounded_t(metrics::SETTINGS_TILE_INNER_RADIUS),
        )
        .child(
            div()
                .h(metrics::SETTINGS_TAB_TILE_TOOLBAR_HEIGHT)
                .bg(c.surface)
                .border_b_1()
                .border_color(c.border),
        )
}

/// A dot and a line, standing for a tab's icon and name.
fn name(look: &TabLook) -> Div {
    h_flex()
        .gap(metrics::SETTINGS_TILE_LINE)
        .child(
            div()
                .flex_none()
                .size(metrics::SETTINGS_TILE_LINE_GAP)
                .rounded(metrics::SETTINGS_TILE_LINE)
                .bg(look.icon),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(metrics::SETTINGS_TILE_LINE)
                .rounded(metrics::SETTINGS_TILE_LINE)
                .bg(look.name),
        )
}
