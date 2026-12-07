//! The Recycle Bin's right-click menu (Phase 3 task 11d, owner 2026-12-04): Windows' own Bin
//! menu, as in Explorer, painted in Shile's style like every other right-click menu
//! ([`crate::windows_menu`]).
//!
//! - **On items** (a right-click on a row selects it first, unless it's part of the selection):
//!   Windows' Restore, Cut, Delete and Properties. Restore and Delete are Shile's own
//!   ([`BinVerb`]): Restore goes through Shile's restore (asks about taken names, one Ctrl+Z sends
//!   the items back), Delete asks before deleting for good (S1). Cut and Properties are Windows':
//!   a cut item pasted in Shile is restored there ([`crate::explorer`]'s paste), in Explorer it
//!   moves out as Explorer does it.
//! - **On the empty space** (the selection is cleared): Shile's Sort by ▸ (the Bin's columns, then
//!   the direction), Refresh and Undo / Redo (when there's something to undo or redo) at the top,
//!   then Windows' Empty Recycle Bin (Shile's: asks first) and Properties.
//!
//! The menu key and Shift+F10 open it from the keyboard, on the selected row, or for the empty
//! space at the list's top left. A choice acts only if the selection is still what the menu was
//! for (S5); otherwise Shile says so and does nothing.

use std::path::PathBuf;

use gpui::{Context, Modifiers, Window};
use shile_core::file_ops::Kind;
use shile_core::recycle_bin::{BinColumn, BinOrder};
use shile_core::shell_menu::{BinVerb, Choice, ExactPath, OwnEntry, OwnItem};
use shile_platform::shell_menu::MenuError;

use super::RecycleBinPage;
use crate::file_ops::{self, notices::Notice};
use crate::strings::context_menu as text;
use crate::{keymap, shortcut_list, strings, windows_menu};

/// Shile's own entries in the Bin's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BinOwn {
    SortBy(BinColumn),
    Ascending,
    Descending,
    Refresh,
    Undo,
    Redo,
}

impl BinOwn {
    /// Every entry, for looking one up by its id.
    fn all() -> impl Iterator<Item = Self> {
        BinColumn::ALL.map(Self::SortBy).into_iter().chain([
            Self::Ascending,
            Self::Descending,
            Self::Refresh,
            Self::Undo,
            Self::Redo,
        ])
    }

    fn id(self) -> u32 {
        match self {
            Self::SortBy(column) => BinColumn::ALL
                .iter()
                .position(|&c| c == column)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0),
            Self::Ascending => 20,
            Self::Descending => 21,
            Self::Refresh => 30,
            Self::Undo => 31,
            Self::Redo => 32,
        }
    }

    fn from_id(id: u32) -> Option<Self> {
        Self::all().find(|own| own.id() == id)
    }
}

/// How things stood when the menu opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Snapshot {
    /// The menu is for the empty space (else for the selected items).
    empty_space: bool,
    order: BinOrder,
    /// What Undo and Redo would undo or redo then.
    undo: Option<Kind>,
    redo: Option<Kind>,
}

/// One item of Shile's part of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    /// An entry, dotted when on.
    Entry(BinOwn, bool),
    Submenu(&'static str, Vec<Item>),
    Line,
}

/// Shile's entries: on the empty space, Sort by ▸ (the columns, a line, the direction), Refresh,
/// and Undo / Redo when there's something to undo or redo; none on items (Windows' Restore, Cut,
/// Delete and Properties are what Explorer offers there).
fn layout(s: &Snapshot) -> Vec<Item> {
    if !s.empty_space {
        return Vec::new();
    }
    let mut sort: Vec<Item> = BinColumn::ALL
        .into_iter()
        .map(|column| Item::Entry(BinOwn::SortBy(column), s.order.key == column))
        .collect();
    sort.push(Item::Line);
    sort.push(Item::Entry(BinOwn::Ascending, !s.order.descending));
    sort.push(Item::Entry(BinOwn::Descending, s.order.descending));
    let mut items = vec![
        Item::Submenu(text::SORT_BY, sort),
        Item::Entry(BinOwn::Refresh, false),
    ];
    if s.undo.is_some() {
        items.push(Item::Entry(BinOwn::Undo, false));
    }
    if s.redo.is_some() {
        items.push(Item::Entry(BinOwn::Redo, false));
    }
    items
}

