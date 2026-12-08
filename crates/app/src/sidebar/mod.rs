//! The sidebar (DESIGN.md, "Sidebar"): a Home row at the top (the Home page, Phase 2 task 8), then
//! the user's favorites ([`favorites`]), the colour tags ([`tags`]), the drives under
//! DRIVES, each with its free space beside the name and a usage bar below (hover for the total
//! size), and NETWORK ([`network`]), in the order the user chose and without what they hid
//! ([`sections`]). The current folder's item is highlighted. An arrow beside each drive opens its
//! folder tree ([`tree`]). A drive that can be ejected (USB drive, memory card, disc drive) has
//! an eject button at the far right ([`eject_button`], `crate::eject`; owner's choice: always
//! shown).
//!
//! Drawn by the window beside its sides ([`crate::shell`]), for the side in use: it passes in
//! where that side is and what to do on a click. A click goes
//! to the place; a middle-click opens it in a new tab ([`goes_to`]). A right-click on a drive,
//! network place, favorite or folder in the tree shows Windows' menu for it, with Shile's own
//! entries on top ([`opens_menu`]; the folder view shows and carries it out, see
//! `explorer::context_menu::sidebar`). Section headings keep Shile's own small menus;
//! a click on one collapses its section or opens it again ([`headings`]).
//!
//! A strip is fixed at the bottom, under the part that scrolls ([`bottom_strip`]): the window
//! passes in what goes there (the workspace picker, `crate::workspaces::menu`); the Recycle Bin's
//! button sits at its right ([`bin_button`]).

use shile_ui::metrics::dp;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::{h_flex, v_flex};
use shile_core::places::{DriveKind, KnownFolder};
use shile_core::sidebar_layout::Section;
use shile_core::{Location, Place, Visibility};
use shile_ui::components::{text_tooltip, usage_bar};
use shile_ui::{ActiveColors as _, Colors, fonts, icons::Icon, metrics};

use crate::drag_drop::zones::{self, Depth, Zone};
use crate::explorer::OpenIn;
use crate::places::Places;
use crate::{keymap, shortcut_list, strings};

mod favorites;
mod headings;
mod network;
mod sections;
mod tags;
mod tree;

pub use favorites::{Editing, OnRename};
pub use sections::{change as change_layout, is_hidden as is_place_hidden};
pub use tree::SidebarTree;

/// Height of a drive's first line (its name and free space); the usage bar sits under it.
const DRIVE_NAME_HEIGHT: gpui::Rems = dp(20.);

/// The Recycle Bin button's width and height (it sits in the 28 px bottom strip).
const BIN_BUTTON_SIZE: gpui::Rems = dp(24.);

/// The eject button's width and height (it sits on a drive's 20 px name line).
const EJECT_BUTTON_SIZE: gpui::Rems = dp(20.);

/// Space between one section and the next heading.
const SECTION_GAP: gpui::Rems = dp(12.);

/// What a click on a sidebar item does: go to the place, here or in a new tab.
pub type OnNavigate = Rc<dyn Fn(Place, OpenIn, &mut Window, &mut App)>;

/// What a sidebar row's right-click menu is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuFor {
    /// A folder in a drive's tree.
    Folder(Location),
    /// A drive or network place (it can be hidden from the sidebar).
    Place(Location),
    /// The favorite at this position in the list.
    Favorite(usize, Location),
}

impl MenuFor {
    /// The folder (or drive, or share) the menu is for.
    pub fn location(&self) -> &Location {
        match self {
            Self::Folder(location) | Self::Place(location) | Self::Favorite(_, location) => {
                location
            }
        }
    }
}

/// Shows a sidebar row's right-click menu (`true`: Shift was held, for Windows' extra entries).
/// `None` while the side in use shows the settings page: there's no folder view to carry the
/// menu out, so rows have no menu then.
pub type OnMenu = Option<Rc<dyn Fn(MenuFor, bool, &mut Window, &mut App)>>;

/// Makes a right-click on `item` show its menu (as the button comes up, as in Explorer and the
/// file list).
fn opens_menu(
    item: gpui::Stateful<gpui::Div>,
    menu_for: MenuFor,
    on_menu: &OnMenu,
) -> gpui::Stateful<gpui::Div> {
    let Some(on_menu) = on_menu.clone() else {
        return item;
    };
    item.on_mouse_up(gpui::MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        on_menu(menu_for.clone(), event.modifiers.shift, window, cx);
    })
}

