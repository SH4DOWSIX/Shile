//! The right-click menu from the keyboard (the menu key, Shift+F10), as in Explorer: for the
//! selection, shown at the cursor's row (scrolled into view first); with nothing selected, the
//! folder's own menu, at the list's top left. In the Recycle Bin, the Bin's menu
//! ([`crate::recycle_bin`]), placed the same way ([`keyboard_point`]).

use gpui::{
    Bounds, Context, Pixels, Point, ScrollStrategy, UniformListScrollHandle, Window, point, px,
};

use super::ExplorerView;

/// How far into the row the menu's corner goes: past the icon, onto the name.
const INTO_ROW: Pixels = px(40.);
/// Where the empty space's menu goes, from the list's top left.
const INTO_LIST: Pixels = px(12.);

impl ExplorerView {
    /// The menu key or Shift+F10.
    pub(in crate::explorer) fn keyboard_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.bin_page().cloned() {
            page.update(cx, |page, cx| page.keyboard_menu(window, cx));
            return;
        }
        if !self.menu_usable() {
            return;
        }
        let items = self.selected_entries();
        // The cursor's row if it's selected, else the first selected one.
        let row = (!items.is_empty()).then(|| {
            self.selection
                .cursor()
                .filter(|&row| self.selection.is_selected(row))
                .or_else(|| self.selection.rows().next())
        });
        // In the icons view, the line of cards holding it.
        let row = row.flatten().map(|row| self.list_row_of(row, cx));
        let at = keyboard_point(&self.scroll, row, window);
        self.open_menu(&items, false, at, window, cx);
    }
}

/// Where a menu opened from the keyboard goes, on screen: on `row` of the list scrolled by
/// `scroll` (scrolled into view first), or the list's top left for its empty space. `None` (the
/// pointer then) if the window can't be placed on screen. Shared with the Recycle Bin's list.
pub(crate) fn keyboard_point(
    scroll: &UniformListScrollHandle,
    row: Option<usize>,
    window: &Window,
) -> Option<(i32, i32)> {
    let (viewport, scrolled, row_height) = {
        let state = scroll.0.borrow();
        let viewport = state.base_handle.bounds();
        let scrolled = state.base_handle.offset().y;
        let height = state.last_item_size.map(|size| size.item.height);
        (viewport, scrolled, height)
    };
    if let Some(row) = row {
        scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }
    let place = menu_place(viewport, scrolled, row_height, row);
    let scale = window.scale_factor();
    let at = crate::shell::native_window(window).and_then(|native| {
        // Physical pixels, as Windows counts them; rounding can't overflow a screen.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "screen positions are small"
        )]
        let (x, y) = (
            (f32::from(place.x) * scale).round() as i32,
            (f32::from(place.y) * scale).round() as i32,
        );
        shile_platform::pointer::screen_point(native, x, y)
    });
    if at.is_none() {
        log::debug!("couldn't place the keyboard's menu; it opens at the pointer");
    }
    at
}

/// Where the menu's corner goes, in the window: on `row` (a row scrolled out of view counts as at
/// the list's nearer edge, where it's scrolled to), or the list's top left for the empty space.
/// `scrolled` is how far the list is scrolled (zero or less); `row_height` is `None` before the
/// list has drawn a row.
fn menu_place(
    viewport: Bounds<Pixels>,
    scrolled: Pixels,
    row_height: Option<Pixels>,
    row: Option<usize>,
) -> Point<Pixels> {
    let corner = point(viewport.left() + INTO_LIST, viewport.top() + INTO_LIST);
    let (Some(row), Some(height)) = (row, row_height) else {
        return corner;
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "row counts are far below f32's limit"
    )]
    let top = viewport.top() + scrolled + height * row as f32;
    let lowest = (viewport.bottom() - height).max(viewport.top());
    let top = top.clamp(viewport.top(), lowest);
    point(viewport.left() + INTO_ROW, top + height / 2.)
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn list() -> Bounds<Pixels> {
        Bounds::new(point(px(200.), px(100.)), size(px(600.), px(300.)))
    }

    #[test]
    fn the_menu_goes_on_the_row() {
        // Row 2, not scrolled: 2 × 20 down, half a row into it.
        assert_eq!(
            menu_place(list(), px(0.), Some(px(20.)), Some(2)),
            point(px(240.), px(150.))
        );
        // Scrolled down by 3 rows: row 5 is where row 2 was.
        assert_eq!(
            menu_place(list(), px(-60.), Some(px(20.)), Some(5)),
            point(px(240.), px(150.))
        );
    }

    #[test]
    fn a_row_out_of_view_counts_as_at_the_nearer_edge() {
        // Above the list: its top row.
        assert_eq!(
            menu_place(list(), px(-400.), Some(px(20.)), Some(1)),
            point(px(240.), px(110.))
        );
        // Below: its bottom row.
        assert_eq!(
            menu_place(list(), px(0.), Some(px(20.)), Some(500)),
            point(px(240.), px(390.))
        );
    }

    #[test]
    fn the_empty_space_or_an_undrawn_list_gets_the_top_left() {
        let corner = point(px(212.), px(112.));
        assert_eq!(menu_place(list(), px(0.), Some(px(20.)), None), corner);
        assert_eq!(menu_place(list(), px(0.), None, Some(3)), corner);
    }
}
