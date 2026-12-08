//! Making an archive of the selected items (Phase 6 task 2c; owner's pick K1, DESIGN.md "Making an
//! archive"): Ctrl+K, Z or "Compress…" in the right-click menu opens a card for its name, kind, size
//! or speed, and an optional password. [`crate::archives::compress`] does the work.
//!
//! The archive goes beside the items. A name already taken there can't be chosen (the names are read
//! by a helper thread when the card opens), so nothing is ever replaced; one taken while the archive
//! is being made is asked about. Once it's made it's selected in the list, or a notice says where it
//! is.
//!
//! - [`draw`]: how the card looks.

mod draw;

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    App, AppContext as _, AsyncApp, Context, Entity, ParentElement as _, Pixels, Size, Styled as _,
    Subscription, UniformListScrollHandle, WeakEntity, Window, px,
};
use gpui_component::WindowExt as _;
use gpui_component::dialog::DialogEntrance;
use gpui_component::input::{InputEvent, InputState};
use parking_lot::Mutex;
use shile_core::archive::Kind;
use shile_core::archive::packing::{self, Effort, NameProblem};
use shile_core::file_ops::{Outcome, paths};
use shile_core::measure::{self, Measured};
use shile_core::{Entry, Fs as _};
use shile_platform::WindowsFs;
use shile_ui::{ActiveColors as _, metrics};

use super::{ExplorerView, card_parts, extracting::file_name};
use crate::archives::compress::{self, Job, Trouble};
use crate::file_ops::{self, Performed, notices::Notice};
use crate::operations::{Before, Kept};
use crate::strings::compress as text;

/// The card.
pub struct CompressCard {
    view: WeakEntity<ExplorerView>,
    /// What goes in, each with its path.
    items: Vec<(PathBuf, Entry)>,
    /// What each holds, once measured.
    sizes: Vec<Option<Measured>>,
    /// The folder the archive goes into.
    dest: PathBuf,
    /// The names already there, once read.
    taken: Option<HashSet<OsString>>,
    /// The name to offer, if it's free.
    base: String,
    /// The name Shile put in the field: while it's still there, Shile may put another.
    offered: String,
    name: Entity<InputState>,
    password: Entity<InputState>,
    kind: Kind,
    effort: Effort,
    scroll: UniformListScrollHandle,
    /// Tells the helper thread to stop (set when the card goes).
    stop: Arc<AtomicBool>,
    /// Create was pressed: a second press does nothing.
    sent: bool,
    _subscriptions: Vec<Subscription>,
}

impl Drop for CompressCard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Where things stand: what the line at the bottom says, and whether Create can be pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Standing {
    /// The names already there are still being read.
    Checking,
    Wrong(NameProblem),
    Ready,
}

/// What the helper thread found out.
enum Found {
    Names(HashSet<OsString>),
    Size(usize, Measured),
}

