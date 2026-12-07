//! The Recycle Bin view (Phase 3 task 11a): what's in the Bin on every drive, with where each item
//! came from, when it was deleted, its size and type (the rules live in
//! [`shile_core::recycle_bin`], the reading in `shile_platform::recycle_bin`).
//!
//! A tab shows it as a place of its own ([`shile_core::Place::RecycleBin`]), reached from the
//! button at the right of the sidebar's bottom strip: a stop in Back / Forward like Home. The
//! folder view ([`crate::explorer`]) keeps its toolbar and status bar around it and passes on the
//! list's keys (arrows, Page Up / Down, Home / End, Ctrl+A, F5) and the filter box, which matches
//! names and original locations.
//!
//! Items can be looked at, sorted, selected, **restored** (11b: the strip above the list, or the
//! right-click menu) and **deleted for good** (11c: Del / Shift+Del, Empty Recycle Bin; always
//! asked first). The right-click menu is Windows' own Bin menu (11d). None of the folder view's
//! own actions (rename, paste, drag and drop, its right-click menu) run while the Bin shows.
//!
//! - [`reading`]: reads the Bin on a helper thread, and again whenever it changes.
//! - [`list`]: draws the strip, the header and the rows.
//! - [`strip`]: the strip above the list (Restore, Empty Recycle Bin).
//! - [`menu`]: the right-click menu (Windows' Bin menu, with Shile doing Restore, Delete and
//!   Empty, and adding Sort by, Refresh and Undo / Redo on the empty space).
//! - [`restoring`]: restoring the selected items, or all of them.
//! - [`out_of_bin`]: Bin items pasted into a folder (cut in the Bin): restored there.
//! - [`purging`]: deleting the selected items for good, or emptying the Bin (asked first).
//! - [`watch`]: app-wide: watches the Bin, says when it changed and whether it holds anything
//!   (the sidebar button's empty / full icon).

mod list;
mod menu;
mod out_of_bin;
mod purging;
mod reading;
mod restoring;
mod strip;
mod watch;

pub(crate) use out_of_bin::request_bringing_in;
pub use watch::BinWatch;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, Context, FocusHandle, ScrollStrategy, Subscription, UniformListScrollHandle};
use shile_core::filter::NameFilter;
use shile_core::recycle_bin::{self, BinColumn, BinOrder, Recycled};
use shile_core::selection::Selection;
use shile_ui::metrics;

use crate::{settings, strings};

