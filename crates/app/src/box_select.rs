//! Box selection (Phase 3 task 12), shared by the folder list ([`crate::explorer`]) and the
//! Recycle Bin's list ([`crate::recycle_bin`]): press the left button on empty space (or on a row
//! anywhere but its icon and name, as in Explorer's details view) and drag; a see-through box
//! follows the mouse and selects every row it touches, live as it grows. A plain box replaces
//! the selection, Ctrl toggles the rows it covers, Shift adds them. Dragging past the list's top
//! or bottom edge scrolls it. Reads only: nothing on disk is touched.
//!
//! The list calls [`press`] when the button goes down there, and draws [`overlay`] as the last
//! child of its body. While the button is down, the overlay listens to every mouse move and the
//! release anywhere in the window (GPUI captures the mouse, so a release outside it arrives too);
//! once the mouse has moved a few pixels the box starts, and a timer scrolls at the edges. The
//! arithmetic (rows touched, how a box combines with the selection, scroll speed) is in
//! [`shile_core::box_select`], tested there.

use std::time::Duration;

use gpui::{
    App, BorderStyle, Bounds, ContentMask, Context, DispatchPhase, Hsla, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Styled as _, Task,
    UniformListScrollHandle, canvas, point, px,
};
use shile_core::box_select::{self, BoxMode, Hit, RowsLayout};
use shile_core::selection::Selection;
use shile_platform::drag_source::{self, Button};
use shile_ui::{ActiveColors as _, metrics};

use crate::settings;

/// A list that can be box-selected: the folder list and the Recycle Bin's list.
pub trait BoxList: Sized + 'static {
    /// Its box selection's state.
    fn boxing(&mut self) -> &mut BoxSelect;
    /// The same, to read.
    fn boxing_ref(&self) -> &BoxSelect;
    /// The scroll handle of its rows' list (which knows where the list is on screen).
    fn list_scroll(&self) -> &UniformListScrollHandle;
    /// How many rows it has (empty space after them isn't counted).
    fn row_count(&self) -> usize;
    /// Its selection, which the box changes.
    fn selection_mut(&mut self) -> &mut Selection;
    /// The press became a box: anything a press holds back for its release (a click on a
    /// selected row) is off.
    fn box_started(&mut self) {}
    /// How high a row is: the row density setting's, unless the list says otherwise.
    fn row_height(&self, cx: &App) -> gpui::Rems {
        metrics::row_height(settings::current(cx).row_density)
    }
    /// What a box from `start` to `end` (in the list's own coordinates) touches. Rows of the
    /// row height, by default; the icons view's grid has its own.
    fn box_hit(&self, start: (f32, f32), end: (f32, f32), cx: &App) -> Option<Hit> {
        rows_hit(self, start, end, cx)
    }
}

/// A list's box selection: the press it may become, while the left button is down.
#[derive(Default)]
pub struct BoxSelect {
    press: Option<Press>,
    /// Scrolls the list while the mouse is past its edge (only while a box is drawn).
    _edge_scrolling: Option<Task<()>>,
}

/// The left button pressed where a box can start.
struct Press {
    /// The selection from before the press, which the box combines with.
    before: Selection,
    mode: BoxMode,
    /// Where it was pressed, in the list's own coordinates (they don't move as it scrolls).
    start: Point<Pixels>,
    /// Where it was pressed, in the window.
    start_in_window: Point<Pixels>,
    /// Where the mouse is now, in the window.
    pointer: Point<Pixels>,
    /// Whether the mouse has moved far enough for the box to start.
    drawing: bool,
}

/// The left button went down in `view`'s list where a box can start (empty space, or a row's
/// blank part), with `before` the selection from before the press did anything. Ignored outside
/// the list's rows area (the header) and for double-clicks.
pub fn press<V: BoxList>(view: &mut V, before: Selection, event: &MouseDownEvent) {
    if event.click_count > 1 {
        return;
    }
    let scroll = view.list_scroll().0.borrow().base_handle.clone();
    if !scroll.bounds().contains(&event.position) {
        return;
    }
    let m = event.modifiers;
    let start = to_list(view.list_scroll(), event.position);
    view.boxing().press = Some(Press {
        before,
        mode: BoxMode::from_keys(m.control, m.shift),
        start,
        start_in_window: event.position,
        pointer: event.position,
        drawing: false,
    });
}

/// While the button is down after a [`press`]: an invisible element that follows the mouse
/// anywhere in the window, and draws the box once it's started. Give it as the list body's last
/// child (so the box is drawn over the rows). `None` while nothing is pressed.
pub fn overlay<V: BoxList>(view: &V, cx: &mut Context<V>) -> Option<impl IntoElement + use<V>> {
    let press = view.boxing_ref().press.as_ref()?;
    let entity = cx.entity();
    let list = view.list_scroll().0.borrow().base_handle.clone();
    let shown = press.drawing.then(|| {
        let offset = list.offset().y;
        // The start moves with the rows as the list scrolls; the mouse's end doesn't.
        let start = point(
            press.start.x + list.bounds().left(),
            press.start.y + list.bounds().top() + offset,
        );
        // Corners in either order: the box may be dragged up or to the left.
        let end = press.pointer;
        Bounds::from_corners(
            point(start.x.min(end.x), start.y.min(end.y)),
            point(start.x.max(end.x), start.y.max(end.y)),
        )
    });
    let c = cx.colors();
    let (fill, edge) = (c.selection, c.accent);
    Some(
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let moved = entity.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        moved.update(cx, |view, cx| mouse_moved(view, event, cx));
                    }
                });
                let released = entity.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        released.update(cx, |view, cx| end(view, cx));
                    }
                });
                if let Some(rect) = shown {
                    paint_box(rect, list.bounds(), fill, edge, window);
                }
            },
        )
        .absolute()
        .size_0(),
    )
}

