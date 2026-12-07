//! The Properties card (Phase 4 task 6; owner's pick P1, DESIGN.md "Properties"): Alt+Enter on
//! the list shows everything about the focused item (or, with nothing focused, the folder
//! shown) in a card over the dimmed window.
//!
//! Left: the item's name and type, where it is, its size (and size on disk), its dates and
//! attributes. Right: for a folder, where its space goes (a click opens a folder inside); for a
//! file, its SHA-256 fingerprint, worked out when asked. At the bottom, a button opens Windows'
//! own Properties window (run by the menu helper, S8, as the right-click menu's entry is).
//!
//! Like Quick Look, the card holds the keyboard: ↑ ↓ step to the item before or after (the list's
//! cursor follows, and the card follows the cursor), Escape or Alt+Enter closes it. Everything
//! that reads the disk happens on helper threads ([`gather`]). What it changes (Unblock, the
//! Read-only / Hidden ticks) goes through the file engine, with Ctrl+Z ([`changes`]).
//!
//! - [`gather`]: the background work for one item.
//! - [`changes`]: Unblock and the ticks.
//! - [`sections`]: the card's parts.

mod changes;
mod gather;
mod sections;

use std::path::PathBuf;

use futures::StreamExt as _;
use futures::channel::mpsc::{self, UnboundedSender};
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, Size, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, WeakEntity, Window, div, prelude::FluentBuilder as _, px,
    size,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::dialog::DialogEntrance;
use gpui_component::{WindowExt as _, h_flex, v_flex};
use shile_core::shell_menu::Choice;
use shile_core::{Entry, EntryKind, Location};
use shile_ui::components::{IconButton, key_chip};
use shile_ui::{ActiveColors as _, icons::Icon, metrics};

use self::gather::{Gathered, Tagged};
use super::ExplorerView;
use crate::file_ops::{self, notices::Notice};
use crate::keymap::{self, PROPERTIES};
use crate::strings::properties as text;
use crate::windows_menu;

/// The Properties card: it follows the list's cursor, reading about each item it shows.
pub struct PropertiesCard {
    view: WeakEntity<ExplorerView>,
    focus: FocusHandle,
    /// What's known about the item shown (`None` until the first is chosen).
    gathered: Option<Gathered>,
    /// The number the next item gets.
    next_number: u64,
    /// Where the background work sends its news.
    send: UnboundedSender<Tagged>,
    /// A change the card asked for is running (the ticks and Unblock wait).
    changing: bool,
    /// The card stays on its item although the list's cursor has moved (the item left the list
    /// after a change, say), until ↑ ↓ move on.
    pinned: bool,
    /// The file this card unblocked, which says so until it's blocked again.
    unblocked: Option<PathBuf>,
    _listening: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl ExplorerView {
    /// Whether the Properties card is open over this view.
    pub(super) fn properties_open(&self) -> bool {
        self.properties
            .as_ref()
            .is_some_and(|card| card.upgrade().is_some())
    }

    /// Alt+Enter: the Properties card, for the focused item or the folder shown. Only on a
    /// folder (not Home or the Recycle Bin), and not while a name is being typed.
    pub(super) fn show_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_list()
            || self.properties_open()
            || self.quick_look_open()
            || self.renaming_typing()
            || self.creating_typing()
            || self.refuse_item_use(window, cx)
        {
            return;
        }
        let view = cx.entity().downgrade();
        // Read from here: the view is busy (this call), so the card can't read it itself yet.
        let first = subject(self);
        if first.is_none() {
            return;
        }
        let card = cx.new(|cx| PropertiesCard::new(view, first, cx));
        cx.observe_release(&card, |view, _, cx| {
            view.properties = None;
            cx.notify();
        })
        .detach();
        self.properties = Some(card.downgrade());
        open_card(card, window, cx);
    }
}

