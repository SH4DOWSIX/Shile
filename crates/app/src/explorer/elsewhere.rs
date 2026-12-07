//! Opening a folder in another program of Windows': a terminal (the right-click menus' "Open in
//! Terminal") or File Explorer ("Open in File Explorer", also in the command palette; always
//! Explorer, also while folders open with Shile). Off the UI thread; says so if it can't.

use std::path::PathBuf;

use gpui::{Context, Window};
use shile_platform::{shell_open, terminal};

use super::ExplorerView;
use crate::file_ops::{self, notices::Notice};
use crate::strings::context_menu::COULDNT_OPEN_TERMINAL;
use crate::strings::replace_explorer::COULDNT_OPEN_EXPLORER;

/// Opens a terminal in `folder`.
pub(super) fn open_terminal(folder: PathBuf, window: &mut Window, cx: &mut Context<ExplorerView>) {
    let start = move || terminal::open_in(&folder);
    run(COULDNT_OPEN_TERMINAL, start, window, cx);
}

/// Opens `folder` in File Explorer.
pub(super) fn open_explorer(folder: PathBuf, window: &mut Window, cx: &mut Context<ExplorerView>) {
    let owner = crate::shell::native_window(window);
    let start = move || {
        shell_open::open_in_explorer(&folder, owner).map_err(|e| format!("Windows said: {e}"))
    };
    run(COULDNT_OPEN_EXPLORER, start, window, cx);
}

impl ExplorerView {
    /// Opens the folder shown in File Explorer.
    pub(super) fn open_shown_in_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What's inside an archive isn't anywhere Explorer could show.
        if self.shows_folder() && !self.refuse_item_use(window, cx) {
            open_explorer(self.folder.path(), window, cx);
        }
    }
}

/// Runs `start` in the background; if it fails, shows why (a sentence without its full stop).
fn run(
    failed: &'static str,
    start: impl FnOnce() -> Result<(), String> + Send + 'static,
    window: &mut Window,
    cx: &mut Context<ExplorerView>,
) {
    let started = cx.background_executor().spawn(async move { start() });
    cx.spawn_in(window, async move |_, cx| {
        if let Err(why) = started.await {
            let notice = Notice::warning(failed.to_owned(), format!("{why}."));
            let told = cx.update(|window, cx| file_ops::tell(&notice, window, cx));
            if told.is_err() {
                log::debug!("the window closed before its notice: {failed}");
            }
        }
    })
    .detach();
}
