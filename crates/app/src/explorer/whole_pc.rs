//! The card shown in the list while "Whole PC" is chosen and the whole-PC index is off (Phase 5
//! task 5c; DESIGN.md "Search"): what the index is, what it costs, and a button that opens
//! Settings ▸ Search to turn it on. Shared by the details list, the icons view and the columns.

use gpui::{AnyElement, App, Context, IntoElement, ParentElement as _, Styled as _, Window, div};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{h_flex, v_flex};
use shile_ui::ActiveColors as _;
use shile_ui::metrics::{self, dp};

use super::ExplorerView;
use crate::keymap;
use crate::strings::search as text;

/// The card, placed near the list's top, while Whole PC is chosen with the index off.
pub(super) fn card(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> Option<AnyElement> {
    if !view.whole_pc_off() {
        return None;
    }
    let c = *cx.colors();
    Some(
        div()
            .absolute()
            .top(dp(40.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                v_flex()
                    .w(dp(420.))
                    .p(dp(16.))
                    .gap(dp(10.))
                    .bg(c.panel)
                    .border_1()
                    .border_color(c.border)
                    .rounded(dp(10.))
                    .child(
                        div()
                            .text_size(metrics::TEXT_BASE)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(c.text)
                            .child(text::WHOLE_PC_CARD_TITLE),
                    )
                    .child(
                        div()
                            .text_size(metrics::TEXT_SMALL)
                            .text_color(c.muted)
                            .child(text::WHOLE_PC_CARD_TEXT),
                    )
                    .child(
                        h_flex().child(
                            Button::new("whole-pc-turn-on")
                                .primary()
                                .label(text::WHOLE_PC_CARD_BUTTON)
                                .on_click(|_, window: &mut Window, cx: &mut App| {
                                    window
                                        .dispatch_action(Box::new(keymap::OpenSearchSettings), cx);
                                }),
                        ),
                    ),
            )
            .into_any_element(),
    )
}
