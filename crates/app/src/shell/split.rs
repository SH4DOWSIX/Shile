//! Split view's layout (Phase 2 task 5): the window's sides, with a draggable divider between them
//! (DESIGN.md, "Split view"). The sidebar lies over the first side's left, under its toolbar
//! ([`super`]): left | right, the first side is that much wider; top / bottom, the bottom side
//! starts to the sidebar's right.
//!
//! Left | right: the sides sit next to each other and their tabs are in the title bar. Top /
//! bottom: the bottom side has its own row of tabs above it. The side not in use is faded. The
//! divider is a 1 px line with a grip in its middle; it can be grabbed a few pixels either side,
//! dragged (each side keeps a minimum size), and double-clicked to share the room evenly. The rules
//! (limits, the share remembered) are in [`shile_core::split`]; the share is saved as it changes.

use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, CursorStyle, DragMoveEvent, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_component::{h_flex, tooltip::Tooltip, v_flex};
use shile_core::split::SplitMode;
use shile_ui::metrics::{Scaled, dp};
use shile_ui::{ActiveColors as _, metrics};

use super::Shell;
use crate::pane::{Pane, tab_strip};
use crate::strings;

/// GPUI's drag value for the divider.
struct DividerDrag;

/// The smallest a side may be along the split's direction, in real pixels at `scale`.
pub fn min_side(mode: SplitMode, scale: Scaled) -> Pixels {
    scale.px(match mode {
        SplitMode::TopBottom => metrics::SPLIT_MIN_SIDE_HEIGHT,
        SplitMode::One | SplitMode::LeftRight => metrics::SPLIT_MIN_SIDE_WIDTH,
    })
}

/// Draws the sides. `panes` are the window's sides in order, `first` the first side's list width
/// (left | right) or height (top / bottom), `lead` the sidebar's width (0 without one).
pub fn render(
    shell: &Shell,
    panes: &[Entity<Pane>],
    first: Pixels,
    lead: Pixels,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let mode = shell.layout().mode();
    let in_use = shell.layout().in_use();
    let (Some(first_pane), Some(second_pane)) = (panes.first(), panes.get(1)) else {
        return match panes.first() {
            Some(pane) => div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(pane.clone())
                .into_any_element(),
            None => div().flex_1().into_any_element(),
        };
    };
    let c = *cx.colors();
    let side = |pane: &Entity<Pane>, index: usize| {
        div()
            .size_full()
            .opacity(if index == in_use {
                1.
            } else {
                metrics::SIDE_NOT_IN_USE_OPACITY
            })
            .child(pane.clone())
    };
    let across = mode == SplitMode::LeftRight;
    let first_side = if across {
        div().flex_none().w(lead + first).h_full()
    } else {
        div().flex_none().h(first).w_full()
    }
    .child(side(first_pane, 0));
    let second_side = if across {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(side(second_pane, 1))
    } else {
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            // To the sidebar's right, tabs and all.
            .pl(lead)
            .child(
                // The bottom side's own row of tabs, on the title bar's colour.
                h_flex()
                    .id("bottom-side-tabs")
                    .flex_none()
                    .h(metrics::SIDE_TAB_ROW_HEIGHT)
                    .w_full()
                    .bg(c.chrome)
                    .items_end()
                    .child(tab_strip::render(second_pane, cx)),
            )
            .child(div().flex_1().min_h_0().child(side(second_pane, 1)))
    };
    let line = if across {
        div().flex_none().w(px(1.)).h_full().bg(c.border)
    } else {
        div().flex_none().h(px(1.)).w_full().bg(c.border)
    };
    let room = if across { h_flex() } else { v_flex() };
    room.id("split-sides")
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .size_full()
        .on_drag_move(cx.listener(
            move |shell, event: &DragMoveEvent<DividerDrag>, _window, cx| {
                let bounds = event.bounds;
                let position = event.event.position;
                let (at, room) = if across {
                    // Measured from where the lists start, right of the sidebar.
                    (
                        position.x - bounds.origin.x - lead,
                        bounds.size.width - lead,
                    )
                } else {
                    (position.y - bounds.origin.y, bounds.size.height)
                };
                shell.drag_divider(at, room - px(1.), cx);
            },
        ))
        .child(first_side)
        .child(line)
        .child(second_side)
        .child(grab(across, first, lead, cx))
        .into_any_element()
}

/// The invisible strip over the divider that the mouse grabs, with the grip drawn in its middle.
/// It's drawn after both sides, so it lies on top of their edges. It starts at the lists, right of
/// the sidebar (`lead` wide).
fn grab(
    across: bool,
    first: Pixels,
    lead: Pixels,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let grab_px = Scaled::current(cx).px(metrics::DIVIDER_GRAB);
    let thickness = grab_px * 2. + px(1.);
    let strip = div()
        .id("split-divider")
        .absolute()
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .tooltip(|window, cx| Tooltip::new(strings::DIVIDER_TOOLTIP).build(window, cx))
        .on_drag(DividerDrag, |_, _, _, cx| cx.new(|_| gpui::EmptyView))
        .on_click(cx.listener(|shell, event: &ClickEvent, _, cx| {
            if event.click_count() == 2 {
                shell.reset_divider(cx);
            }
        }));
    let (strip, grip) = if across {
        (
            strip
                .top_0()
                .bottom_0()
                .left(lead + first - grab_px)
                .w(thickness)
                .cursor(CursorStyle::ResizeLeftRight),
            div()
                .w(metrics::DIVIDER_GRIP_THICKNESS)
                .h(metrics::DIVIDER_GRIP_LENGTH),
        )
    } else {
        (
            strip
                .left(lead)
                .right_0()
                .top(first - grab_px)
                .h(thickness)
                .cursor(CursorStyle::ResizeUpDown),
            div()
                .h(metrics::DIVIDER_GRIP_THICKNESS)
                .w(metrics::DIVIDER_GRIP_LENGTH),
        )
    };
    strip.child(grip.rounded(dp(3.)).bg(c.chip))
}
