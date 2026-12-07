//! Batch rename (Phase 6 task 1; owner's pick B1, DESIGN.md "Batch rename"): F2 with several items
//! selected opens a card over the dimmed window. Choices at the left, every name before and after
//! at the right, worked out as the user types ([`shile_core::batch_rename`]).
//!
//! Nothing changes on disk until Rename is pressed (or Enter), and it can't be while a name is
//! no good: the names already in the items' folders are read by a helper thread when the card
//! opens, so a clash shows in red beforehand. The rename itself is one operation of the file
//! engine ([`Request::RenameMany`]), which checks everything again, never replaces anything, and
//! is taken back whole by one Ctrl+Z.
//!
//! - [`draw`]: how the card looks.

mod draw;

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    App, AppContext as _, Context, Entity, ParentElement as _, Pixels, Size, Styled as _,
    Subscription, UniformListScrollHandle, WeakEntity, Window, px,
};
use gpui_component::WindowExt as _;
use gpui_component::dialog::DialogEntrance;
use gpui_component::input::{InputEvent, InputState};
use shile_core::batch_rename::{Batch, Item, Problem, Rules, Taken};
use shile_core::file_ops::run::Outcome;
use shile_core::file_ops::{Request, paths};
use shile_core::{Entry, Fs as _};
use shile_platform::WindowsFs;
use shile_ui::{ActiveColors as _, metrics};

use super::{ExplorerView, card_parts};
use crate::file_ops::{self, Performed, notices::Notice};
use crate::strings::batch_rename as text;

/// The longest "Start at" number, in digits.
const MAX_START_LEN: usize = 12;

/// The batch rename card.
pub struct BatchRenameCard {
    view: WeakEntity<ExplorerView>,
    /// The items as listed, in the list's order (which is the order they're numbered in).
    entries: Vec<Entry>,
    batch: Batch,
    rules: Rules,
    find: Entity<InputState>,
    replace: Entity<InputState>,
    start: Entity<InputState>,
    digits: Entity<InputState>,
    /// The names already in the items' folders, once read.
    taken: Option<Taken>,
    /// What the rules make of each name, kept up to date by [`Self::work_out`].
    preview: Preview,
    scroll: UniformListScrollHandle,
    /// Tells the helper thread to stop (set when the card goes).
    stop: Arc<AtomicBool>,
    /// Rename was pressed: a second press does nothing.
    sent: bool,
    _subscriptions: Vec<Subscription>,
}

impl Drop for BatchRenameCard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Each item's new name (`None`: unchanged) and what's wrong with it.
struct Preview {
    names: Vec<Option<String>>,
    problems: Vec<Option<Problem>>,
    bad_pattern: bool,
}

/// Where things stand: what the line at the bottom says, and whether Rename can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    BadPattern,
    Nothing,
    /// This many names can't be used.
    NeedFixing(usize),
    /// The names already in the folders are still being read.
    Checking,
    /// This many items would be renamed.
    Ready(usize),
}

impl Preview {
    /// `taken`: the names already in the items' folders, once known.
    fn of(rules: &Rules, batch: &Batch, taken: Option<&Taken>) -> Self {
        let Ok(names) = rules.new_names(batch.items()) else {
            let unchanged = batch.items().len();
            return Self {
                names: vec![None; unchanged],
                problems: vec![None; unchanged],
                bad_pattern: true,
            };
        };
        let problems = match taken {
            Some(taken) => batch.problems(&names, taken),
            None => batch.problems(&names, &Taken::default()),
        };
        Self {
            names,
            problems,
            bad_pattern: false,
        }
    }

    /// `checked`: the names already in the folders are known.
    fn standing(&self, checked: bool) -> Standing {
        if self.bad_pattern {
            return Standing::BadPattern;
        }
        let changing = self.names.iter().flatten().count();
        let wrong = self.problems.iter().flatten().count();
        match (changing, wrong) {
            (0, _) => Standing::Nothing,
            (_, 1..) => Standing::NeedFixing(wrong),
            _ if !checked => Standing::Checking,
            _ => Standing::Ready(changing),
        }
    }
}

impl ExplorerView {
    /// F2 with several items selected: the batch rename card for them.
    pub(super) fn rename_several(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder.is_server() {
            file_ops::tell(&Notice::plain(text::CANT_RENAME_HERE), window, cx);
            return;
        }
        let entries = self.selected_entries();
        let items = entries
            .iter()
            .zip(self.paths_of(&entries))
            .map(|(entry, path)| Item {
                path,
                is_folder: entry.opens_as_folder(),
                date: modified_day(entry),
            })
            .collect();
        let view = cx.entity().downgrade();
        let card = cx.new(|cx| BatchRenameCard::new(view, entries, items, window, cx));
        open_card(card, window, cx);
    }

