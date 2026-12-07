//! Reading the Recycle Bin for its page, on a helper thread, and again whenever it changes (told
//! by the app-wide [`super::watch::BinWatch`]) or F5 is pressed.
//!
//! Each read gets a number; a read that finishes after a newer one started is dropped.

use std::path::PathBuf;

use gpui::{AppContext as _, Context, Subscription, Task};
use shile_platform::recycle_bin::BinContents;

use super::RecycleBinPage;
use super::watch::{BinChanged, BinWatch};

/// A page's reading state.
pub(super) struct Reading {
    /// The newest read's number; results of older ones are dropped.
    generation: u64,
    /// The read running now, if any (dropping it stops waiting for it).
    running: Option<Task<()>>,
    _on_bin_changed: Subscription,
}

/// The reading state for a page: it reads again whenever the Bin changes.
pub(super) fn connect(cx: &mut Context<RecycleBinPage>) -> Reading {
    let on_bin_changed = cx.subscribe(&BinWatch::global(cx), |page, _, _: &BinChanged, cx| {
        page.reread(cx);
    });
    Reading {
        generation: 0,
        running: None,
        _on_bin_changed: on_bin_changed,
    }
}

impl RecycleBinPage {
    /// Reads the Bin again (F5, or after it changed), keeping what's on screen until the new
    /// contents arrive.
    pub fn reread(&mut self, cx: &mut Context<Self>) {
        self.reading.generation += 1;
        let generation = self.reading.generation;
        let read = cx.background_spawn(async { shile_platform::recycle_bin::read() });
        self.reading.running = Some(cx.spawn(async move |page, cx| {
            let contents = read.await;
            if page
                .update(cx, |page, cx| page.read_done(generation, contents, cx))
                .is_err()
            {
                log::debug!("the Recycle Bin was read after its page closed");
            }
        }));
    }

    /// A read finished: shows what it found (unless a newer read has started).
    fn read_done(&mut self, generation: u64, contents: BinContents, cx: &mut Context<Self>) {
        if generation != self.reading.generation {
            return;
        }
        self.reading.running = None;
        self.read_once = true;
        self.unreadable = contents
            .failures
            .iter()
            .filter_map(|(folder, _)| folder.ancestors().last().map(PathBuf::from))
            .collect();
        // Every drive read: the sidebar button's empty / full icon follows what was found.
        if self.unreadable.is_empty() {
            let has_items = !contents.items.is_empty();
            BinWatch::global(cx).update(cx, |watch, cx| watch.read_found(has_items, cx));
        }
        let old = self.rows.clone();
        self.all = contents.items;
        self.order.sort(&mut self.all);
        self.recompute_rows(&old);
        cx.notify();
    }
}
