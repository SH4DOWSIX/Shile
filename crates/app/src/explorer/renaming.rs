//! Renaming an item in place (Phase 3 task 3): F2 turns the focused item's name into a text field
//! ([`NameField`]) with the part before the extension selected, as in Explorer. Enter or clicking
//! elsewhere keeps the new name, Escape keeps the old one. With several items selected, F2 opens
//! the batch rename card instead ([`super::batch_rename`]).
//!
//! The rename itself goes through the app's file operations ([`crate::file_ops`]): planned and
//! done on the worker, recorded for undo, never replacing anything (a name already taken is
//! refused, with a notice saying why). While it's being done, and until the folder's live
//! updates bring the renamed item, the row shows the new name; then the renamed item is selected.
//!
//! With extensions hidden, the field holds the shown name and the extension is put back
//! afterwards ([`shile_core::Visibility::typed_name`]), so hiding them can't change a file's type
//! by accident. Leading and trailing spaces are dropped, as Explorer does.

use std::cell::RefCell;
use std::ffi::OsString;
use std::rc::Rc;

use gpui::{AppContext as _, Context, Entity, ScrollStrategy, Subscription, Window};
use shile_core::file_ops::Request;
use shile_core::{Entry, Visibility};
use shile_ui::metrics;

use super::ExplorerView;
use crate::file_ops::{self, Performed};
use crate::name_field::{NameEvent, NameField};

/// An item being renamed.
pub struct Renaming {
    /// Tells this rename's result from an earlier one's (F2 may be pressed again while an
    /// earlier rename is still being done).
    ticket: u64,
    /// The item as it was when renaming started.
    item: Entry,
    /// What the field started with: kept unchanged, nothing is renamed.
    start: String,
    /// How names were written then (whether the field left the extension out).
    visibility: Visibility,
    stage: Stage,
}

enum Stage {
    /// The user is typing.
    Typing {
        field: Entity<NameField>,
        _done: Subscription,
    },
    /// The new name has been given: the row shows `shown` until the folder's listing has the
    /// item under `new_name` (or the rename fails). `done` once the worker said it worked: only
    /// then is a listed `new_name` taken to be this item (it could be another item's name).
    Saving {
        shown: String,
        new_name: OsString,
        done: bool,
    },
}

/// How the row of the item being renamed is drawn.
pub enum RowName {
    /// The text field, being typed in.
    Field(Entity<NameField>),
    /// This name instead of the old one, while the rename is done.
    Shown(String),
}

impl Renaming {
    /// Whether `entry` is the item being renamed (in the same folder: it may be inside a folder
    /// opened in the list).
    fn is(&self, entry: &Entry) -> bool {
        entry.same_item(&self.item)
    }
}

impl ExplorerView {
    /// Whether a new name is being typed for an item (not yet given).
    pub(super) fn renaming_typing(&self) -> bool {
        matches!(
            self.renaming,
            Some(Renaming {
                stage: Stage::Typing { .. },
                ..
            })
        )
    }

