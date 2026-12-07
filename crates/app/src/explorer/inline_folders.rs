//! Folders opened inside the details list (Phase 4 task 9): with "Expand folders in the list" on
//! (View menu, Ctrl+K, T, the palette, Settings), each folder row gets an arrow; a click on it, or
//! → on the folder, opens it in place, its items under it, indented (← closes it, or goes from an
//! item to its folder). Only in the details list of a folder; the icons view and the Recycle Bin
//! stay flat.
//!
//! The rules (what's open, how the rows are woven together, what's forgotten) are in
//! [`shile_core::inline_tree`]; the view applies them in [`ExplorerView::recompute_rows`], after
//! the show switches and with the filter. Here: listing an opened folder on a helper thread (one
//! per listing, as the sidebar's tree does, so a slow folder holds up nothing else), watching each
//! open folder so it stays current (any change re-lists it after a moment), re-listing on F5 and
//! when Shile itself changes a folder, and forgetting what's open when another folder shows.
//!
//! Nested items carry where they are ([`shile_core::Entry::within`]), so everything else in the
//! list (selection, copy, delete, rename, drag, preview, Properties) works on them as on any row.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::archives::BrowseFs;
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedSender;
use gpui::{App, Context, ScrollStrategy, Task, Window};
use gpui_component::{WindowExt as _, notification::Notification};
use shile_core::inline_tree::{Arrow, InlineTree};
use shile_core::sort::FolderBytes;
use shile_core::view_layout::Layout;
use shile_core::{Entry, Fs as _, FsError, Location};
use shile_platform::WatchHandle;

use super::ExplorerView;
use crate::{settings, strings, watching};

/// How long changes in an open folder are gathered before it's listed again.
const SETTLE: Duration = Duration::from_millis(150);

/// A view's open folders and what keeps them current.
pub(super) struct InlineFolders {
    tree: InlineTree,
    /// Whether folders can be opened now: the setting is on and a folder shows in the details
    /// list.
    on: bool,
    /// Watching each open folder.
    watches: HashMap<PathBuf, WatchHandle>,
    /// Open folders that changed, to list again once things settle.
    changed: HashSet<PathBuf>,
    /// The timer that will list `changed` again.
    flush: Option<Task<()>>,
    /// Watch events, tagged, sent to the view.
    sender: UnboundedSender<(u64, PathBuf)>,
    /// Which folder shown events and listings belong to: older tags are ignored.
    tag: u64,
    /// The window the view is in (from the last folder opened), for the notice when a folder
    /// can't be listed.
    window: Option<gpui::AnyWindowHandle>,
}

/// The state for a view, and the task that delivers watch events to it.
pub(super) fn connect(cx: &mut Context<ExplorerView>) -> (InlineFolders, Task<()>) {
    let (sender, mut receiver) = futures::channel::mpsc::unbounded::<(u64, PathBuf)>();
    let delivery = cx.spawn(async move |view, cx| {
        while let Some((tag, relative)) = receiver.next().await {
            if view
                .update(cx, |view, cx| view.inline_folder_changed(tag, relative, cx))
                .is_err()
            {
                break;
            }
        }
    });
    let state = InlineFolders {
        tree: InlineTree::default(),
        on: false,
        watches: HashMap::new(),
        changed: HashSet::new(),
        flush: None,
        sender,
        tag: 0,
        window: None,
    };
    (state, delivery)
}

impl InlineFolders {
    /// The open folders.
    pub(super) fn tree(&self) -> &InlineTree {
        &self.tree
    }

    /// Whether folder rows have arrows now.
    pub(super) fn is_on(&self) -> bool {
        self.on
    }

    /// Closes everything and forgets what was on its way.
    fn clear(&mut self) {
        self.tree.clear();
        self.watches.clear();
        self.changed.clear();
        self.flush = None;
        self.tag += 1;
    }

    /// Stops watching folders that are no longer open.
    fn drop_closed_watches(&mut self) {
        let tree = &self.tree;
        self.watches.retain(|open, _| tree.is_open(open));
        self.changed.retain(|open| tree.is_open(open));
    }
}

