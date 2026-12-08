//! Dragging a tab out of its window (Phase 2 task 15b).
//!
//! A tab dragged within its window's tab rows moves as before ([`crate::pane::tab_strip`]). Let go
//! **outside the window**, it leaves:
//! - over **another Shile window**, it joins that window: on a tab row, between the tabs under
//!   the mouse; anywhere else in that window, at the end of its side in use. That window comes to
//!   the front.
//! - anywhere else (the desktop, another program), it opens in a **new window** with a new,
//!   unnamed workspace, placed so the tab sits under the mouse, the size of the window it left.
//!
//! A window whose last tab leaves closes (as when its last tab is closed); its workspace is kept
//! only if it has a name (the rule of [`crate::windows`]). The only tab of a window that isn't
//! split stays where it is when let go over no Shile window: a new window would be the same
//! window again (drag the title bar to move it).
//!
//! GPUI can't carry a drag from one window into another, so the target window shows no drop line
//! while the mouse is over it; Windows says which window the mouse was let go over
//! ([`shile_platform::pointer`]). GPUI on Windows keeps the mouse to the window where the drag
//! began, so the release always reaches that window, even outside it.

use gpui::{
    AnyWindowHandle, App, Bounds, Global, MouseUpEvent, Point, WeakEntity, Window, WindowBounds,
    point, px,
};
use shile_platform::pointer;
use shile_ui::metrics::{self, dp};

use crate::pane::{Pane, TabId};
use crate::windows;

/// How far right of the sidebar's edge a tab torn into a new window sits under the mouse.
const GRAB_INTO_ROW: gpui::Rems = dp(40.);

/// The tab being dragged, from the moment the drag starts until the mouse is let go.
#[derive(Default)]
struct DraggedTab(Option<(WeakEntity<Pane>, TabId)>);

impl Global for DraggedTab {}

/// A tab row began dragging tab `id` of `pane`.
pub fn drag_started(pane: WeakEntity<Pane>, id: TabId, cx: &mut App) {
    cx.set_global(DraggedTab(Some((pane, id))));
}

/// The mouse was let go (every tab row hears every release in its window). If a tab was being
/// dragged and the mouse is outside the window, the tab leaves it.
pub fn released(event: &MouseUpEvent, window: &mut Window, cx: &mut App) {
    let Some((pane, id)) = cx
        .try_global::<DraggedTab>()
        .and_then(|dragged| dragged.0.clone())
    else {
        return;
    };
    cx.set_global(DraggedTab(None));
    let inside = Bounds::new(Point::default(), window.viewport_size()).contains(&event.position);
    if inside || !cx.has_active_drag() {
        return;
    }
    let source = window.window_handle();
    let new_window = new_window_bounds(event.position, window, cx);
    // After this event: the windows involved may change, open or close.
    cx.defer(move |cx| move_out(source, &pane, id, new_window, cx));
}

/// Where a new window for a tab let go at `mouse` (in `window`) goes: so its first tab is under
/// the mouse, the size of `window` (never maximised).
fn new_window_bounds(mouse: Point<gpui::Pixels>, window: &Window, cx: &App) -> WindowBounds {
    let rem = window.rem_size();
    let grab = point(
        (crate::pane_widths::sidebar(window, cx) + GRAB_INTO_ROW).to_pixels(rem),
        metrics::TITLE_BAR_HEIGHT.to_pixels(rem) - metrics::TAB_HEIGHT.to_pixels(rem) / 2.,
    );
    let origin = window.bounds().origin + mouse - grab;
    WindowBounds::Windowed(Bounds::new(
        origin,
        window.window_bounds().get_bounds().size,
    ))
}

/// Moves tab `id` of `pane` (in window `source`) to the Shile window under the mouse, or to a new
/// window at `new_window`.
fn move_out(
    source: AnyWindowHandle,
    pane: &WeakEntity<Pane>,
    id: TabId,
    new_window: WindowBounds,
    cx: &mut App,
) {
    let Some(pane) = pane.upgrade() else {
        return;
    };
    let under = pointer::window_under_pointer();
    let target = under.and_then(|under| Some((windows::at_native(under.window, cx)?, under)));
    let arrived = match target {
        // Let go over its own window's frame: nothing to do.
        Some((target, _)) if target.handle == source => false,
        Some((target, under)) => {
            let Some(moved) = pane.read(cx).moving_out(id, cx) else {
                return;
            };
            target
                .handle
                .update(cx, |_, window, cx| {
                    let scale = window.scale_factor();
                    let at = point(px(under.x as f32 / scale), px(under.y as f32 / scale));
                    let taken = target
                        .shell
                        .update(cx, |shell, cx| shell.take_in_tab(moved, at, window, cx))
                        .is_ok();
                    window.activate_window();
                    taken
                })
                .unwrap_or(false)
        }
        None => {
            let alone = {
                let pane = pane.read(cx);
                pane.tab_count() == 1 && !pane.role().is_split()
            };
            let Some(moved) = pane.read(cx).moving_out(id, cx).filter(|_| !alone) else {
                return;
            };
            windows::open_with_tab(moved, new_window, cx)
        }
    };
    if arrived {
        let left = source.update(cx, |_, window, cx| {
            pane.update(cx, |pane, cx| pane.moved_away(id, window, cx));
        });
        if left.is_err() {
            log::debug!("the window a tab left had already closed");
        }
    }
}
