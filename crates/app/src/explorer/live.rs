//! Live updates for the explorer view (Phase 1 task 11): the folder on screen is watched, and what
//! changes in it is folded into the list without re-reading the whole folder.
//!
//! Changes are gathered for a moment ([`SETTLE`]) so a burst (say, a copy of 500 files) becomes one
//! update, then merged on a worker thread by `Loader::apply_changes`. Only one merge runs at a time,
//! and only into a settled list: changes arriving meanwhile wait for the next round. If Windows
//! reports more than it can list (an overflow), or watching stops, the folder is re-read instead.
//!
//! Events from a folder the view has already left are ignored (each watch has its own tag).

use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedSender;
use gpui::{App, Context, Task};
use shile_core::Location;
use shile_core::changes::{ChangeSet, WatchEvent};
use shile_core::loader::Status;
use shile_platform::WatchHandle;

use super::ExplorerView;
use crate::watching;

/// How long changes are gathered before they're applied.
const SETTLE: Duration = Duration::from_millis(100);

/// A view's live-update state.
pub struct Live {
    sender: UnboundedSender<(u64, WatchEvent)>,
    /// Watching the current folder; `None` if watching stopped or isn't available.
    watch: Option<WatchHandle>,
    /// Which watch events belong to; older tags are ignored.
    tag: u64,
    /// Changes gathered but not applied yet.
    pending: ChangeSet,
    /// The timer that will apply `pending`.
    flush: Option<Task<()>>,
}

/// The live-update state for a view, and the task that delivers watch events to it.
pub fn connect(cx: &mut Context<ExplorerView>) -> (Live, Task<()>) {
    let (sender, mut receiver) = futures::channel::mpsc::unbounded::<(u64, WatchEvent)>();
    let delivery = cx.spawn(async move |view, cx| {
        while let Some((tag, event)) = receiver.next().await {
            if view
                .update(cx, |view, cx| view.on_watch_event(tag, event, cx))
                .is_err()
            {
                break;
            }
        }
    });
    let live = Live {
        sender,
        watch: None,
        tag: 0,
        pending: ChangeSet::default(),
        flush: None,
    };
    (live, delivery)
}

impl Live {
    /// Whether the folder is being watched (so changes made to it will show by themselves).
    pub fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    /// Watches `location` instead of whatever was watched before.
    fn watch(&mut self, location: &Location, cx: &App) {
        self.watch = None;
        self.tag += 1;
        self.pending = ChangeSet::default();
        self.flush = None;
        let (sender, tag) = (self.sender.clone(), self.tag);
        self.watch = watching::watch(location, cx, move |event| {
            if sender.unbounded_send((tag, event)).is_err() {
                log::debug!("a folder changed after its view closed");
            }
        });
    }
}

impl ExplorerView {
    /// Starts watching the folder now shown.
    pub(super) fn watch_current(&mut self, cx: &mut Context<Self>) {
        let location = self.folder.clone();
        self.live.watch(&location, cx);
    }

    /// Stops watching (the view left its folder for the Home page); changes gathered are dropped.
    pub(super) fn stop_watching(&mut self) {
        self.live.watch = None;
        self.live.tag += 1;
        self.live.pending = ChangeSet::default();
        self.live.flush = None;
    }

    /// The folder is being re-read in full: changes gathered so far are covered by that. Restarts
    /// watching if it had stopped (F5 after the folder came back, say).
    pub(super) fn live_relisting(&mut self, cx: &mut Context<Self>) {
        self.live.pending = ChangeSet::default();
        if self.live.watch.is_none() {
            self.watch_current(cx);
        }
    }

    /// Applies changes gathered meanwhile, once the list has settled after a load or merge.
    pub(super) fn live_after_load(&mut self, cx: &mut Context<Self>) {
        if self.contents.is_settled() {
            self.schedule_flush(cx);
        }
    }

    fn on_watch_event(&mut self, tag: u64, event: WatchEvent, cx: &mut Context<Self>) {
        if tag != self.live.tag {
            return;
        }
        match event {
            WatchEvent::Changes(changes) => self.live.pending.add(changes),
            WatchEvent::Overflow => self.live.pending.relist(),
            WatchEvent::Stopped(reason) => {
                log::info!(
                    "stopped watching {}: {reason}",
                    self.folder.path().display()
                );
                self.live.watch = None;
                // Show what's there now (or why it can't be read), unless that's known already.
                if !matches!(self.contents.status(), Status::Failed(_)) {
                    self.live.pending.relist();
                }
            }
        }
        self.schedule_flush(cx);
    }

    /// Applies the gathered changes after [`SETTLE`], unless that's already planned.
    fn schedule_flush(&mut self, cx: &mut Context<Self>) {
        if self.live.pending.is_empty() || self.live.flush.is_some() {
            return;
        }
        self.live.flush = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(SETTLE).await;
            let applied = view.update(cx, |view, cx| {
                view.live.flush = None;
                view.flush_changes(cx);
            });
            if applied.is_err() {
                log::debug!("a view closed with changes waiting");
            }
        }));
    }

    /// Starts merging the gathered changes (or re-reading the folder). Waits if a load or merge is
    /// still running: `live_after_load` tries again when it finishes.
    fn flush_changes(&mut self, cx: &mut Context<Self>) {
        if self.live.pending.is_empty() || !self.contents.is_settled() {
            return;
        }
        let changes = std::mem::take(&mut self.live.pending);
        self.sizes_items_changed(changes.refresh.iter());
        let dir = self.folder.path();
        // Another program may have renamed or moved a tagged item.
        let names = changes.refresh.iter().chain(&changes.remove);
        crate::tags::names_changed(&dir, names, cx);
        let order = self.contents.order();
        if changes.relist {
            let generation = self.loader.load(dir, order);
            self.contents.reloading(generation);
        } else {
            let entries = self.contents.entries().clone();
            let generation = self.loader.apply_changes(dir, entries, changes, order);
            self.contents.updating(generation);
        }
        self.job_started(cx);
        cx.notify();
    }
}
