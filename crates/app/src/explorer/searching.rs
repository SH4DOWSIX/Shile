//! Searching the folder shown and everything below it, or the whole PC (Phase 5 tasks 3 and 5c;
//! DESIGN.md "Search").
//!
//! The search box has a *reach* ([`Reach`]): Ctrl+F is "This folder" (the filter as you type,
//! [`super::filtering`]), Ctrl+Shift+F is "Subfolders", F3 is "Whole PC". With Subfolders, what's
//! typed is searched for, a moment after typing stops, on a helper thread at background priority:
//! from the whole-PC index when it covers the folder and matches its drive
//! ([`shile_core::search::index::answer`], all at once), else by a walk
//! ([`shile_core::search::walk`]) whose results stream into the list in place of the folder's
//! items, sorted, as they're found. Whole PC always answers from the index; while it's off the
//! list shows a card offering to turn it on ([`super::whole_pc`]). Only the newest search's
//! results are taken, and an older one is stopped. A search answered from the index runs again
//! as the index takes in changes Shile made, and a whole-PC search once another drive's
//! list is ready. Near-misses wait behind one closed "Similar results" heading (open by itself when
//! nothing matches as typed), drawn a little faded.
//!
//! Unless the user sorts the results themselves, those they open most come first
//! ([`crate::opened`]; not when only filters were typed, which lists the newest first).
//!
//! Results are ordinary rows whose [`Entry::within`] says where they are below the folder, so
//! opening, preview, Quick Look, Properties, copy, cut, delete, rename, Windows' menu and dragging
//! all work on them as on any row. The list gets a Folder column ([`super::columns`]); sorting
//! results (a heading, the sort menu) sorts the search only, not the folder's remembered order.
//! F5, a change of the show switches, or Shile itself changing files there runs the search again
//! quietly: the results on screen stay until the new walk is done.
//!
//! With `content:` words the files that fit are read for them ([`super::searching_inside`]).
//!
//! Escape in the list (or on an empty box) ends the search and goes back to "This folder", as
//! does showing another folder.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

use crate::archives::BrowseFs;
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedSender;
use gpui::{Context, ScrollStrategy, Subscription, Task, Window};
use parking_lot::Mutex;
use shile_core::Entry;
use shile_core::format::LocalTime;
use shile_core::grouping::Arrangement;
use shile_core::search::index::{LiveIndex, answer};
use shile_core::search::inside::Seen;
use shile_core::search::walk::{self, Job, Snapshot};
use shile_core::search::{Highlighter, Query, Reach, ResultOrder, order};
use shile_core::sort::{SortKey, SortOrder};

use super::ExplorerView;
use super::searching_inside;
use crate::search_index::SearchIndex;
use crate::strings::search as text;

/// How long after the last key press a search starts (so each letter doesn't start a walk).
const SETTLE: Duration = Duration::from_millis(150);
/// How long a search keeps following the index after Shile changed files: the index gathers
/// changes for a second, then looks at each on the disk.
const FOLLOW_INDEX_FOR: Duration = Duration::from_secs(5);
/// The most characters of a whole-PC result's folder shown (middle folders left out).
const FOLDER_TEXT_MAX: usize = 60;

