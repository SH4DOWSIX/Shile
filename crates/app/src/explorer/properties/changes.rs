//! What the Properties card changes (Phase 4 task 6b): **Unblock** for a file downloaded from the
//! internet, and the **Read-only** / **Hidden** ticks. Each goes through the file engine like any
//! other change (`crate::file_ops::perform`, planned and run on the worker, recorded for Ctrl+Z;
//! PLAN.md §3), never straight to the disk.
//!
//! While a change runs, the ticks and the button wait. Once it's done, the card reads the item
//! again; it stays on the item even if it has left the list (hidden while hidden items aren't
//! shown), until ↑ ↓ move on. Ctrl+Z and Ctrl+Y work while the card has the keyboard, and the card
//! reads the item again after any change to its folder (an undo from anywhere included).

use std::path::PathBuf;

use gpui::{AppContext as _, Context, Window};
use shile_core::file_ops::{Mark, Request};

use super::PropertiesCard;
use crate::file_ops::{self, ChangedFolders, Performed};

impl PropertiesCard {
    /// Unblocks the file shown.
    pub(super) fn unblock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.changeable_item() else {
            return;
        };
        let request = Request::Unblock {
            items: vec![item.clone()],
        };
        self.change(request, Some(item), window, cx);
    }

    /// Turns `mark` on or off for the item shown.
    pub(super) fn set_mark(
        &mut self,
        mark: Mark,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.changeable_item() else {
            return;
        };
        let request = Request::SetMark {
            items: vec![item],
            mark,
            on,
        };
        self.change(request, None, window, cx);
    }

    /// The item shown, if the card may change it now: nothing else running from the card, and
    /// not a drive (a drive's own marks aren't the user's to change here).
    fn changeable_item(&self) -> Option<PathBuf> {
        if self.changing {
            return None;
        }
        let gathered = self.gathered.as_ref()?;
        gathered.path.parent()?;
        gathered.entry()?;
        Some(gathered.path.clone())
    }

    /// Sends `request` to the engine and reads the item again once it's done. `unblocking`: the
    /// file being unblocked, which then says "Unblocked. Ctrl+Z blocks it again."
    fn change(
        &mut self,
        request: Request,
        unblocking: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(why) = file_ops::refusal(cx) {
            file_ops::tell(&file_ops::unavailable(why.to_owned()), window, cx);
            return;
        }
        self.changing = true;
        // Stay on this item, even if it leaves the list (hidden while hidden items aren't shown).
        self.pinned = true;
        cx.notify();
        let owner = crate::shell::native_window(window);
        let performed = file_ops::perform(request, owner, cx);
        let window_handle = window.window_handle();
        cx.spawn(async move |card, cx| {
            let performed = performed.await.ok();
            let notice = performed.as_ref().and_then(Performed::notice);
            let all_done = matches!(
                &performed,
                Some(Performed::Ran { report, .. }) if report.all_done()
            );
            let alive = card.update(cx, |card, cx| {
                card.changing = false;
                if all_done && unblocking.is_some() {
                    card.unblocked = unblocking;
                }
                card.refresh(cx);
            });
            if alive.is_err() {
                return;
            }
            if let Some(notice) = notice {
                let told = cx.update_window(window_handle, |_, window, cx| {
                    file_ops::tell(&notice, window, cx);
                });
                if told.is_err() {
                    log::debug!("a Properties change finished after its window closed");
                }
            }
        })
        .detach();
    }

    /// Something changed in some folders (here or anywhere in Shile, an undo included): if it's
    /// the item's folder, its marks and note are read again.
    pub(super) fn after_changes(&mut self, changed: &ChangedFolders, cx: &mut Context<Self>) {
        let touched = self
            .gathered
            .as_ref()
            .and_then(|g| g.path.parent())
            .is_some_and(|folder| changed.touched(folder));
        if touched {
            self.refresh(cx);
        }
    }

    /// Reads the item shown again.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(gathered) = self.gathered.as_ref() {
            gathered.refresh();
        }
        cx.notify();
    }

    /// Ctrl+Z / Ctrl+Y while the card has the keyboard: the same as anywhere in Shile.
    pub(super) fn undo(&mut self, undo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if undo {
            file_ops::undo(window, cx);
        } else {
            file_ops::redo(window, cx);
        }
    }
}
