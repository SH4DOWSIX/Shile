//! The column (Miller) view (Phase 4 task 10; Claude's design, no mockup; DESIGN.md "Column
//! view"): the folder shown as one column of names, with the folders above it in columns at its
//! left (each marking the folder on the way down) and, when the cursor is on a folder, what's
//! inside it in a column at its right. Chosen from the View menu (or Ctrl+Shift+7, the palette).
//!
//! The folder shown's column is the real list: selection, the keys, type-ahead, rename, new
//! items, drag and drop, box selection, the menus and the preview all work as in the details
//! list. The side columns only look, and a click there moves: on an item at the left, to that
//! folder with the item selected; at the right, into the folder with the item selected. A
//! right-click moves the same way, then opens the item's menu (as Finder's column view does). → goes
//! into the folder under the cursor (its first item selected), ← goes up (the folder just left
//! selected), so the keyboard walks the tree.
//!
//! **A tab mode**: chosen in one folder, the view stays in columns wherever it goes, until
//! Details or Icons is chosen. The folder it was chosen in remembers it ([`crate::folder_views`]),
//! as with the other layouts, so the tab comes back in columns after a restart there; leaving the
//! column view makes every folder forget it, so none goes back into columns by itself. Columns are
//! never grouped, and folders don't open in place there.
//!
//! Side columns are listed on a helper thread each and kept ([`shile_core::column_view`]): the
//! folder just left keeps its listing as it becomes a side column, so moving doesn't flash.
//! They're read again on F5 and when Shile changes something in them; changes by other programs
//! show after F5 or the next visit (they aren't watched). [`draw`] draws the columns.

mod draw;

use std::collections::HashMap;
use std::path::PathBuf;

use crate::archives::BrowseFs;
use gpui::{App, Context, ScrollStrategy, UniformListScrollHandle, Window};
use shile_core::column_view::{self, Listings, Shown};
use shile_core::loader::Status;
use shile_core::view_layout::Layout;
use shile_core::{Entry, Fs as _, Location};

use super::ExplorerView;
use super::after_load::Then;
use crate::folder_views;

pub(super) use draw::render;

/// The column view's state in a folder view.
#[derive(Default)]
pub(super) struct ColumnView {
    /// The tab is in columns: it stays so in every folder it goes to (see the module's notes).
    held: bool,
    listings: Listings,
    /// Each side column's scroll position, by folder (letter case aside).
    scrolls: HashMap<String, UniformListScrollHandle>,
    /// The item each column at the left was last scrolled to (so it's scrolled there once, and
    /// can then be scrolled away from).
    revealed: HashMap<String, String>,
    /// The folder shown and the folder at the right the columns were last laid out for: when
    /// they change, the strip scrolls to show the last column.
    laid_out_for: Option<(PathBuf, Option<PathBuf>)>,
}

/// A side column, ready to draw.
pub(super) struct SideColumn {
    pub folder: Location,
    pub shown: Shown,
    /// The row marked (the folder on the way down), for a column at the left.
    pub marked: Option<usize>,
    pub scroll: UniformListScrollHandle,
}

/// The side columns around the folder shown.
pub(super) struct Columns {
    pub before: Vec<SideColumn>,
    pub after: Option<SideColumn>,
}

fn key(location: &Location) -> String {
    location.path().to_string_lossy().to_lowercase()
}

impl ExplorerView {
    /// Whether the tab is in the column view (it carries from folder to folder).
    pub(super) fn columns_held(&self) -> bool {
        self.columns.held
    }

    /// Follows a layout chosen for the folder shown: the column view holds the tab; any other lets
    /// it go, and every folder forgets the column view (so none goes back into it by itself).
    pub(super) fn columns_chosen(&mut self, layout: Layout, cx: &mut App) {
        let was = self.layout(cx) == Layout::Columns;
        self.columns.held = layout == Layout::Columns;
        if was && !self.columns.held {
            self.columns = ColumnView::default();
            folder_views::forget_layout(Layout::Columns, cx);
        }
    }

    /// Another folder is about to show: in the column view, the tab stays in it, and the folder
    /// being left keeps its listing for the side column it becomes.
    pub(super) fn columns_leaving(&mut self, cx: &App) {
        // The folder last shown (the place may already be another: Home, say, which keeps it).
        self.columns.held =
            self.columns.held || folder_views::layout_for(&self.folder, cx) == Layout::Columns;
        if self.columns.held
            && self.contents.status() == &Status::Ready
            && self.contents.is_settled()
        {
            self.columns
                .listings
                .seed(&self.folder.path(), self.contents.entries().clone());
        }
    }

    /// F5: the side columns are read again too.
    pub(super) fn columns_reread(&mut self) {
        self.columns.listings.mark_all_stale();
    }

    /// Shile changed something in `folders`: the side columns showing them are read again.
    pub(super) fn columns_files_changed(&mut self, folders: &[PathBuf], cx: &mut Context<Self>) {
        if self.layout(cx) != Layout::Columns {
            return;
        }
        for folder in folders {
            self.columns.listings.mark_stale(folder);
        }
        cx.notify();
    }

    /// The folder whose items show in the column at the right: the cursor's item when it's the
    /// only one selected and opens as a folder.
    fn column_after(&self) -> Option<Location> {
        if self.selection.count() != 1 {
            return None;
        }
        let row = self.selection.cursor()?;
        let entry = self.rows.get(row)?;
        if !self.selection.is_selected(row) || !entry.opens_as_folder() {
            return None;
        }
        entry.location_in(&self.folder)
    }

