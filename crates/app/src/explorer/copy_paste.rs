//! Copy, cut and paste in the folder view (Phase 3 task 6), shared with Explorer and other
//! programs through the Windows clipboard ([`crate::clipboard`]).
//!
//! - **Ctrl+C / Ctrl+X** put the selected items on the clipboard, copied or cut. Cut items are
//!   drawn faded until they're pasted or something else goes on the clipboard. Nothing changes on
//!   disk until they're pasted. Items packed in an archive can be copied, not cut; they're taken
//!   out first ([`super::taking_out`]).
//! - **Ctrl+V** copies (or, for cut items, moves) what's on the clipboard into the folder shown,
//!   as one change that one Ctrl+Z takes back. Pasted into the folder it came from, a copy is
//!   called "name - Copy", as in Explorer. Names already taken are asked about first
//!   ([`super::clash_question`]: replace, keep both, skip, or merge two folders); cancelling it
//!   changes nothing. Once pasted, the new items are selected (a merged folder, not what went
//!   into it). After cut items have all been moved the clipboard is emptied, as Explorer does.
//! - **Ctrl+Shift+C** (Copy path) puts the selected items' full paths on the clipboard as text,
//!   each in quotes on its own line, as Explorer's "Copy as path" does; with nothing selected,
//!   the folder's own path.
//!
//! Windows' own progress window is off: a paste still going after a second gets a card in the
//! window's corner instead (the operations panel, [`crate::operations`]).

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use gpui::{AsyncApp, Context, Div, InteractiveElement as _, ScrollStrategy, Stateful, Window};
use shile_core::drop_effect::Effect;
use shile_core::file_ops::{Outcome, Request, paths};
use shile_core::loader::Status;
use shile_platform::clipboard::ClipboardFiles;

use super::ExplorerView;
use crate::clipboard;
use crate::file_ops::notices::Notice;
use crate::file_ops::{self, Performed};
use crate::keymap;
use crate::strings::clipboard as text;

/// Items pasted into a folder (or just renamed there), to select once they're listed.
pub(super) struct Pasted {
    /// The folder they went into.
    folder: PathBuf,
    /// Their real names, as [`paths::part`] gives them.
    names: HashSet<OsString>,
    /// The listing's generation when the paste finished: a complete listing newer than this
    /// that still lacks some of them won't get them (removed meanwhile, say).
    finished_at: u64,
}

/// Adds Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+Shift+C to the folder view's element (only while a
/// folder shows).
pub(super) fn listen(view: Stateful<Div>, cx: &mut Context<ExplorerView>) -> Stateful<Div> {
    view.on_action(cx.listener(|v, _: &keymap::CopySelected, w, cx| {
        v.put_selection(false, w, cx);
    }))
    .on_action(cx.listener(|v, _: &keymap::CutSelected, w, cx| {
        v.put_selection(true, w, cx);
    }))
    .on_action(cx.listener(|v, _: &keymap::PasteHere, w, cx| v.paste(w, cx)))
    .on_action(cx.listener(|v, _: &keymap::CopyPath, w, cx| v.copy_path(w, cx)))
}

impl ExplorerView {
    /// Whether the clipboard keys work here; says why not where it isn't plain.
    fn clipboard_usable(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // While a name is typed, the field has the keys (it never gets here, but be sure).
        if !self.shows_list() || self.renaming_typing() || self.creating_typing() {
            return false;
        }
        // A computer's list of shared folders: shares aren't items to copy or paste into.
        if self.folder.is_server() {
            file_ops::tell(&Notice::plain(text::CANT_COPY_HERE), window, cx);
            return false;
        }
        true
    }

    /// Ctrl+C / Ctrl+X: the selected items onto the clipboard.
    pub(super) fn put_selection(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.clipboard_usable(window, cx) {
            return;
        }
        let items = self.selected_entries();
        if items.is_empty() || (cut && self.refuse_item_change(window, cx)) {
            return;
        }
        if self.items_in_archive() {
            self.copy_packed(window, cx);
            return;
        }
        let paths = self.paths_of(&items);
        clipboard::put_files(paths, cut, window, cx);
    }

