//! The workspace picker in the strip at the bottom of the sidebar (DESIGN.md, "Sidebar"; owner's
//! choice, 2026-12-04: it held the title bar's left end before, which has Shile's logo and name
//! again): the workspace icon (the layers, as in its menu; owner, 2026-12-05), the name of the
//! window's workspace and a ▴. A click opens the menu, upwards: every workspace (a tick on this window's, its tab count at the right, "other window"
//! on those another window shows; a click switches, or brings that window forward), then New
//! workspace, New window, Rename, Delete (a second click deletes) and Workspace settings.
//!
//! While the name is being typed ([`super::naming`]), the field takes the name's place.

use gpui::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, SharedString, Styled as _, WeakEntity, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::popover::{Popover, PopoverState};
use gpui_component::{Selectable, h_flex, v_flex};
use shile_core::session::WorkspaceId;
use shile_ui::ActiveColors as _;
use shile_ui::components::{MenuItem, menu_heading};
use shile_ui::icons::Icon;
use shile_ui::metrics::{self, dp};

use super::naming::{self, Where};
use crate::shell::Shell;
use crate::strings::workspaces as text;
use crate::{keymap, shortcut_list};

/// The menu's width.
const MENU_WIDTH: gpui::Rems = dp(280.);

/// The workspace name and its menu (or the field typing a new name), filling the room it's given.
/// `shell` runs what needs the window (switch, new, rename, settings); `here` is the workspace it
/// shows.
pub fn picker(
    shell: WeakEntity<Shell>,
    here: WorkspaceId,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let c = *cx.colors();
    let slot = h_flex().id("workspace-picker").flex_1().min_w_0().h_full();
    let position = super::position_of(here, cx).unwrap_or(usize::MAX);
    if let Some(field) = naming::field(Where::Sidebar, position, window, cx) {
        return slot
            .gap(dp(8.))
            .pl(dp(6.))
            .child(Icon::Workspace.render(metrics::ICON_SIZE, c.accent))
            .child(field)
            .into_any_element();
    }
    slot.child(
        Popover::new("workspace-menu")
            // Opens upwards, from the strip at the bottom of the window.
            .anchor(gpui::Anchor::BottomLeft)
            .trigger(PickerButton {
                name: super::name_of(here, cx).into(),
                open: false,
            })
            // A Delete clicked once last time doesn't carry over.
            .on_open_change(|_, _, cx| super::stop_confirming(cx))
            .content(move |_, _, cx| menu(&shell, here, cx)),
    )
    .into_any_element()
}

/// The picker itself: workspace icon, workspace name, ▴. Drawn `panel` while its menu is open.
#[derive(IntoElement)]
struct PickerButton {
    name: SharedString,
    open: bool,
}

impl Selectable for PickerButton {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for PickerButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        h_flex()
            .id("workspace-button")
            .min_w_0()
            .max_w_full()
            .h(metrics::STATUS_BUTTON_HEIGHT)
            .px(dp(6.))
            .gap(dp(8.))
            .rounded(metrics::RADIUS)
            .cursor_pointer()
            .when(self.open, |this| this.bg(c.panel))
            .when(!self.open, |this| this.hover(move |s| s.bg(c.hover)))
            .child(Icon::Workspace.render(metrics::ICON_SIZE, c.accent))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(metrics::TEXT_BASE)
                    .text_color(c.text)
                    .child(self.name),
            )
            .child(Icon::ChevronUp.render(dp(12.), c.muted))
    }
}

/// The menu, as things stand when drawn.
fn menu(
    shell: &WeakEntity<Shell>,
    here: WorkspaceId,
    cx: &mut Context<PopoverState>,
) -> impl IntoElement + use<> {
    let popover = cx.entity();
    let list = super::list(here, cx);
    let in_use = super::position_of(here, cx).unwrap_or(usize::MAX);
    let name = super::name_of(here, cx);
    let only_one = list.len() < 2;

    let rows = list.into_iter().enumerate().map(|(position, workspace)| {
        let (popover, shell) = (popover.clone(), shell.clone());
        let hint = if workspace.elsewhere {
            // Short, so the name keeps its room in the narrow menu.
            text::OTHER_WINDOW.to_owned()
        } else {
            text::tab_count(workspace.tabs)
        };
        MenuItem::new(("workspace", position), workspace.name)
            .icon(Icon::Workspace)
            .checked(workspace.here)
            .hint(hint)
            .on_click(move |_, window, cx| {
                close(&popover, window, cx);
                let id = workspace.id;
                if shell
                    .update(cx, |shell, cx| shell.switch_workspace(id, window, cx))
                    .is_err()
                {
                    log::debug!("workspace menu used after the window closed");
                }
            })
    });

    let on_shell = |run: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
        let (shell, popover) = (shell.clone(), popover.clone());
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            close(&popover, window, cx);
            if shell
                .update(cx, |shell, cx| run(shell, window, cx))
                .is_err()
            {
                log::debug!("workspace menu used after the window closed");
            }
        }
    };
    let delete_label = if super::is_confirming(&name, cx) {
        text::confirm_delete(&name)
    } else {
        text::delete(&name)
    };
    let delete = {
        let popover = popover.clone();
        MenuItem::new("workspace-delete", delete_label)
            .icon(Icon::Delete)
            .disabled(only_one)
            .on_click(move |_, window, cx| {
                if super::delete_or_confirm(in_use, cx) {
                    close(&popover, window, cx);
                } else {
                    window.refresh();
                }
            })
    };
    v_flex()
        .w(MENU_WIDTH)
        .gap(dp(2.))
        .child(menu_heading(text::HEADING, cx))
        .children(rows)
        .child(div().h(dp(4.)))
        .child(with_hint(
            MenuItem::new("workspace-new", text::NEW)
                .icon(Icon::Plus)
                .on_click(on_shell(Shell::new_workspace)),
            &keymap::NewWorkspace,
            cx,
        ))
        .child(with_hint(
            MenuItem::new("workspace-new-window", text::NEW_WINDOW)
                .icon(Icon::Plus)
                .on_click({
                    let popover = popover.clone();
                    move |_, window, cx| {
                        close(&popover, window, cx);
                        crate::windows::new_window(window, cx);
                    }
                }),
            &keymap::NewWindow,
            cx,
        ))
        .child(with_hint(
            MenuItem::new("workspace-rename", text::rename(&name))
                .icon(Icon::Rename)
                .on_click(on_shell(Shell::rename_workspace)),
            &keymap::RenameWorkspace,
            cx,
        ))
        .child(delete)
        .child(
            MenuItem::new("workspace-settings", text::SETTINGS)
                .icon(Icon::Settings)
                .on_click(on_shell(Shell::open_workspace_settings)),
        )
}

/// `item` with the shortcut that does the same, if there is one.
fn with_hint(item: MenuItem, action: &dyn gpui::Action, cx: &App) -> MenuItem {
    match shortcut_list::hint(action, cx) {
        Some(hint) => item.hint(hint),
        None => item,
    }
}

fn close(popover: &Entity<PopoverState>, window: &mut Window, cx: &mut App) {
    popover.update(cx, |state, cx| state.dismiss(window, cx));
}