impl ExplorerView {
    /// Whether folders can be opened in the list as things stand.
    fn inline_wanted(&self, cx: &App) -> bool {
        settings::current(cx).expand_folders_in_list
            && self.shows_folder()
            && !self.comparing()
            && self.layout(cx) == Layout::Details
    }

    /// Whether folder rows have arrows now (the rows have an arrow column).
    pub(super) fn nests_folders(&self) -> bool {
        self.inline.is_on()
    }

    /// How `entry`'s arrow looks: `None` while folders can't be opened (no arrow column at all),
    /// `Some(None)` for a row without one (a file).
    pub(super) fn inline_arrow(&self, entry: &Entry) -> Option<Option<Arrow>> {
        // Search results are flat: no arrows, no indent.
        (self.inline.is_on() && !self.searching())
            .then(|| self.inline.tree().arrow(entry, &self.visibility))
    }

    /// Another folder shows (or none): nothing is open in it yet.
    pub(super) fn inline_reset(&mut self, cx: &App) {
        self.inline.clear();
        self.inline.on = self.inline_wanted(cx);
    }

    /// Follows a change of the setting or the layout: closes everything when folders can no
    /// longer be opened.
    pub(super) fn inline_follow_setting(&mut self, cx: &mut Context<Self>) {
        let wanted = self.inline_wanted(cx);
        if wanted == self.inline.on {
            return;
        }
        self.inline.on = wanted;
        if !wanted && !self.inline.tree().is_empty() {
            self.inline.clear();
            self.inline_rows_changed(cx);
        }
        cx.notify();
    }

    /// The rows on screen with the open folders' items woven in (part of
    /// [`Self::recompute_rows`]); `None` when nothing is open.
    pub(super) fn inline_rows(&self) -> Option<std::sync::Arc<[Entry]>> {
        let tree = self.inline.tree();
        if tree.is_empty() {
            return None;
        }
        let rows = tree.rows(
            self.contents.entries(),
            &self.visibility,
            self.filter.as_ref(),
        );
        Some(rows.into())
    }

    /// The folder's listing changed: open folders it no longer holds are forgotten (only once
    /// it's complete, so a folder isn't forgotten just because it hasn't been listed yet).
    pub(super) fn inline_after_load(&mut self) {
        if self.inline.tree().is_empty()
            || self.contents.status() != &shile_core::loader::Status::Ready
            || !self.contents.is_settled()
        {
            return;
        }
        let entries = self.contents.entries().clone();
        if self.inline.tree.forget_missing(&entries) {
            self.inline.drop_closed_watches();
        }
    }

    /// The list's sort order changed (or folder sizes were measured): the open folders' items
    /// follow it.
    pub(super) fn inline_resort(&mut self, cx: &App) {
        let order = self.contents.order();
        let measured = self.inline_measured(cx);
        self.inline.tree.resort(order, measured);
    }

    /// The measured folder sizes inside an open folder (by its path relative to the folder
    /// shown), for sorting by size.
    fn inline_measured(&self, cx: &App) -> impl Fn(&Path) -> FolderBytes + use<> {
        let (sizes, dir) = (crate::folder_sizes::for_loader(cx), self.folder.path());
        move |relative: &Path| sizes(&dir.join(relative))
    }

    /// F5: every open folder is listed again too.
    pub(super) fn inline_reread(&mut self, cx: &mut Context<Self>) {
        let open: Vec<PathBuf> = self
            .inline
            .tree()
            .open_folders()
            .map(Path::to_path_buf)
            .collect();
        for relative in open {
            self.inline_list(relative, cx);
        }
    }

    /// Shile changed files in `folders`: open folders among them are listed again (in case
    /// Windows doesn't report changes there).
    pub(super) fn inline_files_changed(&mut self, folders: &[PathBuf], cx: &mut Context<Self>) {
        if self.inline.tree().is_empty() {
            return;
        }
        let base = self.folder.path();
        let touched: Vec<PathBuf> = self
            .inline
            .tree()
            .open_folders()
            .filter(|open| {
                let full = base.join(open);
                folders
                    .iter()
                    .any(|f| shile_core::file_ops::paths::same(f, &full))
            })
            .map(Path::to_path_buf)
            .collect();
        for relative in touched {
            self.inline_list(relative, cx);
        }
    }