/// Words `items` for the helper, with their shortcuts.
fn to_items(items: &[Item], s: &Snapshot, cx: &gpui::App) -> Vec<OwnItem> {
    items
        .iter()
        .map(|item| match item {
            Item::Entry(own, on) => OwnEntry::new(own.id(), label(*own, s))
                .keys(keys(*own, cx))
                .dotted(*on)
                .into(),
            Item::Submenu(label, items) => OwnItem::Submenu {
                label: (*label).to_owned(),
                items: to_items(items, s, cx),
            },
            Item::Line => OwnItem::Line,
        })
        .collect()
}

fn label(own: BinOwn, s: &Snapshot) -> String {
    match own {
        BinOwn::SortBy(column) => super::list::heading(column).to_owned(),
        BinOwn::Ascending => strings::SORT_ASCENDING.to_owned(),
        BinOwn::Descending => strings::SORT_DESCENDING.to_owned(),
        BinOwn::Refresh => text::REFRESH.to_owned(),
        BinOwn::Undo => text::step(true, s.undo),
        BinOwn::Redo => text::step(false, s.redo),
    }
}

/// The shortcut that does the same as an entry, if there is one.
fn keys(own: BinOwn, cx: &gpui::App) -> Option<String> {
    let action: Box<dyn gpui::Action> = match own {
        BinOwn::Refresh => Box::new(keymap::Refresh),
        BinOwn::Undo => Box::new(keymap::Undo),
        BinOwn::Redo => Box::new(keymap::Redo),
        _ => return None,
    };
    shortcut_list::hint(action.as_ref(), cx)
}

/// What a menu was opened for, to check it still holds when the choice comes back.
struct Asked {
    /// Where the Bin stores the items (empty: the empty space).
    items: Vec<PathBuf>,
    snapshot: Snapshot,
}

impl RecycleBinPage {
    /// The right button came up on `row`: it's selected first (unless it's part of the
    /// selection), then the menu for the selection opens.
    pub(super) fn row_menu(
        &mut self,
        row: usize,
        held: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rows.get(row).is_none() {
            return;
        }
        self.row_right_clicked(row, cx);
        self.open_menu(held.shift, None, window, cx);
    }

    /// The right button came up on the list's empty space: the Bin's own menu.
    pub(super) fn space_menu(
        &mut self,
        held: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_selection(cx);
        self.open_menu(held.shift, None, window, cx);
    }

