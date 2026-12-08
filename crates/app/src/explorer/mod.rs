//! The explorer view: what a tab shows while browsing. One folder as a details list, with the
//! toolbar above and the status bar below (Phase 1 task 7), or the Home page ([`home_page`],
//! Phase 2 task 8), which is a stop in the same Back / Forward history.
//!
//! It owns the navigation [`History`], the [`FolderContents`] being shown, the [`Selection`] and a
//! background [`Loader`]. At Home nothing is listed or watched, and the list's keys do nothing
//! (until something is searched for there: the results show as a list).
//! The pieces it draws live beside it:
//!
//! - [`toolbar`]: Back / Forward / Up, the [`address_bar`] and the [`filter_box`].
//! - [`file_list`]: the rows ([`columns`] says what each column shows), under the
//!   [`column_header`] (sort, resize and move columns).
//! - [`icon_grid`]: the icons view, cards with big pictures in place of the rows; [`layout`]
//!   says which a folder shows, its picture size, and does the grid's arithmetic.
//! - [`column_view`]: the column view, the folder shown as a column between the folders above it
//!   and what's in the folder under the cursor; the tab stays in it from folder to folder.
//! - [`comparing`]: one side of comparing two folders ([`crate::compare`]).
//! - [`status_bar`]: counts and loading progress.
//! - [`folder_sizing`]: measures the folders in the list for the Size column.
//! - [`loading`]: carries results from the background loader to this view.
//! - [`live`]: watches the folder and folds changes into the list as they happen.
//! - [`drive_left`]: goes Home when the folder's drive is ejected or pulled out.
//! - [`filtering`]: the rows on screen when filtering, and type-ahead.
//! - [`searching`]: searching the folder and its subfolders (Ctrl+Shift+F), results in the list.
//! - [`search_reach`]: where the search box reaches, and its keys.
//! - [`search_return`]: Back and Forward bringing a search back.
//! - [`search_panel`]: the panel under the search box while it has the keyboard (where to search,
//!   examples).
//! - [`sorting`]: sorting by a column, and following each folder's remembered sort order
//!   ([`crate::folder_views`]; the columns are remembered there too, see [`column_header`]).
//! - [`grouping`]: the details list gathered under headings (by type, date or size), and
//!   folding a group away.
//! - [`inline_folders`]: folders opened in place in the details list, their items under them.
//! - [`sort_menu`]: the toolbar's sort button, listing every sort key and the direction.
//! - [`view_options`]: the switches for hidden items and file name extensions.
//! - [`list_message`]: what the list says when it has no items to show.
//! - [`signing_in`]: the Sign in button for shared folders that want a password.
//! - [`patience`]: says when a folder is slow to answer, and gives up on one that went silent.
//! - [`preview_pane`]: details of the selected item (or the folder) at the right (not while the
//!   window is split: two lists and a preview don't fit); [`preview_content`] draws the item's
//!   contents in its box (pictures, text and code, Markdown, a folder's counts).
//! - [`quick_look`]: Space shows the focused item big, in a card over the window.
//! - [`properties`]: Alt+Enter shows everything about the focused item, in a card.
//! - [`navigation`]: going to a place, back, forward, up, refresh; taking in listings.
//! - [`opening`]: opening folders (here or in a new tab) and files.
//! - [`archive_place`]: inside an archive, the strip above the list and what can't be done there.
//! - [`extracting`]: the strip's Extract button, and [`password_question`] for locked archives.
//! - [`compressing`]: the card that makes an archive of the selected items ([`card_parts`]: what it
//!   shares with the batch rename card).
//! - [`taking_out`]: opening, copying and dragging items packed in an archive.
//! - [`home_page`]: favorites, drives and recent files.
//! - [`tagged`]: a colour tag's items, from every folder, as a place the view shows.
//! - [`tagging`]: putting colour tags on the selected items and taking them off.
//! - [`tray`]: gathering the selected items in the collection tray, and its shelf under the list.
//! - [`name_marks`]: what follows a name (tags, gathered).
//! - [`bin_place`]: the Recycle Bin as a place the view shows ([`crate::recycle_bin`] draws it).
//! - [`cursor_keys`]: moving through the list with the arrow keys, Page Up / Down, Home / End.
//! - [`box_selecting`]: pressing the list's empty space (or a row's blank part) and dragging a
//!   box over rows to select them ([`crate::box_select`]).
//! - [`renaming`]: F2, typing a new name in place in the list; [`batch_rename`] is the card F2
//!   opens with several items selected.
//! - [`creating`]: new folders and files, named in place in the list.
//! - [`deleting`]: Del and Shift+Del.
//! - [`copy_paste`]: Ctrl+C / Ctrl+X / Ctrl+V with the Windows clipboard, and Copy path.
//! - [`context_menu`]: the right-click menu (Windows' own, shown by a helper process), the
//!   list's and the sidebar's; [`after_load`] does the sidebar's Rename and New folder once the
//!   folder they're in is listed.
//!
//! The sidebar isn't drawn here: the window has one ([`crate::shell`]). In the first side, the
//! toolbar runs to the window's left edge and the view leaves room beneath it, where the shell puts
//! the sidebar ([`crate::pane::role::SideRole::sidebar_room`]). The sidebar shows the tree and
//! acts on the folder view of the side in use ([`ExplorerView::tree`],
//! [`sidebar_navigation`]). Each view keeps its own tree, so a tab's open folders stay as they were.
//!
//! A folder opened "in a new tab" (middle-click, Ctrl+Enter) isn't opened here: the view sends an
//! [`ExplorerEvent::OpenInNewTab`] to the tab row holding it ([`crate::pane`]).

