//! The breadcrumb's `›` separators (Phase 2 task 10): each one opens a list of the folders inside
//! the folder to its left, with the one the path goes through ticked, so a neighbouring folder is
//! one click away (as in Explorer). Lists are read on helper threads ([`FolderLists`]), so a slow
//! drive or network folder never holds up the window ("Loading…" until it answers). Which folders
//! show follows the hidden-items switches.

use shile_ui::metrics::{self, dp};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::archives::BrowseFs;
use gpui::{
    App, ClickEvent, Context, Div, Entity, InteractiveElement, Interactivity, IntoElement,
    ParentElement as _, RenderOnce, Stateful, StatefulInteractiveElement as _, StyleRefinement,
    Styled, WeakEntity, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::Selectable;
use gpui_component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use shile_core::folder_tree::folders_of;
use shile_core::{Entry, Fs as _, FsError, Location};
use shile_ui::{ActiveColors as _, icons::Icon};

use super::address_bar::{AddressBar, AddressBarEvent};
use crate::{settings, strings};

/// The tallest a list gets before it scrolls.
const MAX_HEIGHT: f32 = 420.;

/// What a folder's listing gave.
type Listed = Result<Vec<Entry>, FsError>;

/// The folder lists read for one path field. A list is read when the mouse comes to rest on its
/// `›` (so it's usually ready by the click, and the menu can open at the ticked folder) or when
/// the menu opens. They're forgotten when the path field moves to another place, and read again
/// on each new hover, so they're never far out of date.
#[derive(Default)]
pub struct FolderLists {
    done: HashMap<String, Listed>,
    reading: HashSet<String>,
}

impl FolderLists {
    /// Forgets every list (the path field shows another place).
    pub fn clear(&mut self) {
        self.done.clear();
    }

    /// The list read for `folder`, if it's in.
    fn get(&self, folder: &Location) -> Option<&Listed> {
        self.done.get(&key(folder))
    }

    /// Reads `folder` on a helper thread (unless it's being read already).
    fn read(&mut self, folder: &Location, cx: &mut Context<Self>) {
        let key = key(folder);
        if !self.reading.insert(key.clone()) {
            return;
        }
        let (sender, receiver) = futures::channel::oneshot::channel();
        let path = folder.path();
        let spawned = std::thread::Builder::new()
            .name("crumb-menu".to_owned())
            .spawn(move || {
                // The receiver is gone if the path field closed meanwhile; nothing to do then.
                if sender.send(BrowseFs.read_dir(&path)).is_err() {}
            });
        if let Err(e) = spawned {
            log::warn!("could not list {folder} for the breadcrumb: {e}");
            self.reading.remove(&key);
            self.done.insert(key, Err(FsError::Other(e.to_string())));
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            let listed = receiver
                .await
                .unwrap_or_else(|_| Err(FsError::Other("the listing stopped".to_owned())));
            let stored = this.update(cx, |this, cx| {
                this.reading.remove(&key);
                this.done.insert(key, listed);
                cx.notify();
            });
            if stored.is_err() {
                log::debug!("a breadcrumb folder list arrived after its path field closed");
            }
        })
        .detach();
    }
}

/// How lists are filed: Windows paths ignore letter case.
fn key(folder: &Location) -> String {
    folder.to_string().to_lowercase()
}

/// One `›` separator: the folders inside `parent`, with `through` (the next folder on the path)
/// ticked. `index` keeps each separator's menu apart.
pub fn separator(
    index: usize,
    parent: Location,
    through: Option<String>,
    bar: WeakEntity<AddressBar>,
    lists: Entity<FolderLists>,
) -> impl IntoElement {
    let hovered = {
        let (lists, parent) = (lists.clone(), parent.clone());
        move |hovered: &bool, _: &mut Window, cx: &mut App| {
            if *hovered {
                lists.update(cx, |lists, cx| lists.read(&parent, cx));
            }
        }
    };
    let chevron = Chevron {
        base: div().id(("crumb-separator", index)).on_hover(hovered),
        open: false,
    };
    // The path field turns into a text box when clicked; a click on a separator stays here.
    div()
        .id(("crumb-separator-holder", index))
        .flex_none()
        .tooltip(shile_ui::components::no_tooltip())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(chevron.dropdown_menu(move |menu, window, cx| {
            open(menu, &parent, through.clone(), &bar, &lists, window, cx)
        }))
}

