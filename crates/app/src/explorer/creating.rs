//! New folder (Ctrl+Shift+N) and new file (Ctrl+K, F), named in place (Phase 3 task 4).
//!
//! A new row appears at the top of the list, its name a [`NameField`] holding "New folder" (or
//! "New text document.txt" with the part before ".txt" selected); the first free name is offered,
//! "New folder (2)" and so on, found among the items already listed, so nothing is read on the UI
//! thread. **Nothing is made until a name is kept**: Enter or clicking elsewhere creates the item
//! under the typed name, as one change (one Ctrl+Z takes it away again); Escape makes nothing.
//! A name left blank gets the offered one, as in Explorer.
//!
//! The item is made through the app's file operations ([`crate::file_ops`]): planned and done on
//! the worker, recorded for undo, never replacing anything (a name already taken is refused, with
//! a notice saying why). The row shows the new name while it's made; once the folder's listing
//! has the item, the row goes and the item is selected in its place in the list.
//!
//! **Move to new folder** (from the right-click menu) uses the same row: once the name is kept,
//! the folder is made and the items chosen are moved into it, as one change (one Ctrl+Z puts them
//! back and takes the folder away once it's empty). Nothing moves unless the folder is made.
//!
//! A new file's field always shows its extension, even with extensions hidden: choosing the name
//! is choosing its type ("notes.md").

use std::borrow::Cow;
use std::cell::RefCell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AppContext as _, Context, Div, Entity, InteractiveElement as _, ScrollStrategy, Stateful,
    Subscription, Window,
};
use shile_core::Entry;
use shile_core::file_ops::{Outcome, Request, names, plan::free_name_among};
use shile_core::loader::Status;
use shile_ui::metrics;

use super::ExplorerView;
use crate::file_ops::notices::Notice;
use crate::file_ops::{self, Performed};
use crate::keymap;
use crate::name_field::{NameEvent, NameField};
use crate::strings::file_ops as text;

/// A new item being named or made.
pub struct Creating {
    /// Tells this item's result from an earlier one's.
    ticket: u64,
    /// A folder, or a file.
    folder: bool,
    /// The name offered (what a blank name becomes).
    offered: String,
    /// Items to move into the new folder once it's made ("Move to new folder"); empty for a
    /// plain new item.
    moving: Vec<PathBuf>,
    stage: Stage,
}

enum Stage {
    /// The user is typing.
    Typing {
        field: Entity<NameField>,
        _done: Subscription,
    },
    /// The name has been given: the row shows `name` until the folder's listing has the item
    /// (or making it fails). `done` holds the listing's generation when the worker said it
    /// worked: only then is a listed `made` taken to be the new item, and a listing newer than
    /// that without it means the item went again (something else removed it).
    Saving {
        name: String,
        made: OsString,
        done: Option<u64>,
    },
}

/// How the new item's row is drawn.
pub struct NewRow {
    /// A folder, or a file.
    pub folder: bool,
    /// A new file's extension, for its icon (the offered one while typing).
    pub extension: String,
    pub name: NewName,
}

/// What the new item's row shows as its name.
pub enum NewName {
    /// The name field, being typed in.
    Field(Entity<NameField>),
    /// The name given, while the item is made.
    Saving(String),
}

/// Adds the keys for new items to the folder view's element (only while a folder shows).
pub(super) fn listen(view: Stateful<Div>, cx: &mut Context<ExplorerView>) -> Stateful<Div> {
    view.on_action(cx.listener(|v, _: &keymap::NewFolder, w, cx| {
        v.start_creating(true, w, cx);
    }))
    .on_action(cx.listener(|v, _: &keymap::NewFile, w, cx| {
        v.start_creating(false, w, cx);
    }))
}

impl ExplorerView {
    /// Whether a new item's name is being typed (renames have [`Self::renaming_typing`]):
    /// neither a rename nor another new item starts meanwhile.
    pub(super) fn creating_typing(&self) -> bool {
        matches!(
            self.creating,
            Some(Creating {
                stage: Stage::Typing { .. },
                ..
            })
        )
    }

    /// Ctrl+Shift+N (`folder`) or Ctrl+K, F: a new row with its name field.
    pub(super) fn start_creating(
        &mut self,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_naming(folder, Vec::new(), window, cx);
    }

    /// "Move to new folder": a new folder's row; once named, `items` move into it.
    pub(super) fn start_moving_into_new(
        &mut self,
        items: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !items.is_empty() {
            self.start_naming(true, items, window, cx);
        }
    }