    /// Gives each of `items` its new name, as one change one Ctrl+Z takes back.
    fn rename_many(
        &mut self,
        items: Vec<(PathBuf, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = crate::shell::native_window(window);
        let result = file_ops::perform(Request::RenameMany { items }, owner, cx);
        cx.spawn_in(window, async move |view, cx| {
            // Gone only if the app is closing.
            let Ok(performed) = result.await else {
                return;
            };
            let heard = view.update_in(cx, |v, window, cx| v.renamed_many(&performed, window, cx));
            if heard.is_err() {
                log::debug!("a batch rename finished after its view closed");
            }
        })
        .detach();
    }

    /// A batch rename is over: says what went wrong, if anything, and selects the items again
    /// once they're listed under their new names.
    fn renamed_many(&mut self, performed: &Performed, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(notice) = performed.notice() {
            file_ops::tell(&notice, window, cx);
        }
        let Performed::Ran { report, .. } = performed else {
            return;
        };
        let folder = self.folder.path();
        let names: HashSet<OsString> = report
            .outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                Outcome::Done(path) if path.parent().is_some_and(|p| paths::same(p, &folder)) => {
                    path.file_name().map(paths::part)
                }
                _ => None,
            })
            .collect();
        self.select_once_listed(folder, names, cx);
    }
}

/// The day an item was last changed, as a date rule writes it ("2026-08-11": sorts by date, and
/// every character is allowed in a name). Empty if it isn't known.
fn modified_day(entry: &Entry) -> String {
    entry
        .modified
        .and_then(shile_platform::time::local_time)
        .map(|t| format!("{:04}-{:02}-{:02}", t.year, t.month, t.day))
        .unwrap_or_default()
}

/// Shows `card` as a dialog over the window, with the keyboard in its Find field.
fn open_card(card: Entity<BatchRenameCard>, window: &mut Window, cx: &mut App) {
    let find = card.read(cx).find.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let size = card_size(window);
        let renames = card.downgrade();
        dialog
            // Solid: gpui-component paints dialogs in the window's base colour, which is
            // see-through while the Mica title bar is on.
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
            // Enter, wherever the keyboard is in the card. The card closes itself, and only if
            // there's something to rename.
            .on_ok(move |_, window, cx| {
                let heard = renames.update(cx, |card, cx| card.rename(window, cx));
                if heard.is_err() {
                    log::debug!("Enter reached a batch rename card that's gone");
                }
                false
            })
            .child(card.clone())
    });
    // After the dialog has taken the focus for itself.
    window.defer(cx, move |window, cx| {
        find.update(cx, |find, cx| find.focus(window, cx));
    });
}

/// The card's size for `window`.
fn card_size(window: &Window) -> Size<Pixels> {
    let (width, height) = (metrics::BATCH_RENAME_WIDTH, metrics::BATCH_RENAME_HEIGHT);
    card_parts::card_size(width, height, window)
}

impl BatchRenameCard {
    fn new(
        view: WeakEntity<ExplorerView>,
        entries: Vec<Entry>,
        items: Vec<Item>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rules = Rules::default();
        let batch = Batch::new(items);
        let stop = Arc::new(AtomicBool::new(false));
        let taken = read_names(&batch, stop.clone(), cx);
        let preview = Preview::of(&rules, &batch, taken.as_ref());

        let find = cx.new(|cx| InputState::new(window, cx));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder(text::WITH_NOTHING));
        let start = number_field(rules.start.to_string(), MAX_START_LEN, window, cx);
        let digits = number_field(rules.digits.to_string(), 1, window, cx);
        let subscriptions = [&find, &replace, &start, &digits]
            .map(|field| {
                cx.subscribe(field, |card, _, event: &InputEvent, cx| match event {
                    InputEvent::Change => card.typed(cx),
                    // The field in use is outlined.
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                    // Enter goes on to the dialog, which renames.
                    InputEvent::PressEnter { .. } => {}
                })
            })
            .into();
        Self {
            view,
            entries,
            batch,
            rules,
            find,
            replace,
            start,
            digits,
            taken,
            preview,
            scroll: UniformListScrollHandle::new(),
            stop,
            sent: false,
            _subscriptions: subscriptions,
        }
    }

    /// Something was typed in one of the fields.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let value = |field: &Entity<InputState>| field.read(cx).value().to_string();
        let usual = Rules::default();
        let find = value(&self.find);
        let replace = value(&self.replace);
        // An emptied number field counts as its usual number until something is typed.
        let start = value(&self.start).parse().unwrap_or(usual.start);
        let digits = value(&self.digits).parse().unwrap_or(usual.digits);
        self.change(cx, |rules| {
            rules.find = find;
            rules.replace = replace;
            rules.start = start;
            rules.digits = digits;
        });
    }

    /// Changes the rules and works the names out again.
    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Rules)) {
        change(&mut self.rules);
        self.work_out(cx);
    }

    fn work_out(&mut self, cx: &mut Context<Self>) {
        self.preview = Preview::of(&self.rules, &self.batch, self.taken.as_ref());
        cx.notify();
    }

    fn standing(&self) -> Standing {
        self.preview.standing(self.taken.is_some())
    }

    /// Rename: closes the card and gives the items their new names. Does nothing while there's
    /// nothing to rename or a name needs fixing.
    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sent || !matches!(self.standing(), Standing::Ready(_)) {
            return;
        }
        self.sent = true;
        let items: Vec<(PathBuf, String)> = self
            .batch
            .items()
            .iter()
            .zip(&self.preview.names)
            .filter_map(|(item, new)| Some((item.path.clone(), new.clone()?)))
            .collect();
        window.close_dialog(cx);
        let asked = self
            .view
            .update(cx, |view, cx| view.rename_many(items, window, cx));
        if asked.is_err() {
            log::warn!("a batch rename was asked for after its view closed: nothing was renamed");
        }
    }
}

