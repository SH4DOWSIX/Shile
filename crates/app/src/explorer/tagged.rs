//! A colour tag's items as a place the view shows (Phase 6 task 3): everything with the tag, from
//! every folder, in the details list with a Folder column, like search results.
//!
//! The rows are ordinary ones whose [`Entry::within`] is their folder's full path, so opening,
//! preview, copy, cut, delete, rename, Windows' menu and dragging work on them as on any row. What
//! needs a folder doesn't: pasting, new items, the empty space's menu, dropping on the empty
//! space. Those actions ask [`ExplorerView::shows_folder`]; what works here too asks
//! [`ExplorerView::shows_list`].
//!
//! The items are looked for in the background each time: first those on this PC's drives, then
//! those on the network (which may take a while to answer). Items found under another name or in
//! another folder are followed ([`crate::tags`]). The list is read again when the tag's items
//! change, when Shile changed files, and on F5.

use std::path::Path;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{App, Context, ScrollStrategy, Task, Window};
use shile_core::Entry;
use shile_core::columns::ColumnLayout;
use shile_core::loader::FolderContents;
use shile_core::search::order;
use shile_core::sort::SortOrder;
use shile_core::tags::{Checked, Item, Tag};

use super::ExplorerView;
use crate::file_ops::ChangedFolders;
use crate::places::Places;
use crate::strings::tags as text;
use crate::tags;

/// What a view knows about the tag it shows.
#[derive(Default)]
pub(super) struct Tagged {
    /// The items found, sorted; `None` until the first look is done.
    entries: Option<Arc<[Entry]>>,
    /// The paths they were looked for at (to tell whether the tag's items changed since).
    paths: Vec<String>,
    /// How many couldn't be found.
    missing: usize,
    /// Items on the network are still being looked for.
    waiting: bool,
    order: SortOrder,
    /// The columns, once resized or moved here (they belong to no folder).
    columns: Option<ColumnLayout>,
    /// The look under way; a newer one takes its place.
    looking: Option<Task<()>>,
}

/// What a look at some of the items gave.
type Looked = Vec<(Checked, Option<Entry>)>;

fn look_for_all(items: &[Item]) -> Looked {
    items.iter().map(tags::look_for).collect()
}

impl ExplorerView {
    /// The tag whose items show, if one's do.
    pub(crate) fn shown_tag(&self) -> Option<Tag> {
        self.place().tag()
    }

    /// Whether the list of files shows: a folder's, a tag's items, or what a search from the Home
    /// page found.
    pub(crate) fn shows_list(&self) -> bool {
        self.shows_folder() || self.shown_tag().is_some() || (self.at_home() && self.searching())
    }

    /// Whether the rows come from several folders (search results, a tag's items), so each says
    /// which it's in.
    pub(crate) fn spans_folders(&self) -> bool {
        self.searching() || self.shown_tag().is_some()
    }

    /// Whether `entry` is (or might be) across the network: its own folder decides, for a row from
    /// another folder than the one shown.
    pub(super) fn is_across_network(&self, entry: &Entry, cx: &App) -> bool {
        let places = Places::global(cx).read(cx);
        match entry.folder_in(&self.folder) {
            Some(folder) => places.is_network(&folder),
            None => places.is_network(&self.folder),
        }
    }

    /// Shows the current place, a tag: whatever the list was doing stops, and the tag's items are
    /// looked for.
    pub(super) fn show_tagged(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tagged = Tagged {
            order: self.tagged.order,
            columns: self.tagged.columns.take(),
            ..Tagged::default()
        };
        // The rows carry full paths, so this is only what a folder-less place falls back on:
        // somewhere ordinary, never the folder left behind.
        self.folder = crate::pane::user_folder();
        self.stop_listing(window, cx);
        // A listing of the folder left behind that's still on its way belongs to nothing now (no
        // job has generation 0).
        self.contents = FolderContents::start(self.folder.path(), SortOrder::default(), 0);
        self.reset_grouping(cx);
        self.recompute_rows();
        self.boxing = Default::default();
        self.reveal_row(0, ScrollStrategy::Top, cx);
        self.read_tagged(cx);
        cx.notify();
    }

    /// Looks for the tag's items again, keeping the list on screen meanwhile.
    pub(super) fn read_tagged(&mut self, cx: &mut Context<Self>) {
        let Some(tag) = self.shown_tag() else {
            return;
        };
        let items: Vec<Item> = tags::current(cx).with_tag(tag).cloned().collect();
        self.tagged.paths = items.iter().map(|item| item.path.clone()).collect();
        let (near, far) = tags::split_by_network(items, cx);
        let first = cx
            .background_executor()
            .spawn(async move { look_for_all(&near) });
        self.tagged.looking = Some(cx.spawn(async move |view, cx| {
            let near = first.await;
            let waiting = !far.is_empty();
            let heard = view.update(cx, |view, cx| {
                // Until the network has answered, what it gave last time stays.
                if !waiting || view.tagged.entries.is_none() {
                    view.tagged_found(&near, waiting, cx);
                }
            });
            if heard.is_err() || !waiting {
                return;
            }
            // A thread of its own: a computer that's off can take half a minute to give up on.
            let (send, answer) = oneshot::channel();
            let asked = std::thread::Builder::new()
                .name("tagged-network".into())
                .spawn(move || if send.send(look_for_all(&far)).is_err() {});
            if let Err(e) = asked {
                log::warn!("couldn't look for tagged items on the network: {e}");
            }
            let all: Looked = near
                .into_iter()
                .chain(answer.await.unwrap_or_default())
                .collect();
            if view
                .update(cx, |view, cx| view.tagged_found(&all, false, cx))
                .is_err()
            {
                log::debug!("tagged items were found after their view closed");
            }
        }));
    }

