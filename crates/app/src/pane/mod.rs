//! A side of the main window: its row of tabs and what the active one shows (Phase 2 tasks 1,
//! 3, 4 and 5).
//! A tab shows a folder or the Home page (task 8; both in its folder view, so Back and Forward pass
//! between them), or the settings page (task 2; at most one settings tab per side). Split
//! view (task 5) puts two sides in the window, each with its own tabs; the shell
//! ([`crate::shell`]) arranges them and gives each its [`role`].
//!
//! The rules for tabs (where a new one goes, which is chosen after a close, Ctrl+1–9) live in
//! [`shile_core::tabs`]. This module keeps one folder view (or the settings page) per tab, follows
//! their titles, opens the folders they ask to have opened in a new tab, and handles the tab
//! shortcuts. [`tab_actions`] adds pinning, duplicating, moving, closing several tabs and
//! reopening closed ones. [`tab_moves`] hands a tab to another window and takes one in (task
//! 15b). [`tab_strip`] draws the tabs (and [`tab_menu`] their right-click menu); the title bar
//! places them.
//!
//! Closing a side's last tab doesn't close anything itself: the side says it's empty
//! ([`PaneEvent::Emptied`]) and the shell closes that side, or the window if it was the only one.
//!
//! A side opens with the tabs the session and the "Start in" setting decide
//! ([`shile_core::session::start`]) and describes its tabs for the session ([`Pane::saved_side`]).
//!
//! Tabs are named by [`TabId`] rather than position from outside, so a click or menu choice still
//! means the same tab if others moved meanwhile.

pub mod role;
mod tab_actions;
mod tab_menu;
pub mod tab_moves;
pub mod tab_strip;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext as _, Bounds, Context, Entity, EntityId, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    Styled as _, Subscription, WeakEntity, Window, div,
};
use shile_core::session::{NewTabShows, SavedSide, SavedTab, Shows, StartPlan, StartTab};
use shile_core::tabs::closed::{ClosedTab, ClosedTabs};
use shile_core::tabs::{Close, Tabs};
use shile_core::{History, Location, Place};
use shile_ui::icons::Icon;

use crate::explorer::{self, ExplorerEvent, ExplorerView, OpenIn};
use crate::keymap::{self, PANE};
use crate::settings_page::SettingsPage;
use crate::{settings, strings};
use role::{SharedRole, SideRole};

/// One side of the window: tabs, each holding a folder view or the settings page.
pub struct Pane {
    tabs: Tabs<Tab>,
    /// The tab row's scroll position (when there are more tabs than fit).
    tab_scroll: ScrollHandle,
    /// Recently closed tabs, for Ctrl+Shift+T.
    closed: ClosedTabs<Reopen>,
    /// This side's part in the window's layout, shared with its tabs.
    role: SharedRole,
    /// Tracked on the side's outer edge, so the shell hears when the keyboard moves anywhere into
    /// this side (that makes it the side in use).
    focus: FocusHandle,
    /// Where the tab row was last drawn (in the window), for a tab dropped in from another
    /// window.
    strip_row: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// What a side tells the window holding it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneEvent {
    /// Its last tab was closed: the side should go (or the window, if it's the only side).
    Emptied,
    /// Open this folder in a new tab on the other side (a folder view's right-click menu).
    OpenOnOtherSide(Place),
}

impl EventEmitter<PaneEvent> for Pane {}

/// Names a tab for as long as it's open, wherever it moves.
pub type TabId = EntityId;

/// What a closed (or moved) tab needs to come back: a folder's Back/Forward history, or the
/// settings page.
enum Reopen {
    Folder(History),
    Settings,
}

/// A tab: what it shows, and what keeps the side informed about it.
struct Tab {
    content: Content,
    _subscriptions: Vec<Subscription>,
}

/// What a tab shows.
enum Content {
    Folder(Entity<ExplorerView>),
    Settings(Entity<SettingsPage>),
}