mod action_buttons;
mod address_bar;
mod after_load;
mod archive_contents;
mod archive_place;
mod batch_rename;
mod bin_place;
mod box_selecting;
mod card_parts;
pub(crate) mod clash_question;
mod cloud_sign;
mod column_header;
mod column_view;
pub(crate) mod columns;
mod compact_filter;
mod comparing;
mod compressing;
mod context_menu;
mod copy_paste;
mod creating;
mod crumb_menu;
mod cursor_keys;
pub(crate) mod delete_question;
mod deleting;
mod drive_left;
mod elsewhere;
mod extracting;
pub(crate) mod file_list;
mod filter_box;
mod filtering;
mod folder_sizing;
mod grouping;
mod history_menu;
mod home_page;
mod icon_grid;
mod inline_folders;
mod layout;
mod list_message;
mod live;
mod loading;
mod name_marks;
mod navigation;
mod opening;
mod password_question;
mod patience;
mod preview_content;
mod preview_pane;
mod properties;
mod quick_look;
mod renaming;
mod search_highlights;
mod search_panel;
mod search_reach;
mod search_return;
mod searching;
mod searching_inside;
mod signing_in;
mod sort_menu;
mod sorting;
mod status_bar;
mod tagged;
mod tagging;
mod taking_out;
mod toolbar;
mod tray;
mod view_actions;
mod view_options;
mod whole_pc;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, FocusHandle, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, NavigationDirection, ParentElement as _, Render,
    Styled as _, Subscription, Task, UniformListScrollHandle, Window, prelude::FluentBuilder as _,
};
use gpui_component::v_flex;
use shile_core::filter::NameFilter;
use shile_core::loader::{FolderContents, Loader};
use shile_core::selection::{Release, Selection};
use shile_core::type_ahead::TypeAhead;
use shile_core::{Entry, History, Location, Place, Visibility};
use shile_ui::ActiveColors as _;

use crate::drag_drop::outgoing::Dragged;
use crate::icons::IconCache;
use crate::keymap::{self, EXPLORER};
use crate::pane::role::SharedRole;
use crate::places::Places;
use crate::recent_files::RecentFiles;
use crate::{folder_views, strings};
use crate::{settings, sidebar};
use address_bar::{AddressBar, AddressBarEvent};
use filter_box::FilterBox;

/// Where to open a folder: in this view, or in a new tab beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenIn {
    Here,
    NewTab,
}

/// What a folder view tells the tab row it sits in.
#[derive(Clone, Debug)]
pub enum ExplorerEvent {
    /// Open this folder (or the Home page) in a new tab, in the background.
    OpenInNewTab(Place),
    /// Open this folder in a new tab on the other side of the window (splitting it if needed).
    OpenOnOtherSide(Place),
}