/// A view's search: where it reaches, what's searched for and what's been found.
pub(super) struct Search {
    pub(super) reach: Reach,
    /// The box's text while reaching beyond this folder.
    text: String,
    /// `text`, read.
    pub(super) query: Option<Arc<Query>>,
    /// Finds the typed letters in result names, to draw them highlighted (kept with `query`;
    /// in a cell because the list asks while it's drawn).
    highlighter: RefCell<Option<Highlighter>>,
    /// The newest search's number: snapshots of any other are dropped.
    generation: u64,
    /// Stops the walk running now.
    stop: Arc<AtomicBool>,
    /// The order the walk sorts its snapshots in (changed while it runs when the user sorts).
    order: Arc<Mutex<ResultOrder>>,
    /// An order the user chose for the results (a heading, the sort menu), if any.
    own_order: Option<SortOrder>,
    /// What's shown: the newest snapshot taken.
    pub(super) shown: Option<Snapshot>,
    /// The running walk is a re-run: its snapshots are only taken once it's done.
    pub(super) quiet: bool,
    /// What the files read for `content:` words gave (kept while the words stay the same).
    pub(super) seen: Arc<Seen>,
    /// Whether "Similar results" is open: `None` until the user clicks it (then it's open only
    /// when nothing matches as typed).
    similar_open: Option<bool>,
    /// The Folder column's width (design pixels), kept for the view's life.
    folder_width: f32,
    /// Starts the search once typing settles.
    start_timer: Option<Task<()>>,
    /// Where walks send their snapshots, tagged with their number.
    sender: UnboundedSender<(u64, Snapshot)>,
    /// Whether the whole-PC index is on.
    index_on: bool,
    /// Shile just changed files the index answers for: run the search again whenever a list it
    /// used changes, until this time (each drive takes in its changes at its own moment).
    follow_index_until: Option<Instant>,
    /// The index's lists the newest search was given (only to tell whether they changed since;
    /// weak, so an old list's memory is let go).
    lists_used: Vec<Weak<LiveIndex>>,
    /// The drives a whole-PC search searched, and the covered drives with no list yet.
    drives: (Vec<char>, Vec<char>),
    _on_index: Subscription,
}

impl Drop for Search {
    /// The view closed: a walk that finds nothing would otherwise run on to its end.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Where a search's results come from.
pub(super) enum Source {
    /// Every drive's list.
    WholePc(Vec<Arc<LiveIndex>>),
    /// The folder's drive's list, if it can answer for the folder; the walk otherwise.
    Folder(Option<Arc<LiveIndex>>),
}

impl Source {
    /// The index's lists it answers from.
    fn lists(&self) -> &[Arc<LiveIndex>] {
        match self {
            Self::WholePc(lists) => lists,
            Self::Folder(list) => list.as_slice(),
        }
    }
}

/// Whether `now` are other lists than those in `used`.
fn lists_differ(used: &[Weak<LiveIndex>], now: &[Arc<LiveIndex>]) -> bool {
    used.len() != now.len()
        || used
            .iter()
            .zip(now)
            .any(|(used, now)| used.as_ptr() != Arc::as_ptr(now))
}

/// The state for a view, and the task that delivers snapshots to it.
pub(super) fn connect(cx: &mut Context<ExplorerView>) -> (Search, Task<()>) {
    let (sender, mut receiver) = futures::channel::mpsc::unbounded::<(u64, Snapshot)>();
    let delivery = cx.spawn(async move |view, cx| {
        while let Some((generation, snapshot)) = receiver.next().await {
            if view
                .update(cx, |view, cx| view.search_arrived(generation, snapshot, cx))
                .is_err()
            {
                break;
            }
        }
    });
    let index = SearchIndex::global(cx);
    let index_on = index.read(cx).is_on();
    let on_index = cx.observe(&index, |view, _, cx| view.index_changed(cx));
    let search = Search {
        reach: Reach::ThisFolder,
        text: String::new(),
        query: None,
        highlighter: RefCell::new(None),
        generation: 0,
        stop: Arc::new(AtomicBool::new(false)),
        order: Arc::new(Mutex::new(ResultOrder::default())),
        own_order: None,
        shown: None,
        quiet: false,
        seen: Arc::default(),
        similar_open: None,
        folder_width: shile_core::columns::ColumnId::Folder
            .default_width()
            .unwrap_or(220.),
        start_timer: None,
        sender,
        index_on,
        follow_index_until: None,
        lists_used: Vec::new(),
        drives: (Vec::new(), Vec::new()),
        _on_index: on_index,
    };
    (search, delivery)
}

/// The order results are listed in when the user hasn't chosen one: newest first when only
/// filters were typed (no name), else the folder's own order.
fn default_order(query: Option<&Query>, folder_order: SortOrder) -> SortOrder {
    match query {
        Some(query) if query.lists_newest_first() => SortOrder::new(SortKey::Modified, true),
        _ => folder_order,
    }
}

/// A sorted copy of `entries` in `order`.
fn sorted(entries: &Arc<[Entry]>, order: SortOrder) -> Arc<[Entry]> {
    let mut entries = entries.to_vec();
    order::sort(&mut entries, order);
    entries.into()
}

impl ExplorerView {
    /// Where the search box reaches now.
    pub(crate) fn search_reach(&self) -> Reach {
        self.search.reach
    }

