//! Extracting from the archive shown (Phase 6 task 2b; [`crate::archives::extract`] does the work):
//! the strip's "Extract all ▾" (or "Extract 2 selected ▾") button and its menu of where to, the
//! password question for locked ones, and showing what arrived.
//!
//! "All" is the whole archive, whichever of its folders shows. Once it's done, the folder it went
//! into shows (the new one, or the one the items are in, selected), unless the user has gone
//! elsewhere meanwhile: then a notice says it's done.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{
    Anchor, App, AsyncApp, Context, Entity, IntoElement, ParentElement as _, PathPromptOptions,
    Styled as _, Window,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::popover::{Popover, PopoverState};
use gpui_component::v_flex;
use parking_lot::Mutex;
use shile_core::Location;
use shile_core::archive::picking::Wanted;
use shile_core::archive::{Inside, stem};
use shile_core::file_ops::{Outcome, paths};
use shile_ui::components::MenuItem;
use shile_ui::icons::Icon;
use shile_ui::metrics::{self, dp};

use super::{ExplorerView, password_question};
use crate::archives::extract::{self, Job, Trouble};
use crate::archives::{self, password};
use crate::file_ops::{self, Performed, notices::Notice};
use crate::operations::{Before, Kept};
use crate::strings::archives as text;

/// Where to extract to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum To {
    /// A new folder beside the archive, named after it.
    NewFolder,
    /// The folder the archive is in.
    Beside,
    /// A folder the user picks.
    Chosen,
}

/// The strip's button: "Enter password…" for an archive that can't be listed without it, else
/// Extract with its menu.
pub(super) fn button(view: &ExplorerView, cx: &Context<ExplorerView>) -> Option<gpui::AnyElement> {
    let at = archives::split(&view.folder.path())?;
    if archives::facts(&view.folder.path()).is_none() {
        return password::list_is_locked(&at.archive).then(|| {
            Button::new("archive-password")
                .primary()
                .label(text::ENTER_PASSWORD)
                .h(metrics::STATUS_BUTTON_HEIGHT + dp(6.))
                .on_click(cx.listener(|v, _, window, cx| v.unlock_list(window, cx)))
                .into_any_element()
        });
    }
    let entity = cx.entity();
    let chosen = view.chosen_in_archive().len();
    Some(
        Popover::new("extract-menu")
            .anchor(Anchor::TopRight)
            .trigger(
                Button::new("extract")
                    .primary()
                    .label(text::extract(chosen))
                    .dropdown_caret(true)
                    .h(metrics::STATUS_BUTTON_HEIGHT + dp(6.)),
            )
            .content(move |_, _, cx| menu(&entity, &at, cx))
            .into_any_element(),
    )
}

fn menu(
    view: &Entity<ExplorerView>,
    at: &Inside,
    cx: &mut Context<PopoverState>,
) -> impl IntoElement + use<> {
    let popover = cx.entity();
    let item = |id: &'static str, label: String, icon: Icon, to: To| {
        let (view, popover) = (view.clone(), popover.clone());
        MenuItem::new(id, label)
            .icon(icon)
            .on_click(move |_, window: &mut Window, cx: &mut App| {
                popover.update(cx, |state, cx| state.dismiss(window, cx));
                view.update(cx, |v, cx| {
                    v.focus.focus(window, cx);
                    v.extract_to(to, window, cx);
                });
            })
    };
    let name = file_name(&at.archive);
    let beside = at.archive.parent().map(file_name).unwrap_or_default();
    v_flex()
        .w(dp(300.))
        .gap(dp(2.))
        .child(item(
            "extract-new",
            text::into_new_folder(stem(&name)),
            Icon::NewFolder,
            To::NewFolder,
        ))
        .child(item(
            "extract-beside",
            text::straight_into(&beside),
            Icon::Folder,
            To::Beside,
        ))
        .child(item(
            "extract-choose",
            text::CHOOSE_FOLDER.to_owned(),
            Icon::MoveTo,
            To::Chosen,
        ))
}