    // ─── Opening and closing

    /// A folder row's arrow was clicked: opens it or closes it.
    pub(super) fn inline_toggle(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        self.inline.window = Some(window.window_handle());
        let Some(entry) = self.rows.get(row).cloned() else {
            return;
        };
        let relative = entry.relative_path().into_owned();
        if self.inline.tree().is_open(&relative) {
            self.inline_close(row, &relative, cx);
        } else {
            self.inline_open(&entry, cx);
        }
    }

    /// → in the details list: opens the focused folder, or steps into it if it's open.
    /// ← closes the focused folder, or steps out to the folder an item is in. Returns false when
    /// it did nothing (folders can't be opened, or there's nothing to open or close there).
    pub(super) fn inline_key(
        &mut self,
        right: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Search results are flat: where one is says nothing about the rows above it.
        if !self.inline.is_on() || self.searching() {
            return false;
        }
        self.inline.window = Some(window.window_handle());
        let Some(row) = self.selection.cursor() else {
            return false;
        };
        let Some(entry) = self.rows.get(row).cloned() else {
            return false;
        };
        let arrow = self.inline.tree().arrow(&entry, &self.visibility);
        let relative = entry.relative_path().into_owned();
        match (right, arrow) {
            (true, Some(Arrow::Closed)) => self.inline_open(&entry, cx),
            (true, Some(Arrow::Open)) => {
                // Into it: its first item is the next row.
                let next = row + 1;
                if self
                    .rows
                    .get(next)
                    .is_some_and(|e| e.depth() > entry.depth())
                {
                    self.selection.click(next);
                    self.reveal_row(next, ScrollStrategy::Nearest, cx);
                    cx.notify();
                }
            }
            (true, _) => return false,
            (false, Some(Arrow::Open | Arrow::Loading | Arrow::Empty)) => {
                self.inline_close(row, &relative, cx);
            }
            (false, _) => {
                // Out to the folder it's in.
                let depth = entry.depth();
                if depth == 0 {
                    return false;
                }
                if let Some(parent) = self.rows[..row].iter().rposition(|e| e.depth() < depth) {
                    self.selection.click(parent);
                    self.reveal_row(parent, ScrollStrategy::Nearest, cx);
                    cx.notify();
                }
            }
        }
        true
    }

    fn inline_open(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        if !self.inline.is_on() || !entry.opens_as_folder() {
            return;
        }
        let relative = entry.relative_path().into_owned();
        if self.inline.tree.open(relative.clone()) {
            self.inline_watch(&relative, entry, cx);
            self.inline_list(relative, cx);
            cx.notify();
        }
    }

    /// Closes the folder on `row` (at `relative`); a cursor that was inside it moves to it.
    fn inline_close(&mut self, row: usize, relative: &Path, cx: &mut Context<Self>) {
        let depth = self.rows.get(row).map_or(0, Entry::depth);
        let cursor_inside = self.selection.cursor().is_some_and(|c| {
            c > row
                && self.rows[row + 1..=c.min(self.rows.len() - 1)]
                    .iter()
                    .all(|e| e.depth() > depth)
        });
        self.inline.tree.close(relative);
        self.inline.drop_closed_watches();
        self.inline_rows_changed(cx);
        if cursor_inside
            && let Some(at) = self
                .rows
                .iter()
                .position(|e| e.relative_path().as_ref() == relative)
        {
            self.selection.click(at);
            self.reveal_row(at, ScrollStrategy::Nearest, cx);
        }
        cx.notify();
    }

    /// Works the rows out again, keeping the selection on the same items where they still show.
    fn inline_rows_changed(&mut self, cx: &mut Context<Self>) {
        let before = self.recompute_rows();
        self.selection.remap(&before, &self.rows);
        cx.notify();
    }

    // ─── Listing and watching