impl ExplorerView {
    /// Ctrl+K, Z: the card for making an archive of the selected items.
    pub(super) fn compress_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_list() || self.renaming_typing() || self.creating_typing() {
            return;
        }
        if self.folder.is_server() {
            file_ops::tell(&Notice::plain(text::CANT_HERE), window, cx);
            return;
        }
        if self.refuse_item_use(window, cx) {
            return;
        }
        let entries = self.selected_entries();
        let items: Vec<_> = self.paths_of(&entries).into_iter().zip(entries).collect();
        let items = packing::without_nested(&items);
        let item_paths: Vec<PathBuf> = items.iter().map(|(path, _)| path.clone()).collect();
        // Nothing selected, then.
        let Some(dest) = packing::place_for(&item_paths, &self.folder.path()) else {
            return;
        };
        let view = cx.entity().downgrade();
        let card = cx.new(|cx| CompressCard::new(view, items, dest, window, cx));
        open_card(card, window, cx);
    }

    /// Makes the archive `job` describes, then shows it.
    fn compress(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let request = job.request();
        // How making it went: the links left out, or why there's no archive.
        let went: Arc<Mutex<Option<Result<usize, Trouble>>>> = Arc::default();
        let before = Before {
            total: None,
            work: Box::new({
                let went = went.clone();
                move |tracker| {
                    let (kept, result) = match compress::make(&job, tracker) {
                        Ok((staging, links)) => (Some(Box::new(staging) as Kept), Ok(links)),
                        Err(why) => (None, Err(why)),
                    };
                    *went.lock() = Some(result);
                    kept
                }
            }),
        };
        let owner = crate::shell::native_window(window);
        let asker = file_ops::asking_in(window);
        let result = file_ops::perform_after(Some(before), request, owner, Some(asker), cx);
        cx.spawn_in(window, async move |view, cx| {
            // Gone only if the app is closing.
            let Ok(performed) = result.await else { return };
            let went = went.lock().take();
            // In case nobody is left to hear it here.
            let said = match &went {
                Some(Err(why)) => notice(why),
                _ => None,
            };
            let heard = view.update_in(cx, |v, window, cx| match went {
                Some(Err(why)) => {
                    if let Some(notice) = notice(&why) {
                        file_ops::tell(&notice, window, cx);
                    }
                }
                Some(Ok(links)) => v.compressed(&performed, links, window, cx),
                // It never started.
                None => v.compressed(&performed, 0, window, cx),
            });
            if heard.is_err()
                && let Some(said) = said
            {
                AsyncApp::update(cx, |cx| file_ops::tell_anywhere(&said, cx));
            }
        })
        .detach();
    }

    /// Making an archive is over: says what went wrong, if anything, and selects it in the list (or
    /// says where it is, if its folder doesn't show).
    fn compressed(
        &mut self,
        performed: &Performed,
        links: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(notice) = performed.notice() {
            file_ops::tell(&notice, window, cx);
        }
        let Performed::Ran { report, .. } = performed else {
            return;
        };
        let Some(Outcome::Done(made)) = report.outcomes.first() else {
            return;
        };
        let Some((folder, name)) = made.parent().zip(made.file_name()) else {
            return;
        };
        if links > 0 {
            file_ops::tell(&Notice::info(text::links_left_out(links)), window, cx);
        }
        let shows =
            self.shows_folder() && !self.searching() && paths::same(folder, &self.folder.path());
        if shows {
            let names = HashSet::from([paths::part(name)]);
            self.select_once_listed(folder.to_path_buf(), names, cx);
        } else {
            let made = text::made(&file_name(made), &folder.display().to_string());
            file_ops::tell(&Notice::info(made), window, cx);
        }
    }
}

/// What to say about `why` (nothing when the user stopped it).
fn notice(why: &Trouble) -> Option<Notice> {
    let says = match why {
        Trouble::Stopped => return None,
        Trouble::Empty => text::ONLY_LINKS.to_owned(),
        Trouble::Unreadable(path, e) => text::unreadable(&file_name(path), &e.to_string()),
        Trouble::OnlineOnly(path) => text::online_only(&file_name(path)),
        Trouble::Unnameable(path) => text::unnameable(&file_name(path)),
        Trouble::Unwritable(e) => text::unwritable(&e.to_string()),
    };
    Some(Notice::warning(text::NOTHING_MADE.to_owned(), says))
}

/// Shows `card` as a dialog over the window, with the keyboard in its name field.
fn open_card(card: Entity<CompressCard>, window: &mut Window, cx: &mut App) {
    let name = card.read(cx).name.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let size = card_size(window);
        let creates = card.downgrade();
        dialog
            // Solid, whatever the window's base colour is (see the batch rename card).
            .bg(cx.colors().panel)
            .w(size.width)
            .h(size.height)
            .p(px(0.))
            .rounded(metrics::QUICK_LOOK_RADIUS)
            .close_button(false)
            // A stray click beside the card would throw away what was typed.
            .overlay_closable(false)
            .centered()
            .entrance(DialogEntrance::Fade)
            // Enter, wherever the keyboard is in the card.
            .on_ok(move |_, window, cx| {
                let heard = creates.update(cx, |card, cx| card.create(window, cx));
                if heard.is_err() {
                    log::debug!("Enter reached a compress card that's gone");
                }
                false
            })
            .child(card.clone())
    });
    // After the dialog has taken the focus for itself.
    window.defer(cx, move |window, cx| {
        name.update(cx, |name, cx| name.focus(window, cx));
    });
}

/// The card's size for `window`.
fn card_size(window: &Window) -> Size<Pixels> {
    card_parts::card_size(metrics::COMPRESS_WIDTH, metrics::COMPRESS_HEIGHT, window)
}

impl CompressCard {
    fn new(
        view: WeakEntity<ExplorerView>,
        items: Vec<(PathBuf, Entry)>,
        dest: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let base = packing::name_after(&items, &dest).unwrap_or_else(|| text::ARCHIVE.to_owned());
        let name = cx.new(|cx| {
            let mut name = InputState::new(window, cx);
            put_name(&mut name, base.clone(), window, cx);
            name
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(text::NO_PASSWORD)
        });
        let subscriptions = [&name, &password]
            .map(|field| {
                cx.subscribe(field, |_, _, event: &InputEvent, cx| match event {
                    // What's wrong with the name, the password's note, the outline of the field in use.
                    InputEvent::Change | InputEvent::Focus | InputEvent::Blur => cx.notify(),
                    // Enter goes on to the dialog, which creates.
                    InputEvent::PressEnter { .. } => {}
                })
            })
            .into();
        let stop = Arc::new(AtomicBool::new(false));
        find_out(items.clone(), dest.clone(), stop.clone(), window, cx);
        Self {
            view,
            sizes: vec![None; items.len()],
            items,
            dest,
            taken: None,
            offered: base.clone(),
            base,
            name,
            password,
            kind: Kind::Zip,
            effort: Effort::default(),
            scroll: UniformListScrollHandle::new(),
            stop,
            sent: false,
            _subscriptions: subscriptions,
        }
    }

