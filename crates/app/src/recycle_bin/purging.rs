//! Deleting from the Recycle Bin for good (Phase 3 task 11c): the selected items (Del or
//! Shift+Del, or the right-click menu), or every item (Empty Recycle Bin, the strip's button at
//! the right, or the menu).
//!
//! **Always asked first** (rule S1), with the "delete for good?" question
//! ([`crate::explorer::delete_question::ask_in_bin`]): Cancel has the focus, so Enter deletes
//! nothing. Only the items the question listed are deleted: emptying never reaches something
//! another program sent to the Bin while the question was open (`shile_core::file_ops` plans
//! [`Request::Purge`] from exactly those items). Del with nothing selected does nothing: it never
//! means "everything".
//!
//! It's an ordinary file operation ([`crate::file_ops`]): run on the worker, a card in the corner
//! if it takes a while, failures reported. It can't be undone. The page reads the Bin again by
//! itself once the items have gone ([`super::watch`]).

use std::rc::Rc;

use gpui::{Context, Window};
use shile_core::file_ops::Request;
use shile_core::recycle_bin::Recycled;

use super::RecycleBinPage;
use crate::explorer::delete_question::{self, Answer};
use crate::file_ops;

impl RecycleBinPage {
    /// Whether the selected items can be deleted for good now.
    pub(super) fn can_delete_selected(&self) -> bool {
        self.selection.count() > 0 && !self.busy
    }

    /// Whether Empty Recycle Bin can be used now: something in the Bin, and nothing of this
    /// page's still running.
    pub(super) fn can_empty(&self) -> bool {
        !self.all.is_empty() && !self.busy
    }

    /// Del / Shift+Del: asks, then deletes the selected items for good.
    pub fn ask_delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_delete_selected() {
            return;
        }
        let items: Vec<Recycled> = self
            .selection
            .rows()
            .filter_map(|row| self.rows.get(row).cloned())
            .collect();
        self.ask(items, false, window, cx);
    }

    /// Empty Recycle Bin: asks, then deletes every item listed for good (those the filter hides
    /// too: it empties the Bin).
    pub fn ask_empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_empty() {
            return;
        }
        self.ask(self.all.clone(), true, window, cx);
    }

    /// Asks about `items`; deletes them only if "Delete permanently" / "Empty Recycle Bin" is
    /// chosen.
    fn ask(
        &mut self,
        items: Vec<Recycled>,
        emptying: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            return;
        }
        let entries = items.iter().map(|item| item.entry.clone()).collect();
        let page = cx.entity().downgrade();
        let on_answer: delete_question::OnAnswer = Rc::new(move |answer, window, cx| {
            // Only "Delete permanently" is offered here; anything else deletes nothing.
            if answer != Answer::DeleteForGood {
                return;
            }
            let items = items.clone();
            if page
                .update(cx, |page, cx| page.purge(items, window, cx))
                .is_err()
            {
                log::debug!("a delete from the Recycle Bin was answered after its page closed");
            }
        });
        delete_question::ask_in_bin(entries, emptying, on_answer, window, cx);
    }

    /// Deletes `items` from the Bin for good (only ever after the question was answered).
    fn purge(&mut self, items: Vec<Recycled>, window: &mut Window, cx: &mut Context<Self>) {
        let owner = crate::shell::native_window(window);
        let result = file_ops::perform(Request::Purge { items }, owner, cx);
        self.busy = true;
        self.selection.clear();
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
                log::debug!("a delete from the Recycle Bin finished after its page closed");
            }
        })
        .detach();
    }
}
