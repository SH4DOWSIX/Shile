//! A window's frame: Shile's own title bar on top, then the window's sides (one, or two with
//! split view), and the sidebar down the left under the first side's toolbar.
//!
//! The window keeps Windows' native frame (so resizing, Aero Snap, the shadow and the snap-layout
//! flyout all work) but hides the native caption; [`title_bar`] draws ours in its place. This module
//! also keeps the native frame in step with the theme: rounded corners and the outline colour
//! (Windows 11; Windows 10 keeps square corners, DESIGN.md's fallback).
//!
//! - [`title_bar`]: app mark, each side's tabs, window buttons.
//! - [`split`]: the sides and the divider between them (Phase 2 task 5).
//! - [`opening`]: which tabs a window opens with.
//! - [`comparing`]: comparing the two sides' folders.
//! - [`corner`]: the split-view button and the gear, in the bottom-right corner.
//! - [`window_buttons`]: minimise / maximise-restore / close.
//!
//! **Split view.** The window has one or two sides ([`Pane`]s), each with its own tabs, and one
//! side is in use: the one with the keyboard. The sidebar shows and acts on the side in use. The
//! shell gives each side its role ([`SideRole`]), turns the split on and off (the corner button,
//! Ctrl+\), moves between sides (F6) and closes a side when its last tab closes (the window, if it
//! was the only side). Turning the split on brings back the tabs the second side had last time, or
//! the folder the first side shows.
//!
//! **Where the sidebar sits** (DESIGN.md, "Layout"). The first side's toolbar (left or top) always
//! runs to the window's left edge, as in the mockup; the sidebar sits beneath it and runs to the
//! bottom of the window. The first side leaves room for it ([`SideRole::sidebar_room`]); the shell
//! lays the sidebar over that room, outside the sides, so it isn't faded with a side not in use.
//! Split top / bottom, the bottom side sits to the sidebar's right.
//!
//! **Command palette** (Ctrl+Shift+P, [`crate::command_palette`], [`palette_opening`]): the shell opens it over the
//! window, remembering where the keyboard was. When a command is chosen, the keyboard goes back
//! there and the command runs there, exactly as its shortcut would; a folder opens in the side in
//! use.
//!
//! **Workspaces** ([`crate::workspaces`], [`workspaces`]): every window shows one workspace (Phase 2
//! task 15; [`crate::windows`] keeps the list of windows). The picker at the bottom of the sidebar shows
//! its name and opens the menu. When the window switches to another workspace, the sides are replaced by
//! that workspace's. Ctrl+N opens a new window. A tab dragged out of another window can open in
//! a new one ([`Opening::WithTab`]) or be let go over this one ([`Shell::take_in_tab`]).
//!
//! The window's title (shown on the taskbar) follows the side in use. The shell also tells the
//! session ([`crate::session`]) where the window is, what tabs are open, how it's split and when
//! it comes to the front, as these change.

mod comparing;
pub mod corner;
mod from_outside;
mod opening;
mod palette_opening;
mod split;
mod title_bar;
mod window_buttons;
mod workspaces;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, EntityId, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::{h_flex, v_flex};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use shile_core::Place;
use shile_core::pane_widths::SidePane;
use shile_core::session::{StartTab, WorkspaceId};
use shile_core::split::{SplitLayout, SplitMode};
use shile_platform::window_frame;
use shile_ui::{ActiveColors as _, Theme, metrics, palette};

use crate::explorer;
use crate::keymap::{self, SHELL};
use crate::name_field::{NameEvent, NameField};
use crate::pane::role::SideRole;
use crate::pane::tab_moves::MovedTab;
use crate::pane::{Pane, PaneEvent};
use crate::sidebar::{self, SidebarTree};
use crate::{session, settings, strings};
pub use opening::Opening;
use palette_opening::OpenPalette;
use title_bar::{TitleBar, TitleTabs};