/// The last part of `path` (all of it for a drive).
pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl ExplorerView {
    /// The selected items' places inside the archive shown (none: nothing there is selected).
    pub(super) fn chosen_in_archive(&self) -> Vec<PathBuf> {
        if !self.items_in_archive() {
            return Vec::new();
        }
        self.paths_of(&self.selected_entries())
            .iter()
            .filter_map(|path| archives::split(path))
            .map(|at| at.inner)
            .filter(|inner| !inner.as_os_str().is_empty())
            .collect()
    }

    /// Extracts what's selected (or everything) to `to`.
    fn extract_to(&mut self, to: To, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = archives::split(&self.folder.path()) else {
            return;
        };
        let Some(beside) = from.archive.parent().map(Path::to_path_buf) else {
            return;
        };
        let chosen = self.chosen_in_archive();
        let job = Job {
            from,
            wanted: if chosen.is_empty() {
                Wanted::All
            } else {
                Wanted::Items(chosen)
            },
            dest: beside,
            new_folder: to == To::NewFolder,
        };
        if to != To::Chosen {
            self.extract(job, window, cx);
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(text::PICK_FOLDER.into()),
        });
        cx.spawn_in(window, async move |view, cx| {
            let dest = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(e)) => {
                    log::error!("the folder picker failed: {e:#}");
                    None
                }
            };
            let Some(dest) = dest else { return };
            let heard = view.update_in(cx, |v, window, cx| {
                v.extract(Job { dest, ..job }, window, cx);
            });
            if heard.is_err() {
                log::debug!("a folder was picked after its view closed");
            }
        })
        .detach();
    }

    /// Does `job`: asks for a password if it needs one, says what went wrong, or shows what arrived.
    fn extract(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let again = job.clone();
        let (send, ready) = oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("extract-ready".to_owned())
            .spawn(move || drop(send.send(extract::get_ready(job))));
        if let Err(e) = spawned {
            log::error!("could not start extracting: {e}");
            return;
        }
        cx.spawn_in(window, async move |view, cx| {
            let Ok(ready) = ready.await else { return };
            // Why unpacking stopped, if it did.
            let trouble: Arc<Mutex<Option<Trouble>>> = Arc::default();
            let performed = match ready {
                Err(why) => {
                    *trouble.lock() = Some(why);
                    Performed::Cancelled
                }
                Ok(ready) => {
                    let request = ready.request();
                    let why = trouble.clone();
                    let before = Before {
                        total: Some(ready.total()),
                        work: Box::new(move |tracker| match extract::unpack(&ready, tracker) {
                            Ok(staging) => Some(Box::new(staging) as Kept),
                            Err(trouble) => {
                                *why.lock() = Some(trouble);
                                None
                            }
                        }),
                    };
                    let started = cx.update(|window, cx| {
                        let owner = crate::shell::native_window(window);
                        let asker = file_ops::asking_in(window);
                        file_ops::perform_after(Some(before), request, owner, Some(asker), cx)
                    });
                    let Ok(result) = started else { return };
                    let Ok(performed) = result.await else { return };
                    performed
                }
            };
            let trouble = trouble.lock().take();
            // In case nobody is left to hear it here.
            let said = match &trouble {
                Some(Trouble::Password { .. }) => Some(Notice::warning(
                    text::NOTHING_EXTRACTED.to_owned(),
                    format!("{}.", text::password_title(&file_name(&again.from.archive))),
                )),
                Some(why) => notice(why),
                None => None,
            };
            let heard = view.update_in(cx, |v, window, cx| match trouble {
                Some(Trouble::Password { wrong }) => v.ask_password(again, wrong, window, cx),
                Some(why) => {
                    if let Some(notice) = notice(&why) {
                        file_ops::tell(&notice, window, cx);
                    }
                }
                None => v.extracted(&again, &performed, window, cx),
            });
            if heard.is_err()
                && let Some(said) = said
            {
                AsyncApp::update(cx, |cx| file_ops::tell_anywhere(&said, cx));
            }
        })
        .detach();
    }

    /// Asks for the password of `job`'s archive, then tries again with it.
    fn ask_password(&self, job: Job, wrong: bool, window: &mut Window, cx: &mut Context<Self>) {
        let archive = job.from.archive.clone();
        let view = cx.entity().downgrade();
        password_question::ask(
            &file_name(&archive),
            wrong,
            move |typed, window, cx| {
                password::keep(&archive, typed);
                let job = job.clone();
                if view.update(cx, |v, cx| v.extract(job, window, cx)).is_err() {
                    log::debug!("a password was typed after its view closed");
                }
            },
            window,
            cx,
        );
    }

    /// Asks for the password of the archive shown, whose list is locked, then reads it again.
    fn unlock_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = archives::split(&self.folder.path()) else {
            return;
        };
        // One typed before didn't open it, or its list would show.
        let wrong = password::known(&at.archive).is_some();
        let view = cx.entity().downgrade();
        password_question::ask(
            &file_name(&at.archive),
            wrong,
            move |typed, window, cx| {
                password::keep(&at.archive, typed);
                if view.update(cx, |v, cx| v.refresh(window, cx)).is_err() {
                    log::debug!("a password was typed after its view closed");
                }
            },
            window,
            cx,
        );
    }

    /// An extraction is over: says what went wrong, if anything, and shows what arrived.
    fn extracted(
        &mut self,
        job: &Job,
        performed: &Performed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(notice) = performed.notice() {
            file_ops::tell(&notice, window, cx);
        }
        let Performed::Ran { report, .. } = performed else {
            return;
        };
        let arrived: Vec<&Path> = report
            .outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                Outcome::Done(path) => Some(path.as_path()),
                _ => None,
            })
            .collect();
        let Some(first) = arrived.first() else {
            return;
        };
        let still_here = self.shows_folder()
            && archives::split(&self.folder.path())
                .is_some_and(|at| paths::same(&at.archive, &job.from.archive));
        // What to show: the new folder itself, or the folder the items went into.
        let shows = if job.new_folder { first } else { &*job.dest };
        let place = shows
            .to_str()
            .and_then(|p| Location::parse_with(p, None, &|_| None).ok());
        match place {
            Some(place) if still_here => {
                // The folder made may itself be called "something.zip".
                archives::note_real_folder(shows);
                self.navigate(place, window, cx);
                if !job.new_folder {
                    let names: HashSet<OsString> = arrived
                        .iter()
                        .filter_map(|path| super::copy_paste::name_in(path, &job.dest))
                        .map(paths::part)
                        .collect();
                    self.select_once_listed(job.dest.clone(), names, cx);
                }
            }
            _ if report.all_done() => {
                let done = text::done(&file_name(&job.from.archive), &file_name(shows));
                file_ops::tell(&Notice::info(done), window, cx);
            }
            _ => {}
        }
    }
}

/// What to say about `why` (nothing when the user stopped it, or is asked for a password).
pub(super) fn notice(why: &Trouble) -> Option<Notice> {
    let says = match why {
        Trouble::Stopped | Trouble::Password { .. } => return None,
        Trouble::Empty => text::EMPTY.to_owned(),
        Trouble::NoRoom { needs, free } => text::no_room(
            &shile_core::format::size(*needs),
            &shile_core::format::size(*free),
        ),
        Trouble::Unreadable { file, why } => text::unreadable(file.as_deref(), why),
        Trouble::Unwritable(e) => text::unwritable(&e.to_string()),
    };
    Some(Notice::warning(text::NOTHING_EXTRACTED.to_owned(), says))
}
