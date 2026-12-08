//! A small row of tabs in a given style, for the settings page's pictures: the open tab and an
//! inactive one, drawn from the same looks as the real tabs ([`shile_ui::tab_look`]), only smaller.

use gpui::{Div, ParentElement as _, Rems, Styled as _, div, prelude::FluentBuilder as _};
use gpui_component::h_flex;
use shile_core::tab_style::{InactiveFill, TabStyle};
use shile_ui::components::{tab_background, tab_divider, tab_frame};
use shile_ui::tab_look::{RowLook, TabLook, TabState};
use shile_ui::{Colors, metrics};

/// A title bar `bar` high with the open tab and another, each up to `width` wide, in the given
/// style and strength of the inactive one's background. `inside` draws what is in each.
pub fn title_bar(
    (style, inactive): (TabStyle, InactiveFill),
    bar: Rems,
    width: Rems,
    inside: [&dyn Fn(&TabLook) -> Div; 2],
    c: &Colors,
) -> Div {
    let zoom = bar.0 / metrics::TITLE_BAR_HEIGHT.0;
    let row = RowLook::of(style);
    let states = [TabState::Open, TabState::Inactive];
    let tabs = states.into_iter().zip(inside).map(|(state, inside)| {
        let look = TabLook::of(style, state, inactive, c);
        div()
            .relative()
            .flex_shrink(1.)
            .min_w_0()
            .w(width)
            .map(|this| match row.height {
                Some(height) => this.h(height * zoom),
                None => this.h_full(),
            })
            .when(state == TabState::Open, |this| this.mr(-row.overlap * zoom))
            .child(tab_background(&look, zoom, None))
            .children(tab_divider(&row, c))
            .child(
                h_flex()
                    .size_full()
                    .pl(row.padding_left * zoom)
                    .pr(row.padding_right * zoom)
                    .text_color(look.name)
                    .font_weight(look.weight)
                    .child(inside(&look).flex_1().min_w_0()),
            )
    });
    h_flex()
        .h(bar)
        .px(metrics::SETTINGS_KEY_GAP)
        .overflow_hidden()
        .bg(c.chrome)
        .child(
            tab_frame(&row, zoom, c).child(
                h_flex()
                    .min_w_0()
                    .h_full()
                    .when(!row.centred, |this| this.items_end())
                    .gap(row.gap * zoom)
                    .px(row.room * zoom)
                    .children(tabs),
            ),
        )
}