/// How a tab looks in the tab row.
pub struct TabFace {
    /// Stays the same while the tab lives, wherever it moves.
    pub id: TabId,
    pub title: String,
    /// Its tooltip: the folder's full path, or the page's name.
    pub tooltip: String,
    pub icon: Icon,
    /// Pinned tabs are drawn small (the icon only) and have no ✕.
    pub pinned: bool,
    /// The folder it shows and its view, which files dropped on the tab land in
    /// ([`crate::drag_drop`]); `None` for the Home page and the settings page.
    pub folder: Option<(Location, WeakEntity<ExplorerView>)>,
}

impl Tab {
    fn id(&self) -> TabId {
        match &self.content {
            Content::Folder(view) => view.entity_id(),
            Content::Settings(page) => page.entity_id(),
        }
    }

    fn face(&self, pinned: bool, cx: &App) -> TabFace {
        match &self.content {
            Content::Folder(view) => {
                let folder = view.read(cx);
                let place = folder.place();
                let tooltip = match place {
                    Place::Folder(location) => location.to_string(),
                    other => strings::place_name(other),
                };
                let icon = place_icon(place);
                let shown = folder
                    .place()
                    .folder()
                    .filter(|location| {
                        !location.is_server() && !crate::archives::inside(&location.path())
                    })
                    .map(|location| (location.clone(), view.downgrade()));
                TabFace {
                    id: view.entity_id(),
                    title: folder.title(),
                    tooltip,
                    icon,
                    pinned,
                    folder: shown,
                }
            }
            Content::Settings(page) => TabFace {
                id: page.entity_id(),
                title: strings::SETTINGS_TITLE.into(),
                tooltip: strings::SETTINGS_TITLE.into(),
                icon: Icon::Settings,
                pinned,
                folder: None,
            },
        }
    }

    /// What it takes to bring this tab back after it's closed.
    fn reopen(&self, cx: &App) -> Reopen {
        match &self.content {
            Content::Folder(view) => {
                let mut history = view.read(cx).history().clone();
                history.forget_found();
                Reopen::Folder(history)
            }
            Content::Settings(_) => Reopen::Settings,
        }
    }

    fn view(&self) -> AnyView {
        match &self.content {
            Content::Folder(view) => view.clone().into(),
            Content::Settings(page) => page.clone().into(),
        }
    }
}

impl Pane {
    /// A side opening with `plan`'s tabs (from the session and the "Start in" setting).
    /// `role` is its part in the window's layout.
    pub fn new(
        plan: StartPlan,
        role: SideRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let role = Rc::new(std::cell::Cell::new(role));
        let mut planned = plan.tabs.into_iter();
        let (first, first_pinned) = planned.next().unwrap_or((StartTab::Home, false));
        let mut tabs = Tabs::new(Self::start_tab(first, &role, window, cx));
        if first_pinned {
            tabs.pin(0);
        }
        for (start, pinned) in planned {
            let tab = Self::start_tab(start, &role, window, cx);
            tabs.insert(tabs.len(), tab, pinned);
        }
        tabs.activate(plan.active);
        Self::with_tabs(tabs, role, window, cx)
    }

    /// A side holding `tabs`, with the keyboard in the chosen one.
    fn with_tabs(
        tabs: Tabs<Tab>,
        role: SharedRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pane = Self {
            tabs,
            tab_scroll: ScrollHandle::new(),
            closed: ClosedTabs::default(),
            role,
            focus: cx.focus_handle(),
            strip_row: Rc::default(),
        };
        // Each new view took the keyboard as it started: give it to the chosen tab.
        pane.focus_active(window, cx);
        pane
    }