    /// Ctrl+Shift+C: the selected items' paths (or the folder's) onto the clipboard as text.
    pub(super) fn copy_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_list() || self.renaming_typing() || self.creating_typing() {
            return;
        }
        let items = self.selected_entries();
        let paths = if items.is_empty() {
            // A tag's items, or a search's from the Home page, have no folder of their own.
            if !self.shows_folder() {
                return;
            }
            vec![self.folder.path()]
        } else {
            self.paths_of(&items)
        };
        copy_paths(&paths, window, cx);
    }

    /// Ctrl+V: reads the clipboard (on a helper thread), then pastes what's on it here.
    pub(super) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_folder() {
            file_ops::tell(
                &Notice::plain(crate::strings::tags::NOT_A_FOLDER),
                window,
                cx,
            );
            return;
        }
        // The folder shown when Ctrl+V was pressed, whatever happens meanwhile.
        let dest = self.folder.path();
        self.paste_into(dest, window, cx);
    }

    /// Pastes what's on the clipboard into `dest` (the folder shown, or a folder in it: the
    /// right-click menu's Paste on a folder).
    pub(super) fn paste_into(
        &mut self,
        dest: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.clipboard_usable(window, cx) && !self.refuse_change(window, cx) {
            self.read_and_paste(dest, window, cx);
        }
    }

    /// Reads the clipboard (on a helper thread), then pastes what's on it into `dest` (which
    /// the caller has checked can take it: the sidebar's Paste goes into a folder not shown).
    pub(super) fn read_and_paste(
        &mut self,
        dest: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reading = clipboard::read_files(cx);
        cx.spawn_in(window, async move |view, cx| {
            let read = reading.await;
            let heard = view.update_in(cx, |v, window, cx| match read {
                Ok(Some(files)) if !files.paths.is_empty() => {
                    v.paste_files(files, dest, window, cx)
                }
                Ok(_) => file_ops::tell(&Notice::plain(text::NOTHING_TO_PASTE), window, cx),
                Err(e) => file_ops::tell(&clipboard::couldnt_read(&e), window, cx),
            });
            if heard.is_err() {
                log::debug!("the clipboard was read after its view closed");
            }
        })
        .detach();
    }

    /// Copies (or moves, if they were cut) `files` into `dest`.
    fn paste_files(
        &mut self,
        files: ClipboardFiles,
        dest: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let effect = if files.cut {
            Effect::Move
        } else {
            Effect::Copy
        };
        let sources = files.paths.clone();
        self.bring_in(effect, sources, dest, Some(files), window, cx);
    }

    /// Copies, moves or makes shortcuts to (`effect`) `sources` in `dest`, asking about names
    /// already taken, as one change one Ctrl+Z takes back; then selects what arrived, once listed
    /// (if `dest` still shows). `clipboard`: the clipboard files this is a paste of (emptied
    /// after a complete move). Paste and drag and drop ([`crate::drag_drop`]) both come here.
    /// Items stored in the Recycle Bin (cut there) are restored into `dest` instead
    /// ([`crate::recycle_bin::request_bringing_in`]).
    pub(crate) fn bring_in(
        &mut self,
        effect: Effect,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        clipboard: Option<ClipboardFiles>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Items cut in the Recycle Bin are restored here instead (their records read first).
        let making = crate::recycle_bin::request_bringing_in(effect, sources, dest.clone(), cx);
        cx.spawn_in(window, async move |view, cx| {
            let made = making.await;
            let heard = view.update_in(cx, |v, window, cx| match made {
                Ok(Some(request)) => v.perform_bringing_in(request, dest, clipboard, window, cx),
                Ok(None) => {}
                Err(notice) => file_ops::tell(&notice, window, cx),
            });
            if heard.is_err() {
                log::debug!("a paste was ready after its view closed");
            }
        })
        .detach();
    }

    /// Carries out `request` (a paste or drop into `dest`), then selects what arrived.
    fn perform_bringing_in(
        &mut self,
        request: Request,
        dest: PathBuf,
        clipboard: Option<ClipboardFiles>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = crate::shell::native_window(window);
        // One that takes a moment gets a card in the corner (`crate::operations`).
        let asker = file_ops::asking_in(window);
        let result = file_ops::perform_asking(request, owner, Some(asker), cx);
        cx.spawn_in(window, async move |view, cx| {
            // Gone only if the app is closing.
            let Ok(performed) = result.await else {
                return;
            };
            // Also once the view has closed: cut items that were moved mustn't stay there.
            if let (Some(files), Performed::Ran { report, .. }) = (&clipboard, &performed) {
                AsyncApp::update(cx, |cx| {
                    clipboard::after_paste(files, report.all_done(), cx);
                });
            }
            let heard = view.update_in(cx, |v, window, cx| {
                v.pasted(&performed, dest, window, cx);
            });
            if heard.is_err() {
                log::debug!("a paste finished after its view closed");
            }
        })
        .detach();
    }

    /// A paste (or drop) is over: says what went wrong, if anything; selects the new items once
    /// they're listed. Also what the tray brought here ([`crate::tray`]).
    pub(crate) fn pasted(
        &mut self,
        performed: &Performed,
        dest: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(notice) = performed.notice() {
            file_ops::tell(&notice, window, cx);
        }
        let Performed::Ran { report, .. } = performed else {
            return;
        };
        let names: HashSet<OsString> = report
            .outcomes
            .iter()
            .filter_map(|o| match o {
                // An item merged into a folder: the folder here is what's selected.
                Outcome::Done(path) => name_in(path, &dest).map(paths::part),
                _ => None,
            })
            .collect();
        self.select_once_listed(dest, names, cx);
    }

    /// Selects the items with these `names` (as [`paths::part`] gives them) in `folder` once
    /// they're listed, if that's the folder shown: what a paste, a drop or a batch rename made.
    pub(super) fn select_once_listed(
        &mut self,
        folder: PathBuf,
        names: HashSet<OsString>,
        cx: &mut Context<Self>,
    ) {
        if names.is_empty() {
            return;
        }
        self.pasted = Some(Pasted {
            folder,
            names,
            finished_at: self.contents.generation(),
        });
        self.paste_landed(cx);
        cx.notify();
    }

    /// After the list changed: once every pasted item is listed (or a complete listing newer
    /// than the paste is in), the ones there are selected. Lets go if another folder shows.
    pub(super) fn paste_landed(&mut self, cx: &gpui::App) {
        let Some(pasted) = &self.pasted else {
            return;
        };
        if !self.shows_folder() || !paths::same(&pasted.folder, &self.folder.path()) {
            self.pasted = None;
            return;
        }
        let listed = self
            .contents
            .entries()
            .iter()
            .filter(|e| pasted.names.contains(&paths::part(&e.real_name())))
            .count();
        let complete = self.contents.generation() > pasted.finished_at
            && self.contents.status() == &Status::Ready
            && self.contents.is_settled();
        if listed < pasted.names.len() && !complete {
            return;
        }
        if let Some(first) = self.selection.select_real_names(&self.rows, &pasted.names) {
            self.reveal_row(first, ScrollStrategy::Nearest, cx);
        }
        self.pasted = None;
    }
}