/// Makes `item` go to `target` when clicked, or open it in a new tab on a middle-click.
fn goes_to(
    item: gpui::Stateful<gpui::Div>,
    target: impl Into<Place>,
    on_navigate: &OnNavigate,
) -> gpui::Stateful<gpui::Div> {
    let target = target.into();
    let (on_click, on_middle_click) = (on_navigate.clone(), on_navigate.clone());
    let new_tab_target = target.clone();
    item.on_click(move |_, window, cx| on_click(target.clone(), OpenIn::Here, window, cx))
        .on_aux_click(move |event, window, cx| {
            if event.is_middle_click() {
                on_middle_click(new_tab_target.clone(), OpenIn::NewTab, window, cx);
            }
        })
}

/// The icon of one of Windows' main folders (shared with the Home page).
pub fn folder_icon(folder: KnownFolder) -> Icon {
    match folder {
        KnownFolder::Home => Icon::UserFolder,
        KnownFolder::Desktop => Icon::Desktop,
        KnownFolder::Documents => Icon::Documents,
        KnownFolder::Downloads => Icon::Downloads,
        KnownFolder::Pictures => Icon::Pictures,
        KnownFolder::Music => Icon::Music,
        KnownFolder::Videos => Icon::Videos,
    }
}

/// The icon of a kind of drive (shared with the Home page).
pub fn drive_icon(kind: DriveKind) -> Icon {
    match kind {
        DriveKind::Local | DriveKind::Unknown => Icon::Drive,
        DriveKind::Removable => Icon::UsbDrive,
        DriveKind::Network => Icon::NetworkDrive,
        DriveKind::Optical => Icon::OpticalDrive,
        DriveKind::Ram => Icon::RamDrive,
    }
}

/// Draws the sidebar. `current` is the place being shown (none while the side in use shows the
/// settings page); `visibility` says whether the tree shows hidden folders; `on_menu` shows a
/// row's right-click menu. The Home row comes
/// first, then the sections in the user's order, without the ones they hid ([`sections`]);
/// `bottom` goes in the strip fixed at the bottom; `width` is how wide it all is
/// ([`crate::pane_widths`]).
#[allow(clippy::too_many_arguments)]
pub fn render(
    current: Option<&Place>,
    visibility: &Visibility,
    tree: &Entity<SidebarTree>,
    on_navigate: OnNavigate,
    on_menu: &OnMenu,
    editing: &Editing,
    bottom: AnyElement,
    width: gpui::Rems,
    cx: &App,
) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let tree_state = tree.read(cx);
    let shown = sections::layout(cx).shown();
    let at_home = current.is_some_and(Place::is_home);
    let in_bin = current.is_some_and(Place::is_recycle_bin);
    let bin_full = crate::recycle_bin::BinWatch::is_full(cx);
    let tag = current.and_then(Place::tag);
    let current = current.and_then(Place::folder);
    // Everything in the list, in order: an item's position here is what scrolling to it needs.
    let mut items = vec![
        home_row(at_home, &on_navigate, &c, cx),
        div().flex_none().h(SECTION_GAP).into_any_element(),
    ];
    let mut current_row = None;
    if shown.is_empty() {
        items.push(sections::all_hidden(&c));
    }
    for (n, section) in shown.iter().enumerate() {
        let last = n + 1 == shown.len();
        match section {
            // FAVORITES ends with its own drop space, which also spaces it from what follows.
            Section::Favorites => {
                items.extend(favorites::render(
                    current,
                    editing,
                    &on_navigate,
                    on_menu,
                    tree.entity_id(),
                    &c,
                    cx,
                ));
                continue;
            }
            Section::Tags => {
                items.extend(tags::render(tag, &on_navigate, &c, cx));
            }
            Section::Drives => {
                let handlers = (&on_navigate, on_menu);
                current_row = drives(&mut items, current, visibility, tree, handlers, &c, cx);
            }
            Section::Network => {
                items.extend(network::render(current, &on_navigate, on_menu, &c, cx));
            }
        }
        if !last {
            items.push(div().flex_none().h(SECTION_GAP).into_any_element());
        }
    }
    tree_state.scroll_into_view(current_row);
    let scrolling = v_flex()
        .id("sidebar")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(tree_state.scroll_handle())
        .px(dp(8.))
        .py(dp(10.))
        .gap(metrics::SIDEBAR_ROW_GAP)
        .children(items);
    v_flex()
        .flex_none()
        .w(width)
        .h_full()
        .bg(c.bg)
        .border_r_1()
        .border_color(c.border)
        .child(scrolling)
        .child(bottom_strip(
            bottom,
            bin_button(in_bin, bin_full, &on_navigate, &c),
            &c,
        ))
}

/// The strip fixed at the bottom, under a line, holding `content` and the Recycle Bin's button at
/// the right. As high as the status bar beside it, so their lines meet.
fn bottom_strip(content: AnyElement, bin: AnyElement, c: &Colors) -> impl IntoElement {
    h_flex()
        .id("sidebar-bottom")
        .flex_none()
        .h(metrics::STATUS_BAR_HEIGHT)
        .px(dp(8.))
        .gap(dp(4.))
        .border_t_1()
        .border_color(c.border)
        .child(content)
        .child(bin)
}