    /// F2: starts renaming the focused item, or opens the batch rename card for several.
    pub(super) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_list() || self.renaming_typing() || self.creating_typing() {
            return;
        }
        if self.refuse_item_change(window, cx) {
            return;
        }
        if self.selection.count() > 1 {
            self.rename_several(window, cx);
            return;
        }
        let Some(row) = self.selection.cursor() else {
            return;
        };
        let Some(item) = self.rows.get(row).cloned() else {
            return;
        };
        // That item's rename is still being done: its old name isn't to be trusted yet.
        if self.renaming.as_ref().is_some_and(|r| r.is(&item)) {
            return;
        }
        self.selection.click(row);
        self.reveal_row(row, ScrollStrategy::Nearest, cx);
        let visibility = self.visibility;
        let (text, selected) = visibility.rename_text(&item);
        // What was typed, handed from the field to its "done" event (which has the window).
        let typed: Rc<RefCell<Option<String>>> = Rc::default();
        let keep = {
            let typed = typed.clone();
            move |text: String, _: &mut gpui::App| *typed.borrow_mut() = Some(text)
        };
        let height = metrics::NAME_FIELD_HEIGHT;
        let field = cx.new(|cx| {
            let mut field = NameField::new(&text, height, keep, window, cx);
            field.select(selected, cx);
            field
        });
        let done = cx.subscribe_in(
            &field,
            window,
            move |view, _, event: &NameEvent, window, cx| {
                match typed.borrow_mut().take() {
                    Some(text) => view.give_name(&text, window, cx),
                    None => view.renaming = None,
                }
                if event.refocus {
                    view.focus.focus(window, cx);
                }
                cx.notify();
            },
        );
        self.naming_tickets += 1;
        self.renaming = Some(Renaming {
            ticket: self.naming_tickets,
            item,
            start: text,
            visibility,
            stage: Stage::Typing { field, _done: done },
        });
        cx.notify();
    }

    /// The user kept `typed`: renames the item (on the worker).
    fn give_name(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.as_mut() else {
            return;
        };
        // Kept as it was: nothing to do (for a name Windows stores in a form that can't be shown
        // exactly, "renaming" to the shown name would change it). Compared before trimming, so
        // an untouched " notes.txt" isn't renamed to "notes.txt".
        if typed == renaming.start {
            self.renaming = None;
            return;
        }
        let typed = typed.trim();
        let new_name = renaming.visibility.typed_name(&renaming.item, typed);
        let ticket = renaming.ticket;
        let request = Request::Rename {
            item: renaming.item.path_in(&self.folder.path()),
            name: new_name.clone(),
        };
        renaming.stage = Stage::Saving {
            shown: typed.to_owned(),
            new_name: new_name.into(),
            done: false,
        };
        let owner = crate::shell::native_window(window);
        let result = file_ops::perform(request, owner, cx);
        cx.spawn_in(window, async move |view, cx| {
            // Gone only if the app is closing.
            let Ok(performed) = result.await else {
                return;
            };
            let heard = view.update_in(cx, |view, window, cx| {
                view.rename_finished(ticket, &performed, window, cx);
            });
            if heard.is_err() {
                log::debug!("a rename finished after its view closed");
            }
        })
        .detach();
    }

    /// The rename with `ticket` is over. A folder that isn't watched reads itself again when
    /// told the change is done ([`file_ops::observe_changes`]), so the list catches up either way.
    fn rename_finished(
        &mut self,
        ticket: u64,
        performed: &Performed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(notice) = performed.notice() {
            file_ops::tell(&notice, window, cx);
        }
        if self.renaming.as_ref().is_none_or(|r| r.ticket != ticket) {
            // Another rename has started since (or the view moved on): leave it be.
            return;
        }
        let renamed = matches!(performed, Performed::Ran { report, .. } if report.all_done());
        if renamed {
            if let Some(Renaming {
                stage: Stage::Saving { done, .. },
                ..
            }) = &mut self.renaming
            {
                *done = true;
            }
            self.rename_landed(cx);
        } else {
            // The old name shows again.
            self.renaming = None;
        }
        cx.notify();
    }

    /// After the list changed: once the renamed item is listed under its new name, selects it.
    /// Also lets go when neither name is listed any more (something else changed it).
    pub(super) fn rename_landed(&mut self, cx: &gpui::App) {
        let Some(Renaming {
            item,
            stage:
                Stage::Saving {
                    new_name,
                    done: true,
                    ..
                },
            ..
        }) = &self.renaming
        else {
            return;
        };
        if let Some(row) = self
            .rows
            .iter()
            .position(|e| e.within == item.within && e.real_name() == new_name.as_os_str())
        {
            self.selection.click(row);
            self.reveal_row(row, ScrollStrategy::Nearest, cx);
            self.renaming = None;
        } else if !self.rows.iter().any(|e| e.same_item(item)) {
            self.renaming = None;
        }
    }

    /// How the row for `entry` shows its name while it's being renamed (`None` for other rows).
    pub(super) fn row_name(&self, entry: &Entry) -> Option<RowName> {
        let renaming = self.renaming.as_ref().filter(|r| r.is(entry))?;
        Some(match &renaming.stage {
            Stage::Typing { field, .. } => RowName::Field(field.clone()),
            Stage::Saving { shown, .. } => RowName::Shown(shown.clone()),
        })
    }
}
