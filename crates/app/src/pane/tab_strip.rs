//! A side's row of tabs (DESIGN.md, "Tabs"), then the `+` new-tab button. It sits in the title bar,
//! or above the bottom side of a top / bottom split.
//!
//! Each tab shows an icon and name (its folder's, or the settings page's) and a close ✕. The active tab has the `surface`
//! background (joining the toolbar below) and a 2 px accent bar on top; the others are see-through
//! and `muted` until hovered. Tabs are 190 px wide and shrink when the row is crowded, down to
//! [`metrics::TAB_MIN_WIDTH`] (the folder icon only). Past that, the row scrolls to keep the active
//! tab in view; the others stay reachable with Ctrl+Tab and Ctrl+1–9. In a split window, the
//! side not in use draws its chosen tab's bar in `chip` grey and its icon `muted`, so the accent
//! marks the side in use.
//!
//! **Pinned tabs** (Phase 2 task 3) sit at the left, always small (their icon and a little pin),
//! with no ✕; a little extra space separates them from the rest.
//!
//! Click a tab to choose it, middle-click or ✕ to close it (pinned tabs close only from their
//! menu). The ✕ stops its click from also choosing the tab. Right-click opens the tab's menu
//! ([`super::tab_menu`]). Drag a tab onto another to move it there (within its own group: pinned
//! or not); an accent line shows the side it will land on. Dropped on the `+`, it goes to the end.
//! The whole row blocks the title bar's window-dragging (`.occlude()`), so a click on a tab is
//! never the start of a window drag.
//!
//! **Between windows** (task 15b): a tab let go outside the window goes to a new window, or into
//! the Shile window it was let go over ([`crate::tab_moving`] decides). The row tells it which tab
//! is being dragged and when the mouse is let go, and remembers where it was drawn
//! ([`Pane::strip_row`]); with the tabs' places (from the row's scroll handle), a tab from
//! another window can land between the right two.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, ClickEvent, ElementId, Entity, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    div, prelude::FluentBuilder as _,
};
use gpui_component::{h_flex, menu::ContextMenuExt as _, tooltip::Tooltip};
use shile_ui::metrics::dp;
use shile_ui::{
    ActiveColors as _, Colors,
    components::{DragChip, IconButton, text_tooltip},
    fonts,
    icons::Icon,
    metrics,
};

use super::{Pane, TabFace, TabId, tab_menu};
use crate::drag_drop::zones::{self, Depth, Zone};
use crate::{keymap, shortcut_list, strings, tab_moving};

/// Extra space after the last pinned tab, setting the pinned group apart.
const PINNED_GROUP_GAP: gpui::Rems = dp(4.);
/// Size of a tab's close button.
const CLOSE_BUTTON_SIZE: gpui::Rems = dp(18.);
/// Size of the ✕ inside it.
const CLOSE_ICON_SIZE: gpui::Rems = dp(12.);

