//! Arranging a page's sections, shared by the sidebar (Phase 2 task 7) and the Home page: the
//! right-click menu on a section's heading (move up, move down, hide, and the settings page),
//! the menu of the line left when every section is hidden ("Show all sections"), and the one
//! way to change an arrangement (through the settings, so it's saved and the settings page
//! agrees).
//!
//! Each kind of section says where its arrangement lives and what it's called by implementing
//! [`Arranged`] beside its own feature (`crate::sidebar::sections`, `crate::explorer::home_page`).

use gpui::{Action, App};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use shile_core::Settings;
use shile_core::section_order::{SectionKind, SectionOrder, Step};
use shile_ui::components::note_menu_opened;

use crate::{settings, strings};

/// A kind of section the user can arrange.
pub trait Arranged: SectionKind {
    /// Names this kind in element ids (`"sidebar"`, `"home"`), so two lists never clash.
    const KEY: &'static str;
    /// The menu item that opens this page's settings ("Sidebar settings…").
    const SETTINGS_ITEM: &'static str;

    /// Where the arrangement is kept in the settings.
    fn order(settings: &Settings) -> &SectionOrder<Self>;
    /// The same, to change.
    fn order_mut(settings: &mut Settings) -> &mut SectionOrder<Self>;
    /// The section's name, as its heading shows it.
    fn name(self) -> &'static str;
    /// What the section holds (the settings page's description).
    fn about(self) -> &'static str;
    /// A number for the section's element ids.
    fn number(self) -> usize;
    /// The action opening the settings page on this page's category.
    fn open_settings() -> Box<dyn Action>;
}

/// The arrangement of `S`'s sections.
pub fn order<S: Arranged>(cx: &App) -> &SectionOrder<S> {
    S::order(settings::current(cx))
}

/// Changes the arrangement of `S`'s sections (saved like any setting).
pub fn change<S: Arranged>(cx: &mut App, edit: impl FnOnce(&mut SectionOrder<S>)) {
    settings::update(cx, |settings| edit(S::order_mut(settings)));
}

/// A section heading's right-click menu: move up or down (past the next *shown* section, so the
/// page visibly changes), hide, and the settings page.
pub fn heading_menu<S: Arranged>(menu: PopupMenu, section: S, cx: &App) -> PopupMenu {
    note_menu_opened();
    let order = order::<S>(cx);
    menu.item(
        PopupMenuItem::new(strings::SECTION_MENU_UP)
            .disabled(!order.can_move_among_shown(section, Step::Up))
            .on_click(move |_, _, cx| {
                change::<S>(cx, |o| o.move_among_shown(section, Step::Up));
            }),
    )
    .item(
        PopupMenuItem::new(strings::SECTION_MENU_DOWN)
            .disabled(!order.can_move_among_shown(section, Step::Down))
            .on_click(move |_, _, cx| {
                change::<S>(cx, |o| o.move_among_shown(section, Step::Down));
            }),
    )
    .item(
        PopupMenuItem::new(strings::SECTION_MENU_HIDE)
            .on_click(move |_, _, cx| change::<S>(cx, |o| o.set_shown(section, false))),
    )
    .separator()
    .item(settings_item::<S>())
}

/// The menu of the line left when every section is hidden: show them all, or the settings page.
pub fn all_hidden_menu<S: Arranged>(menu: PopupMenu) -> PopupMenu {
    note_menu_opened();
    menu.item(
        PopupMenuItem::new(strings::SECTION_MENU_SHOW_ALL)
            .on_click(|_, _, cx| change::<S>(cx, SectionOrder::show_all)),
    )
    .separator()
    .item(settings_item::<S>())
}

/// Opens the settings page on `S`'s category, in the side in use.
pub fn settings_item<S: Arranged>() -> PopupMenuItem {
    PopupMenuItem::new(S::SETTINGS_ITEM).on_click(|_, window, cx| {
        window.dispatch_action(S::open_settings(), cx);
    })
}