/// The Recycle Bin's button: goes there (a middle-click: in a new tab); highlighted while it shows.
/// Its icon is an empty bin, or (`full`) one with something in it.
fn bin_button(here: bool, full: bool, on_navigate: &OnNavigate, c: &Colors) -> AnyElement {
    let c = *c;
    let (icon, tooltip) = if full {
        (Icon::BinFull, strings::recycle_bin::TOOLTIP_BUTTON)
    } else {
        (Icon::Delete, strings::recycle_bin::TOOLTIP_BUTTON_EMPTY)
    };
    let button = div()
        .id("recycle-bin-button")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(BIN_BUTTON_SIZE)
        .rounded(metrics::RADIUS)
        .cursor_pointer()
        .when(here, |this| this.bg(c.panel))
        .when(!here, |this| this.hover(move |s| s.bg(c.hover)))
        .tooltip(text_tooltip(tooltip))
        .child(icon.render(metrics::ICON_SIZE, if here { c.accent } else { c.muted }));
    goes_to(button, Place::RecycleBin, on_navigate).into_any_element()
}

/// The Home row, above the sections: goes to the Home page.
fn home_row(here: bool, on_navigate: &OnNavigate, c: &Colors, cx: &App) -> AnyElement {
    let row = item("home-page", here, c)
        .h(metrics::SIDEBAR_ITEM_HEIGHT)
        .child(Icon::Home.render(metrics::ICON_SIZE, if here { c.accent } else { c.muted }))
        .child(label(strings::HOME_TITLE, c))
        .tooltip(text_tooltip(shortcut_list::tip(
            strings::TOOLTIP_HOME,
            &keymap::GoHome,
            cx,
        )));
    goes_to(row, Place::Home, on_navigate).into_any_element()
}

/// Adds the DRIVES section to `items`: the heading, then (unless it's collapsed) each drive the user
/// hasn't hidden with its folder tree under it. Returns the current folder's position in `items`, if it's there.
fn drives(
    items: &mut Vec<AnyElement>,
    current: Option<&Location>,
    visibility: &Visibility,
    tree: &Entity<SidebarTree>,
    (on_navigate, on_menu): (&OnNavigate, &OnMenu),
    c: &Colors,
    cx: &App,
) -> Option<usize> {
    let places = Places::global(cx).read(cx);
    let tree_state = tree.read(cx);
    let mut current_row = None;
    items.push(headings::with_menu(Section::Drives, c, cx).into_any_element());
    if headings::is_collapsed(Section::Drives, cx) {
        // Opening the section later mustn't jump to the current folder.
        tree_state.forget_scroll();
        return None;
    }
    for drive in places.drives() {
        let root = drive.location();
        if sections::is_hidden(&root, cx) {
            continue;
        }
        let here = current.is_some_and(|current| root.same_folder(current));
        let usage = drive.used_fraction();
        let free = drive.free_text();
        let tooltip = free
            .as_deref()
            .zip(drive.total_text())
            .map(|(free, total)| strings::free_of_total(free, &total));
        let tooltip = drive_tooltip(drive, tooltip);
        let arrow = tree::arrow(
            &root,
            tree_state.tree().arrow(&root, visibility),
            DRIVE_NAME_HEIGHT,
            visibility,
            tree,
            c,
        );
        let (below, current_below) = tree::rows(
            &root,
            current,
            visibility,
            tree,
            (on_navigate, on_menu),
            c,
            cx,
        );
        let row = item(("drive", drive.letter as usize), here, c);
        let row = drop_into(
            row,
            drop_id(tree.entity_id(), format!("drive:{}", drive.letter)),
            root.path(),
            drive.label(strings::drive_kind),
            cx,
        )
        .py(dp(5.))
        .pl_0()
        .items_start()
        .child(arrow)
        .child(div().h(DRIVE_NAME_HEIGHT).flex().items_center().child(
            drive_icon(drive.kind).render(
                metrics::ICON_SIZE,
                match (here, drive.connected) {
                    (true, _) => c.accent,
                    (false, true) => c.muted,
                    (false, false) => c.faint,
                },
            ),
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(dp(3.))
                // Name on the left, free space on the right.
                .child(
                    h_flex()
                        .h(DRIVE_NAME_HEIGHT)
                        .gap(dp(8.))
                        .child(
                            label(&drive.label(strings::drive_kind), c)
                                .flex_1()
                                .when(!drive.connected, |this| this.text_color(c.faint)),
                        )
                        .when_some(free, |this, free| {
                            this.child(
                                div()
                                    .flex_none()
                                    .relative()
                                    .top(metrics::TEXT_BESIDE_ICON_NUDGE)
                                    .font_family(fonts::MONO_FAMILY)
                                    .text_size(metrics::TEXT_MONO_SMALL)
                                    .text_color(c.muted)
                                    .child(free),
                            )
                        })
                        .when(drive.ejectable, |this| {
                            this.child(eject_button(drive, c, cx))
                        }),
                )
                .when_some(usage, |this, used| this.child(usage_bar(used, c))),
        )
        .when_some(tooltip, |this, tooltip| this.tooltip(text_tooltip(tooltip)));
        let row = opens_menu(row, MenuFor::Place(root.clone()), on_menu);
        items.push(goes_to(row, root, on_navigate).into_any_element());
        if let Some(row) = current_below {
            // The drive's own row is at `items.len() - 1`; its tree rows follow it.
            current_row = Some(items.len() + row);
        }
        items.extend(below);
    }
    current_row
}

/// A drive's tooltip: its space, and for a network drive where it leads.
pub fn drive_tooltip(drive: &shile_core::places::Drive, space: Option<String>) -> Option<String> {
    match &drive.share {
        Some(share) => Some(strings::network::drive_tooltip(
            share,
            drive.connected,
            space.as_deref(),
        )),
        None => space,
    }
}

/// A drive's eject button: ejects it (`crate::eject`); dimmed while that's under way. Its clicks
/// stay its own (the row would go to the drive).
fn eject_button(drive: &shile_core::places::Drive, c: &Colors, cx: &App) -> AnyElement {
    let c = *c;
    let busy = crate::eject::is_ejecting(drive.letter, cx);
    let tooltip = if busy {
        strings::drives::EJECTING.to_owned()
    } else {
        strings::drives::eject_tooltip(&drive.label(strings::drive_kind))
    };
    let for_click = drive.clone();
    div()
        .id(("eject", drive.letter as usize))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(EJECT_BUTTON_SIZE)
        .rounded(metrics::RADIUS)
        .when(!busy, |this| {
            this.cursor_pointer()
                .hover(move |s| s.bg(c.panel))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    crate::eject::eject(&for_click, window, cx);
                })
        })
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_aux_click(|_, _, cx| cx.stop_propagation())
        .tooltip(text_tooltip(tooltip))
        .child(Icon::Eject.render(
            metrics::EJECT_ICON_SIZE,
            if busy { c.border } else { c.muted },
        ))
        .into_any_element()
}

