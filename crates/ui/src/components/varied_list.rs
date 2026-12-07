//! A scrolling list whose lines can differ in height (Phase 4 task 8b), for the icons view's
//! grid: a group heading is shorter than a line of cards. Like GPUI's `uniform_list`, it builds
//! only the lines on screen, while it's laid out, so a list of thousands stays quick.
//!
//! The caller says where every line starts (`tops`, worked out in advance, so nothing has to be
//! measured) and builds the lines asked for. It scrolls with a [`UniformListScrollHandle`] and
//! takes that handle's "scroll to item" requests (counted in lines, with lines above to keep in
//! view too), so code written for a `uniform_list` (scrolling to an item, paging, box selection)
//! works with it unchanged.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId,
    Hitbox, InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId, Overflow,
    Pixels, ScrollStrategy, Size, StatefulInteractiveElement, StyleRefinement, Styled,
    UniformListScrollHandle, Window, point, px, size,
};

/// The function that builds the lines in a range.
type RenderLines = Box<dyn Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement>>;

/// A list of lines of different heights, scrolling vertically. `tops` holds each line's top (in
/// pixels, the first at 0) and then the end of the last line; `render` builds the lines in a
/// range, one element each.
#[track_caller]
pub fn varied_list<R: IntoElement>(
    id: impl Into<ElementId>,
    tops: Rc<[Pixels]>,
    render: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<R> + 'static,
) -> VariedList {
    let mut interactivity = Interactivity::new();
    interactivity.element_id = Some(id.into());
    interactivity.base_style.overflow.y = Some(Overflow::Scroll);
    VariedList {
        tops,
        bottom_space: px(0.),
        render: Box::new(move |range, window, cx| {
            render(range, window, cx)
                .into_iter()
                .map(IntoElement::into_any_element)
                .collect()
        }),
        interactivity,
        scroll_handle: None,
    }
}

/// See [`varied_list`].
pub struct VariedList {
    tops: Rc<[Pixels]>,
    /// Empty space after the last line.
    bottom_space: Pixels,
    render: RenderLines,
    interactivity: Interactivity,
    scroll_handle: Option<UniformListScrollHandle>,
}

impl VariedList {
    /// Scrolls with `handle` (and takes its requests to scroll to a line).
    pub fn track_scroll(mut self, handle: &UniformListScrollHandle) -> Self {
        let base = handle.0.borrow().base_handle.clone();
        self = StatefulInteractiveElement::track_scroll(self, &base);
        self.scroll_handle = Some(handle.clone());
        self
    }

    /// Leaves `space` empty after the last line (seen once scrolled to the end).
    pub fn bottom_space(mut self, space: Pixels) -> Self {
        self.bottom_space = space;
        self
    }

    /// How many lines there are.
    fn count(&self) -> usize {
        self.tops.len().saturating_sub(1)
    }

    /// Where the lines end (without the empty space after them).
    fn lines_height(&self) -> Pixels {
        self.tops.last().copied().unwrap_or_default()
    }
}

/// Where the list should scroll to show line `top..bottom` in a view `view` high now scrolled
/// `scrolled` down, as `strategy` says (`None`: it's in view and `Nearest` leaves it).
fn scroll_for(
    top: Pixels,
    bottom: Pixels,
    view: Pixels,
    scrolled: Pixels,
    content: Pixels,
    strategy: ScrollStrategy,
) -> Option<Pixels> {
    let above = top < scrolled;
    let below = bottom > scrolled + view;
    let most = (content - view).max(px(0.));
    let wanted = match strategy {
        ScrollStrategy::Top => top,
        ScrollStrategy::Bottom => bottom - view,
        ScrollStrategy::Center => (top + bottom) / 2. - view / 2.,
        ScrollStrategy::Nearest if above => top,
        ScrollStrategy::Nearest if below => bottom - view,
        ScrollStrategy::Nearest => return None,
    };
    Some(wanted.clamp(px(0.), most))
}