    /// Works out the side columns as things stand (as the view is drawn): starts reading those
    /// not read yet, forgets those gone, scrolls each left column to its marked folder once, and
    /// the strip to its last column when the columns changed.
    pub(super) fn sync_columns(&mut self, cx: &mut Context<Self>) -> Columns {
        let trail = column_view::trail(&self.folder);
        let after = self.column_after();
        let wanted: Vec<&Location> = trail.iter().chain(after.as_ref()).collect();
        let paths: Vec<PathBuf> = wanted.iter().map(|l| l.path()).collect();
        for (path, ticket) in self.columns.listings.keep_only(&paths) {
            if let Some(location) = wanted.iter().find(|l| l.path() == path) {
                self.list_column((*location).clone(), ticket, cx);
            }
        }
        let keys: Vec<String> = wanted.iter().map(|l| key(l)).collect();
        self.columns.scrolls.retain(|k, _| keys.contains(k));
        self.columns.revealed.retain(|k, _| keys.contains(k));

        let laid_out = (self.folder.path(), after.as_ref().map(Location::path));
        if self.columns.laid_out_for.as_ref() != Some(&laid_out) {
            self.columns.laid_out_for = Some(laid_out);
            self.columns_scroll
                .scroll_to_item(trail.len() + usize::from(after.is_some()));
        }

        let visibility = self.visibility;
        let mut before = Vec::with_capacity(trail.len());
        for (k, folder) in trail.iter().enumerate() {
            let mut column = self.side_column(folder.clone(), visibility);
            if let (Shown::Ready(entries), Some(name)) = (
                &column.shown,
                column_view::marked_name(&trail, &self.folder, k),
            ) {
                column.marked = column_view::find(entries, &name);
                let key = key(folder);
                if let Some(row) = column.marked
                    && self.columns.revealed.get(&key) != Some(&name)
                {
                    column.scroll.scroll_to_item(row, ScrollStrategy::Center);
                    self.columns.revealed.insert(key, name);
                }
            }
            before.push(column);
        }
        let after = after.map(|folder| self.side_column(folder, visibility));
        Columns { before, after }
    }

    fn side_column(&mut self, folder: Location, visibility: shile_core::Visibility) -> SideColumn {
        let path = folder.path();
        let scroll = self
            .columns
            .scrolls
            .entry(key(&folder))
            .or_default()
            .clone();
        SideColumn {
            shown: self.columns.listings.shown(&path, visibility),
            folder,
            marked: None,
            scroll,
        }
    }

    /// Lists a side column's folder on a helper thread (one per listing, so a slow folder holds
    /// up nothing else); `ticket` says which listing it is.
    fn list_column(&mut self, folder: Location, ticket: u64, cx: &mut Context<Self>) {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let path = folder.path();
        let spawned = std::thread::Builder::new()
            .name("list-column".to_owned())
            .spawn(move || {
                let result = BrowseFs.read_dir(&path).map_err(|e| e.to_string());
                // The receiver is gone if the view closed meanwhile; nothing to do then.
                if sender.send(result).is_err() {}
            });
        if let Err(e) = spawned {
            log::warn!("could not list {folder} for a column: {e}");
            return;
        }
        cx.spawn(async move |view, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err("the listing stopped".to_owned()));
            let updated = view.update(cx, |view, cx| {
                let order = folder_views::sort_for(&folder, cx);
                if view
                    .columns
                    .listings
                    .arrived(&folder.path(), ticket, result, order)
                {
                    cx.notify();
                }
            });
            if updated.is_err() {
                log::debug!("a column's listing arrived after its view closed");
            }
        })
        .detach();
    }

    /// The left button pressed on `entry` in the side column of `folder`: to that folder with the
    /// item selected (the column at the right: into it). A double-click opens a file, or goes
    /// into a folder.
    fn column_item_pressed(
        &mut self,
        folder: Location,
        entry: &Entry,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if clicks >= 2 {
            if entry.opens_as_folder() {
                if let Some(inside) = entry.location_in(&folder) {
                    self.navigate(inside, window, cx);
                }
            } else {
                let path = entry.path_in(&folder.path());
                self.open_file(path, entry.name.clone(), window, cx);
            }
            return;
        }
        self.navigate_and_select(folder, entry.name.clone(), window, cx);
    }

    /// The right button released on `entry` in the side column of `folder`: moves as a click
    /// does, then opens the item's menu there.
    fn column_item_right_clicked(
        &mut self,
        folder: Location,
        entry: &Entry,
        held: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.menu_usable() {
            return;
        }
        let then = Then::Menu {
            item: entry.path_in(&folder.path()),
            extended: held.shift,
        };
        self.navigate_then(folder, then, window, cx);
    }

    /// ← and → in the column view: up, or into the folder under the cursor (its first item
    /// selected). Returns whether the key was the column view's.
    pub(super) fn columns_key(
        &mut self,
        right: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.layout(cx) != Layout::Columns {
            return false;
        }
        if !right {
            self.go_up(window, cx);
            return true;
        }
        let Some(inside) = self.column_after() else {
            return true;
        };
        let first = match self.columns.listings.shown(&inside.path(), self.visibility) {
            Shown::Ready(entries) => entries.first().map(|e| e.name.clone()),
            Shown::Loading | Shown::Failed(_) => None,
        };
        match first {
            Some(name) => self.navigate_and_select(inside, name, window, cx),
            None => self.navigate(inside, window, cx),
        }
        true
    }
}