/// The tabs of `pane`, then the `+` button.
pub fn render(pane: &Entity<Pane>, cx: &App) -> impl IntoElement + use<> {
    let state = pane.read(cx);
    let active = state.active_index();
    let in_use = state.role().in_use;
    state.tab_scroll().scroll_to_item(active);
    let faces = state.faces(cx);
    let pinned_count = faces.iter().filter(|face| face.pinned).count();
    let tabs: Vec<_> = faces
        .into_iter()
        .enumerate()
        .map(|(index, face)| {
            let place = Place {
                index,
                active: index == active,
                in_use,
                last_pinned: index + 1 == pinned_count,
            };
            tab(face, place, pane.clone(), cx)
        })
        .collect();
    let new_tab = {
        let pane = pane.clone();
        IconButton::new(
            "new-tab",
            Icon::Plus,
            shortcut_list::tip(strings::NEW_TAB, &keymap::NewTab, cx),
        )
        .size(metrics::NEW_TAB_BUTTON_SIZE)
        .on_click(move |_, window, cx| pane.update(cx, |pane, cx| pane.new_tab(window, cx)))
    };
    let to_end = pane.clone();
    let strip_row = state.strip_row().clone();
    h_flex()
        .on_children_prepainted(move |children, _, _| {
            // The tabs, then the `+`: together, the row.
            let row = children.into_iter().reduce(|row, child| row.union(&child));
            strip_row.set(row);
        })
        .id("tab-strip")
        .occlude()
        // A drag let go anywhere: outside the window, the tab may leave it. Every release passes
        // here (inside the row or outside it), so a drag that ended is never mistaken for one
        // still going.
        .capture_any_mouse_up(tab_moving::released)
        .on_mouse_up_out(MouseButton::Left, tab_moving::released)
        .min_w_0()
        .flex_shrink(1.)
        .h_full()
        .items_end()
        // A tab dropped past the others (on the `+`) goes to the end of its group.
        .on_drop(move |drag: &TabDrag, _, cx| {
            to_end.update(cx, |pane, cx| pane.move_tab_to_end(drag.id, cx));
        })
        .child(
            // The tabs shrink as a group; past their smallest the row scrolls to keep the active
            // tab in view, and the `+` stays visible.
            h_flex()
                .id("tabs")
                .min_w_0()
                .flex_shrink(1.)
                .h_full()
                .items_end()
                .gap(dp(2.))
                .overflow_x_scroll()
                .track_scroll(state.tab_scroll())
                .children(tabs),
        )
        .child(
            div()
                .flex_none()
                .h(metrics::TAB_HEIGHT)
                .flex()
                .items_center()
                .pl(dp(4.))
                .child(new_tab),
        )
}

/// Where a tab is in the row.
#[derive(Clone, Copy)]
struct Place {
    index: usize,
    active: bool,
    /// Whether its side is the one in use.
    in_use: bool,
    /// The last of the pinned tabs (a gap follows it).
    last_pinned: bool,
}

/// What travels with the mouse while a tab is dragged.
struct TabDrag {
    id: TabId,
    /// Where it was when the drag began, to show which side of a tab it would land on.
    from: usize,
    pinned: bool,
    title: SharedString,
    icon: Icon,
}

