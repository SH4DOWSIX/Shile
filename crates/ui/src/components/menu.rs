//! The pieces of a small pop-up menu (the theme picker, the view options): a heading in DESIGN.md's
//! small-uppercase style, and [`MenuItem`] rows that show a tick when chosen or switched on.

use crate::metrics::dp;
use gpui::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_component::h_flex;
use shile_core::tags::Tag;

use super::tag_dot;
use crate::{ActiveColors as _, icons::Icon, metrics};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A small uppercase heading at the top of a menu.
pub fn menu_heading(text: &str, cx: &App) -> impl IntoElement + use<> {
    let c = cx.colors();
    div()
        .px(dp(8.))
        .pt(dp(2.))
        .pb(dp(4.))
        .text_size(metrics::TEXT_HEADING)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(c.faint)
        .child(text.to_uppercase())
}

/// One row of a menu: an optional icon (or a colour tag's dot), the label, an optional shortcut hint, and a tick when
/// `checked`. A `disabled` row is greyed out and can't be clicked.
#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    dot: Option<Tag>,
    hint: Option<SharedString>,
    checked: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl MenuItem {
    /// A row reading `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            dot: None,
            hint: None,
            checked: false,
            disabled: false,
            on_click: None,
        }
    }

    /// An icon before the label (drawn in the accent colour when checked).
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A colour tag's dot before the label.
    pub fn dot(mut self, tag: Tag) -> Self {
        self.dot = Some(tag);
        self
    }

    /// A keyboard shortcut shown faintly at the right.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Shows the tick: the chosen option, or a switch that's on.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Greys the row out: it does nothing for now.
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

impl RenderOnce for MenuItem {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let checked = self.checked;
        let enabled = !self.disabled;
        h_flex()
            .id(self.id)
            .flex_none()
            .h(metrics::SIDEBAR_ITEM_HEIGHT)
            .px(dp(8.))
            .gap(dp(10.))
            .rounded(metrics::RADIUS)
            .when(enabled, |row| {
                row.cursor_pointer().hover(move |s| s.bg(c.hover))
            })
            .when_some(self.icon, |row, icon| {
                row.child(icon.render(metrics::ICON_SIZE, if checked { c.accent } else { c.muted }))
            })
            .when_some(self.dot, |row, tag| {
                row.child(tag_dot(tag, metrics::TAG_LIST_DOT_SIZE, cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(if enabled { c.text } else { c.faint })
                    .child(self.label),
            )
            .when_some(self.hint, |row, hint| {
                row.child(div().text_size(dp(12.)).text_color(c.faint).child(hint))
            })
            // The tick's space is always kept, so labels line up whether ticked or not.
            .child(
                div()
                    .flex_none()
                    .size(metrics::ICON_SIZE)
                    .when(checked, |d| {
                        d.child(Icon::Check.render(metrics::ICON_SIZE, c.accent))
                    }),
            )
            .when_some(self.on_click.filter(|_| enabled), |row, handler| {
                row.on_click(handler)
            })
    }
}