impl EventEmitter<ExplorerEvent> for ExplorerView {}

/// One folder view (or the Home page).
pub struct ExplorerView {
    history: History,
    /// The folder the list belongs to: the current one, or away from a folder the user's own (a
    /// stand-in, not shown). Everything about listing and watching works on this.
    folder: Location,
    contents: FolderContents,
    /// The rows on screen: the contents, or the part of them matching the filter (see
    /// [`filtering`]). Row numbers (selection, keyboard, drawing) always refer to this list.
    rows: Arc<[Entry]>,
    /// Which items show and how names are written (from the settings; see [`view_options`]).
    visibility: Visibility,
    /// How many of the folder's items the visibility switches leave out.
    hidden_count: usize,
    filter: Option<NameFilter>,
    type_ahead: TypeAhead,
    loader: Loader,
    selection: Selection,
    /// The click held back while the button is down on a selected row (so the selection can be
    /// dragged), done when it comes up ([`Selection::press`]), with the item pressed (its path
    /// below the folder): if the list changed meanwhile and that row is now another item, it's
    /// dropped.
    held_click: Option<(Release, PathBuf)>,
    /// A box being drawn over the list with the mouse ([`box_selecting`]).
    boxing: crate::box_select::BoxSelect,
    /// After going up, the folder just left is selected once the listing arrives.
    select_after_load: Option<String>,
    /// Told once the folder shown is listed ([`after_load`]); dropped when another is shown.
    when_listed: Option<futures::channel::oneshot::Sender<()>>,
    scroll: UniformListScrollHandle,
    /// How far the columns are scrolled sideways (when the list is narrower than its columns).
    columns_scroll: gpui::ScrollHandle,
    focus: FocusHandle,
    address: Entity<AddressBar>,
    filter_box: Entity<FilterBox>,
    live: live::Live,
    patience: patience::Patience,
    /// Windows' sign-in window is open for this view ([`signing_in`]).
    signing_in: bool,
    /// A column edge being dragged (see [`column_header`]).
    column_resize: Option<column_header::Resize>,
    /// The item being renamed in place, if any (see [`renaming`]).
    renaming: Option<renaming::Renaming>,
    /// The new item being named or made, if any (see [`creating`]).
    creating: Option<creating::Creating>,
    /// Items just pasted here, to select once listed (see [`copy_paste`]).
    pasted: Option<copy_paste::Pasted>,
    /// How many renames and new items this view has started (each gets the next number).
    naming_tickets: u64,
    /// The sidebar's folder tree, as this view left it.
    tree: Entity<sidebar::SidebarTree>,
    /// The part its side plays in the window's layout.
    role: SharedRole,
    /// The Recycle Bin's page while it shows (see [`bin_place`]).
    bin: Option<bin_place::BinShown>,
    /// The colour tag's items while one shows (see [`tagged`]).
    tagged: tagged::Tagged,
    /// The icons view's width, slider and zoom (see [`layout`]).
    grid: layout::GridState,
    /// Quick Look's card while it's open over this view (see [`quick_look`]).
    quick_look: Option<gpui::WeakEntity<quick_look::QuickLook>>,
    /// The Properties card while it's open over this view (see [`properties`]).
    properties: Option<gpui::WeakEntity<properties::PropertiesCard>>,
    _delivery: Task<()>,
    _live_delivery: Task<()>,
    /// The folders' sizes in the Size column (see [`folder_sizing`]).
    sizing: folder_sizing::Sizing,
    /// How the details list is grouped (see [`grouping`]).
    grouping: grouping::Grouping,
    /// Folders opened in place in the details list (see [`inline_folders`]).
    inline: inline_folders::InlineFolders,
    /// The column view's side columns, and whether the tab is in it (see [`column_view`]).
    columns: column_view::ColumnView,
    /// Its part in comparing two folders, while they are (see [`comparing`]).
    comparing: Option<comparing::Comparing>,
    _inline_delivery: Task<()>,
    _sizes_delivery: Task<()>,
    /// Searching the folder and its subfolders (see [`searching`]).
    search: searching::Search,
    _search_delivery: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl ExplorerView {
    /// A view showing `history`'s current place: a folder, which starts loading straight away, or
    /// the Home page. A new tab passes a history holding just its place; a duplicated or reopened
    /// tab passes the one it had, so Back and Forward go where they went before.
    /// `role` is the part its side plays in the window's layout.
    pub fn with_history(
        history: History,
        role: SharedRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Home and the Bin list no folder.
        let at_home = history.current().folder().is_none();
        let start = history
            .current()
            .folder()
            .cloned()
            .unwrap_or_else(crate::pane::user_folder);
        let (loader, delivery) = loading::connect(cx);
        let (live, live_delivery) = live::connect(cx);
        let (sizing, sizes_delivery) = folder_sizing::connect(cx);
        let (inline, inline_delivery) = inline_folders::connect(cx);
        let (search, search_delivery) = searching::connect(cx);
        let address = cx.new(|cx| AddressBar::new(history.current().clone(), window, cx));
        let on_address =
            cx.subscribe_in(&address, window, |view, _, event, window, cx| match event {
                AddressBarEvent::Navigate(location) => view.navigate(location.clone(), window, cx),
                AddressBarEvent::Done => view.focus.focus(window, cx),
            });
        let filter_box = cx.new(|cx| FilterBox::new(window, cx));
        let on_filter = cx.subscribe_in(&filter_box, window, |view, _, event, window, cx| {
            view.on_filter_box(event, window, cx);
        });
        // Redraw the sidebar and free space when drive details arrive (and measure the folders
        // here, once the drive is known to be local).
        let on_places = cx.observe(&Places::global(cx), |view, _, cx| {
            view.sizes_places_changed(cx);
            cx.notify();
        });
        let on_drive_left = drive_left::follow(window, cx);
        // Redraw when file icons arrive.
        let on_icons = cx.observe(&IconCache::global(cx), |_, _, cx| cx.notify());
        let on_settings = settings::observe(cx, Self::settings_changed);
        let on_folder_views = folder_views::observe(cx, |view, cx| {
            view.follow_remembered_sort(cx);
            view.follow_grouping(cx);
            view.inline_follow_setting(cx);
            cx.notify();
        });
        let tree = cx.new(|cx| {
            let mut tree = sidebar::SidebarTree::default();
            if !at_home {
                tree.reveal(Some(&crate::archives::outside(&start)), cx);
            }
            tree
        });
        let on_tree = cx.observe(&tree, |_, _, cx| cx.notify());
        // A folder Windows doesn't report changes for reads itself again after Shile changed it.
        let on_files_changed = crate::file_ops::observe_changes(cx, |view, changed, cx| {
            view.sizes_files_changed(changed, cx);
            view.inline_files_changed(changed.folders(), cx);
            view.columns_files_changed(changed.folders(), cx);
            view.tagged_files_changed(changed, cx);
            if view.search_covers_any(changed.folders()) {
                view.search_again(true, cx);
            }
            if view.shows_folder()
                && !view.live.is_watching()
                && changed.touched(&view.folder.path())
            {
                view.reread(cx);
            }
        });
        // Redraw the Home page when the recent files have been read.
        let on_recent = cx.observe(&RecentFiles::global(cx), |view, _, cx| {
            if view.at_home() {
                cx.notify();
            }
        });
        // Redraw the icons view (and the preview pane's photo) when thumbnails arrive, or when
        // waiting requests were dropped, so whatever is still on screen asks again.
        let on_thumbnails = crate::thumbnails::observe(cx, |view, cx| {
            if view.shows_icons(cx) || !settings::current(cx).hide_preview_pane {
                cx.notify();
            }
        });
        // Redraw the preview pane when a preview arrives.
        let on_previews = crate::previews::observe(cx, |_, cx| {
            if !settings::current(cx).hide_preview_pane {
                cx.notify();
            }
        });
        let [on_tray, on_tray_leaving] = crate::tray::observe(cx);
        let grid = layout::GridState::new(cx);
        let order = folder_views::sort_for(&start, cx);
        // At Home nothing is listed (no job has generation 0: the loader's first is 1).
        let generation = if at_home {
            0
        } else {
            loader.load(start.path(), order)
        };
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            contents: FolderContents::start(start.path(), order, generation),
            rows: Arc::new([]),
            visibility: settings::current(cx).visibility(),
            hidden_count: 0,
            filter: None,
            type_ahead: TypeAhead::new(),
            history,
            folder: start,
            loader,
            selection: Selection::new(),
            held_click: None,
            boxing: Default::default(),
            select_after_load: None,
            when_listed: None,
            scroll: UniformListScrollHandle::new(),
            columns_scroll: gpui::ScrollHandle::new(),
            focus,
            address,
            filter_box,
            live,
            patience: patience::Patience::new(),
            signing_in: false,
            column_resize: None,
            renaming: None,
            creating: None,
            pasted: None,
            naming_tickets: 0,
            tree,
            role,
            bin: None,
            tagged: Default::default(),
            grid,
            quick_look: None,
            properties: None,
            _delivery: delivery,
            _live_delivery: live_delivery,
            sizing,
            grouping: Default::default(),
            inline,
            columns: Default::default(),
            comparing: None,
            _inline_delivery: inline_delivery,
            _sizes_delivery: sizes_delivery,
            search,
            _search_delivery: search_delivery,
            _subscriptions: vec![
                on_address,
                on_filter,
                on_places,
                on_drive_left,
                on_icons,
                on_settings,
                on_folder_views,
                on_tree,
                on_recent,
                on_files_changed,
                on_thumbnails,
                on_previews,
                on_tray,
                on_tray_leaving,
                crate::clipboard::observe(cx),
                crate::tags::observe(cx, Self::tags_changed),
            ],
        };
        view.reset_grouping(cx);
        view.inline_reset(cx);
        view.rest_reach(window, cx);
        if view.place().is_recycle_bin() {
            view.show_recycle_bin(window, cx);
        } else if view.shown_tag().is_some() {
            view.show_tagged(window, cx);
        } else if at_home {
            view.want_recent_files(false, cx);
        } else {
            view.job_started(cx);
            view.watch_current(cx);
        }
        view
    }

