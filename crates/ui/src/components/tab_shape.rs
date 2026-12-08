//! Draws the tabs' backgrounds from [`crate::tab_look`]: the fill in the tab's own shape, its
//! outline and line, and what is around the row. Used by the real tabs and, smaller (`zoom`), by
//! the settings page's pictures.
//!
//! GPUI's boxes can be rounded but not curve outwards or lean, so those two shapes are drawn as
//! paths.

use gpui::{
    AnyElement, Bounds, BoxShadow, Div, Hsla, InteractiveElement as _, IntoElement as _,
    ParentElement as _, PathBuilder, Pixels, Point, SharedString, Styled as _, Window, canvas, div,
    point, prelude::FluentBuilder as _, px,
};
use gpui_component::h_flex;

use crate::metrics;
use crate::tab_look::{Frame, RowLook, TabLine, TabLook, TabShape};
use crate::theme::Colors;

/// The background of a tab, behind its content: give it as the tab's **first** child; the tab must
/// be `relative`. With `hover_group`, it changes while the element of that group is hovered.
pub fn tab_background(look: &TabLook, zoom: f32, hover_group: Option<SharedString>) -> Div {
    let rest = tab_shape(look.shape, look.fill, look.outline, look.shadow, zoom);
    let layers = match (look.hover, hover_group) {
        (Some(hover), Some(group)) => {
            let hovered = tab_shape(look.shape, hover, look.outline, look.shadow, zoom);
            // One goes as the other shows: see-through fills would add up.
            vec![
                cover()
                    .group_hover(group.clone(), |s| s.opacity(0.))
                    .child(rest),
                cover()
                    .opacity(0.)
                    .group_hover(group, |s| s.opacity(1.))
                    .child(hovered),
            ]
        }
        _ => vec![cover().child(rest)],
    };
    cover()
        .children(layers)
        .children(look.line.map(|line| edge_line(look.shape, line, zoom)))
}

/// A tab's shape, filled and perhaps outlined, covering its (`relative`) parent.
pub fn tab_shape(
    shape: TabShape,
    fill: Hsla,
    outline: Option<Hsla>,
    shadow: bool,
    zoom: f32,
) -> AnyElement {
    let plain = cover()
        .bg(fill)
        .when_some(outline, |this, colour| this.border_1().border_color(colour))
        .when(shadow, |this| this.shadow(vec![small_shadow()]));
    match shape {
        TabShape::Square => plain.into_any_element(),
        TabShape::Rounded(radius) => plain.rounded(radius * zoom).into_any_element(),
        TabShape::TopRounded(radius) => plain.rounded_t(radius * zoom).into_any_element(),
        TabShape::Flared(radius) => drawn(fill, outline, move |path, bounds, window| {
            flared(path, bounds, metrics::to_px(radius * zoom, window));
        }),
        TabShape::Slanted(lean) => drawn(fill, outline, move |path, bounds, window| {
            let lean = metrics::to_px(lean * zoom, window);
            slanted(path, bounds, lean, bounds.size.height);
        }),
    }
}

/// The row the tabs go in, with what is around them: the box, or the first line. It doesn't
/// scroll; the tabs' own row inside it may.
pub fn tab_frame(row: &RowLook, zoom: f32, c: &Colors) -> Div {
    let frame = h_flex().min_w_0().flex_shrink(1.);
    match row.frame {
        Frame::None => frame.h_full(),
        Frame::Lines => frame.h_full().border_l_1().border_color(c.border),
        Frame::Box => frame
            .h(metrics::TAB_STRIP_HEIGHT * zoom)
            .px(metrics::TAB_STRIP_PADDING_X * zoom)
            .rounded(metrics::TAB_STRIP_RADIUS * zoom)
            .bg(c.panel)
            .border_1()
            .border_color(c.border),
    }
}

/// The line after a tab, for a row with lines between its tabs.
pub fn tab_divider(row: &RowLook, c: &Colors) -> Option<Div> {
    (row.frame == Frame::Lines).then(|| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(1.))
            .bg(c.border)
    })
}

fn cover() -> Div {
    div().absolute().inset_0()
}

fn small_shadow() -> BoxShadow {
    BoxShadow {
        color: gpui::black().opacity(0.25),
        offset: point(px(0.), px(1.)),
        blur_radius: px(2.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// The open tab's line along its top or bottom edge.
fn edge_line(shape: TabShape, line: TabLine, zoom: f32) -> AnyElement {
    let thickness = metrics::TAB_ACCENT_BAR * zoom;
    if let TabShape::Slanted(lean) = shape {
        // Its ends lean like the tab's sides.
        return drawn(line.color, None, move |path, bounds, window| {
            let lean = metrics::to_px(lean * zoom, window);
            slanted(path, bounds, lean, metrics::to_px(thickness, window));
        });
    }
    let inset = line.inset * zoom;
    div()
        .absolute()
        .left(inset)
        .right(inset)
        .h(thickness)
        .bg(line.color)
        .map(|this| {
            if line.bottom {
                this.bottom_0().rounded_t(thickness)
            } else {
                this.top_0()
            }
        })
        .into_any_element()
}

/// Fills (and outlines) the path `trace` makes within the parent's bounds.
fn drawn(
    fill: Hsla,
    outline: Option<Hsla>,
    trace: impl Fn(&mut PathBuilder, Bounds<Pixels>, &Window) + 'static,
) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let fills = (PathBuilder::fill(), fill);
            let outlines = outline.map(|colour| (PathBuilder::stroke(px(1.)), colour));
            for (mut path, colour) in [Some(fills), outlines].into_iter().flatten() {
                trace(&mut path, bounds, window);
                match path.build() {
                    Ok(path) => window.paint_path(path, colour),
                    Err(e) => log::debug!("a tab's shape could not be drawn: {e:#}"),
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// The top corners rounded by `radius`, the bottom ones curving outwards by as much.
fn flared(path: &mut PathBuilder, bounds: Bounds<Pixels>, radius: Pixels) {
    let (left, right) = (bounds.left(), bounds.right());
    let (top, bottom) = (bounds.top(), bounds.bottom());
    let curve = |path: &mut PathBuilder, clockwise: bool, to: Point<Pixels>| {
        path.arc_to(point(radius, radius), px(0.), false, clockwise, to);
    };
    path.move_to(point(left - radius, bottom));
    curve(path, false, point(left, bottom - radius));
    path.line_to(point(left, top + radius));
    curve(path, true, point(left + radius, top));
    path.line_to(point(right - radius, top));
    curve(path, true, point(right, top + radius));
    path.line_to(point(right, bottom - radius));
    curve(path, false, point(right + radius, bottom));
    path.close();
}

/// The top `depth` of a tab whose sides lean by `lean` over its whole height.
fn slanted(path: &mut PathBuilder, bounds: Bounds<Pixels>, lean: Pixels, depth: Pixels) {
    let (left, right, top) = (bounds.left(), bounds.right(), bounds.top());
    let shift = lean * (depth / bounds.size.height.max(px(1.)));
    path.move_to(point(left + lean, top));
    path.line_to(point(right, top));
    path.line_to(point(right - shift, top + depth));
    path.line_to(point(left + lean - shift, top + depth));
    path.close();
}