/// Shows `card` as a dialog over the window, with the keyboard.
fn open_card(card: Entity<PropertiesCard>, window: &mut Window, cx: &mut App) {
    let focus = card.read(cx).focus.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let size = card_size(window);
        dialog
            // Solid: gpui-component paints dialogs in the window's base colour, which is
            // see-through while the Mica title bar is on.
            .bg(cx.colors().panel)
            .w(size.width)
            .h(size.height)
            .p(px(0.))
            .rounded(metrics::QUICK_LOOK_RADIUS)
            .close_button(false)
            .centered()
            .entrance(DialogEntrance::Fade)
            .child(card.clone())
    });
    // After the dialog has taken the focus for itself.
    window.defer(cx, move |window, cx| focus.focus(window, cx));
}

/// The card's size for `window`: its own size, shrunk to stay inside a small window.
fn card_size(window: &Window) -> Size<Pixels> {
    let view = window.viewport_size();
    let to_px = |rems| metrics::to_px(rems, window);
    let edge = to_px(metrics::QUICK_LOOK_EDGE) * 2.;
    size(
        to_px(metrics::PROPERTIES_WIDTH).min((view.width - edge).max(px(0.))),
        to_px(metrics::PROPERTIES_HEIGHT).min((view.height - edge).max(px(0.))),
    )
}

/// What the card is about: an item of the list, or the folder shown.
struct Subject {
    path: PathBuf,
    /// A folder as a place to go (its space rows open the folders inside).
    location: Option<Location>,
    /// The item's row in the list; `None` for the folder shown.
    entry: Option<Entry>,
}

/// The list's focused item, or the folder shown when nothing is focused (`None` away from a
/// folder: Home, the Recycle Bin).
fn subject(view: &ExplorerView) -> Option<Subject> {
    if !view.shows_list() {
        return None;
    }
    let folder = view.folder();
    Some(
        match view.selection().cursor().and_then(|i| view.rows().get(i)) {
            Some(entry) => Subject {
                path: entry.path_in(&folder.path()),
                location: (entry.kind == EntryKind::Dir)
                    .then(|| entry.location_in(folder))
                    .flatten(),
                entry: Some(entry.clone()),
            },
            // A tag's items have no folder of their own.
            None if !view.shows_folder() => return None,
            None => Subject {
                path: folder.path(),
                location: Some(folder.clone()),
                entry: None,
            },
        },
    )
}

impl PropertiesCard {
    fn new(view: WeakEntity<ExplorerView>, first: Option<Subject>, cx: &mut Context<Self>) -> Self {
        let (send, mut news) = mpsc::unbounded::<Tagged>();
        let listening = cx.spawn(async move |card, cx| {
            while let Some((number, update)) = news.next().await {
                let heard = card.update(cx, |card, cx| {
                    if let Some(gathered) = card.gathered.as_mut().filter(|g| g.number == number) {
                        gathered.apply(update);
                        cx.notify();
                    }
                });
                if heard.is_err() {
                    break;
                }
            }
        });
        let mut subscriptions = Vec::new();
        if let Some(view) = view.upgrade() {
            // The cursor moved, the item changed or went away: follow it.
            subscriptions.push(cx.observe(&view, |card, view, cx| {
                let now = subject(view.read(cx));
                card.follow(now, cx);
            }));
        }
        // Any change to the item's folder (an undo from anywhere included): read it again.
        subscriptions.push(file_ops::observe_changes(cx, |card, changed, cx| {
            card.after_changes(changed, cx);
        }));
        let mut card = Self {
            view: view.clone(),
            focus: cx.focus_handle(),
            gathered: None,
            next_number: 0,
            send,
            changing: false,
            pinned: false,
            unblocked: None,
            _listening: listening,
            _subscriptions: subscriptions,
        };
        card.follow(first, cx);
        card
    }