    /// The tab title: the current folder's name, "Home" or "Recycle Bin".
    pub fn title(&self) -> String {
        strings::place_name(self.history.current())
    }

    /// Where the view is: a folder or the Home page.
    pub fn place(&self) -> &Place {
        self.history.current()
    }

    /// Whether the Home page is showing.
    pub fn at_home(&self) -> bool {
        self.history.current().is_home()
    }

    /// Whether a folder is showing (not Home, the Recycle Bin or a tag's items): what happens to
    /// the folder itself (pasting, new items, its view) works only then. What can be done to the
    /// list's items asks [`Self::shows_list`].
    pub(crate) fn shows_folder(&self) -> bool {
        self.history.current().folder().is_some()
    }

    /// The folder the list belongs to (a stand-in away from a folder: see [`Self::folder`]'s field).
    pub(crate) fn folder(&self) -> &Location {
        &self.folder
    }

    /// Puts the keyboard in the file list (when its tab is chosen).
    pub fn focus_list(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    /// The sidebar's folder tree, as this view left it.
    pub fn tree(&self) -> &Entity<sidebar::SidebarTree> {
        &self.tree
    }

    /// The part its side plays in the window's layout.
    pub(crate) fn role(&self) -> crate::pane::role::SideRole {
        self.role.get()
    }

    pub(crate) fn history(&self) -> &History {
        &self.history
    }

    pub(crate) fn contents(&self) -> &FolderContents {
        &self.contents
    }

    /// The rows on screen (the folder's items, or those matching the filter).
    pub(crate) fn rows(&self) -> &Arc<[Entry]> {
        &self.rows
    }

    /// Which items show and how names are written.
    pub(crate) fn visibility(&self) -> &Visibility {
        &self.visibility
    }

    /// How many of the folder's items are hidden by the visibility switches.
    pub(crate) fn hidden_count(&self) -> usize {
        self.hidden_count
    }

    pub(crate) fn selection(&self) -> &Selection {
        &self.selection
    }

    pub(crate) fn address_bar(&self) -> &Entity<AddressBar> {
        &self.address
    }

    pub(crate) fn filter_box(&self) -> &Entity<FilterBox> {
        &self.filter_box
    }

    pub(crate) fn scroll_handle(&self) -> &UniformListScrollHandle {
        &self.scroll
    }

    pub(crate) fn columns_scroll(&self) -> &gpui::ScrollHandle {
        &self.columns_scroll
    }

    // ─── Selection and opening

    fn row_mouse_down(
        &mut self,
        row: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        let m = event.modifiers;
        if event.click_count >= 2 && !m.control && !m.shift {
            self.held_click = None;
            self.selection.click(row);
            self.open_row(row, window, cx);
            return;
        }
        self.held_click = self
            .selection
            .press(row, m.control, m.shift)
            .zip(self.rows.get(row).map(|e| e.relative_path().into_owned()));
        cx.notify();
    }

    /// The left button came up on a row without a drag: the click held back on a selected row.
    fn row_mouse_up(&mut self, cx: &mut Context<Self>) {
        if let Some((held, name)) = self.held_click.take()
            && let Release::Click(row) | Release::Toggle(row) = held
            && self
                .rows
                .get(row)
                .is_some_and(|e| e.relative_path() == name.as_path())
        {
            self.selection.release(held);
            cx.notify();
        }
    }

    /// The items a drag from `row` carries, as it starts: the selection, or just that row if it
    /// isn't selected. `None` (no drag) while a name is typed, on the Home page or in the Bin.
    pub(super) fn items_to_drag(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Dragged> {
        // The press became a drag: the click it held back is off.
        self.held_click = None;
        if !self.shows_list() || self.renaming_typing() || self.creating_typing() {
            return None;
        }
        self.rows.get(row)?;
        if !self.selection.is_selected(row) {
            self.selection.click(row);
            cx.notify();
        }
        if self.items_in_archive() {
            return self.drag_packed(window, cx);
        }
        let paths = self.paths_of(&self.selected_entries());
        (!paths.is_empty()).then_some(Dragged::Files(paths))
    }

    fn clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.held_click = None;
        self.focus.focus(window, cx);
        if self.selection.count() > 0 {
            self.selection.clear();
            cx.notify();
        }
    }
}

impl Render for ExplorerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let home = self.shows_home_page();
        let preview_width = (self.shows_list() && !self.role().is_split())
            .then(|| preview_pane::width(self, window, cx))
            .flatten();
        let view = v_flex()
            .id("explorer")
            .key_context(EXPLORER)
            .track_focus(&self.focus)
            .size_full()
            .bg(c.bg)
            .text_color(c.text)
            // Mouse back / forward buttons.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|view, _, window, cx| view.go_back(window, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|view, _, window, cx| view.go_forward(window, cx)),
            )
            .on_action(cx.listener(|v, _: &keymap::GoBack, w, cx| v.go_back(w, cx)))
            .on_action(cx.listener(|v, _: &keymap::GoForward, w, cx| v.go_forward(w, cx)))
            .on_action(cx.listener(|v, _: &keymap::GoUp, w, cx| v.go_up(w, cx)))
            .on_action(cx.listener(|v, _: &keymap::GoHome, w, cx| {
                v.navigate(Place::Home, w, cx);
            }))
            .on_action(cx.listener(|v, _: &keymap::Refresh, w, cx| v.refresh(w, cx)))
            .on_action(cx.listener(|v, _: &keymap::OpenInExplorer, w, cx| {
                v.open_shown_in_explorer(w, cx);
            }))
            .on_action(cx.listener(|v, _: &keymap::ShowContextMenu, w, cx| {
                v.keyboard_menu(w, cx);
            }))
            .on_action(cx.listener(|v, _: &keymap::EditPath, w, cx| {
                v.address.update(cx, |a, cx| a.start_editing(w, cx));
            }));
        let view = if self.bin_page().is_none() {
            search_reach::listen(view, cx)
        } else {
            view
        };
        // The toolbar spans the side; in the first side, the sidebar sits beneath it, in the room
        // left at the left of the page (or list) and the status bar.
        let sidebar_room = self.role().sidebar_room(true, window, cx);
        if home {
            return view.child(toolbar::render(self, cx)).child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .pl(sidebar_room)
                    .child(home_page::render(cx))
                    .child(status_bar::render(self, cx)),
            );
        }
        if let Some(page) = self.bin_page().cloned() {
            return bin_place::render(self, view, page, sidebar_room, cx);
        }
        let items = match self.layout(cx) {
            shile_core::view_layout::Layout::Icons => {
                self.sync_size_slider(window, cx);
                icon_grid::render(self, cx).into_any_element()
            }
            shile_core::view_layout::Layout::Columns => {
                column_view::render(self, cx).into_any_element()
            }
            shile_core::view_layout::Layout::Details => {
                file_list::render(self, cx).into_any_element()
            }
        };
        // The list's keys: only while a folder (or a tag's items) shows.
        let view = creating::listen(view_actions::listen(view, cx), cx);
        let view = deleting::listen(cursor_keys::listen(view, cx), cx);
        let view = tagging::listen(copy_paste::listen(view, cx), cx);
        let view = tray::listen(view, cx);
        view.on_action(cx.listener(|v, _: &keymap::OpenSelected, w, cx| {
            if let Some(row) = v.selection.cursor() {
                v.open_row(row, w, cx);
            }
        }))
        .on_action(cx.listener(|v, _: &keymap::OpenSelectedInNewTab, _, cx| {
            if let Some(row) = v.selection.cursor() {
                v.open_row_in_new_tab(row, cx);
            }
        }))
        .on_action(cx.listener(|v, _: &keymap::QuickLook, w, cx| v.quick_look_key(w, cx)))
        .on_action(cx.listener(|v, _: &keymap::ShowProperties, w, cx| v.show_properties(w, cx)))
        .on_action(cx.listener(|v, _: &keymap::RenameSelected, w, cx| {
            v.start_rename(w, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::CompressSelected, w, cx| {
            v.compress_selected(w, cx);
        }))
        .on_action(cx.listener(|v, _: &keymap::SelectAll, _, cx| {
            v.selection.select_all(v.rows.len());
            cx.notify();
        }))
        .on_action(cx.listener(|v, _: &keymap::ToggleFavorite, _, cx| {
            if let Some(here) = v.place().folder().cloned() {
                crate::favorites::toggle(&here, cx);
            }
        }))
        .on_action(cx.listener(|v, _: &keymap::ClearFilter, w, cx| {
            if !v.clear_filter(w, cx) {
                cx.propagate();
            }
        }))
        .on_key_down(cx.listener(|v, event, w, cx| v.type_ahead_key(event, w, cx)))
        .child(toolbar::render(self, cx))
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .pl(sidebar_room)
                .children(archive_place::strip(self, cx))
                .children(comparing::strip_room(self))
                .child(
                    gpui_component::h_flex()
                        .flex_1()
                        .min_h_0()
                        .items_stretch()
                        .child(items)
                        .when_some(preview_width, |this, width| {
                            this.child(preview_pane::render(self, width, window, cx))
                        }),
                )
                .children(tray::shelf(self, cx))
                .child(status_bar::render(self, cx)),
        )
    }
}

/// A list heading's text (the Recycle Bin's list uses it too).
pub(crate) use column_header::heading_text;
/// What [`crate::compare`] hands its two views, and hears from them.
pub(crate) use comparing::{Listed, Shared, SideFacts};
/// What a sidebar click does while `view` is the folder view in use: go there in this view, or
/// open a new tab there.
pub(crate) use context_menu::keyboard_point;
pub use context_menu::sidebar_menus;
pub(crate) use navigation::visited;

pub fn sidebar_navigation(view: &Entity<ExplorerView>) -> sidebar::OnNavigate {
    let view = view.downgrade();
    std::rc::Rc::new(move |place, open_in, window, cx| {
        let done = view.update(cx, |view, cx| match open_in {
            OpenIn::Here => view.navigate(place, window, cx),
            OpenIn::NewTab => cx.emit(ExplorerEvent::OpenInNewTab(place)),
        });
        if done.is_err() {
            log::debug!("sidebar click after the view closed");
        }
    })
}
