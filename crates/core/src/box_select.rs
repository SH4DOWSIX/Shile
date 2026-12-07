//! Box selection's arithmetic (Phase 3 task 12): which rows of a list a box drawn with the mouse
//! touches, how a box combines with what was selected before it ([`BoxMode`], applied by
//! [`crate::selection::Selection::with_box`]), and how fast the list scrolls while the mouse is
//! dragged past its top or bottom edge.
//!
//! Plain numbers only (pixels as `f32`), so the UI's box can be tested without a window.
//! Positions are in the list's own coordinates: x from the rows' left edge, y from the top of the
//! first row, so scrolling the list doesn't move them.

use std::ops::RangeInclusive;

/// How a box combines with the selection from before it, from the keys held as it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxMode {
    /// No key: the box's rows become the selection.
    Replace,
    /// Ctrl: the box's rows are toggled (selected ones come out, others go in), as in Explorer.
    Toggle,
    /// Shift: the box's rows are added to the selection.
    Add,
}

impl BoxMode {
    /// The mode for the keys held as the box started (Ctrl wins over Shift).
    pub fn from_keys(ctrl: bool, shift: bool) -> Self {
        if ctrl {
            Self::Toggle
        } else if shift {
            Self::Add
        } else {
            Self::Replace
        }
    }
}

/// What a box touches, in a list or in the icons view's grid ([`crate::card_lines`]): the items,
/// in order, and which of them the anchor and cursor go to (nearest where the box started, and
/// nearest its moving corner), so Shift+click and Shift+arrows carry on from there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub items: Vec<usize>,
    pub anchor: usize,
    pub cursor: usize,
}

/// A list's rows as a box sees them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowsLayout {
    /// Each row's height.
    pub row_height: f32,
    /// How wide the rows are (the empty strip at the list's right isn't part of them).
    pub row_width: f32,
    /// How many rows there are.
    pub count: usize,
}

impl RowsLayout {
    /// The rows a box with corners `a` and `b` (in either order; `(x, y)`) touches, first to
    /// last, or `None` if it touches none (above, below or beside every row).
    pub fn touched(&self, a: (f32, f32), b: (f32, f32)) -> Option<RangeInclusive<usize>> {
        if self.count == 0 || self.row_height <= 0.0 {
            return None;
        }
        let (left, right) = (a.0.min(b.0), a.0.max(b.0));
        let (top, bottom) = (a.1.min(b.1), a.1.max(b.1));
        let rows_bottom = self.count as f32 * self.row_height;
        if right < 0.0 || left >= self.row_width || bottom < 0.0 || top >= rows_bottom {
            return None;
        }
        let first = (top.max(0.0) / self.row_height).floor() as usize;
        // A box ending exactly on a row's top edge doesn't reach into it.
        let last = ((bottom / self.row_height).ceil() as usize)
            .saturating_sub(1)
            .clamp(first, self.count - 1);
        Some(first..=last)
    }

    /// What a box from `start` to `end` touches: the rows of [`Self::touched`], the anchor at the
    /// end nearest `start` and the cursor at the end nearest `end`.
    pub fn hit(&self, start: (f32, f32), end: (f32, f32)) -> Option<Hit> {
        let touched = self.touched(start, end)?;
        let (first, last) = (*touched.start(), *touched.end());
        let (anchor, cursor) = if end.1 >= start.1 {
            (first, last)
        } else {
            (last, first)
        };
        Some(Hit {
            items: touched.collect(),
            anchor,
            cursor,
        })
    }
}

/// How far (pixels, negative = up) to scroll the list for each step of the edge-scrolling timer
/// while the mouse is at `y` (window coordinates) and the list spans `top` to `bottom`: nothing
/// inside the list, and faster the further past an edge the mouse is, up to a limit.
pub fn edge_scroll(y: f32, top: f32, bottom: f32) -> f32 {
    let speed = |past: f32| (EDGE_SCROLL_MIN + past * EDGE_SCROLL_GAIN).min(EDGE_SCROLL_MAX);
    if y < top {
        -speed(top - y)
    } else if y > bottom {
        speed(y - bottom)
    } else {
        0.0
    }
}

