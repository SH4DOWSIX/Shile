//! Moving around in one view: going to a place (the path field, breadcrumbs, opening a folder,
//! Home, the Bin), back, forward, up, refresh, and taking in what the background loader lists
//! for the folder shown.

use gpui::{App, Context, ScrollStrategy, Window};
use shile_core::loader::{FolderContents, Status, Tagged};
use shile_core::sort::SortOrder;
use shile_core::{History, Location, Place};

use super::{ExplorerView, history_menu};
use crate::folder_views;
use crate::recent_files::RecentFiles;

/// The user opened `place`: a folder is now a recent one, and counts for what searches put first.
/// Tabs opened again at start-up don't count, so a view doesn't say this of the place it begins
/// with: whoever opens a new tab or window for the user does.
pub fn visited(place: &Place, cx: &mut App) {
    if let Place::Folder(folder) = place {
        crate::recent_folders::visited(folder, cx);
        crate::opened::visited(folder, cx);
    }
}

impl ExplorerView {
    /// Goes to `to` (from the path field, a breadcrumb, opening a folder, or the Home page).
    pub fn navigate(&mut self, to: impl Into<Place>, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .step_history(|h| h.navigate(to).then_some(()))
            .is_some()
        {
            self.show_current(None, window, cx);
        } else {
            // Already there: refresh, as Explorer does.
            self.refresh(window, cx);
        }
    }

    /// Goes to `folder` and selects the item `name` in it once it's listed (a recent file's
    /// "Show in its folder").
    pub(crate) fn navigate_and_select(
        &mut self,
        folder: Location,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_history(|h| h.navigate(folder).then_some(()));
        self.show_current(Some(name), window, cx);
    }

