//! The settings page's category list: an icon and name each, the one shown on `panel` with its icon
//! in the accent, and a dot on those with something changed. On a narrow page only the icons show,
//! the names in tooltips.

use gpui::{
    AnyElement, App, Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _,
};
use gpui_component::{h_flex, v_flex};
use shile_ui::components::text_tooltip;
use shile_ui::{ActiveColors as _, metrics};

use super::SettingsPage;
use super::categories::{self, Category};

/// The categories; `shown` is the one on display (none while searching) and `changed` says which
/// have something changed.
pub fn render(
    shown: Option<usize>,
    changed: &[bool],
    narrow: bool,
    cx: &Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let rows: Vec<AnyElement> = categories::ALL
        .iter()
        .enumerate()
        .map(|(n, category)| {
            let dot = changed.get(n).copied().unwrap_or(false);
            row(category, shown == Some(n), dot, narrow, cx)
                .on_click(cx.listener(move |page, _, window, cx| page.choose(n, window, cx)))
                .into_any_element()
        })
        .collect();
    v_flex()
        .w_full()
        .gap(metrics::SETTINGS_ABOUT_GAP)
        .children(rows)
}

fn row(
    category: &Category,
    shown: bool,
    changed: bool,
    narrow: bool,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let c = *cx.colors();
    let title = category.title;
    h_flex()
        .id(title)
        .relative()
        .w_full()
        .flex_none()
        .h(metrics::SETTINGS_CATEGORY_HEIGHT)
        .gap(metrics::SIDEBAR_ITEM_GAP)
        .rounded(metrics::SIDEBAR_ITEM_RADIUS)
        .cursor_pointer()
        .text_color(if shown { c.text } else { c.muted })
        .when(shown, |this| this.bg(c.panel))
        .when(!shown, |this| this.hover(move |s| s.bg(c.hover)))
        .child(
            category
                .icon
                .render(metrics::ICON_SIZE, if shown { c.accent } else { c.muted }),
        )
        .map(|this| {
            if narrow {
                this.justify_center()
                    .tooltip(text_tooltip(title))
                    .when(changed, |this| {
                        this.child(dot(c.accent).absolute().top_1().right_1())
                    })
            } else {
                this.px(metrics::SETTINGS_NAV_PADDING)
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .when(changed, |this| this.child(dot(c.accent)))
            }
        })
}

/// Says that something in the category was changed.
fn dot(colour: Hsla) -> gpui::Div {
    div()
        .flex_none()
        .size(metrics::SETTINGS_CHANGED_DOT)
        .rounded_full()
        .bg(colour)
}