/// The root of a window's content.
pub struct Shell {
    /// The workspace this window shows.
    workspace: WorkspaceId,
    /// The window's sides, left (or top) first: one, or two when split.
    sides: Vec<Side>,
    /// Whether and how the window is split, and which side is in use.
    layout: SplitLayout,
    /// The sidebar's tree while the side in use shows the settings page.
    spare_tree: Entity<SidebarTree>,
    /// The window title last given to Windows, so it's only set when it changes.
    window_title: String,
    /// The sidebar's field for renaming a favorite (at that position), while one is open.
    renaming: Option<(usize, Entity<NameField>, Subscription)>,
    /// The command palette, while it's open.
    palette: Option<OpenPalette>,
    /// The two sides' folders being compared, while they are.
    comparison: comparing::Running,
    /// The operations panel's cards in the bottom-right corner.
    operations: Entity<crate::operations::cards::CornerCards>,
    _subscriptions: Vec<Subscription>,
}

/// A side of the window, and what keeps the shell informed about it.
struct Side {
    pane: Entity<Pane>,
    _subscriptions: [Subscription; 3],
}

impl Shell {
    /// A window's content, showing the workspace numbered `workspace`, opening with the sides (and
    /// tabs) `opening` says. Also starts following Windows' light/dark mode.
    pub fn new(
        workspace: WorkspaceId,
        opening: Opening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let follow_system = shile_ui::theme::follow_system(window, cx);
        style_native_frame(window, cx);
        let restyle_on_theme_change =
            cx.observe_global_in::<Theme>(window, |_, window, cx| style_native_frame(window, cx));
        let on_move = cx.observe_window_bounds(window, |shell: &mut Self, window, cx| {
            session::remember_window(shell.workspace, window.window_bounds(), cx);
        });
        session::remember_window(workspace, window.window_bounds(), cx);
        let on_front = cx.observe_window_activation(window, |shell: &mut Self, window, cx| {
            if window.is_window_active() {
                session::remember_front(shell.workspace, cx);
            }
        });
        let layout = opening.layout(workspace, cx);
        // The sidebar's bottom strip shows the workspace's name (or the field typing a new one).
        let on_workspaces = crate::workspaces::observe(cx, |_: &mut Self, cx| cx.notify());
        // The sidebar counts each tag's items.
        let on_tags = crate::tags::observe(cx, |_: &mut Self, cx| cx.notify());
        // Its Recycle Bin button shows whether the Bin is empty.
        let on_bin = cx.observe(&crate::recycle_bin::BinWatch::global(cx), |_, _, cx| {
            cx.notify();
        });
        let mut shell = Self {
            workspace,
            sides: Vec::new(),
            layout,
            spare_tree: cx.new(|_| SidebarTree::default()),
            window_title: String::new(),
            renaming: None,
            palette: None,
            comparison: None,
            operations: crate::operations::cards::new(cx),
            _subscriptions: [
                follow_system,
                restyle_on_theme_change,
                on_move,
                on_front,
                on_bin,
                on_tags,
            ]
            .into_iter()
            .chain(on_workspaces)
            .collect(),
        };
        for index in 0..layout.sides() {
            if let Some(plan) = opening.side(workspace, index, cx) {
                shell.add_side(plan, window, cx);
            }
        }
        if let Opening::WithTab(moved) = opening {
            let pane = cx.new(|cx| Pane::holding(moved, SideRole::ALONE, window, cx));
            shell.attach_side(pane, window, cx);
        }
        shell.settle(window, cx);
        shell
    }

    /// Whether and how the window is split.
    fn layout(&self) -> &SplitLayout {
        &self.layout
    }

    /// Opens a new side after the others (its role is set by [`Shell::settle`]).
    fn add_side(
        &mut self,
        plan: shile_core::session::StartPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = cx.new(|cx| Pane::new(plan, SideRole::ALONE, window, cx));
        self.attach_side(pane, window, cx);
    }