    fn start_tab(
        start: StartTab,
        role: &SharedRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Tab {
        match start {
            StartTab::Home => Self::folder_tab(History::new(Place::Home), role, window, cx),
            StartTab::RecycleBin => {
                Self::folder_tab(History::new(Place::RecycleBin), role, window, cx)
            }
            StartTab::Tagged(tag) => {
                Self::folder_tab(History::new(Place::Tagged(tag)), role, window, cx)
            }
            StartTab::Folder(location) => {
                Self::folder_tab(History::new(location), role, window, cx)
            }
            StartTab::Settings => Self::settings_tab(role, window, cx),
        }
    }

    /// Gives this side a new part in the window's layout; its tabs redraw to match.
    pub fn set_role(&mut self, role: SideRole, cx: &mut Context<Self>) {
        if self.role.get() == role {
            return;
        }
        self.role.set(role);
        for tab in self.tabs.iter() {
            match &tab.content {
                Content::Folder(view) => view.update(cx, |_, cx| cx.notify()),
                Content::Settings(page) => page.update(cx, |_, cx| cx.notify()),
            }
        }
        cx.notify();
    }

    /// This side's part in the window's layout.
    pub fn role(&self) -> SideRole {
        self.role.get()
    }

    /// Tracked on the side's outer edge: focus anywhere inside counts as focus here.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The chosen tab's folder view, unless it shows the settings page.
    pub fn active_folder(&self) -> Option<&Entity<ExplorerView>> {
        match &self.tabs.active().content {
            Content::Folder(view) => Some(view),
            Content::Settings(_) => None,
        }
    }

    /// Opens `place` from outside the folder view (the sidebar, while this side shows the
    /// settings page): in a new chosen tab at the end, or a background one beside this tab.
    pub fn open_place(
        &mut self,
        location: Place,
        open_in: OpenIn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match open_in {
            OpenIn::NewTab => self.open_beside(location, window, cx),
            OpenIn::Here => {
                explorer::visited(&location, cx);
                let tab = Self::folder_tab(History::new(location), &self.role, window, cx);
                self.tabs.open_at_end(tab);
                self.focus_active(window, cx);
                cx.notify();
            }
        }
    }

    /// The tabs as the session remembers them: what each shows, which are pinned, which is chosen.
    pub fn saved_side(&self, cx: &App) -> SavedSide {
        let tabs = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| SavedTab {
                shows: match &tab.content {
                    Content::Folder(view) => match view.read(cx).place() {
                        Place::Home => Shows::Home,
                        Place::RecycleBin => Shows::RecycleBin,
                        Place::Tagged(tag) => Shows::Tagged(*tag),
                        Place::Folder(location) => Shows::Folder(location.to_string()),
                    },
                    Content::Settings(_) => Shows::Settings,
                },
                pinned: self.tabs.is_pinned(index),
            })
            .collect();
        SavedSide {
            tabs,
            active: self.tabs.active_index(),
        }
    }

