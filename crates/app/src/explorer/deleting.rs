//! Deleting the selected items (Phase 3 task 5).
//!
//! - **Del sends them to the Recycle Bin** without asking, as in Explorer; one Ctrl+Z brings them
//!   all back (rule S3). Where an item can't go to the Bin (a network folder, a drive without one,
//!   an item too big for it), Windows itself asks before deleting it for good (the engine asks it
//!   to warn), so Del never deletes anything permanently without a question (rule S1).
//! - **Shift+Del deletes them for good, after asking** ([`delete_question`]): the question lists
//!   them and what's inside, and can send them to the Recycle Bin instead. Nothing is deleted
//!   unless "Delete permanently" is chosen; this can't be undone.
//!
//! Both go through the app's file operations ([`crate::file_ops`]), done on the worker. The
//! selection moves on to the item that slides into the deleted ones' place
//! ([`Selection::after_removing`](shile_core::selection::Selection::after_removing)), so Del
//! pressed again deletes the next item, as in Explorer. The list catches up by itself (live
//! updates, or re-reading folders that aren't watched once the change is done).

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Context, Div, InteractiveElement as _, ScrollStrategy, Stateful, Window};
use shile_core::Entry;
use shile_core::file_ops::Request;

use super::ExplorerView;
use super::delete_question;
use crate::file_ops::notices::Notice;
use crate::file_ops::{self, Performed};
use crate::keymap;
use crate::strings::file_ops as text;

/// Adds Del and Shift+Del to the folder view's element (only while a folder shows).
pub(super) fn listen(view: Stateful<Div>, cx: &mut Context<ExplorerView>) -> Stateful<Div> {
    view.on_action(cx.listener(|v, _: &keymap::DeleteSelected, w, cx| {
        v.recycle_selected(w, cx);
    }))
    .on_action(cx.listener(|v, _: &keymap::DeleteForGood, w, cx| {
        v.ask_delete_for_good(w, cx);
    }))
}

impl ExplorerView {
    /// Del: sends the selected items to the Recycle Bin (no question; Ctrl+Z brings them back).
    pub(super) fn recycle_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(items) = self.items_to_delete(window, cx) {
            let paths = self.paths_of(&items);
            self.move_selection_on(cx);
            self.remove(Request::Recycle { items: paths }, window, cx);
        }
    }

    /// The selected items, if they can be deleted from here; `None` (after saying why, where it
    /// isn't plain) if not.
    fn items_to_delete(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Vec<Entry>> {
        // While a name is typed, Del belongs to the field (it never gets here, but be sure).
        if !self.shows_list() || self.renaming_typing() || self.creating_typing() {
            return None;
        }
        // A computer's list of shared folders: shares aren't items that can be deleted.
        if self.folder.is_server() {
            file_ops::tell(&Notice::plain(text::CANT_DELETE_HERE), window, cx);
            return None;
        }
        if self.refuse_item_change(window, cx) {
            return None;
        }
        let items = self.selected_entries();
        (!items.is_empty()).then_some(items)
    }

    pub(super) fn selected_entries(&self) -> Vec<Entry> {
        self.selection
            .rows()
            .filter_map(|row| self.rows.get(row).cloned())
            .collect()
    }

    pub(super) fn paths_of(&self, items: &[Entry]) -> Vec<PathBuf> {
        let folder = self.folder.path();
        items.iter().map(|e| e.path_in(&folder)).collect()
    }

    /// Shift+Del: asks first; deletes for good only if the user says so.
    fn ask_delete_for_good(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(items) = self.items_to_delete(window, cx) else {
            return;
        };
        // The items asked about, exactly: whatever happens to the list meanwhile.
        let paths = self.paths_of(&items);
        let view = cx.entity().downgrade();
        let on_answer: delete_question::OnAnswer = Rc::new(move |answer, window, cx| {
            let paths = paths.clone();
            let heard = view.update(cx, |v, cx| {
                // The selection moves on only if it's still those items (the folder may have
                // changed while the question was open).
                if v.paths_of(&v.selected_entries()) == paths {
                    v.move_selection_on(cx);
                }
                v.remove(delete_question::request(answer, paths), window, cx);
            });
            if heard.is_err() {
                log::debug!("a delete was answered after its view closed");
            }
        });
        delete_question::ask(self.folder.path(), items, on_answer, window, cx);
    }

    /// Selects the item that slides into the selected ones' place once they're deleted.
    fn move_selection_on(&mut self, cx: &gpui::App) {
        match self.selection.after_removing(self.rows.len()) {
            Some(next) => {
                self.selection.click(next);
                self.reveal_row(next, ScrollStrategy::Nearest, cx);
            }
            None => self.selection.clear(),
        }
    }

    /// Runs a delete (`Request::Recycle`, or `Request::Delete` only ever after the question
    /// was answered) and says what went wrong, if anything.
    pub(super) fn remove(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let owner = crate::shell::native_window(window);
        let result = file_ops::perform(request, owner, cx);
        cx.spawn_in(window, async move |view, cx| {
            // Gone only if the app is closing.
            let Ok(performed) = result.await else {
                return;
            };
            let heard = view.update_in(cx, |_, window, cx| deleted(&performed, window, cx));
            if heard.is_err() {
                log::debug!("a delete finished after its view closed");
            }
        })
        .detach();
    }
}

/// A delete is over: says what went wrong, if anything (one that worked says nothing).
fn deleted(performed: &Performed, window: &mut Window, cx: &mut Context<ExplorerView>) {
    if let Some(notice) = performed.notice() {
        file_ops::tell(&notice, window, cx);
    }
}
