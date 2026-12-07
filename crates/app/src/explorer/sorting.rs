//! Sorting the list: clicking a column heading sorts by it (again to reverse), the toolbar's sort
//! menu ([`super::sort_menu`]) picks a key or a direction, Shift+click on a heading adds a
//! second column to sort by where the first ties, and the order chosen is remembered for the
//! folder ([`crate::folder_views`]). A view also follows its folder's remembered order when it
//! changes elsewhere (another tab on the same folder, "Use this view for every folder", a new
//! default on the settings page).

use gpui::{Context, Window};
use shile_core::loader::{FolderContents, Status};
use shile_core::sort::SortOrder;

use super::ExplorerView;
use super::columns::Column;
use crate::folder_views;

impl ExplorerView {
    /// Sorts by `column`: a new column starts in its natural direction, the same column flips.
    /// With `second` (Shift held), the column becomes the second one to sort by instead
    /// ([`SortOrder::clicked`]). The folder remembers the order.
    pub(super) fn sort_by(
        &mut self,
        column: Column,
        second: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let order = self
            .list_order()
            .clicked(column.key, column.starts_descending, second);
        self.focus.focus(window, cx);
        // A tag's items too (see [`super::tagged`]).
        if self.sort_tagged(order, cx) {
            return;
        }
        // Search results sort on their own (see [`super::searching`]).
        if self.searching() {
            self.sort_search(order, cx);
            return;
        }
        // Both lists of a comparison (see [`super::comparing`]).
        if self.sort_compared(order, cx) {
            return;
        }
        self.sort_in(order, cx);
        folder_views::remember_sort(&self.folder, order, cx);
    }

    /// Sorts in `order` (from the toolbar's sort menu) and remembers it for the folder.
    pub(super) fn set_sort(&mut self, order: SortOrder, cx: &mut Context<Self>) {
        if order == self.list_order() {
            return;
        }
        if self.sort_tagged(order, cx) {
            return;
        }
        if self.searching() {
            self.sort_search(order, cx);
            return;
        }
        if self.sort_compared(order, cx) {
            return;
        }
        self.sort_in(order, cx);
        folder_views::remember_sort(&self.folder, order, cx);
    }

    /// Re-sorts if the folder's remembered order isn't the one shown (it changed elsewhere).
    pub(super) fn follow_remembered_sort(&mut self, cx: &mut Context<Self>) {
        if !self.shows_folder() {
            return;
        }
        let wanted = folder_views::sort_for(&self.folder, cx);
        if wanted != self.contents.order() {
            self.sort_in(wanted, cx);
        }
    }

    /// Shows the list in `order`.
    pub(super) fn sort_in(&mut self, order: SortOrder, cx: &mut Context<Self>) {
        if self.contents.status() == &Status::Loading {
            // Still reading: restart with the new order rather than sorting half a listing.
            let path = self.folder.path();
            let generation = self.loader.load(path.clone(), order);
            self.contents = FolderContents::start(path, order, generation);
        } else if !self.contents.is_settled() {
            // A merge of live changes (or another sort) is running: re-sorting the entries on
            // screen would lose its changes, so re-read the folder in the new order instead.
            let generation = self.loader.load(self.folder.path(), order);
            self.contents.resorting(order, generation);
        } else {
            let generation =
                self.loader
                    .resort(self.folder.path(), self.contents.entries().clone(), order);
            self.contents.resorting(order, generation);
        }
        self.job_started(cx);
        self.inline_resort(cx);
        // Only a restarted listing changes the entries now; re-sorts arrive later as events.
        let before = self.recompute_rows();
        self.selection.remap(&before, &self.rows);
        cx.notify();
    }
}