/// The name, in `folder`, of the item at `path` or of the folder there that holds it.
pub(super) fn name_in<'p>(path: &'p Path, folder: &Path) -> Option<&'p std::ffi::OsStr> {
    path.ancestors()
        .find(|a| a.parent().is_some_and(|p| paths::same(p, folder)))
        .and_then(Path::file_name)
}

/// The paths as Explorer's "Copy as path" writes them: each in quotes, one per line.
fn as_path_text(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| format!("\"{}\"", p.display()))
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// A path's last part as shown (the whole path for a drive or share root).
fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Puts `paths` on the clipboard as text, saying so (Copy path, and Windows' Copy as path).
pub(super) fn copy_paths(paths: &[PathBuf], window: &mut Window, cx: &mut gpui::App) {
    let one = match paths {
        [only] => Some(display_name(only)),
        _ => None,
    };
    let done = Notice::info(text::copied_paths(one.as_deref(), paths.len()));
    clipboard::put_text(as_path_text(paths), done, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_written_as_explorer_writes_them() {
        let paths = [
            PathBuf::from(r"C:\sandbox\a.txt"),
            PathBuf::from(r"C:\sandbox\my folder"),
        ];
        assert_eq!(
            as_path_text(&paths),
            "\"C:\\sandbox\\a.txt\"\r\n\"C:\\sandbox\\my folder\""
        );
        assert_eq!(display_name(Path::new(r"C:\")), r"C:\");
        assert_eq!(display_name(Path::new(r"C:\sandbox")), "sandbox");
    }

    #[test]
    fn merged_items_select_their_folder() {
        let dest = Path::new(r"C:\dest");
        let name = |p: &str| name_in(Path::new(p), dest).map(|n| n.to_string_lossy().into_owned());
        assert_eq!(name(r"C:\dest\a.txt").as_deref(), Some("a.txt"));
        assert_eq!(
            name(r"C:\DEST\photos\inner\x.jpg").as_deref(),
            Some("photos")
        );
        assert_eq!(name(r"C:\elsewhere\x.jpg"), None);
    }
}
