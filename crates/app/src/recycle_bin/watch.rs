//! Keeping track of the Recycle Bin for the whole app: whether it holds anything (the sidebar
//! button's empty or full icon) and when it changes (open Bin pages read it again).
//!
//! Each drive's Bin folder is watched. A change there, or a change Shile made itself (a delete on a
//! drive whose Bin folder didn't exist yet, so isn't watched), takes a quick look at the Bin once
//! things have been quiet for a moment ([`SETTLE`]), so emptying 500 items is one look, not 500.
//! Every look also watches folders that appeared since. Then [`BinChanged`] goes out.
//!
//! Not covered: a first delete on a drive by another program (its Bin folder is new, so not yet
//! watched) shows once anything else makes Shile look again.

use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedSender;
use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global, Subscription, Task};
use shile_core::changes::WatchEvent;
use shile_platform::WatchHandle;
use shile_platform::recycle_bin::BinPeek;

use crate::watching;

/// How long the Bin must be quiet before it's looked at again.
const SETTLE: Duration = Duration::from_millis(250);

/// Sent after the Bin changed (and was looked at).
#[derive(Clone, Copy, Debug)]
pub struct BinChanged;

/// The app-wide view of the Recycle Bin.
pub struct BinWatch {
    /// Whether it holds anything (`false` until first looked at).
    full: bool,
    /// The look running now, if any; another change meanwhile asks for one more after it.
    looking: Option<Task<()>>,
    again: bool,
    /// The timer that looks again once changes settle.
    settle: Option<Task<()>>,
    /// The Bin folders being watched, and their watches.
    watched: Vec<PathBuf>,
    watches: Vec<WatchHandle>,
    /// Where watch events are sent (from the watcher's thread to [`Self::_delivery`]): `true`
    /// when a watch stopped (then every folder is watched afresh after the next look).
    sender: UnboundedSender<bool>,
    _delivery: Task<()>,
    _on_files_changed: Subscription,
}

impl EventEmitter<BinChanged> for BinWatch {}

struct GlobalBinWatch(Entity<BinWatch>);

impl Global for GlobalBinWatch {}

impl BinWatch {
    /// Starts watching the Bin for the whole app. After `watching` and `file_ops` are set up.
    pub fn init(cx: &mut App) {
        let watch = cx.new(|cx| {
            let (sender, mut receiver) = futures::channel::mpsc::unbounded::<bool>();
            let delivery = cx.spawn(
                async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                    while let Some(stopped) = receiver.next().await {
                        let done = this.update(cx, |this, cx| {
                            if stopped {
                                this.watched.clear();
                            }
                            this.changed(cx);
                        });
                        if done.is_err() {
                            break;
                        }
                    }
                },
            );
            let on_files_changed =
                crate::file_ops::observe_changes(cx, |this: &mut Self, _, cx| this.changed(cx));
            let mut this = Self {
                full: false,
                looking: None,
                again: false,
                settle: None,
                watched: Vec::new(),
                watches: Vec::new(),
                sender,
                _delivery: delivery,
                _on_files_changed: on_files_changed,
            };
            this.look(cx);
            this
        });
        cx.set_global(GlobalBinWatch(watch));
    }

    /// The app-wide watch.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalBinWatch>().0.clone()
    }

    /// Whether the Bin holds anything, as last seen.
    pub fn is_full(cx: &App) -> bool {
        Self::global(cx).read(cx).full
    }

    /// A Bin page read the whole Bin: what it found is the latest word on whether it's empty.
    pub fn read_found(&mut self, has_items: bool, cx: &mut Context<Self>) {
        if self.full != has_items {
            self.full = has_items;
            cx.notify();
        }
    }

    /// Something changed in the Bin: look again once things settle.
    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.settle.is_some() {
            return;
        }
        self.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            crate::background::until_window(cx).await;
            if this
                .update(cx, |this, cx| {
                    this.settle = None;
                    this.look(cx);
                })
                .is_err()
            {
                log::debug!("the Recycle Bin changed after its watch closed");
            }
        }));
    }

    /// Takes a quick look at the Bin on a helper thread (or after the look running now).
    fn look(&mut self, cx: &mut Context<Self>) {
        if self.looking.is_some() {
            self.again = true;
            return;
        }
        let peek = cx.background_spawn(async { shile_platform::recycle_bin::peek() });
        self.looking = Some(cx.spawn(async move |this, cx| {
            let peek = peek.await;
            if this.update(cx, |this, cx| this.looked(peek, cx)).is_err() {
                log::debug!("the Recycle Bin was looked at after its watch closed");
            }
        }));
    }

    fn looked(&mut self, peek: BinPeek, cx: &mut Context<Self>) {
        self.looking = None;
        self.watch(peek.folders, cx);
        if self.full != peek.has_items {
            self.full = peek.has_items;
            cx.notify();
        }
        cx.emit(BinChanged);
        if std::mem::take(&mut self.again) {
            self.look(cx);
        }
    }

    /// Watches `folders` (the Bin's, one per drive), unless they're the ones already watched.
    fn watch(&mut self, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        if folders == self.watched {
            return;
        }
        self.watches = folders
            .iter()
            .filter_map(|folder| {
                let sender = self.sender.clone();
                // Any event (changes, an overflow, watching stopping) means "look again".
                watching::watch_local(folder.clone(), cx, move |event| {
                    let stopped = matches!(event, WatchEvent::Stopped(_));
                    if sender.unbounded_send(stopped).is_err() {
                        log::debug!("the Recycle Bin changed after its watch closed");
                    }
                })
            })
            .collect();
        self.watched = folders;
    }
}