impl Element for VariedList {
    type RequestLayoutState = Vec<AnyElement>;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        self.interactivity.element_id.clone()
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        self.interactivity.source_location()
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let layout_id = self.interactivity.request_layout(
            global_id,
            inspector_id,
            window,
            cx,
            |style, window, cx| window.request_layout(style, None, cx),
        );
        (layout_id, Vec::new())
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        lines: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Hitbox> {
        let content_height = self.lines_height() + self.bottom_space;
        let content_size = Size {
            width: bounds.size.width,
            height: content_height,
        };
        let request = self
            .scroll_handle
            .as_ref()
            .and_then(|handle| handle.0.borrow_mut().deferred_scroll_to_item.take());
        let base = self
            .scroll_handle
            .as_ref()
            .map(|handle| handle.0.borrow().base_handle.clone());
        let tops = self.tops.clone();
        let count = self.count();
        let render = &self.render;
        self.interactivity.prepaint(
            global_id,
            inspector_id,
            bounds,
            content_size,
            window,
            cx,
            |_style, mut scroll_offset, hitbox, window, cx| {
                let view = bounds.size.height;
                if let (Some(request), Some(base)) = (request, base.as_ref())
                    && count > 0
                {
                    let line = request.item_index.min(count - 1);
                    // The lines above it asked for (a heading) are shown with it.
                    let (top, bottom) = (tops[line.saturating_sub(request.offset)], tops[line + 1]);
                    let strategy = if request.scroll_strict {
                        request.strategy
                    } else {
                        match request.strategy {
                            ScrollStrategy::Nearest => ScrollStrategy::Nearest,
                            other => {
                                // Not strict: only when it isn't in view already.
                                let scrolled = -scroll_offset.y;
                                if top >= scrolled && bottom <= scrolled + view {
                                    ScrollStrategy::Nearest
                                } else {
                                    other
                                }
                            }
                        }
                    };
                    if let Some(to) = scroll_for(
                        top,
                        bottom,
                        view,
                        -scroll_offset.y,
                        content_height,
                        strategy,
                    ) {
                        scroll_offset.y = -to;
                        base.set_offset(point(scroll_offset.x, scroll_offset.y));
                    }
                }
                if count == 0 {
                    return hitbox;
                }
                // The lines between the view's top and bottom.
                let scrolled = -scroll_offset.y;
                let first = tops[..count]
                    .partition_point(|&t| t <= scrolled)
                    .saturating_sub(1);
                let end = tops[..count].partition_point(|&t| t < scrolled + view);
                let range = first..end.max(first);
                let built = render(range.clone(), window, cx);
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for (mut line, i) in built.into_iter().zip(range) {
                        let height = tops[i + 1] - tops[i];
                        let origin = bounds.origin + point(px(0.), tops[i] + scroll_offset.y);
                        line.layout_as_root(
                            size(
                                AvailableSpace::Definite(bounds.size.width),
                                AvailableSpace::Definite(height),
                            ),
                            window,
                            cx,
                        );
                        line.prepaint_at(origin, window, cx);
                        lines.push(line);
                    }
                });
                hitbox
            },
        )
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        lines: &mut Self::RequestLayoutState,
        hitbox: &mut Option<Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.interactivity.paint(
            global_id,
            inspector_id,
            bounds,
            hitbox.as_ref(),
            window,
            cx,
            |_, window, cx| {
                for line in lines.iter_mut() {
                    line.paint(window, cx);
                }
            },
        );
    }
}

impl Styled for VariedList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.interactivity.base_style
    }
}

impl InteractiveElement for VariedList {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl StatefulInteractiveElement for VariedList {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_to_a_line_follows_the_strategy() {
        // A 100 px view over 1000 px of lines, scrolled 200 px down.
        let to = |top: f32, bottom: f32, strategy| {
            scroll_for(px(top), px(bottom), px(100.), px(200.), px(1000.), strategy)
        };
        // Already in view: Nearest leaves it.
        assert_eq!(to(220., 260., ScrollStrategy::Nearest), None);
        // Above: to the top; below: to the bottom.
        assert_eq!(to(50., 90., ScrollStrategy::Nearest), Some(px(50.)));
        assert_eq!(to(400., 440., ScrollStrategy::Nearest), Some(px(340.)));
        assert_eq!(to(400., 440., ScrollStrategy::Center), Some(px(370.)));
        assert_eq!(to(400., 440., ScrollStrategy::Top), Some(px(400.)));
        // Never past the ends.
        assert_eq!(to(980., 1000., ScrollStrategy::Top), Some(px(900.)));
        assert_eq!(to(0., 40., ScrollStrategy::Center), Some(px(0.)));
    }
}
