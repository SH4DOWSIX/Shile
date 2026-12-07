//! The strip above both lists while comparing (DESIGN.md "Comparing folders"): how many items
//! differ, the switch for matching items, the two copy buttons, and the way out. Where there's little
//! room the buttons say less (their tooltips say it all), then the heading goes.

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, Styled as _, Window, canvas, div, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, h_flex};
use shile_core::compare::Side;
use shile_ui::ActiveColors as _;
use shile_ui::icons::Icon;
use shile_ui::metrics::{self, dp};

use super::{Comparison, Ended};
use crate::strings::compare as text;

impl Comparison {
    /// The button copying away from `from`.
    fn copy_button(&self, from: Side, short: bool, cx: &mut Context<Self>) -> AnyElement {
        let offer = self.offer(from, cx);
        let (id, primary) = match from {
            Side::Left => ("compare-copy-right", true),
            Side::Right => ("compare-copy-left", false),
        };
        Button::new(id)
            .label(text::copy_label(offer.selected, from, short))
            .tooltip(text::copy_tip(offer.selected, from))
            .when(primary, |this| this.primary())
            .disabled(!offer.ready)
            .flex_none()
            .h(metrics::COMPARE_BUTTON_HEIGHT)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus_side_in_use(window, cx);
                this.copy_across(from, window, cx);
            }))
            .into_any_element()
    }
}

impl Render for Comparison {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let says = match self.tally(cx) {
            Some(tally) => text::summary(&tally),
            None if self.unreadable() => text::UNREADABLE.to_owned(),
            None => text::READING.to_owned(),
        };
        let room = window.viewport_size().width - self.lead.get();
        let short = room < metrics::to_px(metrics::COMPARE_ROOM_FOR_WORDS, window);
        let tight = room < metrics::to_px(metrics::COMPARE_ROOM_FOR_HEADING, window);
        let to_left = self.copy_button(Side::Right, short, cx);
        let to_right = self.copy_button(Side::Left, short, cx);
        let same = Button::new("compare-hide-same")
            .label(text::same_label(self.hides_same(), short))
            .flex_none()
            .h(metrics::COMPARE_BUTTON_HEIGHT)
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_same(cx);
                this.focus_side_in_use(window, cx);
            }));
        let stop = Button::new("compare-stop")
            .label(if short {
                text::STOP_SHORT
            } else {
                text::STOP.label
            })
            .ghost()
            .flex_none()
            .h(metrics::COMPARE_BUTTON_HEIGHT)
            .on_click(cx.listener(|this, _, window, cx| {
                this.focus_side_in_use(window, cx);
                cx.emit(Ended(None));
            }));
        // Drawn after both lists: they've scrolled as far as they will this frame.
        let scroll = self.scroll.clone();
        let after_lists = canvas(move |_, _, _| scroll.settled(), |_, _, _, _| {});
        h_flex()
            .id("compare-strip")
            .occlude()
            .size_full()
            .px(dp(16.))
            .gap(dp(8.))
            .bg(c.surface)
            .border_b_1()
            .border_color(c.border)
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(after_lists.absolute().size_0())
            .child(Icon::Compare.render(metrics::ICON_SIZE, c.accent))
            .when(!tight, |this| {
                this.child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text::COMPARING),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c.muted)
                    .child(says),
            )
            .child(same)
            .child(to_left)
            .child(to_right)
            .child(stop)
    }
}