    pub(super) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.step_history(|h| h.back().map(|_| ())).is_some() {
            self.show_current(None, window, cx);
        }
    }

    pub(super) fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.step_history(|h| h.forward().map(|_| ())).is_some() {
            self.show_current(None, window, cx);
        }
    }

    /// Goes `steps` places back or forward at once (the Back / Forward buttons' menus).
    pub(super) fn step(
        &mut self,
        direction: history_menu::Direction,
        steps: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moved = self.step_history(|h| {
            match direction {
                history_menu::Direction::Back => h.go_back(steps),
                history_menu::Direction::Forward => h.go_forward(steps),
            }
            .map(|_| ())
        });
        if moved.is_some() {
            self.show_current(None, window, cx);
        }
    }

    pub(super) fn go_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(left) = self.step_history(History::up) {
            self.show_current(Some(left), window, cx);
        }
    }

    /// Re-reads the current folder, keeping the list and selection on screen until it's done (at
    /// Home: reads the recent files again).
    pub(super) fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.bin_page() {
            page.update(cx, |page, cx| page.reread(cx));
            self.focus.focus(window, cx);
            return;
        }
        if self.at_home() {
            self.want_recent_files(true, cx);
            self.search_again(true, cx);
            self.focus.focus(window, cx);
            return;
        }
        if self.shown_tag().is_some() {
            self.read_tagged(cx);
            self.focus.focus(window, cx);
            return;
        }
        self.reread(cx);
        self.compare_afresh();
        self.search_again(true, cx);
        self.focus.focus(window, cx);
    }

    /// Reads the current folder again, keeping the list and selection on screen until it's done
    /// (and leaving the keyboard where it is).
    pub(super) fn reread(&mut self, cx: &mut Context<Self>) {
        self.sizes_reread();
        let order = self.contents.order();
        let generation = self.loader.load(self.folder.path(), order);
        self.contents.reloading(generation);
        self.job_started(cx);
        self.live_relisting(cx);
        self.inline_reread(cx);
        self.columns_reread();
        cx.notify();
    }

    /// Starts showing the history's current place; `select` names an item to select once a
    /// folder is loaded.
    pub(super) fn show_current(
        &mut self,
        select: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.columns_leaving(cx);
        self.sizes_leave();
        crate::thumbnails::Thumbnails::forget_waiting(cx);
        if !self.place().is_recycle_bin() {
            self.bin = None;
        }
        // Come back to: the search it was left with returns (see [`super::search_return`]).
        let left = self.history.take_left();
        let location = match self.history.current().clone() {
            Place::Home => {
                self.show_home(window, cx);
                if let Some(left) = left {
                    self.return_to_search(left, window, cx);
                }
                return;
            }
            Place::RecycleBin => {
                self.show_recycle_bin(window, cx);
                return;
            }
            Place::Tagged(_) => {
                self.show_tagged(window, cx);
                if let Some(left) = left {
                    self.return_to_search(left, window, cx);
                }
                return;
            }
            Place::Folder(location) => location,
        };
        self.folder = location.clone();
        self.renaming = None;
        self.creating = None;
        visited(&location.clone().into(), cx);
        let order = folder_views::sort_for(&location, cx);
        let generation = self.loader.load(location.path(), order);
        // A filter belongs to the folder it was typed in.
        self.clear_filter(window, cx);
        self.contents = FolderContents::start(location.path(), order, generation);
        self.job_started(cx);
        self.reset_grouping(cx);
        self.inline_reset(cx);
        self.recompute_rows();
        self.watch_current(cx);
        self.selection.clear();
        self.boxing = Default::default();
        self.select_after_load = select;
        self.when_listed = None;
        self.reveal_row(0, ScrollStrategy::Top, cx);
        if let Some(left) = left {
            self.return_to_search(left, window, cx);
        }
        // Archives aren't in the tree: the folder they're in is.
        let real_folder = crate::archives::outside(&location);
        self.tree
            .update(cx, |tree, cx| tree.reveal(Some(&real_folder), cx));
        self.address
            .update(cx, |address, cx| address.set_place(location.into(), cx));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Shows the Home page: whatever the list was doing stops, and the recent files are read again.
    pub(super) fn show_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Results of a search from here carry full paths, so this is only what a folder-less place
        // falls back on: somewhere ordinary, never the folder left behind (as for a tag's items).
        self.folder = crate::pane::user_folder();
        self.stop_listing(window, cx);
        // No job has generation 0.
        self.contents = FolderContents::start(self.folder.path(), SortOrder::default(), 0);
        self.reset_grouping(cx);
        self.recompute_rows();
        self.boxing = Default::default();
        self.want_recent_files(false, cx);
        cx.notify();
    }

    /// Something other than a folder shows now (Home, the Bin, a tag's items): whatever the list was doing stops,
    /// the tree closes what it opened for the last folder, and the path field names the place.
    pub(super) fn stop_listing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming = None;
        self.creating = None;
        self.clear_filter(window, cx);
        self.loader.cancel();
        self.patience.stop();
        self.stop_watching();
        self.inline_reset(cx);
        self.selection.clear();
        self.select_after_load = None;
        self.when_listed = None;
        self.tree.update(cx, |tree, cx| tree.reveal(None, cx));
        let place = self.place().clone();
        self.address
            .update(cx, |address, cx| address.set_place(place, cx));
        self.focus.focus(window, cx);
    }

    /// Asks for the recent files to be read again (`force`: even if they just were).
    pub(super) fn want_recent_files(&self, force: bool, cx: &mut Context<Self>) {
        RecentFiles::global(cx).update(cx, |recent, cx| recent.want(force, cx));
    }

    /// Applies a result from the background loader (stale ones are ignored).
    pub(crate) fn apply_load_event(&mut self, event: Tagged, cx: &mut Context<Self>) {
        if event.generation == self.contents.generation() {
            self.job_heard_from();
        }
        let had_rows = !self.contents.entries().is_empty();
        if !self.contents.apply(event) {
            return;
        }
        self.log_load_timing(had_rows);
        self.inline_after_load();
        let before = self.recompute_rows();
        if self.contents.status() != &Status::Loading
            && let Some(name) = self.select_after_load.take()
            && let Some(row) = self.selection.select_named(&self.rows, &name)
        {
            self.reveal_row(row, ScrollStrategy::Center, cx);
        } else {
            self.selection.remap(&before, &self.rows);
        }
        self.rename_landed(cx);
        self.creation_landed(cx);
        self.paste_landed(cx);
        self.listing_arrived();
        self.live_after_load(cx);
        self.tree_after_load(cx);
        self.sizes_after_load(cx);
        cx.notify();
    }

    /// Lets the sidebar's tree see a complete listing of the current folder, so its subfolders
    /// there stay current without being listed twice.
    pub(super) fn tree_after_load(&mut self, cx: &mut Context<Self>) {
        if self.contents.status() == &Status::Ready
            && self.contents.is_settled()
            && !self.in_archive()
        {
            let location = self.folder.clone();
            let entries = self.contents.entries().clone();
            self.tree
                .update(cx, |tree, cx| tree.listing_seen(&location, &entries, cx));
        }
    }
}