/// A clickable sidebar row; the current folder's row is highlighted. Its left padding is the
/// arrow column, so rows with and without a tree arrow have their icons lined up.
fn item(id: impl Into<ElementId>, here: bool, c: &Colors) -> gpui::Stateful<gpui::Div> {
    let c = *c;
    h_flex()
        .id(id)
        .flex_none()
        .w_full()
        .pl(metrics::SIDEBAR_ARROW_COLUMN)
        .pr(dp(8.))
        .gap(metrics::SIDEBAR_ITEM_GAP)
        .rounded(metrics::SIDEBAR_ITEM_RADIUS)
        .cursor_pointer()
        .when(here, |this| this.bg(c.panel))
        .when(!here, |this| this.hover(move |s| s.bg(c.hover)))
}

/// A drop zone's id, unique to this window's sidebar (`scope`: the window's sidebar tree), so
/// another window's sidebar never shows the highlight.
fn drop_id(scope: gpui::EntityId, what: impl std::fmt::Display) -> ElementId {
    ElementId::Name(format!("drop-sidebar:{}:{what}", scope.as_u64()).into())
}

/// Makes a sidebar row take files dropped on it into `folder` ([`crate::drag_drop`]), outlined
/// while they would land there. Call it before giving the row its children (the outline goes
/// under them).
fn drop_into(
    row: gpui::Stateful<gpui::Div>,
    id: impl Into<ElementId>,
    folder: std::path::PathBuf,
    name: String,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let zone = Zone::into(id, folder, name, Depth::Item);
    let hovered = zones::is_hovered(&zone.id, cx);
    let row = row.relative().when(hovered, |row| {
        row.child(zones::outline(metrics::SIDEBAR_ITEM_RADIUS, cx))
    });
    zones::zone(row, move |_, _| Some(zone.clone()))
}

/// An item's name, nudged down to line up with its icon.
fn label(text: &str, c: &Colors) -> gpui::Div {
    div()
        .relative()
        .top(metrics::SIDEBAR_TEXT_NUDGE)
        .min_w_0()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .text_size(metrics::TEXT_BASE)
        .text_color(c.text)
        .child(text.to_owned())
}
