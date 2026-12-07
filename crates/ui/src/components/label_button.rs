//! A flat button with an icon and words: the Recycle Bin strip's Restore and Empty, and the
//! toolbar's Paste and New folder (DESIGN.md, "Toolbar" and "Recycle Bin"). Flat until hovered
//! (a `hover` wash); greyed out (`faint`, no hover, clicks ignored) when it can't be used; always
//! with a tooltip.

use gpui::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Rems,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_component::h_flex;

use super::text_tooltip;
use crate::metrics::dp;
use crate::{ActiveColors as _, icons::Icon, metrics};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A button showing an icon and its words, with a tooltip.
#[derive(IntoElement)]
pub struct LabelButton {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    tooltip: SharedString,
    height: Rems,
    icon_size: Rems,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl LabelButton {
    /// A button showing `icon` and `label`, explained by `tooltip`.
    pub fn new(
        id: impl Into<ElementId>,
        icon: Icon,
        label: impl Into<SharedString>,
        tooltip: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            tooltip: tooltip.into(),
            height: metrics::NAV_BUTTON_SIZE,
            icon_size: metrics::ICON_SIZE,
            disabled: false,
            on_click: None,
        }
    }

    /// Its height (default: the toolbar's 30 px).
    pub fn height(mut self, height: Rems) -> Self {
        self.height = height;
        self
    }

    /// Its icon's size (default 16 px).
    pub fn icon_size(mut self, size: Rems) -> Self {
        self.icon_size = size;
        self
    }

    /// Greys the button out and ignores clicks.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What happens on click.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for LabelButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let enabled = !self.disabled;
        let (icon_color, text_color) = if enabled {
            (c.muted, c.text)
        } else {
            (c.faint, c.faint)
        };
        h_flex()
            .id(self.id)
            .flex_none()
            .h(self.height)
            .px(dp(8.))
            .gap(dp(6.))
            .rounded(dp(6.))
            .text_size(metrics::TEXT_BASE)
            .text_color(text_color)
            .when(enabled, |this| {
                this.cursor_pointer().hover(move |s| s.bg(c.hover))
            })
            .tooltip(text_tooltip(self.tooltip))
            .when_some(self.on_click.filter(|_| enabled), |this, handler| {
                this.on_click(handler)
            })
            .child(self.icon.render(self.icon_size, icon_color))
            .child(
                div()
                    .relative()
                    .top(metrics::TEXT_BESIDE_ICON_NUDGE)
                    .whitespace_nowrap()
                    .child(self.label),
            )
    }
}