    /// Starts reading about `now` (the list's focused item, or the folder shown) if it's a new
    /// one; `None` (gone Home or to the Recycle Bin) leaves nothing to show, and the card closes.
    fn follow(&mut self, now: Option<Subject>, cx: &mut Context<Self>) {
        let Some(Subject {
            path,
            location,
            entry,
        }) = now
        else {
            self.gathered = None;
            cx.notify();
            return;
        };
        if let Some(gathered) = self.gathered.as_mut()
            && gathered.path == path
        {
            match (entry.as_ref(), gathered.entry()) {
                // The folder shown: the card reads its own entry.
                (None, _) => return,
                (Some(new), Some(old))
                    if new.size == old.size
                        && new.modified == old.modified
                        && new.kind == old.kind =>
                {
                    // Only its marks changed (perhaps by the card): keep what's known.
                    if new.attributes != old.attributes {
                        gathered.entry = entry.map(Ok);
                        cx.notify();
                    }
                    return;
                }
                _ => {}
            }
        } else if self.pinned && self.gathered.is_some() {
            return;
        }
        self.next_number += 1;
        // Replacing the old one stops its work.
        self.gathered = Some(Gathered::start(
            self.next_number,
            path,
            location,
            entry,
            self.send.clone(),
        ));
        cx.notify();
    }

    /// Steps to the item `delta` rows away (the list's cursor and selection follow).
    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.pinned = false;
        if let Some(view) = self.view.upgrade() {
            view.update(cx, |view, cx| view.move_cursor(delta, false, cx));
            // The cursor may not have moved (at the list's end) while the card was elsewhere.
            let now = subject(view.read(cx));
            self.follow(now, cx);
        }
    }

    fn work_out_fingerprint(&mut self, cx: &mut Context<Self>) {
        if let Some(gathered) = self.gathered.as_mut() {
            gathered.work_out_fingerprint();
            cx.notify();
        }
    }

    /// Closes the card and opens the folder `name` inside the folder shown in it.
    fn open_inside(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(inside) = self
            .gathered
            .as_ref()
            .and_then(|g| g.location.as_ref())
            .and_then(|location| location.child(name))
        else {
            return;
        };
        let Some(view) = self.view.upgrade() else {
            return;
        };
        window.close_dialog(cx);
        view.update(cx, |view, cx| {
            view.navigate(inside, window, cx);
            view.focus_list(window, cx);
        });
    }

    /// Opens Windows' own Properties window for the item (run by the menu helper).
    fn windows_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gathered) = self.gathered.as_ref() else {
            return;
        };
        // The folder shown is its own menu's subject (the list's empty space); an item is one of
        // the folder's items.
        let (folder, items): (PathBuf, Vec<PathBuf>) = if gathered.folder_shown {
            (gathered.path.clone(), Vec::new())
        } else {
            let folder = gathered
                .path
                .parent()
                .map(PathBuf::from)
                .unwrap_or_default();
            (folder, vec![gathered.path.clone()])
        };
        windows_menu::run_at_once(
            &folder,
            &items,
            "properties",
            window,
            cx,
            |_, ran, window, cx| match ran {
                Ok(Choice::Nothing) => {
                    let notice = Notice::info(text::NO_WINDOWS_PROPERTIES.to_owned());
                    file_ops::tell(&notice, window, cx);
                }
                Ok(_) => {}
                Err(e) => windows_menu::couldnt_show(&e, window, cx),
            },
        );
    }
}