    fn tagged_found(&mut self, looked: &Looked, waiting: bool, cx: &mut Context<Self>) {
        if self.shown_tag().is_none() {
            return;
        }
        let mut entries: Vec<Entry> = looked.iter().filter_map(|(_, e)| e.clone()).collect();
        order::sort(&mut entries, self.tagged.order);
        self.tagged.missing = looked.len() - entries.len();
        self.tagged.waiting = waiting;
        self.tagged.entries = Some(entries.into());
        self.refresh_tagged_rows(cx);
        self.rename_landed(cx);
        // Those found elsewhere are known by their new paths from now on: no need to look again.
        let checks: Vec<Checked> = looked.iter().map(|(checked, _)| checked.clone()).collect();
        for checked in &checks {
            if let shile_core::tags::Found::Moved(to) = &checked.found
                && let Some(path) = self.tagged.paths.iter_mut().find(|p| **p == checked.path)
            {
                path.clone_from(to);
            }
        }
        self.tagged.paths.sort_by_key(|path| path.to_lowercase());
        tags::take_in(&checks, cx);
    }

    /// Shile changed something in `changed`: the tag's items are looked for again if any is there.
    pub(super) fn tagged_files_changed(
        &mut self,
        changed: &ChangedFolders,
        cx: &mut Context<Self>,
    ) {
        let touched = |path: &String| Path::new(path).parent().is_some_and(|f| changed.touched(f));
        if self.shown_tag().is_some() && self.tagged.paths.iter().any(touched) {
            self.read_tagged(cx);
        }
    }

    /// Tags changed somewhere: the dots are drawn again, and a tag's list follows its items.
    pub(super) fn tags_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(tag) = self.shown_tag() {
            let now = tags::current(cx).with_tag(tag).map(|item| &item.path);
            if !now.eq(self.tagged.paths.iter()) {
                self.read_tagged(cx);
            }
        }
        cx.notify();
    }

    /// The rows while a tag shows (part of [`Self::recompute_rows`]): those matching the filter.
    pub(super) fn tagged_rows(&self) -> Option<Arc<[Entry]>> {
        self.shown_tag()?;
        let entries = self.tagged.entries.clone().unwrap_or_default();
        Some(match &self.filter {
            Some(filter) => filter.apply(&entries),
            None => entries,
        })
    }

    fn refresh_tagged_rows(&mut self, cx: &mut Context<Self>) {
        let before = self.recompute_rows();
        self.selection.remap(&before, &self.rows);
        cx.notify();
    }

    /// The order a tag's items are in, while they show.
    pub(super) fn tagged_order(&self) -> Option<SortOrder> {
        self.shown_tag().map(|_| self.tagged.order)
    }

    /// Sorts a tag's items. Returns `false` if none show.
    pub(super) fn sort_tagged(&mut self, order: SortOrder, cx: &mut Context<Self>) -> bool {
        if self.shown_tag().is_none() {
            return false;
        }
        self.tagged.order = order;
        if let Some(entries) = &self.tagged.entries {
            let mut sorted = entries.to_vec();
            order::sort(&mut sorted, order);
            self.tagged.entries = Some(sorted.into());
        }
        self.refresh_tagged_rows(cx);
        true
    }

    /// The columns of a list that belongs to no folder (a tag's, a search from the Home page): as
    /// chosen there, or the usual ones. `None` while a folder shows.
    pub(super) fn folderless_columns(&self) -> Option<ColumnLayout> {
        (!self.shows_folder()).then(|| self.tagged.columns.clone().unwrap_or_default())
    }

    /// Keeps `layout` for the lists that belong to no folder. Returns `false` while a folder shows.
    pub(super) fn keep_folderless_columns(&mut self, layout: &ColumnLayout) -> bool {
        let shows = !self.shows_folder();
        if shows {
            self.tagged.columns = Some(layout.clone());
        }
        shows
    }

    /// The status bar's text while a tag shows.
    pub(super) fn tagged_status(&self) -> Option<String> {
        self.shown_tag()?;
        let Some(entries) = &self.tagged.entries else {
            return Some(text::LOOKING.to_owned());
        };
        Some(match self.filter {
            Some(_) => text::filtered(self.rows.len(), entries.len()),
            None => text::status(entries.len(), self.tagged.missing, self.tagged.waiting),
        })
    }

    /// What the list says while a tag shows and no item does.
    pub(super) fn tagged_message(&self) -> Option<String> {
        let tag = self.shown_tag()?;
        Some(match (&self.tagged.entries, self.filter_query()) {
            (None, _) => text::LOOKING.to_owned(),
            (Some(entries), Some(query)) if !entries.is_empty() => {
                crate::strings::filter_no_match(query)
            }
            _ if self.tagged.waiting => text::LOOKING.to_owned(),
            _ if self.tagged.missing > 0 => text::NONE_FOUND.to_owned(),
            _ => text::nothing_tagged(text::name(tag)),
        })
    }
}