    /// The menu key or Shift+F10: the selection's menu at the cursor's row, or the empty space's.
    pub fn keyboard_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = self
            .selection
            .cursor()
            .filter(|&row| self.selection.is_selected(row))
            .or_else(|| self.selection.rows().next());
        let at = crate::explorer::keyboard_point(&self.scroll, row, window);
        self.open_menu(false, at, window, cx);
    }

    /// Where the Bin stores the selected items.
    fn selected_stored(&self) -> Vec<PathBuf> {
        self.selection
            .rows()
            .filter_map(|row| self.rows.get(row))
            .map(|item| item.stored.clone())
            .collect()
    }

    /// Asks the helper for the menu for the selection (none: the empty space), at `at` (screen
    /// pixels) or the pointer.
    fn open_menu(
        &mut self,
        extended: bool,
        at: Option<(i32, i32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.selected_stored();
        let snapshot = Snapshot {
            empty_space: items.is_empty(),
            order: self.order,
            undo: file_ops::next_undo(cx),
            redo: file_ops::next_redo(cx),
        };
        let own = to_items(&layout(&snapshot), &snapshot, cx);
        let Some(mut request) =
            windows_menu::request(&PathBuf::new(), &items, extended, own, at, window, cx)
        else {
            return;
        };
        request.bin = true;
        request.folder = ExactPath::default();
        request.taken = BinVerb::all_verbs();
        let asked = Asked { items, snapshot };
        windows_menu::show(request, window, cx, move |page, closed, window, cx| {
            page.menu_closed(&asked, closed, window, cx);
        });
    }

    fn menu_closed(
        &mut self,
        asked: &Asked,
        closed: Result<Choice, MenuError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match closed {
            Ok(Choice::Nothing | Choice::Windows(_)) => {}
            Ok(Choice::Own(id)) => match BinOwn::from_id(id) {
                Some(own) => self.do_own(own, asked, window, cx),
                None => log::warn!("the Recycle Bin's menu answered with an unknown entry {id}"),
            },
            Ok(Choice::Taken(verb)) => match BinVerb::from_verb(&verb) {
                Some(taken) => self.do_taken(taken, asked, window, cx),
                None => log::warn!("the Recycle Bin's menu answered with an unknown verb {verb:?}"),
            },
            Err(e) => windows_menu::couldnt_show(&e, window, cx),
        }
    }

    fn do_own(&mut self, own: BinOwn, asked: &Asked, window: &mut Window, cx: &mut Context<Self>) {
        match own {
            BinOwn::SortBy(column) => self.set_order(self.order.chosen(column), cx),
            BinOwn::Ascending => self.set_order(self.order.with_descending(false), cx),
            BinOwn::Descending => self.set_order(self.order.with_descending(true), cx),
            BinOwn::Refresh => self.reread(cx),
            BinOwn::Undo | BinOwn::Redo => {
                let undo = own == BinOwn::Undo;
                let (said, now) = if undo {
                    (asked.snapshot.undo, file_ops::next_undo(cx))
                } else {
                    (asked.snapshot.redo, file_ops::next_redo(cx))
                };
                if said != now {
                    file_ops::tell(&Notice::plain(text::STEP_CHANGED_MEANWHILE), window, cx);
                } else if undo {
                    file_ops::undo(window, cx);
                } else {
                    file_ops::redo(window, cx);
                }
            }
        }
    }

    /// Windows' Restore, Delete or Empty Recycle Bin, done Shile's way.
    fn do_taken(
        &mut self,
        taken: BinVerb,
        asked: &Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Emptying asks about the whole Bin as it is then, whatever was selected.
        if taken != BinVerb::Empty && self.selected_stored() != asked.items {
            file_ops::tell(&Notice::plain(text::CHANGED_MEANWHILE), window, cx);
            return;
        }
        match taken {
            BinVerb::Restore => self.restore(window, cx),
            BinVerb::Delete => self.ask_delete_selected(window, cx),
            BinVerb::Empty => self.ask_empty(window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                Item::Entry(own, true) => format!("{own:?} •"),
                Item::Entry(own, false) => format!("{own:?}"),
                Item::Submenu(label, _) => format!("{label} >"),
                Item::Line => "-".to_owned(),
            })
            .collect()
    }

    #[test]
    fn items_get_only_windows_entries() {
        let s = Snapshot {
            empty_space: false,
            undo: Some(Kind::Delete),
            ..Snapshot::default()
        };
        assert!(layout(&s).is_empty());
    }

    #[test]
    fn the_empty_space_sorts_refreshes_and_undoes_as_explorer_does() {
        let s = Snapshot {
            empty_space: true,
            order: BinOrder {
                key: BinColumn::Size,
                descending: true,
            },
            undo: None,
            redo: None,
        };
        let items = layout(&s);
        assert_eq!(entries(&items), ["Sort by >", "Refresh"]);
        let Item::Submenu(_, sort) = &items[0] else {
            panic!("Sort by first");
        };
        assert_eq!(
            entries(sort),
            [
                "SortBy(Name)",
                "SortBy(OriginalLocation)",
                "SortBy(Deleted)",
                "SortBy(Size) •",
                "SortBy(Type)",
                "SortBy(Modified)",
                "-",
                "Ascending",
                "Descending •",
            ]
        );
        let with_steps = Snapshot {
            undo: Some(Kind::Restore),
            redo: Some(Kind::Delete),
            ..s
        };
        assert_eq!(
            entries(&layout(&with_steps)),
            ["Sort by >", "Refresh", "Undo", "Redo"]
        );
    }

    #[test]
    fn every_entry_has_its_own_id() {
        let all: Vec<BinOwn> = BinOwn::all().collect();
        for own in &all {
            assert_eq!(BinOwn::from_id(own.id()), Some(*own));
        }
        let mut ids: Vec<u32> = all.iter().map(|own| own.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
        assert_eq!(BinOwn::from_id(99), None);
    }
}