/// Fills the menu from the list already read, or starts with "Loading…" and fills it when the
/// list arrives.
fn open(
    menu: PopupMenu,
    parent: &Location,
    through: Option<String>,
    bar: &WeakEntity<AddressBar>,
    lists: &Entity<FolderLists>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    shile_ui::components::note_menu_opened();
    if let Some(listed) = lists.read(cx).get(parent).cloned() {
        return fill(menu, parent, listed, through.as_deref(), bar, cx);
    }
    lists.update(cx, |lists, cx| lists.read(parent, cx));
    let filled = Rc::new(std::cell::Cell::new(false));
    let (parent, bar) = (parent.clone(), bar.clone());
    cx.observe_in(lists, window, move |menu, lists, window, cx| {
        if filled.get() {
            return;
        }
        if let Some(listed) = lists.read(cx).get(&parent).cloned() {
            filled.set(true);
            menu.rebuild(window, cx, |menu, _, cx| {
                fill(menu, &parent, listed, through.as_deref(), &bar, cx)
            });
        }
    })
    .detach();
    base(menu, cx).item(PopupMenuItem::new(strings::LOADING).disabled(true))
}

/// The menu's shared look: scrolls when long.
fn base(menu: PopupMenu, cx: &App) -> PopupMenu {
    let scale = metrics::Scaled::current(cx);
    menu.scrollable(true)
        .max_h(scale.px(dp(MAX_HEIGHT)))
        .min_w(scale.px(dp(160.)))
}

/// The menu's items once `parent` is read: its folders (or why there are none).
fn fill(
    menu: PopupMenu,
    parent: &Location,
    listed: Listed,
    through: Option<&str>,
    bar: &WeakEntity<AddressBar>,
    cx: &App,
) -> PopupMenu {
    let menu = base(menu, cx);
    let entries = match listed {
        Ok(entries) => entries,
        Err(e) => {
            let why = strings::crumb_menu_failed(&e.to_string());
            return menu.item(PopupMenuItem::new(why).disabled(true));
        }
    };
    let visibility = settings::current(cx).visibility();
    let folders: Vec<Entry> = folders_of(entries)
        .into_iter()
        .filter(|entry| visibility.shows(entry))
        .collect();
    if folders.is_empty() {
        return menu.item(PopupMenuItem::new(strings::CRUMB_MENU_EMPTY).disabled(true));
    }
    folders.into_iter().fold(menu, |menu, entry| {
        let Some(target) = entry.location_in(parent) else {
            return menu;
        };
        let ticked = through.is_some_and(|name| name.eq_ignore_ascii_case(&entry.name));
        let bar = bar.clone();
        menu.item(PopupMenuItem::new(entry.name).checked(ticked).on_click(
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let target = target.clone();
                let sent = bar.update(cx, |_, cx| cx.emit(AddressBarEvent::Navigate(target)));
                if sent.is_err() {
                    log::debug!("a breadcrumb folder was chosen after its tab closed");
                }
            },
        ))
    })
}

/// The `›` itself: faint, with a hover wash; while its menu is open it's raised and points down.
#[derive(IntoElement)]
struct Chevron {
    base: Stateful<Div>,
    open: bool,
}

impl Styled for Chevron {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Chevron {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl Selectable for Chevron {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl DropdownMenu for Chevron {}

impl RenderOnce for Chevron {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let icon = if self.open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        self.base
            .flex()
            .items_center()
            .justify_center()
            .h(dp(20.))
            .w(dp(14.))
            .rounded(dp(3.))
            .cursor_pointer()
            .when(self.open, |this| this.bg(c.raised))
            .when(!self.open, |this| this.hover(move |s| s.bg(c.hover)))
            .child(icon.render(dp(12.), if self.open { c.muted } else { c.faint }))
    }
}
