//! Typing a workspace's name in place (the shared [`NameField`]): in the sidebar's bottom strip,
//! where the name of the one in use is shown ("New workspace", "Rename", Ctrl+K, F2), or in the workspace's
//! row on the settings page. One at a time, app-wide, drawn only in the window it was opened in.
//!
//! Enter or clicking elsewhere keeps the name; Escape keeps the old one. After Enter or Escape the
//! keyboard goes back to where it was when the field opened.

use gpui::{AnyWindowHandle, App, AppContext as _, Context, Entity, Global, Subscription, Window};
use shile_ui::metrics::{self, dp};

use crate::name_field::{NameEvent, NameField};

/// Where the field is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    /// In the sidebar's bottom strip, in place of the name of the workspace in use.
    Sidebar,
    /// In the workspace's row on the settings page.
    Settings,
}

/// The field while it's open.
struct Open {
    position: usize,
    place: Where,
    window: AnyWindowHandle,
    field: Entity<NameField>,
    _done: Subscription,
}

#[derive(Default)]
struct Naming(Option<Open>);

impl Global for Naming {}

pub(super) fn init(cx: &mut App) {
    cx.set_global(Naming::default());
}

/// Opens the field for the workspace at `position`, drawn at `place`. `give_back` puts the
/// keyboard back after Enter or Escape.
pub fn start(
    position: usize,
    place: Where,
    give_back: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(workspace) = super::list(0, cx).into_iter().nth(position) else {
        return;
    };
    let old_name = workspace.name.clone();
    let keep = move |text: String, cx: &mut App| super::rename(position, &old_name, &text, cx);
    let height = metrics::SIDEBAR_ITEM_HEIGHT - dp(6.);
    let field = cx.new(|cx| NameField::new(&workspace.name, height, keep, window, cx));
    let done = window.subscribe(&field, cx, move |field, event: &NameEvent, window, cx| {
        // Only if it's still this field (another may have replaced it meanwhile).
        let open = cx.global::<Naming>().0.as_ref();
        if open.is_some_and(|open| open.field == field) {
            cx.set_global(Naming(None));
        }
        if event.refocus {
            give_back(window, cx);
        }
    });
    cx.set_global(Naming(Some(Open {
        position,
        place,
        window: window.window_handle(),
        field,
        _done: done,
    })));
}

/// The field, if one is open at `place` in `window` for the workspace at `position`.
pub fn field(
    place: Where,
    position: usize,
    window: &Window,
    cx: &App,
) -> Option<Entity<NameField>> {
    let handle = window.window_handle();
    cx.global::<Naming>()
        .0
        .as_ref()
        .filter(|open| open.place == place && open.position == position && open.window == handle)
        .map(|open| open.field.clone())
}

/// Calls `on_change` on `view` when a field opens or closes.
pub fn observe<V: 'static>(
    cx: &mut Context<V>,
    on_change: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Naming>(move |view, cx| on_change(view, cx))
}