    /// The helper thread found something out.
    fn found(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        match found {
            Found::Names(names) => {
                self.taken = Some(names);
                self.offer(window, cx);
            }
            Found::Size(index, size) => {
                if let Some(place) = self.sizes.get_mut(index) {
                    *place = Some(size);
                }
            }
        }
        cx.notify();
    }

    /// Puts a name that's free in the field, unless the user typed one.
    fn offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(taken) = &self.taken else { return };
        if self.name.read(cx).value().as_ref() != self.offered.as_str() {
            return;
        }
        let free = packing::free_base(&self.base, self.kind, taken);
        if free != self.offered {
            self.offered.clone_from(&free);
            self.name
                .update(cx, |name, cx| put_name(name, free, window, cx));
        }
    }

    fn pick_kind(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.kind = kind;
        self.offer(window, cx);
        cx.notify();
    }

    fn standing(&self, cx: &App) -> Standing {
        let typed = self.name.read(cx).value();
        let none = HashSet::new();
        let taken = self.taken.as_ref();
        match packing::check_name(&typed, self.kind, taken.unwrap_or(&none)) {
            Some(wrong) => Standing::Wrong(wrong),
            None if taken.is_none() => Standing::Checking,
            None => Standing::Ready,
        }
    }

    /// Create archive: closes the card and starts. Does nothing while the name is no good.
    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sent || self.standing(cx) != Standing::Ready {
            return;
        }
        self.sent = true;
        let job = Job::new(
            self.items.iter().map(|(path, _)| path.clone()).collect(),
            self.dest.clone(),
            packing::full_name(&self.name.read(cx).value(), self.kind),
            self.kind,
            self.effort,
            self.password.read(cx).value().to_string(),
        );
        window.close_dialog(cx);
        let asked = self
            .view
            .update(cx, |view, cx| view.compress(job, window, cx));
        if asked.is_err() {
            log::warn!("an archive was asked for after its view closed: nothing was made");
        }
    }
}

/// Puts `text` in the name field, selected: typing replaces it.
fn put_name(
    name: &mut InputState,
    text: String,
    window: &mut Window,
    cx: &mut Context<InputState>,
) {
    name.set_value(text, window, cx);
    name.select_all(window, cx);
}

/// Reads the names in `dest` and measures the items on a helper thread; the card hears of each as
/// it's known. Names that can't be read count as none: the engine checks again before anything
/// arrives.
fn find_out(
    items: Vec<(PathBuf, Entry)>,
    dest: PathBuf,
    stop: Arc<AtomicBool>,
    window: &Window,
    cx: &mut Context<CompressCard>,
) {
    let (send, mut found) = mpsc::unbounded();
    let spare = send.clone();
    let spawned = std::thread::Builder::new()
        .name("compress-card".to_owned())
        .spawn(move || {
            let there = WindowsFs.read_dir(&dest).unwrap_or_else(|e| {
                log::info!("a folder's names couldn't be read for an archive: {e}");
                Vec::new()
            });
            let there = there.iter().map(|e| paths::part(&e.real_name())).collect();
            if send.unbounded_send(Found::Names(there)).is_err() {
                return;
            }
            for (index, (path, entry)) in items.iter().enumerate() {
                let Some(folder) = path.parent() else {
                    continue;
                };
                // By its own folder, wherever it's listed.
                let entry = Entry {
                    within: None,
                    ..entry.clone()
                };
                let Some(size) = measure::item(folder, &entry, &WindowsFs, &stop) else {
                    return;
                };
                if send.unbounded_send(Found::Size(index, size)).is_err() {
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("could not read the names for an archive: {e}");
        if spare.unbounded_send(Found::Names(HashSet::new())).is_err() {
            log::debug!("the compress card stopped listening before it opened");
        }
    }
    // The card stops listening once the thread is done.
    drop(spare);
    cx.spawn_in(window, async move |card, cx| {
        while let Some(found) = found.next().await {
            let heard = card.update_in(cx, |card, window, cx| card.found(found, window, cx));
            if heard.is_err() {
                return;
            }
        }
    })
    .detach();
}
