//! Copying and cutting files to the Windows clipboard, and reading them back to paste (Phase 3
//! task 6), app-wide. The folder view's keys are in `crate::explorer::copy_paste`.
//!
//! - [`put_files`] (Ctrl+C / Ctrl+X) and [`put_text`] (Copy path) write on a helper thread, in
//!   the format Explorer uses, so pasting works both ways with Explorer and other programs.
//! - [`read_files`] (Ctrl+V) reads them on a helper thread.
//! - **Cut items are drawn faded** until they're pasted or something else goes on the clipboard
//!   ([`CutItems`]), as in Explorer. The clipboard's change counter is checked twice a second
//!   while any are marked (a counter read, no waiting).
//! - [`after_paste`]: once cut items have all been moved, the clipboard is emptied (if nothing
//!   else changed it meanwhile), as Explorer does, so they can't be "moved" a second time.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Entity, Global, Subscription, Task, Window};
use shile_core::file_ops::paths;
use shile_platform::clipboard::{self, ClipboardError, ClipboardFiles};

use crate::file_ops::{self, notices::Notice};
use crate::strings::clipboard as text;

/// How often the clipboard's change counter is checked while cut items are marked.
const CHECK_EVERY: Duration = Duration::from_millis(500);

/// The items last cut to the clipboard by Shile, while they're still there.
#[derive(Clone, Default)]
pub struct CutItems {
    /// The clipboard's change counter once they were put there, and their paths (as
    /// [`paths::key`]s). `None` once pasted or replaced.
    marked: Option<(u32, Arc<HashSet<Vec<OsString>>>)>,
}

impl CutItems {
    /// The paths drawn faded, if any (cheap to keep for a whole redraw).
    pub fn marked(&self) -> Option<Arc<HashSet<Vec<OsString>>>> {
        self.marked.as_ref().map(|(_, keys)| keys.clone())
    }
}

/// Whether `path` is among `marked` (from [`CutItems::marked`]).
pub fn is_cut(marked: &HashSet<Vec<OsString>>, path: &Path) -> bool {
    marked.contains(&paths::key(path))
}

struct Clipboard {
    cut: Entity<CutItems>,
    /// Checks the change counter while items are marked.
    watch: Option<Task<()>>,
}

impl Global for Clipboard {}

/// Sets up the (empty) cut marks.
pub fn init(cx: &mut App) {
    let cut = cx.new(|_| CutItems::default());
    cx.set_global(Clipboard { cut, watch: None });
}

/// The cut marks, to read while drawing.
pub fn cut_items(cx: &App) -> Entity<CutItems> {
    cx.global::<Clipboard>().cut.clone()
}

/// Redraws a view whenever the cut marks change.
pub fn observe<V: 'static>(cx: &mut Context<V>) -> Subscription {
    let cut = cut_items(cx);
    cx.observe(&cut, |_, _, cx| cx.notify())
}

/// Puts `paths` on the clipboard, copied or `cut` (then drawn faded); says so in `window` if
/// the clipboard couldn't be used.
pub fn put_files(paths: Vec<PathBuf>, cut: bool, window: &mut Window, cx: &mut App) {
    let keys: HashSet<Vec<OsString>> = paths.iter().map(|p| paths::key(p)).collect();
    let writing = cx.background_spawn(async move { clipboard::put_files(&paths, cut) });
    let window = window.window_handle();
    cx.spawn(async move |cx| {
        let written = writing.await;
        cx.update(|cx| match written {
            Ok(sequence) if cut => mark(sequence, keys, cx),
            Ok(_) => unmark(cx),
            Err(e) => {
                let notice = couldnt(text::COULDNT_COPY, &e);
                let shown = window.update(cx, |_, window, cx| file_ops::tell(&notice, window, cx));
                if shown.is_err() {
                    log::debug!("the clipboard failed after its window closed: {e}");
                }
            }
        });
    })
    .detach();
}

/// Puts `content` on the clipboard as text, then shows `done` in `window` (or why it failed).
pub fn put_text(content: String, done: Notice, window: &mut Window, cx: &mut App) {
    let writing = cx.background_spawn(async move { clipboard::put_text(&content) });
    let window = window.window_handle();
    cx.spawn(async move |cx| {
        let notice = match writing.await {
            Ok(()) => done,
            Err(e) => couldnt(text::COULDNT_COPY, &e),
        };
        let shown = window.update(cx, |_, window, cx| file_ops::tell(&notice, window, cx));
        if shown.is_err() {
            log::debug!("text went on the clipboard after its window closed");
        }
    })
    .detach();
}

/// Reads the files on the clipboard, on a helper thread: `None` if it holds something else.
pub fn read_files(cx: &App) -> Task<Result<Option<ClipboardFiles>, ClipboardError>> {
    cx.background_spawn(async move { clipboard::files() })
}

/// What a failed read says.
pub fn couldnt_read(e: &ClipboardError) -> Notice {
    couldnt(text::COULDNT_PASTE, e)
}

/// After `files` were pasted: if they were cut and `all_moved`, the clipboard is emptied (unless
/// something else changed it since they were read) and their marks go.
pub fn after_paste(files: &ClipboardFiles, all_moved: bool, cx: &mut App) {
    if !files.cut || !all_moved {
        return;
    }
    let seen = files.sequence;
    let clearing = cx.background_spawn(async move { clipboard::clear_if_unchanged(seen) });
    cx.spawn(async move |cx| {
        match clearing.await {
            Ok(_) => {}
            Err(e) => log::warn!("could not empty the clipboard after a paste: {e}"),
        }
        // Whatever happened, the counter tells whether the marks still stand.
        cx.update(still_marked);
    })
    .detach();
}

fn couldnt(title: &str, e: &ClipboardError) -> Notice {
    Notice::warning(title.to_owned(), text::reason(e))
}

/// Marks `keys` as cut while the clipboard's counter stays at `sequence`.
fn mark(sequence: u32, keys: HashSet<Vec<OsString>>, cx: &mut App) {
    let cut = cut_items(cx);
    cut.update(cx, |cut, cx| {
        cut.marked = Some((sequence, Arc::new(keys)));
        cx.notify();
    });
    let watch = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(CHECK_EVERY).await;
            crate::background::until_window(cx).await;
            if !cx.update(still_marked) {
                break;
            }
        }
    });
    cx.global_mut::<Clipboard>().watch = Some(watch);
}

/// Takes the marks away if the clipboard has changed since they were made; whether any remain.
fn still_marked(cx: &mut App) -> bool {
    let cut = cut_items(cx);
    let Some((sequence, _)) = cut.read(cx).marked else {
        return false;
    };
    if clipboard::sequence() == sequence {
        return true;
    }
    unmark(cx);
    false
}

fn unmark(cx: &mut App) {
    let cut = cut_items(cx);
    cut.update(cx, |cut, cx| {
        if cut.marked.take().is_some() {
            cx.notify();
        }
    });
    // A watch that's running stops at its next check (nothing marked).
}
