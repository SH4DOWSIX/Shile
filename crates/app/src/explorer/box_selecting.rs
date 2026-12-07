//! Box selection in the folder list (Phase 3 task 12; the box itself is
//! [`crate::box_select`]): the left button pressed on the list's empty space, or on a row
//! anywhere but its icon and name (which drag the items instead, as in Explorer's details view),
//! may become a box once the mouse moves. In the icons view the box starts from the empty space
//! around and between the cards (or a group heading's line), and selects the cards it touches.

use gpui::{App, Context, MouseDownEvent, UniformListScrollHandle, Window};
use shile_core::box_select::Hit;
use shile_core::selection::Selection;

use super::ExplorerView;
use crate::box_select::{self, BoxList, BoxSelect};

impl BoxList for ExplorerView {
    fn boxing(&mut self) -> &mut BoxSelect {
        &mut self.boxing
    }

    fn boxing_ref(&self) -> &BoxSelect {
        &self.boxing
    }

    fn list_scroll(&self) -> &UniformListScrollHandle {
        &self.scroll
    }

    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    fn row_height(&self, cx: &App) -> gpui::Rems {
        self.list_row_height(cx)
    }

    fn box_started(&mut self) {
        // The press on a selected row was holding back a click for when the button came up.
        self.held_click = None;
    }

    fn box_hit(&self, start: (f32, f32), end: (f32, f32), cx: &App) -> Option<Hit> {
        if self.shows_icons(cx) {
            self.card_lines(cx).hit(start, end)
        } else if !self.arrangement().is_plain() {
            // Counted in lines (group headings and gaps included), then turned into rows.
            let lines = self.arrangement().line_count();
            let hit = box_select::lines_hit(self, start, end, lines, cx)?;
            self.arrangement().rows_of_hit(&hit)
        } else {
            box_select::rows_hit(self, start, end, cx)
        }
    }
}

impl ExplorerView {
    /// The left button pressed on the list's empty space: nothing selected (unless Ctrl or Shift
    /// is held: a box drawn from there adds to the selection), and a box may start.
    pub(super) fn space_pressed(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.selection.clone();
        let m = event.modifiers;
        if m.control || m.shift {
            self.held_click = None;
            self.focus.focus(window, cx);
        } else {
            self.clear_selection(window, cx);
        }
        box_select::press(self, before, event);
    }

    /// The left button pressed on row `row`, but not on its icon or name: a click there as
    /// anywhere on the row, and a box may start.
    pub(super) fn row_blank_pressed(
        &mut self,
        row: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.selection.clone();
        self.row_mouse_down(row, event, window, cx);
        box_select::press(self, before, event);
    }
}
