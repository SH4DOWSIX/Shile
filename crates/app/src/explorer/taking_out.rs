//! Opening, copying (Ctrl+C) and dragging items packed in the archive shown (Phase 6 task 2b-2):
//! they're taken out first ([`crate::archives::take_out`]), with a card in the corner if that takes a
//! moment, and asking for the password of a locked archive.
//!
//! - **Opened** files are read-only copies; the first time, a notice says so. Programs and scripts
//!   aren't opened from inside an archive: they'd miss the files packed beside them.
//! - **Copied** items go on the clipboard once they're unpacked, unless something else was copied
//!   meanwhile. Pasting (here, in Explorer, anywhere) then works as for any files.
//! - **Dragged** items have to be there before Windows' drag can start. If the button came up before
//!   that, a notice says they can be dragged now: what was taken out is kept.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui::{AsyncWindowContext, Context, Window};
use gpui_component::{WindowExt as _, notification::Notification};
use parking_lot::Mutex;
use shile_core::archive::{Inside, is_program};

use super::{ExplorerView, extracting, password_question};
use crate::archives::extract::Trouble;
use crate::archives::take_out::{self, For, Found};
use crate::archives::{self, password};
use crate::drag_drop::outgoing::Dragged;
use crate::file_ops::{self, notices::Notice};
use crate::operations::{Before, Kept, run_alone};
use crate::strings::archives as text;
use crate::{clipboard, opener, strings};

/// Taking out that went on longer than this says when it's done: the user may have looked away.
const A_WHILE: Duration = Duration::from_secs(1);

/// What to do with the items once they're out.
#[derive(Clone, Debug)]
enum Then {
    /// Open the one file, called this.
    Open(String),
    /// Put them on the clipboard, if its change counter is still this.
    Copy(u32),
    /// Hand them to the drag that waits for them, or say they can be dragged now.
    Drag,
}

/// What to take out, and what for.
#[derive(Clone, Debug)]
struct Errand {
    from: Inside,
    /// Places inside the archive.
    items: Vec<PathBuf>,
    then: Then,
}

/// Where the items are once they're out, or why they aren't.
type Went = Result<Vec<PathBuf>, Trouble>;

/// A drag waiting for its items.
type Waiting = Option<oneshot::Sender<Vec<PathBuf>>>;

impl ExplorerView {
    /// Opens a copy of the file at `path`, called `name`, packed in the archive shown.
    pub(super) fn open_packed(
        &mut self,
        path: &std::path::Path,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_program(&name) {
            file_ops::tell(&Notice::plain(text::PROGRAM), window, cx);
            return;
        }
        if let Some(at) = archives::split(path) {
            let items = vec![at.inner.clone()];
            let then = Then::Open(name);
            self.take_out(
                Errand {
                    from: at,
                    items,
                    then,
                },
                None,
                window,
                cx,
            );
        }
    }

