//! Restoring from the Recycle Bin (Phase 3 task 11b): the selected items, or every item shown
//! when none is selected, go back where they were deleted from.
//!
//! It's an ordinary file operation ([`crate::file_ops`]): planned and run on the worker (a card in
//! the corner if it takes a while), the "name already exists" question asked when a name there is
//! taken (Replace sends the item there to the Bin; never overwritten), a folder gone since made
//! again, and **one Ctrl+Z sends everything back to the Bin**. The page reads the Bin again by
//! itself once the items have left it ([`super::watch`]).

use gpui::{Context, Window};
use shile_core::file_ops::Request;
use shile_core::recycle_bin::Recycled;

use super::RecycleBinPage;
use crate::{file_ops, strings};

impl RecycleBinPage {
    /// What Restore would bring back now: the selected items, or every item shown when none is.
    fn to_restore(&self) -> Vec<Recycled> {
        if self.selection.count() > 0 {
            self.selection
                .rows()
                .filter_map(|row| self.rows.get(row).cloned())
                .collect()
        } else {
            self.rows.to_vec()
        }
    }

    /// Whether Restore can be used now: something to restore, and no restore or delete of this
    /// page's still running (its items are still listed until it's done).
    pub(super) fn can_restore(&self) -> bool {
        !self.rows.is_empty() && !self.busy
    }

    /// The Restore button's and menu entry's words ("Restore all", "Restore 3 items").
    pub(super) fn restore_label(&self) -> String {
        strings::recycle_bin::restore_label(
            self.selection.count(),
            self.rows.len(),
            self.filter.is_some(),
        )
    }

    /// Restores the selected items (every item shown when none is), asking about any name
    /// already taken where they go back to.
    pub fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_restore() {
            return;
        }
        let items = self.to_restore();
        if items.is_empty() {
            return;
        }
        let owner = crate::shell::native_window(window);
        let asker = file_ops::asking_in(window);
        let result = file_ops::perform_asking(Request::Restore { items }, owner, Some(asker), cx);
        self.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |page, cx| {
            // Gone only if the app is closing.
            let performed = result.await.ok();
            let heard = page.update_in(cx, |page, window, cx| {
                page.busy = false;
                cx.notify();
                if let Some(notice) = performed.as_ref().and_then(file_ops::Performed::notice) {
                    file_ops::tell(&notice, window, cx);
                }
            });
            if heard.is_err() {
                log::debug!("a restore finished after the Recycle Bin page closed");
            }
        })
        .detach();
    }
}
