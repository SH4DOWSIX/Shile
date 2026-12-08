//! Doing something in a folder once its listing is in, for the sidebar's right-click menu
//! ([`super::context_menu`]): Windows' Rename on a folder in the tree opens the folder above it,
//! selects the folder and opens its name field; New ▸ Folder opens the folder and starts a new
//! folder's naming row there. Both then work as they do in the list (undo, names already taken).
//! A right-click in a column view's side column moves to that folder, selects the item and opens
//! its menu there ([`super::column_view`]).
//!
//! Going elsewhere before the listing is in calls it off.

use std::path::PathBuf;

use futures::channel::oneshot;
use gpui::{Context, Window};
use shile_core::Location;
use shile_core::loader::Status;

use super::ExplorerView;
use crate::file_ops::{self, notices::Notice};
use crate::strings::context_menu as text;

/// What to do once the folder is listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Then {
    /// Rename this item (in the folder opened), selected as the listing arrives.
    Rename(PathBuf),
    /// Start a new folder's naming row.
    NewFolder,
    /// Open the right-click menu for this item (in the folder opened), selected as the listing
    /// arrives; `extended` (Shift held) adds Windows' extra entries.
    Menu { item: PathBuf, extended: bool },
}

impl ExplorerView {
    /// Shows `folder`, then does `then` once it's listed.
    pub(super) fn navigate_then(
        &mut self,
        folder: Location,
        then: Then,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let select = match &then {
            Then::Rename(item) | Then::Menu { item, .. } => item
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            Then::NewFolder => None,
        };
        // Shown afresh even if it's the folder already shown, so the listing comes in again.
        self.step_history(|h| h.navigate(folder).then_some(()));
        self.show_current(select, window, cx);
        let (send, listed) = oneshot::channel();
        self.when_listed = Some(send);
        cx.spawn_in(window, async move |view, cx| {
            // Dropped unsent when another folder is shown first.
            if listed.await.is_err() {
                return;
            }
            let heard = view.update_in(cx, |view, window, cx| view.listed_then(&then, window, cx));
            if heard.is_err() {
                log::debug!("a folder was listed after its view closed");
            }
        })
        .detach();
    }

    /// After the list changed: once the listing is in, whatever waits for it goes ahead.
    pub(super) fn listing_arrived(&mut self) {
        if self.contents.status() != &Status::Loading
            && let Some(send) = self.when_listed.take()
            && send.send(()).is_err()
        {
            log::debug!("nothing waited for the listing any more");
        }
    }

    fn listed_then(&mut self, then: &Then, window: &mut Window, cx: &mut Context<Self>) {
        match then {
            Then::NewFolder => self.start_creating(true, window, cx),
            Then::Rename(item) => {
                // Only the item asked about, never another the cursor happens to be on.
                let selected = self.paths_of(&self.selected_entries());
                if selected.as_slice() == std::slice::from_ref(item) {
                    self.start_rename(window, cx);
                } else {
                    file_ops::tell(&Notice::plain(text::NOT_FOUND_TO_RENAME), window, cx);
                }
            }
            Then::Menu { item, extended } => {
                // Gone meanwhile (or another item selected): no menu.
                let selected = self.paths_of(&self.selected_entries());
                if selected.as_slice() == std::slice::from_ref(item) {
                    self.selection_menu(*extended, window, cx);
                }
            }
        }
    }
}