/// The slowest edge scroll, per step (just past the edge).
const EDGE_SCROLL_MIN: f32 = 4.0;
/// How much faster it gets per pixel further past the edge.
const EDGE_SCROLL_GAIN: f32 = 0.5;
/// The fastest edge scroll, per step.
const EDGE_SCROLL_MAX: f32 = 60.0;

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: RowsLayout = RowsLayout {
        row_height: 32.0,
        row_width: 600.0,
        count: 10,
    };

    #[test]
    fn a_box_touches_every_row_it_overlaps_in_either_direction() {
        assert_eq!(LIST.touched((10.0, 40.0), (200.0, 100.0)), Some(1..=3));
        // Dragged up and to the left: the same rows.
        assert_eq!(LIST.touched((200.0, 100.0), (10.0, 40.0)), Some(1..=3));
        // A thin box down the middle of one row.
        assert_eq!(LIST.touched((50.0, 70.0), (50.0, 80.0)), Some(2..=2));
    }

    #[test]
    fn row_edges_belong_to_the_row_below() {
        // From the top edge of row 1 to the top edge of row 3: rows 1 and 2.
        assert_eq!(LIST.touched((10.0, 32.0), (10.0, 96.0)), Some(1..=2));
        // Just past it reaches row 3.
        assert_eq!(LIST.touched((10.0, 32.0), (10.0, 96.5)), Some(1..=3));
    }

    #[test]
    fn a_box_past_the_ends_stops_at_the_first_and_last_rows() {
        // Above the first row (scrolled past the top while dragging) and below the last.
        assert_eq!(LIST.touched((10.0, -50.0), (10.0, 5.0)), Some(0..=0));
        assert_eq!(LIST.touched((10.0, 300.0), (10.0, 900.0)), Some(9..=9));
        assert_eq!(LIST.touched((10.0, -50.0), (10.0, 900.0)), Some(0..=9));
    }

    #[test]
    fn a_box_beside_or_beyond_the_rows_touches_none() {
        // Wholly below the last row (the empty space there).
        assert_eq!(LIST.touched((10.0, 330.0), (100.0, 400.0)), None);
        // Wholly in the empty strip at the right.
        assert_eq!(LIST.touched((610.0, 10.0), (650.0, 200.0)), None);
        // Reaching from the strip into the rows touches them.
        assert_eq!(LIST.touched((650.0, 10.0), (590.0, 40.0)), Some(0..=1));
        // An empty list.
        let empty = RowsLayout { count: 0, ..LIST };
        assert_eq!(empty.touched((0.0, 0.0), (100.0, 100.0)), None);
    }

    #[test]
    fn the_keys_choose_the_mode() {
        assert_eq!(BoxMode::from_keys(false, false), BoxMode::Replace);
        assert_eq!(BoxMode::from_keys(true, false), BoxMode::Toggle);
        assert_eq!(BoxMode::from_keys(false, true), BoxMode::Add);
        assert_eq!(BoxMode::from_keys(true, true), BoxMode::Toggle);
    }

    #[test]
    fn edge_scrolling_only_past_the_edges_and_faster_further_out() {
        assert_eq!(edge_scroll(150.0, 100.0, 500.0), 0.0);
        assert_eq!(edge_scroll(100.0, 100.0, 500.0), 0.0);
        let up = edge_scroll(90.0, 100.0, 500.0);
        let faster_up = edge_scroll(40.0, 100.0, 500.0);
        assert!(up < 0.0 && faster_up < up);
        let down = edge_scroll(510.0, 100.0, 500.0);
        assert!(down > 0.0 && edge_scroll(560.0, 100.0, 500.0) > down);
        // Capped far out.
        assert_eq!(edge_scroll(5000.0, 100.0, 500.0), EDGE_SCROLL_MAX);
        assert_eq!(edge_scroll(-5000.0, 100.0, 500.0), -EDGE_SCROLL_MAX);
    }
}
