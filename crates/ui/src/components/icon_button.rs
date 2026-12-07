//! A square, icon-only button: the title bar's theme and accent buttons, and later the toolbar's
//! back / forward / up. Flat until hovered (a `hover` wash), `raised` while selected or while its
//! menu is open, always with a tooltip that names it (DESIGN.md, "Accessibility").
//!
//! It does *not* block the mouse from what's behind it: a popover wrapping it must still see the
//! click. In the title bar, put buttons inside a container that calls `.occlude()`, so a click is a
//! click and not the start of a window drag.

use gpui::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, Rems, RenderOnce, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::Selectable;

use super::text_tooltip;
use crate::{ActiveColors as _, icons::Icon, metrics};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// What the button shows: one of Shile's icons, or any small element (such as a colour dot).
enum Face {
    Icon(Icon),
    Element(AnyElement),
}

/// A square icon-only button with a tooltip.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    face: Face,
    tooltip: SharedString,
    size: Rems,
    selected: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    /// A button showing `icon`, named `tooltip` (the tooltip doubles as its accessible name).
    pub fn new(id: impl Into<ElementId>, icon: Icon, tooltip: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            face: Face::Icon(icon),
            tooltip: tooltip.into(),
            size: metrics::NAV_BUTTON_SIZE,
            selected: false,
            disabled: false,
            on_click: None,
        }
    }

    /// A button showing any small element instead of an icon.
    pub fn with_face(
        id: impl Into<ElementId>,
        face: impl IntoElement,
        tooltip: impl Into<SharedString>,
    ) -> Self {
        Self {
            face: Face::Element(face.into_any_element()),
            ..Self::new(id, Icon::Check, tooltip)
        }
    }

    /// Width and height (default: the toolbar's 30 px).
    pub fn size(mut self, size: Rems) -> Self {
        self.size = size;
        self
    }

    /// Greys the button out and ignores clicks (say, Back with nowhere to go back to).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What happens on click. Leave unset when the button opens a popover (the popover handles it).
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl Selectable for IconButton {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let tooltip = self.tooltip;
        let face = match self.face {
            Face::Icon(icon) => icon
                .render(
                    metrics::ICON_SIZE,
                    if self.disabled {
                        c.faint.opacity(0.5)
                    } else if self.selected {
                        c.text
                    } else {
                        c.muted
                    },
                )
                .into_any_element(),
            Face::Element(element) => element,
        };
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(self.size)
            .rounded(metrics::RADIUS)
            .when(!self.disabled, |this| this.cursor_pointer())
            .when(self.selected, |this| this.bg(c.raised))
            .when(!self.selected && !self.disabled, |this| {
                this.hover(move |s| s.bg(c.hover))
            })
            // No tooltip while selected: then its pop-up is open and the tooltip would cover it.
            // Menu-aware, so it stays off a right-click menu opened from the button (Back's history).
            .when(!self.selected, |this| this.tooltip(text_tooltip(tooltip)))
            .when_some(self.on_click.filter(|_| !self.disabled), |this, handler| {
                this.on_click(handler)
            })
            .child(face)
    }
}
