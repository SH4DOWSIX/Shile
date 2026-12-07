//! Parts shared by the cards with choices at the left and a list at the right: batch rename
//! ([`super::batch_rename`]) and making an archive ([`super::compressing`]).

use gpui::{
    AnyElement, App, Entity, Focusable as _, FontWeight, IntoElement, ParentElement as _, Pixels,
    Rems, Size, Styled as _, Window, div, px, size,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use shile_core::{Entry, EntryKind};
use shile_ui::components::{FileIcon, IconButton, section_heading};
use shile_ui::{ActiveColors as _, Colors, icons::Icon, metrics};

/// A card's size for `window`: its own size, shrunk to stay inside a small window.
pub(super) fn card_size(width: Rems, height: Rems, window: &Window) -> Size<Pixels> {
    let view = window.viewport_size();
    let to_px = |rems| metrics::to_px(rems, window);
    let edge = to_px(metrics::QUICK_LOOK_EDGE) * 2.;
    size(
        to_px(width).min((view.width - edge).max(px(0.))),
        to_px(height).min((view.height - edge).max(px(0.))),
    )
}

/// The strip at the top: the title, and × to close.
pub(super) fn header(
    title: String,
    close_id: &'static str,
    close_tip: &'static str,
    c: &Colors,
) -> impl IntoElement + use<> {
    h_flex()
        .flex_none()
        .h(metrics::PROPERTIES_HEADER_HEIGHT)
        .pl(metrics::PROPERTIES_PADDING)
        .pr(metrics::DIALOG_LIST_PADDING_X)
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(metrics::TEXT_PREVIEW_TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            IconButton::new(close_id, Icon::Close, close_tip)
                .on_click(|_, window, cx| window.close_dialog(cx)),
        )
}

/// The strip at the bottom: where things stand (red when something's `wrong`), Cancel (its id and
/// label), and `go`, the button that goes ahead, off until `ready`.
pub(super) fn footer(
    says: String,
    wrong: bool,
    (cancel_id, cancel_label): (&'static str, &'static str),
    go: Button,
    ready: bool,
    c: &Colors,
) -> impl IntoElement + use<> {
    h_flex()
        .flex_none()
        .h(metrics::PROPERTIES_FOOTER_HEIGHT)
        .px(metrics::PROPERTIES_PADDING)
        .gap(metrics::DIALOG_GAP)
        .border_t_1()
        .border_color(c.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(metrics::TEXT_SMALL)
                .text_color(if wrong { c.danger_icon } else { c.muted })
                .child(says),
        )
        .child(
            Button::new(cancel_id)
                .label(cancel_label)
                .h(metrics::DIALOG_BUTTON_HEIGHT)
                .on_click(|_, window, cx| window.close_dialog(cx)),
        )
        .child(
            go.h(metrics::DIALOG_BUTTON_HEIGHT)
                .primary()
                .disabled(!ready),
        )
}

/// A group of choices under its heading.
pub(super) fn section(heading: &'static str, c: &Colors) -> gpui::Div {
    v_flex()
        .gap(metrics::CARD_INNER_GAP)
        .child(section_heading(heading, c))
}

/// The frame of a row of the list, or of its headings.
pub(super) fn list_row() -> gpui::Div {
    h_flex()
        .h(metrics::CARD_ROW_HEIGHT)
        .w_full()
        .px(metrics::CARD_ROW_PADDING_X)
        .gap(metrics::CARD_ROW_GAP)
        .border_b_1()
}

/// The icon of an item in the list.
pub(super) fn icon(entry: &Entry) -> FileIcon {
    if entry.opens_as_folder() {
        FileIcon::folder()
    } else {
        FileIcon::file(entry.extension())
    }
    .link(entry.kind == EntryKind::Link)
}

/// A text field: outlined while it has the keyboard, red while what's in it is `wrong`.
pub(super) fn field(
    input: &Entity<InputState>,
    wrong: bool,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    framed(input, Input::new(input), wrong, window, cx)
}

/// A field that hides what's typed, with an eye to show it.
pub(super) fn password_field(input: &Entity<InputState>, window: &Window, cx: &App) -> gpui::Div {
    framed(input, Input::new(input).mask_toggle(), false, window, cx)
}

fn framed(
    state: &Entity<InputState>,
    input: Input,
    wrong: bool,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    let c = cx.colors();
    let border = if wrong {
        c.danger_icon
    } else if state.focus_handle(cx).is_focused(window) {
        c.accent
    } else {
        c.chip
    };
    h_flex()
        .min_w_0()
        .h(metrics::CARD_FIELD_HEIGHT)
        .px(metrics::CARD_FIELD_GAP)
        .rounded(metrics::CARD_FIELD_RADIUS)
        .bg(c.surface)
        .border_1()
        .border_color(border)
        // gpui-component's input brings its own padding, height and text size in fixed pixels.
        .child(
            input
                .appearance(false)
                .h_full()
                .px_0()
                .py_0()
                .text_size(metrics::TEXT_BASE),
        )
}

/// A drop-down filling a column `side` wide (its padding included), showing which of `choices` is in
/// use (`now`); picking one calls `pick`.
pub(super) fn drop_down<T: Copy + PartialEq + 'static>(
    id: &'static str,
    choices: &'static [(T, &'static str)],
    now: T,
    side: Rems,
    pick: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    let shown = choices
        .iter()
        .find(|(choice, _)| *choice == now)
        .map_or("", |(_, label)| *label);
    Button::new(id)
        .label(shown)
        .outline()
        .dropdown_caret(true)
        .w_full()
        .h(metrics::CARD_FIELD_HEIGHT)
        .dropdown_menu(move |menu, _, cx| {
            let scale = metrics::Scaled::current(cx);
            let padding = scale.px(metrics::PROPERTIES_PADDING) * 2.;
            let menu = menu.min_w(scale.px(side) - padding);
            choices.iter().fold(menu, |menu, &(choice, label)| {
                let pick = pick.clone();
                let item = PopupMenuItem::new(label).checked(choice == now);
                menu.item(item.on_click(move |_, window, cx| pick(choice, window, cx)))
            })
        })
        .into_any_element()
}