    fn start_naming(
        &mut self,
        folder: bool,
        moving: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shown_tag().is_some() {
            file_ops::tell(
                &Notice::plain(crate::strings::tags::NOT_A_FOLDER),
                window,
                cx,
            );
            return;
        }
        if !self.shows_folder() || self.creating_typing() || self.renaming_typing() {
            return;
        }
        // A computer's list of shared folders, or a folder that couldn't be read: nothing can be
        // made there (the second already says why).
        if self.folder.is_server() {
            file_ops::tell(&Notice::plain(text::CANT_MAKE_HERE), window, cx);
            return;
        }
        if self.refuse_change(window, cx) || matches!(self.contents.status(), Status::Failed(_)) {
            return;
        }
        // The new item is made in the folder shown: its own items come back in place of any
        // search results, so the new row sits among them.
        if self.searching() {
            self.clear_filter(window, cx);
        }
        let base = if folder {
            text::NEW_FOLDER_NAME
        } else {
            text::NEW_FILE_NAME
        };
        // An item still being made here isn't listed yet, but its name is taken all the same.
        let being_made = match &self.creating {
            Some(Creating {
                stage: Stage::Saving { made, .. },
                ..
            }) => Some(Cow::Borrowed(made.as_os_str())),
            _ => None,
        };
        let listed = self.contents.entries().iter().map(Entry::real_name);
        let Some(offered) = free_name_among(listed.chain(being_made), base, folder) else {
            return;
        };
        // Only the new row looks selected, and Enter afterwards can't open another item.
        self.selection.clear();
        let selected = names::stem_len(&offered, folder);
        // What was typed, handed from the field to its "done" event (which has the window).
        let typed: Rc<RefCell<Option<String>>> = Rc::default();
        let keep = {
            let typed = typed.clone();
            move |text: String, _: &mut gpui::App| *typed.borrow_mut() = Some(text)
        };
        let height = metrics::NAME_FIELD_HEIGHT;
        let field = cx.new(|cx| {
            let mut field = NameField::new(&offered, height, keep, window, cx);
            field.select(selected, cx);
            field
        });
        let done = cx.subscribe_in(
            &field,
            window,
            move |view, _, event: &NameEvent, window, cx| {
                match typed.borrow_mut().take() {
                    Some(text) => view.make_named(&text, window, cx),
                    None => view.creating = None,
                }
                if event.refocus {
                    view.focus.focus(window, cx);
                }
                cx.notify();
            },
        );
        self.naming_tickets += 1;
        self.creating = Some(Creating {
            ticket: self.naming_tickets,
            folder,
            offered,
            moving,
            stage: Stage::Typing { field, _done: done },
        });
        cx.notify();
    }

    /// The user kept `typed`: makes the item (on the worker).
    fn make_named(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(creating) = self.creating.as_mut() else {
            return;
        };
        let typed = typed.trim();
        let name = if typed.is_empty() {
            creating.offered.clone()
        } else {
            typed.to_owned()
        };
        let parent = self.folder.path();
        let request = if !creating.moving.is_empty() {
            Request::MoveToNewFolder {
                sources: std::mem::take(&mut creating.moving),
                parent,
                name: name.clone(),
            }
        } else if creating.folder {
            Request::NewFolder {
                parent,
                name: name.clone(),
            }
        } else {
            Request::NewFile {
                parent,
                name: name.clone(),
            }
        };
        let ticket = creating.ticket;
        creating.stage = Stage::Saving {
            made: name.clone().into(),
            name,
            done: None,
        };
        let owner = crate::shell::native_window(window);
        let result = file_ops::perform(request, owner, cx);
        cx.spawn_in(window, async move |view, cx| {
            // Gone only if the app is closing.
            let Ok(performed) = result.await else {
                return;
            };
            let heard = view.update_in(cx, |view, window, cx| {
                view.making_finished(ticket, &performed, window, cx);
            });
            if heard.is_err() {
                log::debug!("a new item was made after its view closed");
            }
        })
        .detach();
    }

    /// Making the item with `ticket` is over. A folder that isn't watched reads itself again when
    /// told the change is done ([`file_ops::observe_changes`]), so the list catches up either way.
    fn making_finished(
        &mut self,
        ticket: u64,
        performed: &Performed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(notice) = performed.notice() {
            file_ops::tell(&notice, window, cx);
        }
        let Some(creating) = self.creating.as_mut().filter(|c| c.ticket == ticket) else {
            // Another item or the view has moved on: leave it be.
            return;
        };
        // Where it was made (the name asked for: the worker never picks another, but its word
        // is the one to trust). It's the first step; with "Move to new folder", items that
        // couldn't move into it have been told about, and the folder is still selected.
        let made = match performed {
            Performed::Ran { report, .. } => match report.outcomes.first() {
                Some(Outcome::Done(path)) => path.file_name().map(ToOwned::to_owned),
                _ => None,
            },
            _ => None,
        };
        let generation = self.contents.generation();
        match (made, &mut creating.stage) {
            (Some(name), Stage::Saving { made, done, .. }) => {
                *made = name;
                *done = Some(generation);
                self.creation_landed(cx);
            }
            // Nothing was made: the row goes.
            _ => self.creating = None,
        }
        cx.notify();
    }

    /// After the list changed: once the new item is listed, the row goes and the item is
    /// selected (if the filter or the show switches let it show). Also lets go when a complete
    /// listing newer than the item doesn't have it (something else removed it meanwhile).
    pub(super) fn creation_landed(&mut self, cx: &gpui::App) {
        let Some(Creating {
            stage:
                Stage::Saving {
                    made,
                    done: Some(made_at),
                    ..
                },
            ..
        }) = &self.creating
        else {
            return;
        };
        let made = made.as_os_str();
        if !self
            .contents
            .entries()
            .iter()
            .any(|e| e.real_name() == made)
        {
            let newer = self.contents.generation() > *made_at;
            if newer && self.contents.status() == &Status::Ready && self.contents.is_settled() {
                self.creating = None;
            }
            return;
        }
        if let Some(row) = self
            .rows
            .iter()
            .position(|e| e.is_top_level() && e.real_name() == made)
        {
            self.selection.click(row);
            self.reveal_row(row, ScrollStrategy::Nearest, cx);
        }
        self.creating = None;
    }

    /// The new item's row, if one is being named or made.
    pub(super) fn new_row(&self) -> Option<NewRow> {
        let creating = self.creating.as_ref()?;
        let (shown, name) = match &creating.stage {
            Stage::Typing { field, .. } => (&creating.offered, NewName::Field(field.clone())),
            Stage::Saving { name, .. } => (name, NewName::Saving(name.clone())),
        };
        let stem = names::stem_len(shown, creating.folder);
        let extension = shown.get(stem + 1..).unwrap_or_default().to_owned();
        Some(NewRow {
            folder: creating.folder,
            extension,
            name,
        })
    }
}
