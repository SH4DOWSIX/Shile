//! What follows the mouse while something is dragged (a tab, a folder, a favorite): its icon and
//! name on a raised chip with an accent outline (DESIGN.md, "Tabs" and "Sidebar").
//!
//! GPUI draws a drag's picture from a view, so this is a small view: make one with
//! `cx.new(|cx| DragChip::new(icon, name, cx))` in an element's `on_drag`.

use crate::metrics::dp;
use gpui::{
    App, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
};
use gpui_component::h_flex;

use crate::{ActiveColors as _, Colors, fonts, icons::Icon, metrics};

/// A dragged thing's picture.
pub struct DragChip {
    icon: Icon,
    name: SharedString,
    colors: Colors,
}

impl DragChip {
    /// A chip showing `icon` and `name`, in the current theme's colours.
    pub fn new(icon: Icon, name: impl Into<SharedString>, cx: &App) -> Self {
        Self {
            icon,
            name: name.into(),
            colors: *cx.colors(),
        }
    }
}

impl Render for DragChip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        h_flex()
            .h(metrics::TAB_HEIGHT)
            .max_w(metrics::TAB_WIDTH)
            .px(dp(12.))
            .gap(dp(8.))
            .bg(c.raised)
            .border_1()
            .border_color(c.accent)
            .rounded(metrics::TAB_RADIUS)
            .opacity(0.9)
            .child(self.icon.render(metrics::ICON_SIZE, c.accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_family(fonts::UI_FAMILY)
                    .text_size(metrics::TEXT_BASE)
                    .text_color(c.text)
                    .child(self.name.clone()),
            )
    }
}