/// One tab's view of the Recycle Bin.
pub struct RecycleBinPage {
    /// Every item, sorted.
    all: Vec<Recycled>,
    /// The rows on screen: every item, or those matching the filter. Row numbers (selection,
    /// keyboard, drawing) refer to this list.
    rows: Arc<[Recycled]>,
    order: BinOrder,
    filter: Option<NameFilter>,
    selection: Selection,
    /// A box being drawn over the list with the mouse ([`crate::box_select`]).
    boxing: crate::box_select::BoxSelect,
    /// Whether the Bin has been read at least once.
    read_once: bool,
    /// The drives whose Bin couldn't be read last time (their root folders).
    unreadable: Vec<PathBuf>,
    reading: reading::Reading,
    /// A restore or delete started here is still running (the buttons wait for it).
    busy: bool,
    scroll: UniformListScrollHandle,
    /// How far the columns are scrolled sideways (when the list is narrower than its columns).
    columns_scroll: gpui::ScrollHandle,
    /// The folder view's keyboard focus, given back to it on a click.
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl RecycleBinPage {
    /// A page that starts reading the Bin straight away. `focus` is the folder view's.
    pub fn new(focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        let reading = reading::connect(cx);
        // Redraw when file icons arrive.
        let on_icons = cx.observe(&crate::icons::IconCache::global(cx), |_, _, cx| cx.notify());
        let on_settings = settings::observe(cx, |_, cx| cx.notify());
        let mut page = Self {
            all: Vec::new(),
            rows: Arc::new([]),
            order: BinOrder::default(),
            filter: None,
            selection: Selection::new(),
            boxing: Default::default(),
            read_once: false,
            unreadable: Vec::new(),
            reading,
            busy: false,
            scroll: UniformListScrollHandle::new(),
            columns_scroll: gpui::ScrollHandle::new(),
            focus,
            _subscriptions: vec![on_icons, on_settings],
        };
        page.reread(cx);
        page
    }

    /// Sorts by `column` (again: the other way round), keeping the selection.
    pub fn sort_by(&mut self, column: BinColumn, cx: &mut Context<Self>) {
        self.order = self.order.clicked(column);
        let old = self.rows.clone();
        self.order.sort(&mut self.all);
        self.recompute_rows(&old);
        cx.notify();
    }

    /// Sorts in `order` (the right-click menu's Sort by), keeping the selection.
    fn set_order(&mut self, order: BinOrder, cx: &mut Context<Self>) {
        if order == self.order {
            return;
        }
        self.order = order;
        let old = self.rows.clone();
        self.order.sort(&mut self.all);
        self.recompute_rows(&old);
        cx.notify();
    }

    /// Shows only what matches `text` (blank: everything).
    pub fn set_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        let filter = NameFilter::new(text);
        if filter.as_ref().map(NameFilter::query) == self.filter_query() {
            return;
        }
        self.filter = filter;
        let old = self.rows.clone();
        self.recompute_rows(&old);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Enter in the filter box: the first row is selected if nothing is.
    pub fn filter_submitted(&mut self, cx: &mut Context<Self>) {
        if self.selection.cursor().is_none() && !self.rows.is_empty() {
            self.land_on(0, false, cx);
        }
    }

    /// What the filter box holds, if anything.
    pub fn filter_query(&self) -> Option<&str> {
        self.filter.as_ref().map(NameFilter::query)
    }

    /// The rows from `all` and the filter, carrying the selection over from `old`.
    fn recompute_rows(&mut self, old: &[Recycled]) {
        let rows: Arc<[Recycled]> = match &self.filter {
            Some(filter) => recycle_bin::filtered(&self.all, filter).into(),
            None => self.all.clone().into(),
        };
        self.selection.remap_by(old, &rows, |item| &item.stored);
        self.rows = rows;
    }

    /// The status bar's text: how many items and how much they take, or the selection's; and
    /// which drives couldn't be read.
    pub fn status_text(&self) -> String {
        if !self.read_once {
            return strings::recycle_bin::READING.to_owned();
        }
        let selected = (self.selection.count() > 0).then(|| {
            let size = self
                .selection
                .rows()
                .filter_map(|row| self.rows.get(row))
                .map(|item| item.entry.size)
                .sum();
            (self.selection.count(), size)
        });
        let text = strings::recycle_bin::status(
            self.rows.len(),
            recycle_bin::total_size(&self.rows),
            selected,
        );
        if self.unreadable.is_empty() {
            return text;
        }
        let drives: Vec<String> = self
            .unreadable
            .iter()
            .map(|root| root.display().to_string())
            .collect();
        format!(
            "{text} \u{00b7} {}",
            strings::recycle_bin::unreadable(&drives.join(", "))
        )
    }

    // ─── Selection and the keyboard

    /// The left button pressed on `row`: a click; on the row's blank part (not `on_name`), a box
    /// may start too.
    fn row_pressed(
        &mut self,
        row: usize,
        on_name: bool,
        event: &gpui::MouseDownEvent,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        let before = self.selection.clone();
        let m = event.modifiers;
        self.row_clicked(row, m.control, m.shift, cx);
        if !on_name {
            crate::box_select::press(self, before, event);
        }
    }

    /// The left button pressed below the rows (or right of them): nothing selected (unless Ctrl
    /// or Shift is held: a box drawn from there adds to the selection), and a box may start.
    fn space_pressed(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        let before = self.selection.clone();
        if !(event.modifiers.control || event.modifiers.shift) {
            self.clear_selection(cx);
        }
        crate::box_select::press(self, before, event);
    }

    /// A left click on `row`, with Ctrl / Shift as held.
    fn row_clicked(&mut self, row: usize, ctrl: bool, shift: bool, cx: &mut Context<Self>) {
        match (ctrl, shift) {
            (false, false) => self.selection.click(row),
            (true, false) => self.selection.ctrl_click(row),
            (false, true) => self.selection.shift_click(row),
            (true, true) => self.selection.ctrl_shift_click(row),
        }
        cx.notify();
    }

    /// A right-click on `row`: it's selected first, unless it's part of the selection already
    /// (the menu then acts on the whole selection, as in Explorer).
    fn row_right_clicked(&mut self, row: usize, cx: &mut Context<Self>) {
        if !self.selection.is_selected(row) {
            self.selection.click(row);
            cx.notify();
        }
    }

    /// A click on empty space: nothing selected.
    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selection.count() > 0 {
            self.selection.clear();
            cx.notify();
        }
    }

    /// Ctrl+A.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection.select_all(self.rows.len());
        cx.notify();
    }

    /// Moves the cursor by `delta` rows, selecting (or with `extend`, extending to) where it lands.
    pub fn move_cursor(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        if let Some(target) = self.selection.target(delta, self.rows.len()) {
            self.land_on(target, extend, cx);
        }
    }

    /// Moves a page of rows up (`-1`) or down (`1`).
    pub fn move_page(&mut self, direction: isize, extend: bool, cx: &mut Context<Self>) {
        let page = self.page(cx);
        self.move_cursor(direction * page, extend, cx);
    }

    /// Home / End: the first or last row.
    pub fn move_to_end(&mut self, last: bool, extend: bool, cx: &mut Context<Self>) {
        let Some(end) = self.rows.len().checked_sub(1) else {
            return;
        };
        self.land_on(if last { end } else { 0 }, extend, cx);
    }

    fn land_on(&mut self, row: usize, extend: bool, cx: &mut Context<Self>) {
        self.selection.move_to(row, extend);
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// How many rows fit on screen, less one (Page Up / Down).
    fn page(&self, cx: &App) -> isize {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        let row =
            metrics::Scaled::current(cx).px(metrics::row_height(settings::current(cx).row_density));
        let rows = (height / row).floor() as isize;
        rows.max(1) - 1
    }
}

impl crate::box_select::BoxList for RecycleBinPage {
    fn boxing(&mut self) -> &mut crate::box_select::BoxSelect {
        &mut self.boxing
    }

    fn boxing_ref(&self) -> &crate::box_select::BoxSelect {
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
}