    /// Whether search results show in place of the folder's items: a reach beyond this folder,
    /// with something typed (or Whole PC while the index is off: its card shows).
    pub(crate) fn searching(&self) -> bool {
        self.search.reach.reaches_other_folders()
            && (!self.search.text.trim().is_empty() || self.whole_pc_off())
    }

    /// Whether Whole PC is chosen while the index is off (the list shows a card offering to
    /// turn it on).
    pub(crate) fn whole_pc_off(&self) -> bool {
        self.search.reach == Reach::WholePc && !self.search.index_on
    }

    /// The order the list is in: a tag's items' or the search's while those show, else the
    /// folder's.
    pub(crate) fn list_order(&self) -> SortOrder {
        if let Some(order) = self.tagged_order() {
            order
        } else if self.searching() {
            self.search.own_order.unwrap_or_else(|| {
                default_order(self.search.query.as_deref(), self.contents.order())
            })
        } else {
            self.compared_order()
                .unwrap_or_else(|| self.contents.order())
        }
    }

    /// The order a search of `root` for `query` lists its results in: [`Self::list_order`], with
    /// what the user opens most first unless they chose the order or only typed filters.
    fn result_order(
        &self,
        query: &Query,
        root: &std::path::Path,
        cx: &Context<Self>,
    ) -> ResultOrder {
        let opened_first = self.search.own_order.is_none() && !query.lists_newest_first();
        ResultOrder {
            sort: self.list_order(),
            first: opened_first
                .then(|| crate::opened::most(root, cx))
                .flatten()
                .map(Arc::new),
        }
    }

    /// The Folder column's width (design pixels).
    pub(super) fn search_folder_width(&self) -> f32 {
        self.search.folder_width
    }

    /// Keeps the Folder column's new width (after a drag on its edge).
    pub(super) fn set_search_folder_width(&mut self, width: f32) {
        self.search.folder_width = width;
    }

    /// Ctrl+F / Ctrl+Shift+F: the box reaches `reach`, gets the keyboard, and what's typed is
    /// filtered or searched for there.
    pub(super) fn choose_reach(
        &mut self,
        reach: Reach,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A tag's items are only filtered.
        let reach = if self.shown_tag().is_some() {
            Reach::ThisFolder
        } else {
            reach
        };
        self.filter_box.update(cx, |b, cx| {
            b.set_reach(reach, window, cx);
            b.focus(window, cx);
        });
        if reach == self.search.reach || !self.shows_folder() {
            return;
        }
        let typed = self.filter_box.read(cx).text(cx);
        self.search.reach = reach;
        self.search.own_order = None;
        self.search.similar_open = None;
        if reach.reaches_other_folders() {
            // The filter gives way to the search.
            self.set_filter("", cx);
            self.search_typed(&typed, cx);
        } else {
            self.stop_search();
            self.search.text.clear();
            self.refresh_search_rows(cx);
            self.set_filter(&typed, cx);
        }
        cx.notify();
    }