    /// How each tab looks, in order.
    pub fn faces(&self, cx: &App) -> Vec<TabFace> {
        self.tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| tab.face(self.tabs.is_pinned(index), cx))
            .collect()
    }

    /// The active tab's title (the window title follows it).
    pub fn active_title(&self, cx: &App) -> String {
        let index = self.tabs.active_index();
        self.tabs
            .active()
            .face(self.tabs.is_pinned(index), cx)
            .title
    }

    /// Where the tab `id` is in the row, if it's still open.
    fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.position(|tab| tab.id() == id)
    }

    /// The position of the active tab.
    pub fn active_index(&self) -> usize {
        self.tabs.active_index()
    }

    /// The active tab's id.
    fn active_id(&self) -> TabId {
        self.tabs.active().id()
    }

    /// Whether the active tab is pinned.
    pub fn active_is_pinned(&self) -> bool {
        self.tabs.is_pinned(self.tabs.active_index())
    }

    /// The tab row's scroll position.
    pub fn tab_scroll(&self) -> &ScrollHandle {
        &self.tab_scroll
    }

    /// Where the tab row was last drawn (the tab row keeps this up to date).
    pub fn strip_row(&self) -> &Rc<Cell<Option<Bounds<Pixels>>>> {
        &self.strip_row
    }

    /// How many tabs this side has.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// A new tab at the end, chosen (Ctrl+T, the `+` button): the Home page or the user's folder,
    /// as the "New tabs show" setting says.
    pub fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = match settings::current(cx).new_tab {
            NewTabShows::HomePage => Place::Home,
            NewTabShows::UserFolder => user_folder().into(),
        };
        let tab = Self::folder_tab(History::new(place), &self.role, window, cx);
        self.tabs.open_at_end(tab);
        self.focus_active(window, cx);
        cx.notify();
    }

    /// A background tab showing `location`, just after the active one (middle-click on a folder).
    /// The keyboard stays where it was.
    pub fn open_beside(
        &mut self,
        location: impl Into<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = window.focused(cx);
        let location = location.into();
        explorer::visited(&location, cx);
        let tab = Self::folder_tab(History::new(location), &self.role, window, cx);
        self.tabs.open_beside(tab);
        // A new view takes the keyboard when it starts; give it back.
        match focused {
            Some(handle) => handle.focus(window, cx),
            None => self.focus_active(window, cx),
        }
        cx.notify();
    }

    /// Goes to the settings tab, opening it at the end of the row if there isn't one yet
    /// (Ctrl+, and the title bar's gear button).
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self
            .tabs
            .position(|tab| matches!(tab.content, Content::Settings(_)));
        match open {
            Some(index) => {
                self.tabs.activate(index);
            }
            None => {
                let tab = Self::settings_tab(&self.role, window, cx);
                self.tabs.open_at_end(tab);
            }
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Goes to the settings tab (opening it if needed) and shows its category `title`.
    pub fn open_settings_on(
        &mut self,
        title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(window, cx);
        let page = self.tabs.iter().find_map(|tab| match &tab.content {
            Content::Settings(page) => Some(page.clone()),
            Content::Folder(_) => None,
        });
        if let Some(page) = page {
            page.update(cx, |page, cx| page.show_category(title, window, cx));
        }
    }

    /// Chooses the tab `id`.
    pub fn activate(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.index_of(id)
            && self.tabs.activate(index)
        {
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    /// Closes the tab `id` (pinned or not); closing the only tab empties the side (see
    /// [`PaneEvent::Emptied`]). The tab is remembered for Ctrl+Shift+T.
    pub fn close(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.index_of(id) {
            self.close_at(index, window, cx);
        }
    }

    fn close_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let was_active = index == self.tabs.active_index();
        let pinned = self.tabs.is_pinned(index);
        match self.tabs.close(index) {
            Close::Closed(tab) => {
                self.closed.push(ClosedTab {
                    position: index,
                    pinned,
                    state: tab.reopen(cx),
                });
                if was_active {
                    self.focus_active(window, cx);
                }
                cx.notify();
            }
            Close::WasLast => cx.emit(PaneEvent::Emptied),
            Close::NoSuchTab => {}
        }
    }

    /// Ctrl+W: closes the active tab, unless it's pinned (pinned tabs close only from their menu).
    fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.tabs.active_index();
        if !self.tabs.is_pinned(index) {
            self.close_at(index, window, cx);
        }
    }

    fn activate_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.activate_next();
        self.focus_active(window, cx);
        cx.notify();
    }

    fn activate_previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.activate_previous();
        self.focus_active(window, cx);
        cx.notify();
    }

    fn activate_number(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.activate_number(number) {
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    /// Puts the keyboard in the active tab: a folder's file list, or the settings search box.
    pub fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.tabs.active().content {
            Content::Folder(view) => view.update(cx, |view, cx| view.focus_list(window, cx)),
            Content::Settings(page) => page.update(cx, |page, cx| page.focus(window, cx)),
        }
    }

    /// A tab carrying on from `history` (for a new tab, one holding just its folder). Its view
    /// starts loading straight away, even in the background.
    fn folder_tab(
        history: History,
        role: &SharedRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Tab {
        let view = cx.new(|cx| ExplorerView::with_history(history, role.clone(), window, cx));
        // Its title (the folder's name) shows in the tab.
        let retitle = cx.observe(&view, |_, _, cx| cx.notify());
        let requests = cx.subscribe_in(&view, window, |pane, _, event, window, cx| match event {
            ExplorerEvent::OpenInNewTab(location) => {
                pane.open_beside(location.clone(), window, cx);
            }
            ExplorerEvent::OpenOnOtherSide(place) => {
                cx.emit(PaneEvent::OpenOnOtherSide(place.clone()));
            }
        });
        Tab {
            content: Content::Folder(view),
            _subscriptions: vec![retitle, requests],
        }
    }

    /// A tab showing the settings page.
    fn settings_tab(role: &SharedRole, window: &mut Window, cx: &mut Context<Self>) -> Tab {
        let page = cx.new(|cx| SettingsPage::new(role.clone(), window, cx));
        Tab {
            content: Content::Settings(page),
            _subscriptions: Vec::new(),
        }
    }
}

impl Render for Pane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("pane")
            .key_context(PANE)
            .track_focus(&self.focus)
            .size_full()
            .on_action(cx.listener(|p, _: &keymap::NewTab, w, cx| p.new_tab(w, cx)))
            .on_action(cx.listener(|p, _: &keymap::CloseTab, w, cx| p.close_active(w, cx)))
            .on_action(cx.listener(|p, _: &keymap::NextTab, w, cx| p.activate_next(w, cx)))
            .on_action(cx.listener(|p, _: &keymap::PreviousTab, w, cx| {
                p.activate_previous(w, cx);
            }))
            .on_action(cx.listener(|p, action: &keymap::ActivateTab, w, cx| {
                p.activate_number(action.0, w, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::OpenSettings, w, cx| p.open_settings(w, cx)))
            .on_action(cx.listener(|p, _: &keymap::OpenSidebarSettings, w, cx| {
                p.open_settings_on(strings::SETTINGS_SIDEBAR, w, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::OpenHomeSettings, w, cx| {
                p.open_settings_on(strings::SETTINGS_HOME_PAGE, w, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::OpenSearchSettings, w, cx| {
                p.open_settings_on(strings::search::settings::CATEGORY, w, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::ReopenClosedTab, w, cx| {
                p.reopen_closed(w, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::ShowShortcuts, w, cx| {
                p.open_settings_on(strings::shortcuts::CATEGORY, w, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::DuplicateTab, w, cx| {
                p.duplicate(p.active_id(), w, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::TogglePinTab, _, cx| {
                let pinned = p.active_is_pinned();
                p.set_pinned(p.active_id(), !pinned, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::CloseOtherTabs, w, cx| {
                p.close_others(p.active_id(), w, cx);
            }))
            .on_action(cx.listener(|p, _: &keymap::CloseTabsToRight, w, cx| {
                p.close_to_right(p.active_id(), w, cx);
            }))
            .child(self.tabs.active().view())
    }
}

/// A place's icon (its tab, breadcrumb): a folder, Home, the Recycle Bin or a tag.
pub fn place_icon(place: &Place) -> Icon {
    match place {
        Place::Home => Icon::Home,
        Place::RecycleBin => Icon::Delete,
        Place::Tagged(_) => Icon::Tag,
        Place::Folder(_) => Icon::Folder,
    }
}

/// The user's own folder, or `C:\` if Windows doesn't say where that is: for "Start in: Your user
/// folder" and "New tabs show: Your user folder".
pub fn user_folder() -> Location {
    Location::parse("%USERPROFILE%", None)
        .ok()
        .filter(|location| !location.to_string().contains('%'))
        .unwrap_or_default()
}
