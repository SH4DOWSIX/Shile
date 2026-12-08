//! The explorer view's side of filter-as-you-type and type-ahead (Phase 1 task 12).
//!
//! The view keeps two lists: the folder's full [`FolderContents`](shile_core::loader::FolderContents)
//! and the *rows* on screen. Without a filter (or hidden items left out, see
//! [`super::view_options`]) they are the same list (shared, not copied); otherwise the rows are the
//! items that show and match, in the same order. Everything that works with row numbers
//! (selection, keyboard, opening, drawing) uses the rows, so an item hidden by the filter can't be
//! selected or acted on by accident.
//!
//! Type-ahead jumps among the rows on screen: letters typed while the list has the keyboard select
//! the next item whose name starts with them (rules in [`shile_core::type_ahead`]).

use std::sync::Arc;
use std::time::Instant;

use gpui::{Context, KeyDownEvent, ScrollStrategy, Window};
use shile_core::Entry;
use shile_core::filter::NameFilter;
use shile_core::grouping::Arrangement;

use super::ExplorerView;
use super::filter_box::FilterBoxEvent;

impl ExplorerView {
    /// Recomputes the rows on screen from the folder's entries, the visibility switches, the
    /// filter and the grouping. Returns the rows before, so the caller can carry the selection over.
    pub(super) fn recompute_rows(&mut self) -> Arc<[Entry]> {
        let started = Instant::now();
        // A tag's items come from every folder (see [`super::tagged`]).
        if let Some(rows) = self.tagged_rows() {
            self.hidden_count = 0;
            self.use_arrangement(Arrangement::ungrouped(rows.len()));
            return std::mem::replace(&mut self.rows, rows);
        }
        let (visible, hidden_count) = self.visibility.apply(self.contents.entries());
        self.hidden_count = hidden_count;
        // Search results take the folder's place (see [`super::searching`]).
        if let Some((rows, arrangement)) = self.search_rows() {
            self.use_arrangement(arrangement);
            return std::mem::replace(&mut self.rows, rows);
        }
        // While comparing, both folders' items decide the lines (see [`super::comparing`]).
        if let Some((rows, arrangement)) = self.compared_rows() {
            self.use_arrangement(arrangement);
            return std::mem::replace(&mut self.rows, rows);
        }
        // Folders opened in the list bring their items in, filtered too (see
        // [`super::inline_folders`]).
        let rows = match (self.inline_rows(), &self.filter) {
            (Some(rows), _) => rows,
            (None, Some(filter)) => filter.apply(&visible),
            (None, None) => visible,
        };
        // Last, the groups (see [`super::grouping`]).
        let rows = self.arrange_rows(rows);
        // Runs on the window's thread: logged to check it stays quick on huge folders.
        log::debug!(
            "rows rebuilt: {} rows in {:.1} ms",
            rows.len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
        std::mem::replace(&mut self.rows, rows)
    }

    /// Reacts to the filter box.
    pub(super) fn on_filter_box(
        &mut self,
        event: &FilterBoxEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The toolbar redraws: in a side-by-side split the box opens and closes with the keyboard.
        if matches!(event, FilterBoxEvent::FocusChanged) {
            cx.notify();
            return;
        }
        if self.bin_filter_box(event, window, cx) {
            return;
        }
        match event {
            // Already searched for: the box was emptied as a folder was left, and by the time
            // that's reported holds the search come back to (see [`super::search_return`]).
            FilterBoxEvent::Changed(text) if self.is_searched_for(text) => {}
            FilterBoxEvent::Changed(text) if self.search_reach().reaches_other_folders() => {
                self.search_typed(text, cx);
            }
            FilterBoxEvent::Changed(text) => self.set_filter(text, cx),
            FilterBoxEvent::Submit => {
                if self.selection.cursor().is_none() && !self.rows.is_empty() {
                    self.selection.click(0);
                    self.reveal_row(0, ScrollStrategy::Top, cx);
                }
                self.focus.focus(window, cx);
                cx.notify();
            }
            FilterBoxEvent::Done => {
                // Escape on an empty box: back to the list, and to "This folder".
                self.reset_search(window, cx);
                self.focus.focus(window, cx);
            }
            FilterBoxEvent::FocusChanged => {}
        }
    }

    /// Filters the list by `text` (blank shows everything again).
    pub(super) fn set_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.filter.as_ref().map(NameFilter::query) == Some(text) {
            return;
        }
        let started = Instant::now();
        self.filter = NameFilter::new(text);
        let before = self.recompute_rows();
        self.selection.remap(&before, &self.rows);
        log::debug!(
            "filter {text:?}: {} of {} rows in {:.1} ms",
            self.rows.len(),
            self.contents.entries().len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
        let row = self.selection.cursor().unwrap_or(0);
        self.reveal_row(row, ScrollStrategy::Nearest, cx);
        cx.notify();
    }

    /// Empties the filter box (Escape in the list, or another folder opened), ending any search
    /// ([`super::searching`]). Returns whether there was a filter or search to clear.
    pub(super) fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.type_ahead.reset();
        let had_filter = self.filter.is_some() || self.searching();
        self.reset_search(window, cx);
        // The box reports the change back, which removes the filter.
        self.filter_box
            .update(cx, |filter_box, cx| filter_box.clear(window, cx));
        // Remove it now too, so a folder opened next is never shown filtered.
        if had_filter {
            self.set_filter("", cx);
        }
        had_filter
    }

    /// The current filter text, if filtering.
    pub(crate) fn filter_query(&self) -> Option<&str> {
        self.filter.as_ref().map(NameFilter::query)
    }

    /// A key pressed while the list has the keyboard: letters jump to a matching name.
    pub(super) fn type_ahead_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Only when the list itself has the keyboard, not the path or filter box inside the view.
        if !self.focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        let m = keystroke.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        let Some(text) = keystroke.key_char.as_deref() else {
            return;
        };
        let now = Instant::now();
        let mut jumped = None;
        for ch in text.chars() {
            let cursor = jumped.or(self.selection.cursor());
            if let Some(row) = self.type_ahead.key(ch, now, &self.rows, cursor) {
                jumped = Some(row);
            }
        }
        if let Some(row) = jumped {
            self.selection.click(row);
            self.reveal_row(row, ScrollStrategy::Nearest, cx);
            cx.notify();
        }
        cx.stop_propagation();
    }
}