    /// The box's text changed while it reaches beyond this folder: search for it once typing
    /// settles (blank: the folder's items come back).
    pub(super) fn search_typed(&mut self, typed: &str, cx: &mut Context<Self>) {
        let was_searching = self.searching();
        self.search.text = typed.to_owned();
        if typed.trim().is_empty() {
            self.stop_search();
            self.set_query(None);
            self.search.own_order = None;
            self.search.similar_open = None;
            if was_searching {
                self.refresh_search_rows(cx);
            }
            return;
        }
        self.search.start_timer = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(SETTLE).await;
            if view
                .update(cx, |view, cx| view.start_search(false, cx))
                .is_err()
            {
                log::debug!("view closed before its search started");
            }
        }));
    }

    /// Ends any search and goes back to "This folder" (Escape, another folder shown).
    pub(super) fn reset_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_searching = self.searching();
        self.stop_search();
        self.search.text.clear();
        self.set_query(None);
        self.search.own_order = None;
        self.search.similar_open = None;
        if self.search.reach != Reach::ThisFolder {
            self.search.reach = Reach::ThisFolder;
            self.filter_box
                .update(cx, |b, cx| b.set_reach(Reach::ThisFolder, window, cx));
        }
        if was_searching {
            self.refresh_search_rows(cx);
        }
    }

    /// Runs the search again: `quiet` (F5, Shile changed files there) keeps the results on
    /// screen until the new walk is done; otherwise (the show switches changed) they stream in
    /// afresh.
    pub(super) fn search_again(&mut self, quiet: bool, cx: &mut Context<Self>) {
        if self.searching() {
            self.start_search(quiet, cx);
            // The index takes in changes a moment later: answer again then.
            self.search.follow_index_until =
                (quiet && self.answers_from_index(cx)).then(|| Instant::now() + FOLLOW_INDEX_FOR);
        }
    }

    /// Whether `folders` (changed by Shile) touch the folder searched or any below it (any
    /// folder at all for the whole PC).
    pub(super) fn search_covers_any(&self, folders: &[std::path::PathBuf]) -> bool {
        let root = self.folder.path();
        self.searching()
            && (self.search.reach == Reach::WholePc || folders.iter().any(|f| f.starts_with(&root)))
    }

    /// Whether the search answers from the index (rather than walking folders).
    fn answers_from_index(&self, cx: &Context<Self>) -> bool {
        match self.search.reach {
            Reach::WholePc => true,
            Reach::Subfolders => SearchIndex::global(cx)
                .read(cx)
                .current_list_for(&self.folder.path())
                .is_some(),
            Reach::ThisFolder => false,
        }
    }

    /// Where a search started now gets its results.
    fn source(&self, cx: &Context<Self>) -> Source {
        let index = SearchIndex::global(cx);
        let index = index.read(cx);
        match self.search.reach {
            Reach::WholePc => Source::WholePc(index.lists()),
            _ => Source::Folder(index.current_list_for(&self.folder.path())),
        }
    }

    /// The index changed (turned on or off, a drive's list ready or updated): run the search
    /// again where that changes its results.
    fn index_changed(&mut self, cx: &mut Context<Self>) {
        let index = SearchIndex::global(cx);
        let (on, ready) = {
            let index = index.read(cx);
            (index.is_on(), index.coverage().0.len())
        };
        let was_on = std::mem::replace(&mut self.search.index_on, on);
        // The panel's Whole PC line says what the index is doing.
        if self.filter_box.read(cx).is_focused() {
            cx.notify();
        }
        if self.search.reach == Reach::WholePc && was_on != on {
            // The card comes or goes.
            self.search.shown = None;
            self.refresh_search_rows(cx);
            self.search_again(false, cx);
            return;
        }
        if !self.searching() {
            return;
        }
        let more_drives = self.search.reach == Reach::WholePc && ready > self.search.drives.0.len();
        let follows = self.search.follow_index_until.is_some_and(|until| {
            let changed = lists_differ(&self.search.lists_used, self.source(cx).lists());
            // A drive being read takes in what changed meanwhile only afterwards.
            if changed && Instant::now() >= until && !index.read(cx).is_reading() {
                self.search.follow_index_until = None;
            }
            changed
        });
        if more_drives || follows {
            let quiet = self.search.shown.is_some();
            self.start_search(quiet, cx);
        }
    }

    /// Keeps `query` as what's searched for, and a highlighter for its words.
    fn set_query(&mut self, query: Option<Arc<Query>>) {
        *self.search.highlighter.get_mut() = query.as_deref().map(Highlighter::new);
        self.search.query = query;
    }

    /// Which letters of a result's `name` (counted in characters) hold the typed words, to draw
    /// them highlighted; empty when not searching, for near-misses, or with no words typed.
    pub(crate) fn typed_letters(&self, name: &str) -> Vec<usize> {
        if !self.searching() {
            return Vec::new();
        }
        self.search
            .highlighter
            .borrow_mut()
            .as_mut()
            .map(|h| h.positions(name))
            .unwrap_or_default()
    }

    /// Stops the walk running now (its snapshots will be dropped) and forgets what was found.
    fn stop_search(&mut self) {
        self.search.stop.store(true, Ordering::Relaxed);
        self.search.generation += 1;
        self.search.start_timer = None;
        self.search.shown = None;
        self.search.quiet = false;
    }

    /// Starts a walk for the box's text (`quiet`: a re-run, see [`Search::quiet`]).
    fn start_search(&mut self, quiet: bool, cx: &mut Context<Self>) {
        if !self.searching() || !self.shows_folder() {
            return;
        }
        let kept = self.search.shown.take();
        self.stop_search();
        let query = Arc::new(Query::parse(&self.search.text));
        self.set_query(Some(query.clone()));
        if !self.search.seen.is_for(query.content()) {
            self.search.seen = Arc::new(Seen::new(query.content()));
        }
        let seen = self.search.seen.clone();
        if quiet {
            self.search.shown = kept;
            self.search.quiet = true;
        }
        let root = self.folder.path();
        let source = self.source(cx);
        self.search.lists_used = source.lists().iter().map(Arc::downgrade).collect();
        if self.search.reach == Reach::WholePc {
            self.search.drives = SearchIndex::global(cx).read(cx).coverage();
        }
        if self.whole_pc_off() || matches!(&source, Source::WholePc(lists) if lists.is_empty()) {
            // Nothing to search yet: the list says why.
            self.search.shown = None;
            self.search.quiet = false;
            self.refresh_search_rows(cx);
            return;
        }
        *self.search.order.lock() = self.result_order(&query, &root, cx);
        let stop = Arc::new(AtomicBool::new(false));
        self.search.stop = stop.clone();
        let generation = self.search.generation;
        let order = self.search.order.clone();
        let sender = self.search.sender.clone();
        let visibility = self.visibility;
        let spawned = std::thread::Builder::new()
            .name("search".into())
            .spawn(move || {
                shile_platform::background::lower_this_thread();
                let local_time = |at: SystemTime| shile_platform::time::local_time(at);
                let now = local_time(SystemTime::now()).unwrap_or(LocalTime {
                    year: 1970,
                    month: 1,
                    day: 1,
                    hour: 0,
                    minute: 0,
                });
                let mut send = |snapshot: Snapshot| {
                    if sender.unbounded_send((generation, snapshot)).is_err() {
                        stop.store(true, Ordering::Relaxed);
                    }
                };
                let order = move || order.lock().clone();
                let walk = |root| Job {
                    root,
                    query: &query,
                    visibility,
                    now,
                    local_time: &local_time,
                    order: &order,
                };
                let from_index = answer::AnswerJob {
                    query: &query,
                    visibility,
                    now,
                    local_time: &local_time,
                    order: &order,
                    prepare_thread: &shile_platform::background::lower_this_thread,
                };
                if !query.content().is_empty() {
                    let walk = walk(root);
                    searching_inside::run(&walk, &from_index, source, &seen, &stop, &mut send);
                    return;
                }
                let list = match source {
                    Source::WholePc(lists) => {
                        if let Some(found) = answer::whole(&from_index, &lists, &stop) {
                            send(found);
                        }
                        return;
                    }
                    Source::Folder(list) => list,
                };
                if let Some(found) =
                    list.and_then(|list| answer::below(&from_index, &list, &root, &stop))
                {
                    send(found);
                    return;
                }
                walk::run(&walk(root), &BrowseFs, &stop, &mut send);
            });
        if let Err(e) = spawned {
            log::warn!("couldn't start a search: {e}");
        }
        if !quiet {
            self.refresh_search_rows(cx);
            self.reveal_row(0, ScrollStrategy::Top, cx);
        }
    }

    /// A walk sent what it has found so far.
    fn search_arrived(&mut self, generation: u64, snapshot: Snapshot, cx: &mut Context<Self>) {
        if generation != self.search.generation || !self.searching() {
            return;
        }
        if self.search.quiet && !snapshot.done && !self.catches_up(&snapshot) {
            return;
        }
        self.search.quiet = false;
        if snapshot.done {
            log::debug!(
                "search done: {} found, {} similar, {} folders in {:.0} ms",
                snapshot.as_typed.len(),
                snapshot.similar.len(),
                snapshot.folders,
                snapshot.elapsed.as_secs_f64() * 1000.0
            );
        }
        // Sorted by the walk in the order it was given; a sort chosen since is applied here.
        let order = self.list_order();
        let mut snapshot = snapshot;
        if self.search.order.lock().sort != order {
            snapshot.as_typed = sorted(&snapshot.as_typed, order);
            snapshot.similar = sorted(&snapshot.similar, order);
        }
        let done = snapshot.done;
        self.search.shown = Some(snapshot);
        self.refresh_search_rows(cx);
        // A result renamed in place: selected under its new name once the search finds it.
        if done {
            self.rename_landed(cx);
        }
    }

    /// Sorts the results in `order` (a heading, the sort menu): the search's own order, not
    /// remembered for the folder.
    pub(super) fn sort_search(&mut self, order: SortOrder, cx: &mut Context<Self>) {
        self.search.own_order = Some(order);
        *self.search.order.lock() = order.into();
        if let Some(shown) = &mut self.search.shown {
            shown.as_typed = sorted(&shown.as_typed, order);
            shown.similar = sorted(&shown.similar, order);
        }
        self.refresh_search_rows(cx);
    }

    /// Opens or closes "Similar results" (its heading's click).
    pub(super) fn toggle_similar(&mut self, cx: &mut Context<Self>) {
        let open = self.similar_is_open();
        self.search.similar_open = Some(!open);
        self.refresh_search_rows(cx);
    }

    fn similar_is_open(&self) -> bool {
        let none_as_typed = self
            .search
            .shown
            .as_ref()
            .is_none_or(|s| s.as_typed.is_empty());
        self.search.similar_open.unwrap_or(none_as_typed)
    }

    /// Works out the rows again from the results, keeping the selection on the same items.
    fn refresh_search_rows(&mut self, cx: &mut Context<Self>) {
        let before = self.recompute_rows();
        self.selection.remap(&before, &self.rows);
        cx.notify();
    }

    /// The rows and headings while searching (part of [`Self::recompute_rows`]): the items
    /// matching as typed, then "Similar results" and, when it's open, the near-misses. `None`
    /// when not searching.
    pub(super) fn search_rows(&self) -> Option<(Arc<[Entry]>, Arrangement)> {
        if !self.searching() {
            return None;
        }
        let Some(shown) = &self.search.shown else {
            return Some((Arc::new([]), Arrangement::ungrouped(0)));
        };
        if shown.similar.is_empty() {
            let count = shown.as_typed.len();
            return Some((shown.as_typed.clone(), Arrangement::ungrouped(count)));
        }
        let open = self.similar_is_open();
        let label = if shown.as_typed.is_empty() {
            text::similar_only(&self.search.text)
        } else {
            text::SIMILAR.to_owned()
        };
        let arrangement = Arrangement::with_tail_group(
            shown.as_typed.len(),
            label,
            shown.similar.len(),
            !open,
            shown.similar.len(),
        );
        let rows: Arc<[Entry]> = if open {
            shown
                .as_typed
                .iter()
                .chain(shown.similar.iter())
                .cloned()
                .collect()
        } else {
            shown.as_typed.clone()
        };
        Some((rows, arrangement))
    }

    /// Whether row `row` is a near-miss (drawn faded).
    pub(crate) fn is_similar_row(&self, row: usize) -> bool {
        self.searching()
            && self
                .search
                .shown
                .as_ref()
                .is_some_and(|s| row >= s.as_typed.len())
    }

    /// The Folder column's text for a result: where it is, starting from the folder searched
    /// ("Documents\Work").
    pub(crate) fn result_folder(&self, entry: &Entry) -> String {
        // A whole-PC result carries its folder's full path: the middle folders are left out.
        if let Some(within) = entry.within.as_deref().filter(|w| w.is_absolute()) {
            return shile_core::format::short_path(&within.to_string_lossy(), FOLDER_TEXT_MAX);
        }
        let top = self.folder.name();
        match &entry.within {
            Some(within) => format!("{top}\\{}", within.display()),
            None => top,
        }
    }

    /// The status bar's text while searching.
    pub(crate) fn search_status(&self) -> Option<String> {
        if !self.searching() {
            return None;
        }
        if let Some(status) = self.inside_status() {
            return Some(status);
        }
        if self.search.reach == Reach::WholePc {
            let (drives, waiting) = &self.search.drives;
            return Some(match &self.search.shown {
                Some(shown) => text::status_whole_pc(
                    shown.as_typed.len(),
                    drives,
                    (shown.done && !self.search.quiet).then_some(shown.elapsed.as_secs_f64()),
                    shown.capped,
                    waiting,
                ),
                None if self.whole_pc_off() => text::index_line(&text::IndexSummary::default()),
                None => text::SEARCHING.to_owned(),
            });
        }
        let folder = self.folder.name();
        Some(match &self.search.shown {
            Some(shown) => text::status(
                shown.as_typed.len(),
                &folder,
                shown.folders,
                (shown.done && !self.search.quiet).then_some(shown.elapsed.as_secs_f64()),
                shown.unreadable,
                shown.capped,
            ),
            None => text::SEARCHING.to_owned(),
        })
    }

    /// What the list says while searching and nothing shows: still looking, nothing found, the
    /// folder couldn't be read. `None` when not searching.
    pub(super) fn search_message(&self, cx: &gpui::App) -> Option<String> {
        // The card says it instead while Whole PC is chosen with the index off.
        if !self.searching() || self.whole_pc_off() {
            return None;
        }
        if self.search.reach == Reach::WholePc {
            return match &self.search.shown {
                Some(shown) if shown.done => Some(text::nothing_found_whole_pc(&self.search.text)),
                None if self.search.drives.0.is_empty() => {
                    Some(text::WHOLE_PC_NOT_READY.to_owned())
                }
                _ => Some(text::SEARCHING.to_owned()),
            };
        }
        Some(match &self.search.shown {
            Some(shown) if shown.done => match &shown.error {
                Some(e) => crate::strings::folder_failed(
                    &e.to_string(),
                    e.is_worth_retrying(),
                    crate::shortcut_list::hint(&crate::keymap::Refresh, cx).as_deref(),
                ),
                None => text::nothing_found(&self.search.text, &self.folder.name()),
            },
            _ => text::SEARCHING.to_owned(),
        })
    }
}