impl Render for PropertiesCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let card = card_size(window);
        let Some(gathered) = self.gathered.as_ref() else {
            window.defer(cx, |window, cx| window.close_dialog(cx));
            return div().into_any_element();
        };
        let unblocked_here = self.unblocked.as_ref() == Some(&gathered.path);
        let download = sections::download_note(gathered, unblocked_here, self.changing, cx);
        let attributes = gathered
            .entry()
            .map(|entry| sections::attribute_row(entry, gathered, self.changing, cx));
        let left = v_flex()
            .id("properties-facts")
            .flex_1()
            .min_w_0()
            .p(metrics::PROPERTIES_PADDING)
            .overflow_y_scroll()
            .child(sections::item_header(gathered, &c))
            .when_some(download, |this, note| this.child(note))
            .child(sections::divider(&c))
            .child(sections::fact_rows(sections::general_facts(gathered), &c))
            .when_some(attributes, |this, attributes| {
                this.child(sections::divider(&c))
                    .child(sections::fact_rows(sections::date_facts(gathered), &c))
                    .child(sections::divider(&c))
                    .child(attributes)
            });
        let kind = gathered.entry().map(|e| e.kind);
        let right = match kind {
            Some(EntryKind::Dir) => {
                Some(sections::space_column(&gathered.space, cx).into_any_element())
            }
            Some(EntryKind::File) => {
                Some(sections::fingerprint_column(&gathered.fingerprint, cx).into_any_element())
            }
            _ => None,
        };

        v_flex()
            .key_context(PROPERTIES)
            .track_focus(&self.focus)
            .on_action(cx.listener(|card, _: &keymap::PropertiesPrevious, _, cx| card.step(-1, cx)))
            .on_action(cx.listener(|card, _: &keymap::PropertiesNext, _, cx| card.step(1, cx)))
            .on_action(cx.listener(|_, _: &keymap::CloseProperties, w, cx| w.close_dialog(cx)))
            .on_action(cx.listener(|card, _: &keymap::Undo, w, cx| card.undo(true, w, cx)))
            .on_action(cx.listener(|card, _: &keymap::Redo, w, cx| card.undo(false, w, cx)))
            // The dialog's inner area: its borders aside, the card's whole size.
            .w(card.width - px(2.))
            .h(card.height - px(2.))
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(
                h_flex()
                    .flex_none()
                    .h(metrics::PROPERTIES_HEADER_HEIGHT)
                    .pl(metrics::PROPERTIES_PADDING)
                    .pr(metrics::DIALOG_LIST_PADDING_X)
                    .border_b_1()
                    .border_color(c.border)
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.muted)
                            .child(text::TITLE),
                    )
                    .child(
                        IconButton::new("properties-close", Icon::Close, text::CLOSE)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(left)
                    .when_some(right, |this, right| {
                        this.child(
                            div()
                                .id("properties-side")
                                .flex_none()
                                .w(metrics::PROPERTIES_SIDE_WIDTH)
                                .p(metrics::PROPERTIES_PADDING)
                                .border_l_1()
                                .border_color(c.border)
                                .bg(c.bg)
                                .overflow_y_scroll()
                                .child(right),
                        )
                    }),
            )
            .child(
                h_flex()
                    .flex_none()
                    .h(metrics::PROPERTIES_FOOTER_HEIGHT)
                    .pl(metrics::PROPERTIES_PADDING)
                    .pr(metrics::DIALOG_LIST_PADDING_X + metrics::DIALOG_LIST_PADDING_Y)
                    .gap(metrics::DIALOG_GAP)
                    .border_t_1()
                    .border_color(c.border)
                    .child(
                        Button::new("windows-properties")
                            .label(text::WINDOWS_PROPERTIES)
                            .outline()
                            .h(metrics::DIALOG_BUTTON_HEIGHT)
                            .tooltip(text::WINDOWS_PROPERTIES_TIP)
                            .on_click(cx.listener(|card, _, window, cx| {
                                card.windows_properties(window, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .gap(metrics::DIALOG_GAP)
                            .text_size(metrics::TEXT_SMALL)
                            .text_color(c.muted)
                            .child(key_chip(text::KEY_HINT.0.into(), cx))
                            .child(text::KEY_HINT.1),
                    )
                    .child(
                        Button::new("properties-done")
                            .label(text::CLOSE_BUTTON)
                            .primary()
                            .h(metrics::DIALOG_BUTTON_HEIGHT)
                            .ml(metrics::DIALOG_GAP)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
            .into_any_element()
    }
}
