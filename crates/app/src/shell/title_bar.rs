//! Shile's title bar (DESIGN.md, "Layout"): the app mark, the tabs, and the window buttons, on the
//! `chrome` colour. The settings gear and the split-view button live in the window's bottom-right
//! corner ([`super::corner`]); theme and accent are on the settings page (owner's choice,
//! 2026-12-03, so the tabs have the title bar's room).
//!
//! The app mark (Shile's logo and name) is as wide as the sidebar, so the tabs start where the
//! lists do. (The workspace switcher, which held this spot for a while, sits at the bottom of the
//! sidebar: owner's choice, 2026-12-04.) When the window is
//! split left | right, the title bar is cut at the divider: each side's tabs sit above it. Split
//! top / bottom (or not split), the title bar holds the first side's tabs; the bottom side has its
//! own row ([`super::split`]).
//!
//! The whole bar is a native drag area, so dragging moves the window, double-clicking maximises,
//! and Aero Snap works, all handled by Windows itself. Anything clickable sits in a container that
//! blocks the mouse from the drag area (`.occlude()`); the tab rows do this themselves
//! ([`crate::pane::tab_strip`]). The empty space after each side's tabs drags the window.

use gpui::{
    App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    Styled as _, Window, WindowControlArea, div, px,
};
use gpui_component::h_flex;
use shile_ui::metrics::{self, dp};
use shile_ui::{ActiveColors as _, logo};

use super::window_buttons::WindowButtons;
use crate::pane::{Pane, tab_strip};
use crate::strings;

/// The logo's size in the app mark.
const LOGO_SIZE: gpui::Rems = dp(28.);

/// Space above the name: lowers it by half this, so the middle of its letters lines up with the
/// middle of the logo's artwork (owner, 2026-12-04; measured on screen). Plain centring lines up
/// the name's whole line, whose letters sit a little high in it.
const NAME_DROP: gpui::Rems = dp(3.);

/// Whose tabs the title bar shows.
pub enum TitleTabs {
    /// One side's tabs (not split, or split top / bottom).
    One(Entity<Pane>),
    /// Split left | right: each side's tabs above it; the left side is `left_width` wide.
    Two {
        left: Entity<Pane>,
        right: Entity<Pane>,
        left_width: Pixels,
    },
}

/// The title bar.
#[derive(IntoElement)]
pub struct TitleBar {
    tabs: TitleTabs,
}

impl TitleBar {
    /// The app mark at the left end (as wide as the sidebar), then `tabs`.
    pub fn new(tabs: TitleTabs) -> Self {
        Self { tabs }
    }
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let bar = h_flex()
            .id("title-bar")
            .flex_none()
            .h(metrics::TITLE_BAR_HEIGHT)
            .w_full()
            .bg(c.title_bar)
            .window_control_area(WindowControlArea::Drag)
            .child(app_mark(window, cx));
        let last = match self.tabs {
            TitleTabs::One(pane) => pane,
            TitleTabs::Two {
                left,
                right,
                left_width,
            } => {
                // The left side's tabs, with room to drag the window after them, up to the
                // divider (its 1 px included, so the right side's tabs start where its list does).
                let left_tabs = div()
                    .id("left-side-tabs")
                    .flex_none()
                    .w(left_width + px(1.))
                    .h_full()
                    .flex()
                    .child(tab_strip::render(&left, cx))
                    .child(div().flex_1());
                return bar.child(left_tabs).child(side_tabs_and_buttons(
                    "right-side-tabs",
                    &right,
                    cx,
                ));
            }
        };
        bar.child(side_tabs_and_buttons("side-tabs", &last, cx))
    }
}

/// The last side's tabs, room to drag the window, then the window buttons.
fn side_tabs_and_buttons(id: &'static str, pane: &Entity<Pane>, cx: &App) -> impl IntoElement {
    h_flex()
        .id(id)
        .flex_1()
        .min_w_0()
        .h_full()
        .items_end()
        // Tabs sit on the bottom edge, joining the toolbar below.
        .child(tab_strip::render(pane, cx))
        // Room to drag the window, however many tabs there are.
        .child(div().flex_1().min_w(metrics::TITLE_BAR_DRAG_MIN))
        // Window buttons hug the top edge, so a maximised window's top-right pixel closes it.
        .child(div().h_full().child(WindowButtons))
}

/// Shile's logo and name, in a slot as wide as the sidebar. Part of the drag area: dragging it
/// moves the window.
fn app_mark(window: &Window, cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    let size = metrics::to_px(LOGO_SIZE, window);
    h_flex()
        .flex_none()
        .w(crate::pane_widths::sidebar(window, cx))
        .gap(dp(8.))
        .px(dp(14.))
        // The name is centred beside the logo (see `NAME_DROP`).
        .items_center()
        .child(logo::render(size, size * window.scale_factor()))
        .child(
            div()
                .mt(NAME_DROP)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_size(metrics::TEXT_BASE)
                .text_color(c.text)
                .child(strings::APP_NAME),
        )
}