    /// Ctrl+C on items packed in the archive shown.
    pub(super) fn copy_packed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then = Then::Copy(shile_platform::clipboard::sequence());
        if let Some(errand) = self.errand(then) {
            self.take_out(errand, None, window, cx);
        }
    }

    /// A drag of the selected items, packed in the archive shown, is starting.
    pub(super) fn drag_packed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Dragged> {
        let errand = self.errand(Then::Drag)?;
        let (send, out) = oneshot::channel();
        self.take_out(errand, Some(send), window, cx);
        Some(Dragged::Packed(out))
    }

    /// Taking out the selected items.
    fn errand(&self, then: Then) -> Option<Errand> {
        let items = self.chosen_in_archive();
        let from = archives::split(&self.folder.path())?;
        (!items.is_empty()).then_some(Errand { from, items, then })
    }

    /// Takes the items out on helper threads, then does what they're wanted for.
    fn take_out(
        &mut self,
        errand: Errand,
        waiting: Waiting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let started = Instant::now();
        cx.spawn_in(window, async move |view, cx| {
            let Some(went) = bring_out(&errand, cx).await else {
                return;
            };
            let took = started.elapsed();
            let heard = view.update_in(cx, |v, window, cx| match went {
                Ok(paths) => v.taken_out(errand, paths, waiting, took, window, cx),
                Err(Trouble::Password { wrong }) => v.ask_to_take_out(errand, wrong, window, cx),
                Err(why) => {
                    if let Some(notice) = extracting::notice(&why) {
                        file_ops::tell(&notice, window, cx);
                    }
                }
            });
            if heard.is_err() {
                log::debug!("items were taken out after their view closed");
            }
        })
        .detach();
    }

    /// Asks for the archive's password, then tries again with it.
    fn ask_to_take_out(
        &self,
        errand: Errand,
        wrong: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let archive = errand.from.archive.clone();
        let view = cx.entity().downgrade();
        password_question::ask(
            &extracting::file_name(&archive),
            wrong,
            move |typed, window, cx| {
                password::keep(&archive, typed);
                let mut errand = errand.clone();
                // The password itself may have been copied from somewhere.
                if let Then::Copy(seen) = &mut errand.then {
                    *seen = shile_platform::clipboard::sequence();
                }
                // A drag is over by now: it's told that the items can be dragged.
                let tried = view.update(cx, |v, cx| v.take_out(errand, None, window, cx));
                if tried.is_err() {
                    log::debug!("a password was typed after its view closed");
                }
            },
            window,
            cx,
        );
    }

    /// The items are out, at `paths`.
    fn taken_out(
        &mut self,
        errand: Errand,
        paths: Vec<PathBuf>,
        waiting: Waiting,
        took: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (errand.then, waiting) {
            (Then::Open(name), _) => {
                if let Some(path) = paths.into_iter().next() {
                    open_copy(path, name, window, cx);
                }
            }
            (Then::Copy(seen), _) => {
                if shile_platform::clipboard::sequence() != seen {
                    file_ops::tell(&Notice::plain(text::COPIED_ELSE), window, cx);
                    return;
                }
                clipboard::put_files(paths, false, window, cx);
                if took > A_WHILE {
                    file_ops::tell(&Notice::info(text::READY_TO_PASTE.to_owned()), window, cx);
                }
            }
            // It says so itself if the button came up meanwhile.
            (Then::Drag, Some(waiting)) => {
                if waiting.send(paths).is_err() {
                    log::debug!("a drag ended before its items were out");
                }
            }
            (Then::Drag, None) => {
                file_ops::tell(&Notice::info(text::READY_TO_DRAG.to_owned()), window, cx);
            }
        }
    }
}

/// Gets `errand`'s items out: where they are, or why not. `None` if Shile is closing.
async fn bring_out(errand: &Errand, cx: &mut AsyncWindowContext) -> Option<Went> {
    let purpose = match errand.then {
        Then::Open(_) => For::Opening,
        Then::Copy(_) | Then::Drag => For::Carrying,
    };
    let (send, found) = oneshot::channel();
    let (from, items) = (errand.from.clone(), errand.items.clone());
    let spawned = std::thread::Builder::new()
        .name("take-out".to_owned())
        .spawn(move || drop(send.send(take_out::find(&from, &items, purpose))));
    if let Err(e) = spawned {
        log::error!("could not start taking items out: {e}");
    }
    let packed = match found.await.ok()? {
        Err(why) => return Some(Err(why)),
        Ok(Found::Already(paths)) => return Some(Ok(paths)),
        Ok(Found::Packed(packed)) => packed,
    };
    let went: Arc<Mutex<Option<Went>>> = Arc::default();
    let request = packed.request();
    let before = Before {
        total: Some(packed.total()),
        work: Box::new({
            let went = went.clone();
            move |tracker| {
                let result = packed.unpack(tracker);
                let done = result.is_ok();
                *went.lock() = Some(result);
                done.then(|| Box::new(()) as Kept)
            }
        }),
    };
    let working = cx.update(|_, cx| run_alone(&request, before, cx)).ok()?;
    if working.await.is_err() {
        return Some(Err(Trouble::Stopped));
    }
    let went = went.lock().take();
    Some(went.unwrap_or(Err(Trouble::Stopped)))
}

/// Opens the copy at `path` with its program; says once that it's only a copy.
fn open_copy(path: PathBuf, name: String, window: &mut Window, cx: &mut Context<ExplorerView>) {
    static SAID: AtomicBool = AtomicBool::new(false);
    let outcome = opener::open(path, crate::shell::native_window(window));
    cx.spawn_in(window, async move |view, cx| {
        let Ok(outcome) = outcome.await else { return };
        let shown = view.update_in(cx, |_, window, cx| match outcome {
            opener::Outcome::Failed(reason) => window.push_notification(
                Notification::warning(strings::open_failed(&name, &reason))
                    .title(strings::OPEN_FAILED_TITLE),
                cx,
            ),
            // (Shortcuts, the only ones that lead to a folder, aren't opened from an archive.)
            opener::Outcome::Launched | opener::Outcome::Folder(_) => {
                if !SAID.swap(true, Ordering::Relaxed) {
                    file_ops::tell(&Notice::info(text::opened_copy(&name)), window, cx);
                }
            }
        });
        if shown.is_err() {
            log::debug!("a packed file finished opening after its view closed");
        }
    })
    .detach();
}
