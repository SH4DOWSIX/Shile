//! Coming back to a search (owner, 2026-12-08): Back and Forward bring back what the search box
//! was showing when a place was left, results or filter.
//!
//! Every step in the history goes through [`ExplorerView::step_history`], which keeps the search
//! with the place being left ([`LeftSearch`]); [`ExplorerView::return_to_search`] puts it back once
//! the place shows again. A search's results show at once, scrolled as they were with the same
//! item selected, and the search runs again quietly behind them to take in what changed. A
//! folder's filter is put back as its items are listed. Escape, and typing something else, work
//! as on any search.
//!
//! The Recycle Bin's filter isn't kept: nothing opens from there.

use gpui::{Context, Window, point, px};
use shile_core::navigation::LeftSearch;
use shile_core::navigation::left_search::Found;
use shile_core::search::Reach;
use shile_core::{Entry, History};

use super::ExplorerView;

impl ExplorerView {
    /// Moves in the history by `go`, keeping the search showing now with the place left. Returns
    /// what `go` does: `None` if there was nowhere to go (nothing changes then).
    pub(super) fn step_history<R>(
        &mut self,
        go: impl FnOnce(&mut History) -> Option<R>,
    ) -> Option<R> {
        let left = self.search_to_leave();
        self.history.leave(left);
        let went = go(&mut self.history);
        if went.is_none() {
            // Still here: the search is the view's own.
            self.history.take_left();
        }
        went
    }

    /// The search (or filter) showing now, to keep while the view is elsewhere.
    fn search_to_leave(&self) -> Option<LeftSearch> {
        let cursor = self
            .selection
            .cursor()
            .and_then(|row| self.rows.get(row))
            .map(|entry| entry.relative_path().into_owned());
        if !self.searching() {
            let filter = self.filter_query()?;
            return Some(LeftSearch {
                reach: Reach::ThisFolder,
                text: filter.to_owned(),
                own_order: None,
                similar_open: None,
                cursor,
                found: None,
            });
        }
        let search = &self.search;
        // Whole PC with the index off shows its card with nothing typed: nothing to come back to.
        if search.text.trim().is_empty() {
            return None;
        }
        Some(LeftSearch {
            reach: search.reach,
            text: search.text.clone(),
            own_order: search.own_order,
            similar_open: search.similar_open,
            cursor,
            found: search.shown.clone().map(|results| Found {
                results,
                order: search.order.lock().clone(),
                scrolled: f32::from(self.scroll.0.borrow().base_handle.offset().y),
            }),
        })
    }

    /// Puts `left` back in the place it was left at, which has just been shown afresh.
    pub(super) fn return_to_search(
        &mut self,
        left: LeftSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.filter_box.update(cx, |b, cx| {
            b.set_reach(left.reach, window, cx);
            b.put_back(&left.text, window, cx);
        });
        if !left.is_search() {
            self.set_filter(&left.text, cx);
            // The folder's items are still being listed: the item is selected once they are.
            self.select_after_load = left
                .cursor
                .filter(|item| item.components().count() == 1)
                .map(|item| item.to_string_lossy().into_owned());
            return;
        }
        self.search.reach = left.reach;
        self.search.text = left.text;
        self.search.own_order = left.own_order;
        self.search.similar_open = left.similar_open;
        let Some(found) = left.found else {
            self.start_search(false, cx);
            return;
        };
        self.search.first_as_left = Some(found.order.first);
        self.search.shown = Some(found.results);
        self.start_search(true, cx);
        self.refresh_search_rows(cx);
        let is_cursor = |entry: &Entry| Some(&*entry.relative_path()) == left.cursor.as_deref();
        if let Some(row) = self.rows.iter().position(is_cursor) {
            self.selection.click(row);
        }
        // In place of the scroll to the top asked for as the place was shown.
        let mut scroll = self.scroll.0.borrow_mut();
        scroll.deferred_scroll_to_item = None;
        let x = scroll.base_handle.offset().x;
        scroll.base_handle.set_offset(point(x, px(found.scrolled)));
    }
}
