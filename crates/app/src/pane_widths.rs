//! Dragging the sidebar and the preview pane wider or narrower ([`shile_core::pane_widths`] has
//! the rules). [`edge`] is the invisible strip over a pane's inner edge: drag it, or double-click
//! for the usual width. Every window follows as it's dragged; the settings are changed (and saved)
//! once the mouse has been still for a moment, not at every step.

use std::time::Duration;

use gpui::{
    App, AppContext as _, ClickEvent, CursorStyle, DragMoveEvent, Global, InteractiveElement as _,
    IntoElement, Rems, StatefulInteractiveElement as _, Styled as _, Task, Window, div,
};
use shile_core::pane_widths::{PaneWidths, SidePane};
use shile_ui::components::text_tooltip;
use shile_ui::metrics::{self, Scaled, dp};

use crate::{settings, strings};

/// How long after the last step of a drag the widths are saved.
const SETTLE: Duration = Duration::from_millis(400);

/// The widths being dragged, until they're in the settings (`None` otherwise).
#[derive(Default)]
struct Dragged(Option<(PaneWidths, Task<()>)>);

impl Global for Dragged {}

/// GPUI's drag value for a pane's edge.
struct EdgeDrag(SidePane);

fn chosen(cx: &App) -> PaneWidths {
    cx.try_global::<Dragged>()
        .and_then(|dragged| dragged.0.as_ref())
        .map_or_else(|| settings::current(cx).pane_widths, |(widths, _)| *widths)
}

fn window_width(window: &Window) -> f32 {
    Scaled::of(window).to_design(window.viewport_size().width)
}

/// How wide the sidebar is in `window`.
pub fn sidebar(window: &Window, cx: &App) -> Rems {
    dp(chosen(cx).sidebar_in(window_width(window)))
}

/// How wide the preview pane is in `window` beside the sidebar and a list whose columns take `list`.
/// `None` when there's no room for it.
pub fn preview(list: Rems, window: &Window, cx: &App) -> Option<Rems> {
    let scale = Scaled::of(window);
    let columns = scale.to_design(scale.px(list));
    chosen(cx).preview_in(window_width(window), columns).map(dp)
}

/// Uses `widths` from now on, and saves them once they've settled.
fn use_widths(widths: PaneWidths, cx: &mut App) {
    if widths == chosen(cx) {
        return;
    }
    let save = cx.spawn(async move |cx| {
        cx.background_executor().timer(SETTLE).await;
        cx.update(|cx| {
            settings::update(cx, |s| s.pane_widths = widths);
            // Detached: this is the task itself, which mustn't be dropped while it runs.
            if let Some((_, task)) = cx.default_global::<Dragged>().0.take() {
                task.detach();
            }
        });
    });
    cx.set_global(Dragged(Some((widths, save))));
    cx.refresh_windows();
}

/// The strip that drags `pane`'s inner edge, to place last in a `relative` (or `absolute`) element
/// the pane fills.
pub fn edge(pane: SidePane) -> impl IntoElement {
    let (id, strip) = match pane {
        SidePane::Sidebar => ("sidebar-edge", div().right(-metrics::DIVIDER_GRAB)),
        SidePane::Preview => ("preview-edge", div().left(-metrics::DIVIDER_GRAB)),
    };
    strip
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .w(metrics::DIVIDER_GRAB * 2.)
        .occlude()
        .cursor(CursorStyle::ResizeLeftRight)
        .tooltip(text_tooltip(strings::PANE_EDGE_TOOLTIP))
        .on_drag(EdgeDrag(pane), |_, _, _, cx| cx.new(|_| gpui::EmptyView))
        .on_drag_move(move |event: &DragMoveEvent<EdgeDrag>, window, cx| {
            if event.drag(cx).0 != pane {
                return;
            }
            // The sidebar starts at the window's left, the preview pane ends at its right.
            let x = event.event.position.x;
            let width = match pane {
                SidePane::Sidebar => x,
                SidePane::Preview => window.viewport_size().width - x,
            };
            let width = Scaled::of(window).to_design(width);
            use_widths(chosen(cx).with(pane, width), cx);
        })
        .on_click(move |event: &ClickEvent, _, cx| {
            if event.click_count() == 2 {
                use_widths(chosen(cx).with(pane, f32::from(pane.usual())), cx);
            }
        })
}