/// Draws the box (DESIGN.md "File list"), cut off at the list's edges.
fn paint_box(
    rect: Bounds<Pixels>,
    list: Bounds<Pixels>,
    fill: Hsla,
    edge: Hsla,
    window: &mut gpui::Window,
) {
    window.with_content_mask(Some(ContentMask { bounds: list }), |window| {
        window.paint_quad(gpui::quad(
            rect,
            px(0.),
            fill,
            px(1.),
            edge,
            BorderStyle::Solid,
        ));
    });
}

/// The mouse moved with a press pending: start the box once it's far enough, then follow it.
fn mouse_moved<V: BoxList>(view: &mut V, event: &MouseMoveEvent, cx: &mut Context<V>) {
    if event.pressed_button != Some(MouseButton::Left) {
        // Let go where the release wasn't seen.
        end(view, cx);
        return;
    }
    let Some(press) = view.boxing().press.as_mut() else {
        return;
    };
    press.pointer = event.position;
    if !press.drawing {
        let moved = event.position - press.start_in_window;
        if moved.x.abs().max(moved.y.abs()) < START_DISTANCE {
            return;
        }
        press.drawing = true;
        view.box_started();
        view.boxing()._edge_scrolling = Some(edge_scrolling(cx));
    }
    follow(view, cx);
}

/// Selects the rows the box touches now (worked out afresh from the selection before it).
fn follow<V: BoxList>(view: &mut V, cx: &mut Context<V>) {
    let scroll = view.list_scroll().clone();
    let Some(press) = view.boxing_ref().press.as_ref() else {
        return;
    };
    let end = to_list(&scroll, press.pointer);
    let hit = view.box_hit(xy(press.start), xy(end), cx);
    let boxed = press.before.with_box(hit, press.mode);
    let selection = view.selection_mut();
    if *selection != boxed {
        *selection = boxed;
    }
    cx.notify();
}

/// The button came up: the box (or the press) is over, its selection kept.
fn end<V: BoxList>(view: &mut V, cx: &mut Context<V>) {
    let boxing = view.boxing();
    if boxing.press.take().is_some() {
        boxing._edge_scrolling = None;
        cx.notify();
    }
}

/// Every step, while the mouse is past the list's top or bottom edge, scrolls the list towards it
/// and lets the box follow. Ends the box if the button turns out to be up.
fn edge_scrolling<V: BoxList>(cx: &mut Context<V>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(EDGE_SCROLL_STEP).await;
            let going = this.update(cx, |view, cx| {
                if !drag_source::button_down(Button::Left) {
                    end(view, cx);
                    return false;
                }
                let Some(pointer) = view.boxing_ref().press.as_ref().map(|p| p.pointer) else {
                    return false;
                };
                let list = view.list_scroll().0.borrow().base_handle.clone();
                let bounds = list.bounds();
                let step = box_select::edge_scroll(
                    f32::from(pointer.y),
                    f32::from(bounds.top()),
                    f32::from(bounds.bottom()),
                );
                if step != 0.0 {
                    let offset = list.offset();
                    let lowest = -list.max_offset().y;
                    let y = (offset.y - px(step)).clamp(lowest, px(0.));
                    if y != offset.y {
                        list.set_offset(point(offset.x, y));
                        follow(view, cx);
                    }
                }
                true
            });
            if !matches!(going, Ok(true)) {
                break;
            }
        }
    })
}

/// What a box from `start` to `end` touches in `view`'s rows (a list's usual [`BoxList::box_hit`]).
pub fn rows_hit<V: BoxList>(view: &V, start: (f32, f32), end: (f32, f32), cx: &App) -> Option<Hit> {
    rows_layout(view, cx).hit(start, end)
}

/// What a box touches in a list of `lines` lines of the row height (a grouped list, whose
/// headings are lines too), counted in lines.
pub fn lines_hit<V: BoxList>(
    view: &V,
    start: (f32, f32),
    end: (f32, f32),
    lines: usize,
    cx: &App,
) -> Option<Hit> {
    let layout = RowsLayout {
        count: lines,
        ..rows_layout(view, cx)
    };
    layout.hit(start, end)
}

/// The list's rows as the box sees them: their height and width (short of the empty strip at
/// the right), and how many there are.
fn rows_layout<V: BoxList>(view: &V, cx: &App) -> RowsLayout {
    let scaled = metrics::Scaled::current(cx);
    let row_height = scaled.px(view.row_height(cx));
    let width = view
        .list_scroll()
        .0
        .borrow()
        .base_handle
        .bounds()
        .size
        .width;
    RowsLayout {
        row_height: f32::from(row_height),
        row_width: f32::from(width - scaled.px(metrics::LIST_SPARE_RIGHT)),
        count: view.row_count(),
    }
}

/// A window position in the list's own coordinates: from the rows' left edge and the first
/// row's top (wherever the list is scrolled to).
fn to_list(scroll: &UniformListScrollHandle, at: Point<Pixels>) -> Point<Pixels> {
    let list = scroll.0.borrow().base_handle.clone();
    let bounds = list.bounds();
    point(at.x - bounds.left(), at.y - bounds.top() - list.offset().y)
}

fn xy(at: Point<Pixels>) -> (f32, f32) {
    (f32::from(at.x), f32::from(at.y))
}

/// How far the mouse moves with the button down before a box starts (about Windows' own drag
/// distance, as GPUI uses for drags).
const START_DISTANCE: Pixels = px(3.);
/// How often the list scrolls while the mouse is past its edge.
const EDGE_SCROLL_STEP: Duration = Duration::from_millis(16);