    /// Lists the open folder at `relative` on a helper thread and hands the result to the tree.
    fn inline_list(&mut self, relative: PathBuf, cx: &mut Context<Self>) {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let path = self.folder.path().join(&relative);
        let spawned = std::thread::Builder::new()
            .name("list-inline".to_owned())
            .spawn(move || {
                // The receiver is gone if the view closed meanwhile; nothing to do then.
                if sender.send(BrowseFs.read_dir(&path)).is_err() {}
            });
        let tag = self.inline.tag;
        if let Err(e) = spawned {
            log::warn!("could not list {} in the list: {e}", relative.display());
            self.inline_loaded(tag, &relative, Err(FsError::Other(e.to_string())), cx);
            return;
        }
        cx.spawn(async move |view, cx| {
            let result = receiver
                .await
                .unwrap_or_else(|_| Err(FsError::Other("the listing stopped".to_owned())));
            let updated = view.update(cx, |view, cx| {
                view.inline_loaded(tag, &relative, result, cx);
            });
            if updated.is_err() {
                log::debug!("an opened folder's listing arrived after its view closed");
            }
        })
        .detach();
    }

    /// A listing of the open folder at `relative` arrived (for the folder shown when `tag` was
    /// current). A failure closes it and says why.
    fn inline_loaded(
        &mut self,
        tag: u64,
        relative: &Path,
        result: Result<Vec<Entry>, FsError>,
        cx: &mut Context<Self>,
    ) {
        if tag != self.inline.tag {
            return;
        }
        let failed = result.as_ref().err().map(ToString::to_string);
        let order = self.contents.order();
        let measured = self.inline_measured(cx);
        if !self.inline.tree.loaded(relative, result, order, measured) {
            return;
        }
        self.inline.drop_closed_watches();
        if let Some(reason) = failed {
            let name = relative
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.inline_tell(strings::open_failed(&name, &reason), cx);
        }
        self.inline_rows_changed(cx);
        // An item renamed inside it may have just arrived under its new name.
        self.rename_landed(cx);
        // Its folders get their sizes.
        self.sizes_after_load(cx);
    }

    /// Shows `text` as a "Couldn't open" notice in the view's window.
    fn inline_tell(&self, text: String, cx: &mut Context<Self>) {
        let Some(handle) = self.inline.window else {
            log::warn!("{text}");
            return;
        };
        // Later, so the window isn't in use by whatever is running now.
        cx.defer(move |cx| {
            let shown = handle.update(cx, |_, window, cx| {
                window.push_notification(
                    Notification::warning(text).title(strings::OPEN_FAILED_TITLE),
                    cx,
                );
            });
            if shown.is_err() {
                log::debug!("a folder couldn't be opened after its window closed");
            }
        });
    }

    /// Watches the newly opened folder `entry` (at `relative`), so it stays current.
    fn inline_watch(&mut self, relative: &Path, entry: &Entry, cx: &mut Context<Self>) {
        let Some(location) = entry.location_in(&self.folder) else {
            return;
        };
        let watch = self.watch_inline(&location, relative.to_path_buf(), cx);
        if let Some(watch) = watch {
            self.inline.watches.insert(relative.to_path_buf(), watch);
        }
    }

    fn watch_inline(
        &self,
        location: &Location,
        relative: PathBuf,
        cx: &App,
    ) -> Option<WatchHandle> {
        let (sender, tag) = (self.inline.sender.clone(), self.inline.tag);
        watching::watch(location, cx, move |_event| {
            if sender.unbounded_send((tag, relative.clone())).is_err() {
                log::debug!("an opened folder changed after its view closed");
            }
        })
    }

    /// Something changed in the open folder at `relative` (or watching it stopped): it's listed
    /// again shortly, once a burst of changes has settled.
    fn inline_folder_changed(&mut self, tag: u64, relative: PathBuf, cx: &mut Context<Self>) {
        if tag != self.inline.tag || !self.inline.tree().is_open(&relative) {
            return;
        }
        self.inline.changed.insert(relative);
        if self.inline.flush.is_some() {
            return;
        }
        self.inline.flush = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(SETTLE).await;
            let listed = view.update(cx, |view, cx| {
                view.inline.flush = None;
                let changed: Vec<PathBuf> = view.inline.changed.drain().collect();
                let base = view.folder.path();
                for relative in changed {
                    if view.inline.tree().is_open(&relative) {
                        view.sizes_inside_changed(&base.join(&relative));
                        view.inline_list(relative, cx);
                    }
                }
            });
            if listed.is_err() {
                log::debug!("a view closed with opened folders to list");
            }
        }));
    }
}