/// A field for a whole number of at most `longest` digits.
fn number_field(
    value: String,
    longest: usize,
    window: &mut Window,
    cx: &mut Context<BatchRenameCard>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut field = InputState::new(window, cx).validate(move |typed, _| {
            typed.len() <= longest && typed.bytes().all(|b| b.is_ascii_digit())
        });
        field.set_value(value, window, cx);
        field
    })
}

/// Reads the names in the batch's folders on a helper thread; the card has them when it's done.
/// If that can't even start, the names count as read and empty (returned): the engine checks
/// each one again anyway.
fn read_names(
    batch: &Batch,
    stop: Arc<AtomicBool>,
    cx: &mut Context<BatchRenameCard>,
) -> Option<Taken> {
    let folders = batch.folders().to_vec();
    let (send, read) = futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("batch-rename-names".to_owned())
        .spawn(move || {
            let mut taken = Taken::default();
            for folder in folders {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let entries = WindowsFs.read_dir(&folder).unwrap_or_else(|e| {
                    log::info!("a folder's names couldn't be read for a batch rename: {e}");
                    Vec::new()
                });
                taken.add_folder(entries.iter().map(Entry::real_name));
            }
            // The card has closed meanwhile: nobody needs the names.
            if send.send(taken).is_err() {}
        });
    if let Err(e) = spawned {
        log::warn!("could not read the names for a batch rename: {e}");
        return Some(Taken::default());
    }
    cx.spawn(async move |card, cx| {
        // Gone when the card closed (or the reading broke down: the engine checks anyway).
        let taken = read.await.unwrap_or_default();
        let heard = card.update(cx, |card, cx| {
            card.taken = Some(taken);
            card.work_out(cx);
        });
        if heard.is_err() {
            log::debug!("the names were read after the batch rename card closed");
        }
    })
    .detach();
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use shile_core::batch_rename::Placing;

    fn batch(names: &[&str]) -> Batch {
        let item = |name: &&str| Item {
            path: PathBuf::from(r"C:\p").join(name),
            is_folder: false,
            date: String::new(),
        };
        Batch::new(names.iter().map(item).collect())
    }

    fn standing(rules: &Rules, on_disk: Option<&[&str]>) -> Standing {
        let taken = on_disk.map(|names| {
            let mut taken = Taken::default();
            taken.add_folder(names);
            taken
        });
        let batch = batch(&["a.txt", "b.txt"]);
        Preview::of(rules, &batch, taken.as_ref()).standing(taken.is_some())
    }

    #[test]
    fn rename_waits_until_every_name_is_known_to_be_good() {
        let disk: Option<&[&str]> = Some(&["a.txt", "b.txt", "x.txt"]);
        assert_eq!(standing(&Rules::default(), disk), Standing::Nothing);
        let mut rules = Rules {
            number: Placing::After,
            ..Rules::default()
        };
        assert_eq!(standing(&rules, None), Standing::Checking);
        assert_eq!(standing(&rules, disk), Standing::Ready(2));
        rules.number = Placing::Nowhere;
        rules.find = "a".to_owned();
        rules.replace = "x".to_owned();
        assert_eq!(standing(&rules, disk), Standing::NeedFixing(1));
        rules.pattern = true;
        rules.find = "(".to_owned();
        assert_eq!(standing(&rules, disk), Standing::BadPattern);
    }

    #[test]
    fn an_unknown_date_is_left_out() {
        assert_eq!(modified_day(&Entry::file("a", 1)), "");
    }
}
