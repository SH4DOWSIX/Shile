//! Opening what's in the list: a folder opens in place (or, middle-clicked, in a new tab); a file
//! opens with its program on a helper thread ([`crate::opener`]); a shortcut to a folder opens
//! that folder here. A file packed in an archive is taken out first ([`super::taking_out`]).

use gpui::{Context, Window};
use gpui_component::{WindowExt as _, notification::Notification};
use shile_core::{Entry, Location};

use super::{ExplorerEvent, ExplorerView};
use crate::{archives, opener, strings};

impl ExplorerView {
    /// Opens the row's folder in a new tab (middle-click, Ctrl+Enter), an archive too; other
    /// files are ignored.
    pub(super) fn open_row_in_new_tab(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.rows.get(row) else {
            return;
        };
        let path = entry.path_in(&self.folder.path());
        let place = if entry.opens_as_folder() {
            entry.location_in(&self.folder)
        } else {
            archives::opens_at(&path)
        };
        if let Some(child) = place {
            cx.emit(ExplorerEvent::OpenInNewTab(child.into()));
        }
    }

    /// Opens a row: folders (and links to folders) open in place; files open with their program
    /// on a helper thread (see [`crate::opener`]).
    pub(super) fn open_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.rows.get(row).cloned() {
            self.open_entry(&entry, window, cx);
        }
    }

    /// Opens an item of the folder shown, as a double-click would.
    pub(super) fn open_entry(
        &mut self,
        entry: &Entry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = entry.path_in(&self.folder.path());
        if entry.opens_as_folder() {
            if !archives::is_packed(&path) {
                archives::note_real_folder(&path);
            }
            match entry.location_in(&self.folder) {
                Some(child) => self.navigate(child, window, cx),
                // Its name can't be held exactly as text, which places are built from.
                None => window.push_notification(
                    Notification::warning(strings::open_failed(
                        &entry.name,
                        strings::NAME_NOT_READABLE,
                    ))
                    .title(strings::OPEN_FAILED_TITLE),
                    cx,
                ),
            }
            return;
        }
        let name = entry.name.clone();
        if self.items_in_archive() {
            self.open_packed(&path, name, window, cx);
            return;
        }
        self.open_file(path, name, window, cx);
    }

    /// Opens the file at `path` (called `name`) with its program, on a helper thread (see
    /// [`crate::opener`]). A shortcut to a folder opens that folder here instead, and an archive
    /// opens here like a folder ([`crate::archives`]).
    pub(super) fn open_file(
        &mut self,
        path: std::path::PathBuf,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(archive) = archives::opens_at(&path) {
            self.navigate(archive, window, cx);
            return;
        }
        let outcome = opener::open(path.clone(), crate::shell::native_window(window));
        cx.spawn_in(window, async move |view, cx| {
            let Ok(outcome) = outcome.await else {
                return;
            };
            let shown = view.update_in(cx, |view, window, cx| match outcome {
                opener::Outcome::Launched => crate::opened::opened_file(&path, cx),
                opener::Outcome::Folder(target) => {
                    match target.to_str().map(|t| Location::parse(t, None)) {
                        Some(Ok(location)) => view.navigate(location, window, cx),
                        _ => log::warn!("shortcut target {} isn't a usable path", target.display()),
                    }
                }
                opener::Outcome::Failed(reason) => window.push_notification(
                    Notification::warning(strings::open_failed(&name, &reason))
                        .title(strings::OPEN_FAILED_TITLE),
                    cx,
                ),
            });
            if shown.is_err() {
                log::debug!("a file finished opening after its view closed");
            }
        })
        .detach();
    }
}