fn tab(face: TabFace, place: Place, pane: Entity<Pane>, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let Place { index, active, .. } = place;
    let id = face.id;
    let pinned = face.pinned;
    let title = SharedString::from(face.title);
    let tooltip = SharedString::from(if pinned {
        strings::pinned_tooltip(&face.tooltip)
    } else {
        face.tooltip
    });
    let dragged_from = pane.downgrade();
    let (choose, middle_close, close, drop, menu) =
        (pane.clone(), pane.clone(), pane.clone(), pane.clone(), pane);
    let close_button = div()
        .id("close-tab")
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(CLOSE_BUTTON_SIZE)
        .rounded(metrics::RADIUS)
        .hover(move |s| s.bg(c.hover))
        .tooltip(|window, cx| {
            Tooltip::new(shortcut_list::tip(
                strings::CLOSE_TAB,
                &keymap::CloseTab,
                cx,
            ))
            .build(window, cx)
        })
        .on_click(move |_, window, cx| {
            // Closing isn't also choosing.
            cx.stop_propagation();
            close.update(cx, |pane, cx| pane.close(id, window, cx));
        })
        .child(Icon::Close.render(CLOSE_ICON_SIZE, c.muted));
    let marked = active && place.in_use;
    // Files dropped on the tab land in its folder; resting on it a moment switches to it.
    let opens = drop.clone();
    let on_rest: zones::OnRest = Rc::new(move |window, cx| {
        opens.update(cx, |pane, cx| pane.activate(id, window, cx));
    });
    let drop_zone = face.folder.map(|(location, view)| Zone {
        view: Some(view),
        on_rest: Some(on_rest),
        ..Zone::into(
            ElementId::NamedInteger("drop-tab".into(), id.as_u64()),
            location.path(),
            title.to_string(),
            Depth::Item,
        )
    });
    let drop_hovered = drop_zone
        .as_ref()
        .is_some_and(|zone| zones::is_hovered(&zone.id, cx));
    let icon = face
        .icon
        .render(metrics::ICON_SIZE, if marked { c.accent } else { c.muted });
    let drag = TabDrag {
        id,
        from: index,
        pinned,
        title: title.clone(),
        icon: face.icon,
    };
    // The tab's own id, so hover, tooltips and its menu follow the tab rather than its position.
    let element = div()
        .id(ElementId::NamedInteger("tab".into(), id.as_u64()))
        .relative();
    let element = match drop_zone {
        Some(zone) => zones::zone(element, move |_, _| Some(zone.clone())),
        None => element,
    };
    element
        .when(drop_hovered, |this| {
            this.child(zones::outline(metrics::TAB_RADIUS, cx))
        })
        .h(metrics::TAB_HEIGHT)
        .rounded_t(metrics::TAB_RADIUS)
        .overflow_hidden()
        .when(pinned, |this| this.flex_none().w(metrics::PINNED_TAB_WIDTH))
        .when(!pinned, |this| {
            this.flex_shrink(1.)
                .w(metrics::TAB_WIDTH)
                .min_w(metrics::TAB_MIN_WIDTH)
        })
        .when(place.last_pinned, |this| this.mr(PINNED_GROUP_GAP))
        .when(active, |this| this.bg(c.surface))
        .when(!active, |this| this.hover(move |s| s.bg(c.hover)))
        .tooltip(text_tooltip(tooltip))
        .on_click(move |_, window, cx| {
            choose.update(cx, |pane, cx| pane.activate(id, window, cx));
        })
        .on_aux_click(move |event: &ClickEvent, window, cx| {
            if event.is_middle_click() && !pinned {
                middle_close.update(cx, |pane, cx| pane.close(id, window, cx));
            }
        })
        .on_drag(drag, move |drag, _offset, _window, cx| {
            tab_moving::drag_started(dragged_from.clone(), drag.id, cx);
            cx.new(|cx| DragChip::new(drag.icon, drag.title.clone(), cx))
        })
        // Only within its own group (pinned or not); elsewhere the drop is refused.
        .can_drop(move |dragged, _, _| {
            dragged
                .downcast_ref::<TabDrag>()
                .is_some_and(|drag| drag.pinned == pinned)
        })
        // Show which side of this tab the dragged one would land on.
        .drag_over::<TabDrag>(move |style, drag, _, _| {
            if drag.pinned != pinned {
                style
            } else if drag.from < index {
                style.border_r_2().border_color(c.accent)
            } else if drag.from > index {
                style.border_l_2().border_color(c.accent)
            } else {
                style
            }
        })
        .on_drop(move |drag: &TabDrag, _, cx| {
            drop.update(cx, |pane, cx| pane.move_tab(drag.id, index, cx));
        })
        .when(active, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(metrics::TAB_ACCENT_BAR)
                    .bg(if marked { c.accent } else { c.chip }),
            )
        })
        .child(if pinned {
            h_flex()
                .size_full()
                .justify_center()
                .gap(dp(3.))
                .child(icon)
                .child(Icon::Pin.render(metrics::PIN_ICON_SIZE, c.muted))
        } else {
            h_flex()
                .size_full()
                .pl(dp(12.))
                .pr(dp(6.))
                .gap(dp(8.))
                .child(icon)
                .child(tab_title(title, active, &c))
                .child(close_button)
        })
        .context_menu(move |popup, window, cx| tab_menu::build(&menu, id, popup, window, cx))
}

/// A tab's name, cut short with "…" when it doesn't fit.
fn tab_title(title: SharedString, active: bool, c: &Colors) -> impl IntoElement + use<> {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .font_family(fonts::UI_FAMILY)
        .text_size(metrics::TEXT_BASE)
        .text_color(if active { c.text } else { c.muted })
        .child(title)
}
