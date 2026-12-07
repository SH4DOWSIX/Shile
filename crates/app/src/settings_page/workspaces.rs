//! The settings page's Workspaces category (Phase 2 task 14): a row per workspace in menu order,
//! with its tab count, arrows to move it, and Switch to / Rename / Delete; then "New workspace".
//! A workspace another window shows has "Show window" instead of "Switch to" (Phase 2 task 15).
//!
//! Renaming types the name in place in the row ([`crate::workspaces::naming`]). Delete asks for a
//! second click, like the workspace menu. Everything goes through [`crate::workspaces`], so the
//! page, the menu and the palette always agree.

use gpui::{App, IntoElement, ParentElement as _, Styled as _, Window, div};
use gpui_component::button::ButtonVariants as _;
use gpui_component::{Disableable as _, h_flex};
use shile_core::section_order::Step;
use shile_ui::components::IconButton;
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, icons::Icon, metrics};

use super::controls::button;
use super::item::{Group, Item};
use crate::keymap;
use crate::strings::workspaces as text;
use crate::workspaces::{self, naming};

/// The category's cards.
pub fn groups(window: &Window, cx: &App) -> Vec<Group> {
    let list = workspaces::list(crate::windows::workspace_of(window, cx), cx);
    let count = list.len();
    let mut items: Vec<Item> = list
        .into_iter()
        .enumerate()
        .map(|(position, workspace)| {
            let (here, elsewhere) = (workspace.here, workspace.elsewhere);
            let tabs = text::tab_count(workspace.tabs);
            let about = if here {
                format!("{} \u{b7} {tabs}", text::IN_USE)
            } else if elsewhere {
                format!("{} \u{b7} {tabs}", text::ELSEWHERE)
            } else {
                tabs
            };
            let name = workspace.name;
            let item = Item::new(name.clone())
                .about(about)
                .keywords(&text::LIST_KEYWORDS)
                .lead(move |_, cx| {
                    let c = cx.colors();
                    Icon::Workspace
                        .render(metrics::ICON_SIZE, if here { c.accent } else { c.muted })
                })
                .control(move |_, cx| {
                    let spot = Spot {
                        position,
                        last: position + 1 >= count,
                        only: count < 2,
                        here,
                        elsewhere,
                    };
                    controls(spot, workspaces::is_confirming(&name, cx))
                });
            // While it's being renamed, the field is in place of the name.
            if naming::field(naming::Where::Settings, position, window, cx).is_none() {
                return item;
            }
            item.name(move |window, cx| {
                div()
                    .flex()
                    .w_full()
                    .max_w(dp(320.))
                    .children(naming::field(naming::Where::Settings, position, window, cx))
            })
        })
        .collect();
    items.push(
        Item::new(text::NEW)
            .about(text::NEW_ABOUT)
            .keywords(&text::LIST_KEYWORDS)
            .key(keymap::NewWorkspace)
            .control(|_, _| {
                button("workspace-new", text::CREATE, |window, cx| {
                    window.dispatch_action(Box::new(keymap::NewWorkspace), cx);
                })
            }),
    );
    vec![Group::new(text::GROUP, items)]
}

/// Where a workspace is: in the list, and in which window.
#[derive(Clone, Copy)]
struct Spot {
    position: usize,
    last: bool,
    only: bool,
    here: bool,
    elsewhere: bool,
}

/// A workspace's arrows and buttons; `confirming` while Delete waits for its second click.
fn controls(spot: Spot, confirming: bool) -> impl IntoElement {
    let position = spot.position;
    let label = if confirming {
        text::CONFIRM
    } else {
        text::DELETE
    };
    let delete = button("workspace-delete", label, move |window, cx| {
        workspaces::delete_or_confirm(position, cx);
        window.refresh();
    })
    .disabled(spot.only);
    let delete = if confirming { delete.danger() } else { delete };
    let switch = if spot.elsewhere {
        text::SHOW
    } else {
        text::SWITCH
    };
    h_flex()
        .flex_wrap()
        .gap(metrics::SETTINGS_KEY_GAP)
        .child(
            IconButton::new("workspace-up", Icon::SortUp, text::UP)
                .size(metrics::SETTINGS_RESET_SIZE)
                .disabled(position == 0)
                .on_click(move |_, _, cx| workspaces::move_one(position, Step::Up, cx)),
        )
        .child(
            IconButton::new("workspace-down", Icon::SortDown, text::DOWN)
                .size(metrics::SETTINGS_RESET_SIZE)
                .disabled(spot.last)
                .on_click(move |_, _, cx| workspaces::move_one(position, Step::Down, cx)),
        )
        .child(
            // The window's shell switches (or brings the other window forward).
            button("workspace-switch", switch, move |window, cx| {
                window.dispatch_action(Box::new(keymap::SwitchWorkspace(position)), cx);
            })
            .disabled(spot.here),
        )
        .child(button(
            "workspace-rename",
            text::RENAME,
            move |window, cx| rename(position, window, cx),
        ))
        .child(delete)
}

/// Opens the name field in the row of the workspace at `position`; Enter or Escape puts the
/// keyboard back where it was.
fn rename(position: usize, window: &mut Window, cx: &mut App) {
    let back = window.focused(cx);
    let give_back = move |window: &mut Window, cx: &mut App| {
        if let Some(focus) = &back {
            focus.focus(window, cx);
        }
    };
    naming::start(position, naming::Where::Settings, give_back, window, cx);
}