    /// Adds `pane` as a side after the others, following what it does.
    fn attach_side(&mut self, pane: Entity<Pane>, window: &mut Window, cx: &mut Context<Self>) {
        // The window title follows the tabs, and the session remembers them.
        let on_tabs = cx.observe(&pane, |shell, pane, cx| {
            shell.remember_side(pane.entity_id(), cx);
            shell.check_comparison(cx);
            cx.notify();
        });
        let on_event = cx.subscribe_in(
            &pane,
            window,
            |shell, pane, event, window, cx| match event {
                PaneEvent::Emptied => shell.close_side(pane.entity_id(), window, cx),
                PaneEvent::OpenOnOtherSide(place) => {
                    shell.open_on_other_side(pane.entity_id(), place.clone(), window, cx);
                }
            },
        );
        let id = pane.entity_id();
        let focus = pane.read(cx).focus_handle().clone();
        let on_focus = cx.on_focus_in(&focus, window, move |shell, _, cx| {
            shell.side_focused(id, cx);
        });
        self.sides.push(Side {
            pane,
            _subscriptions: [on_tabs, on_event, on_focus],
        });
    }

    /// After the sides or the layout changed: gives each side its role, remembers it all, and
    /// puts the keyboard in the side in use.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.check_comparison(cx);
        self.give_roles(cx);
        for index in 0..self.sides.len() {
            self.remember_side_at(index, cx);
        }
        session::remember_split(self.workspace, self.layout, cx);
        if let Some(side) = self.sides.get(self.layout.in_use()) {
            side.pane
                .update(cx, |pane, cx| pane.focus_active(window, cx));
        }
        cx.notify();
    }

    /// Tells each side its part in the layout: the mode, whether it's in use, and whether it
    /// holds the window's bottom-right corner (the last side does).
    fn give_roles(&self, cx: &mut Context<Self>) {
        let mode = self.layout.mode();
        let in_use = self.layout.in_use();
        let last = self.sides.len().saturating_sub(1);
        for (index, side) in self.sides.iter().enumerate() {
            let role = SideRole {
                mode,
                in_use: index == in_use,
                corner: index == last,
                first: index == 0,
            };
            side.pane.update(cx, |pane, cx| pane.set_role(role, cx));
        }
    }

    fn index_of(&self, id: EntityId) -> Option<usize> {
        self.sides
            .iter()
            .position(|side| side.pane.entity_id() == id)
    }

    fn remember_side(&self, id: EntityId, cx: &mut Context<Self>) {
        if let Some(index) = self.index_of(id) {
            self.remember_side_at(index, cx);
        }
    }

    fn remember_side_at(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(side) = self.sides.get(index) {
            let saved = side.pane.read(cx).saved_side(cx);
            session::remember_side(self.workspace, index, saved, cx);
        }
    }

    /// Something in side `id` took the keyboard: it's now the side in use.
    fn side_focused(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if self.layout.in_use() == index {
            return;
        }
        self.layout.use_side(index);
        self.give_roles(cx);
        session::remember_split(self.workspace, self.layout, cx);
        cx.notify();
    }

    /// Changes the split (the corner button, Ctrl+\), opening or closing the second side.
    fn change_split(
        &mut self,
        change: impl FnOnce(&mut SplitLayout),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        change(&mut self.layout);
        let wanted = self.layout.sides();
        if self.sides.len() < wanted {
            // The second side: its tabs from last time, or what the first side shows (the Home
            // page while the first side shows settings).
            let start = self
                .sides
                .first()
                .and_then(|side| side.pane.read(cx).active_folder().cloned())
                .map_or(StartTab::Home, |view| match view.read(cx).place() {
                    Place::Home => StartTab::Home,
                    Place::RecycleBin => StartTab::RecycleBin,
                    Place::Tagged(tag) => StartTab::Tagged(*tag),
                    Place::Folder(location) => StartTab::Folder(location.clone()),
                });
            let plan = session::second_side_plan(self.workspace, start, cx);
            self.add_side(plan, window, cx);
        } else if self.sides.len() > wanted {
            // Its tabs stay remembered in the session for next time.
            self.sides.truncate(wanted);
        }
        self.settle(window, cx);
    }

    /// Side `id`'s last tab was closed: that side goes, or the window if it was the only one.
    fn close_side(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if self.sides.len() == 1 {
            window.remove_window();
            return;
        }
        self.sides.remove(index);
        self.layout.side_closed();
        // The closed side's tabs are gone: splitting again starts afresh.
        session::forget_sides_from(self.workspace, self.sides.len(), cx);
        self.settle(window, cx);
    }

    /// A tab dragged from another window was let go at `at` (in this window): it joins the side
    /// whose tab row is there, between the tabs there, or else the end of the side in use.
    pub fn take_in_tab(
        &mut self,
        moved: MovedTab,
        at: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Left | right, both rows are level: the one starting furthest right, left of the mouse.
        let over_row = self
            .sides
            .iter()
            .enumerate()
            .filter_map(|(index, side)| {
                let (left, position) = side.pane.read(cx).drop_place(at)?;
                Some((index, f32::from(left), position))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let (index, position) = over_row.map_or(
            (self.layout.in_use(), usize::MAX),
            |(index, _, position)| (index, position),
        );
        let Some(pane) = self
            .sides
            .get(index)
            .or_else(|| self.sides.first())
            .map(|side| side.pane.clone())
        else {
            return;
        };
        pane.update(cx, |pane, cx| pane.take_in(moved, position, window, cx));
        self.side_focused(pane.entity_id(), cx);
    }

    /// Opens `place` in a new tab on the side other than `from`, splitting the window (left |
    /// right, or as it was last split) if it isn't, and puts the keyboard there.
    fn open_on_other_side(
        &mut self,
        from: EntityId,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.index_of(from) else {
            return;
        };
        if self.sides.len() < 2 {
            self.change_split(SplitLayout::toggle, window, cx);
        }
        let other = if index == 0 { 1 } else { 0 };
        let Some(pane) = self.sides.get(other).map(|side| side.pane.clone()) else {
            return;
        };
        pane.update(cx, |pane, cx| {
            pane.open_place(place, explorer::OpenIn::Here, window, cx);
        });
        self.side_focused(pane.entity_id(), cx);
    }

    /// F6: puts the keyboard in the other side.
    fn switch_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sides.len() < 2 {
            return;
        }
        let other = 1 - self.layout.in_use();
        let Some(pane) = self.sides.get(other).map(|side| side.pane.clone()) else {
            return;
        };
        pane.update(cx, |pane, cx| pane.focus_active(window, cx));
        // Windows' focus notice would say so too, but only once something else redraws.
        self.side_focused(pane.entity_id(), cx);
    }

    /// The divider is being dragged: `at` is the mouse's distance from the start of the sides'
    /// room, `room` their combined length.
    fn drag_divider(&mut self, at: Pixels, room: Pixels, cx: &mut Context<Self>) {
        let min = split::min_side(self.layout.mode(), metrics::Scaled::current(cx));
        if self.layout.fraction_at(at.into(), room.into(), min.into()) {
            session::remember_split(self.workspace, self.layout, cx);
            cx.notify();
        }
    }

    /// Double-click on the divider: both sides the same size.
    fn reset_divider(&mut self, cx: &mut Context<Self>) {
        self.layout.reset_divider();
        session::remember_split(self.workspace, self.layout, cx);
        cx.notify();
    }

    /// The side in use.
    fn pane_in_use(&self) -> Option<&Entity<Pane>> {
        self.sides
            .get(self.layout.in_use())
            .or_else(|| self.sides.first())
            .map(|side| &side.pane)
    }

    /// Opens the sidebar's rename field on the favorite at `index` (from its menu).
    fn rename_favorite(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let shown = crate::favorites::shown(cx);
        let (Some(favorite), Some(target)) = (
            shown.iter().find(|f| f.index == index),
            crate::favorites::target(index, cx),
        ) else {
            return;
        };
        // A blank name goes back to the folder's own name; the folder itself is never renamed.
        let default_label = favorite.default_label.clone();
        let keep = move |text: String, cx: &mut gpui::App| {
            crate::favorites::rename(index, &target, &text, &default_label, cx);
        };
        let height = metrics::SIDEBAR_ITEM_HEIGHT - shile_ui::metrics::dp(6.);
        let field = cx.new(|cx| NameField::new(&favorite.label, height, keep, window, cx));
        let on_done = cx.subscribe_in(&field, window, |shell, _, event: &NameEvent, window, cx| {
            shell.renaming = None;
            if event.refocus
                && let Some(pane) = shell.pane_in_use().cloned()
            {
                pane.update(cx, |pane, cx| pane.focus_active(window, cx));
            }
            cx.notify();
        });
        self.renaming = Some((index, field, on_done));
        cx.notify();
    }

    /// What the sidebar needs for editing favorites.
    fn sidebar_editing(&self, cx: &mut Context<Self>) -> sidebar::Editing {
        let shell = cx.entity().downgrade();
        sidebar::Editing {
            renaming: self
                .renaming
                .as_ref()
                .map(|(index, field, _)| (*index, field.clone())),
            on_rename: std::rc::Rc::new(move |index, window, cx| {
                let done = shell.update(cx, |shell, cx| shell.rename_favorite(index, window, cx));
                if done.is_err() {
                    log::debug!("favorite rename asked for after the window closed");
                }
            }),
        }
    }

    /// The sidebar for the side in use: its folder view's place and tree. While that side shows
    /// the settings page, a split window still shows the sidebar (a click opens a folder tab
    /// there); a window with one side shows the settings page alone, as before.
    fn sidebar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pane = self.pane_in_use()?;
        let editing = self.sidebar_editing(cx);
        let width = crate::pane_widths::sidebar(window, cx);
        let bottom =
            crate::workspaces::menu::picker(cx.entity().downgrade(), self.workspace, window, cx);
        if let Some(view) = pane.read(cx).active_folder() {
            let state = view.read(cx);
            return Some(
                sidebar::render(
                    Some(state.place()),
                    state.visibility(),
                    state.tree(),
                    explorer::sidebar_navigation(view),
                    &explorer::sidebar_menus(view, editing.on_rename.clone()),
                    &editing,
                    bottom,
                    width,
                    cx,
                )
                .into_any_element(),
            );
        }
        if !self.layout.on {
            return None;
        }
        let target = pane.downgrade();
        let on_navigate: sidebar::OnNavigate =
            std::rc::Rc::new(move |location, open_in, window, cx| {
                let done = target.update(cx, |pane, cx| {
                    pane.open_place(location, open_in, window, cx);
                });
                if done.is_err() {
                    log::debug!("sidebar click after the side closed");
                }
            });
        let visibility = settings::current(cx).visibility();
        Some(
            sidebar::render(
                None,
                &visibility,
                &self.spare_tree,
                on_navigate,
                // No folder view to carry a menu out: the rows have none while settings show.
                &None,
                &editing,
                bottom,
                width,
                cx,
            )
            .into_any_element(),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        if let Some(pane) = self.pane_in_use() {
            let shown = pane.read(cx).active_title(cx);
            let title = strings::window_title(&shown);
            if title != self.window_title {
                window.set_window_title(&title);
                self.window_title = title;
            }
        }
        // Live previews are placed (or hidden under menus) once this frame is on screen.
        crate::live_preview::frame_started(window, cx);
        // File icons are fetched at the size this window draws them (UI scale, screen scaling).
        crate::icons::IconCache::global(cx).update(cx, |icons, cx| icons.follow_window(window, cx));
        let sidebar = self.sidebar(window, cx);
        // The sidebar's width, which the first side leaves free under its toolbar.
        let scale = metrics::Scaled::of(window);
        let lead = if sidebar.is_some() {
            scale.px(crate::pane_widths::sidebar(window, cx))
        } else {
            px(0.)
        };
        let mode = self.layout.mode();
        let viewport = window.viewport_size();
        // The room the sides' lists share (the 1 px divider not counted), and the first side's part.
        let room = match mode {
            SplitMode::TopBottom => viewport.height - scale.px(metrics::TITLE_BAR_HEIGHT),
            SplitMode::One | SplitMode::LeftRight => viewport.width - lead,
        } - px(1.);
        let first = px(self
            .layout
            .first_size(room.into(), split::min_side(mode, scale).into()));
        let panes: Vec<Entity<Pane>> = self.sides.iter().map(|side| side.pane.clone()).collect();
        let tabs = match (mode, panes.first(), panes.get(1)) {
            (SplitMode::LeftRight, Some(left), Some(right)) => TitleTabs::Two {
                left: left.clone(),
                right: right.clone(),
                left_width: first,
            },
            (_, Some(first_pane), _) => TitleTabs::One(first_pane.clone()),
            (_, None, _) => return div().into_any_element(),
        };
        // The sidebar starts under the first side's toolbar (the settings page has none).
        let sidebar_top = match panes.first() {
            Some(pane) if pane.read(cx).active_folder().is_some() => metrics::TOOLBAR_HEIGHT,
            _ => gpui::Rems::ZERO,
        };
        let compare_strip = self.compare_strip(lead, cx);
        let sides = split::render(self, &panes, first, lead, cx);
        v_flex()
            .id("shell")
            .key_context(SHELL)
            .relative()
            .size_full()
            // Nothing solid under the title bar while Mica shows through it.
            .bg(c.window_base)
            .text_color(c.text)
            .on_action(cx.listener(|shell, _: &keymap::ToggleSplit, window, cx| {
                shell.change_split(SplitLayout::toggle, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &keymap::CycleSplit, window, cx| {
                shell.change_split(SplitLayout::cycle, window, cx);
            }))
            .on_action(cx.listener(|shell, _: &keymap::ToggleCompare, window, cx| {
                shell.toggle_compare(window, cx);
            }))
            .on_action(cx.listener(|shell, _: &keymap::SwitchSide, window, cx| {
                shell.switch_side(window, cx);
            }))
            .on_action(cx.listener(|shell, _: &keymap::ToggleOperations, _, cx| {
                shell.operations.update(cx, |cards, cx| cards.toggle(cx));
            }))
            .on_action(|_: &keymap::ScaleUp, _, cx| crate::ui_scale::bigger(cx))
            .on_action(|_: &keymap::ScaleDown, _, cx| crate::ui_scale::smaller(cx))
            .on_action(|_: &keymap::ResetScale, _, cx| crate::ui_scale::reset(cx))
            // Undo and redo are app-wide (one history for every window, as in Explorer).
            .on_action(|_: &keymap::Undo, window, cx| crate::file_ops::undo(window, cx))
            .on_action(|_: &keymap::Redo, window, cx| crate::file_ops::redo(window, cx))
            .on_action(
                cx.listener(|shell, _: &keymap::ToggleCommandPalette, window, cx| {
                    shell.toggle_palette(window, cx);
                }),
            )
            // A side handles this itself while it has the keyboard; this catches it from outside
            // the sides (the sidebar's "Sidebar settings…").
            .on_action(cx.listener(|shell, _: &keymap::OpenSettings, window, cx| {
                if let Some(pane) = shell.pane_in_use().cloned() {
                    pane.update(cx, |pane, cx| pane.open_settings(window, cx));
                }
            }))
            .on_action(
                cx.listener(|shell, _: &keymap::OpenSidebarSettings, window, cx| {
                    if let Some(pane) = shell.pane_in_use().cloned() {
                        pane.update(cx, |pane, cx| {
                            pane.open_settings_on(strings::SETTINGS_SIDEBAR, window, cx);
                        });
                    }
                }),
            )
            .on_action(
                cx.listener(|shell, _: &keymap::OpenHomeSettings, window, cx| {
                    if let Some(pane) = shell.pane_in_use().cloned() {
                        pane.update(cx, |pane, cx| {
                            pane.open_settings_on(strings::SETTINGS_HOME_PAGE, window, cx);
                        });
                    }
                }),
            )
            .on_action(cx.listener(|shell, _: &keymap::NextWorkspace, window, cx| {
                shell.next_workspace(window, cx);
            }))
            .on_action(
                cx.listener(|shell, action: &keymap::SwitchWorkspace, window, cx| {
                    shell.switch_to_position(action.0, window, cx);
                }),
            )
            .on_action(cx.listener(|_, _: &keymap::NewWindow, window, cx| {
                crate::windows::new_window(window, cx);
            }))
            // Every window stays marked as open in the session, so all come back next time.
            .on_action(|_: &keymap::QuitShile, _, cx| cx.quit())
            .on_action(cx.listener(|shell, _: &keymap::NewWorkspace, window, cx| {
                shell.new_workspace(window, cx);
            }))
            .on_action(
                cx.listener(|shell, _: &keymap::RenameWorkspace, window, cx| {
                    shell.rename_workspace(window, cx);
                }),
            )
            .on_action(
                cx.listener(|shell, _: &keymap::OpenWorkspaceSettings, window, cx| {
                    shell.open_workspace_settings(window, cx);
                }),
            )
            .child(TitleBar::new(tabs))
            .child(
                h_flex()
                    .relative()
                    .bg(c.bg)
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(sides)
                    .children(compare_strip)
                    .children(sidebar.map(|sidebar| {
                        // Laid over the room the first side leaves for it (drawn after the sides,
                        // so it's on top). Right under the title bar, it has its own top edge.
                        div()
                            .absolute()
                            .left_0()
                            .top(sidebar_top)
                            .bottom_0()
                            .when(sidebar_top == gpui::Rems::ZERO, |this| {
                                this.border_t_1().border_color(c.border)
                            })
                            .child(sidebar)
                            .child(crate::pane_widths::edge(SidePane::Sidebar))
                    })),
            )
            // The operations' cards, over the lists but under the palette.
            .child(self.operations.clone())
            // Over everything else, the whole window.
            .children(self.palette.as_ref().map(|open| open.view.clone()))
            // A right-button drop's menu, at the spot it was let go.
            .children(crate::drag_drop::drop_menu::layer(window, cx))
            .into_any_element()
    }
}

/// Asks Windows for rounded corners, an outline in the theme's `frame` colour, its light or dark
/// frame, and the Mica backdrop if the user wants it. What Windows answers about Mica goes back to
/// the theme (which then draws the title bar see-through, or keeps it solid), and the window is
/// told whether to leave its background clear for Mica.
fn style_native_frame(window: &mut Window, cx: &mut gpui::App) {
    let theme = Theme::global(cx);
    let frame = window_frame::FrameStyle {
        outline_rgb: palette::palette(theme.brightness).frame,
        dark: theme.brightness.is_dark(),
        mica: theme.backdrop_wanted,
    };
    let Some(id) = native_window(window) else {
        return;
    };
    let supported = window_frame::style(id, frame);
    shile_ui::theme::backdrop_supported(supported, cx);
    window.set_background_appearance(if Theme::global(cx).backdrop() {
        gpui::WindowBackgroundAppearance::MicaBackdrop
    } else {
        gpui::WindowBackgroundAppearance::Opaque
    });
}

/// The window as Windows knows it (to style its frame, or to own a Windows prompt).
pub fn native_window(window: &Window) -> Option<window_frame::WindowId> {
    // (`HasWindowHandle::` because GPUI's `Window` has its own `window_handle` too.)
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => Some(window_frame::WindowId(handle.hwnd.get())),
        Ok(_) => None,
        Err(e) => {
            log::warn!("no native window handle: {e}");
            None
        }
    }
}
