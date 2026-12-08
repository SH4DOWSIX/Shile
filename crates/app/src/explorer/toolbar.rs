//! The toolbar under the tabs (DESIGN.md, "Toolbar"): Back, Forward (each with a right-click menu
//! of where it leads) and Up, the path field, then the file buttons ([`action_buttons`]: Paste and
//! New folder, or Move to, Cut, Copy, Rename and Delete while something is selected), the filter
//! box, then the sort, view-options and preview-pane buttons. The view switcher joins it in
//! Phase 4. In a split window the preview-pane button steps aside (the preview pane doesn't show
//! while split); top / bottom, the filter box is narrower; side by side ([`folds`]), the file
//! buttons fold into a "⋯" menu and the filter box into a button ([`compact_filter`]). On the Home page only the navigation buttons, the path field
//! and the search box show: the rest acts on a folder. The Recycle Bin adds the filter box; a
//! colour tag's items have everything but the view button.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    div, prelude::FluentBuilder as _,
};
use gpui_component::h_flex;
use gpui_component::menu::ContextMenuExt as _;
use shile_core::split::SplitMode;
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, components::IconButton, icons::Icon, metrics};

use super::history_menu::{self, Direction};
use super::{
    ExplorerView, action_buttons, compact_filter, preview_pane, search_panel, sort_menu,
    view_options,
};
use crate::{keymap, shortcut_list, strings};

/// Draws the toolbar for `view`.
pub fn render(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let history = view.history();
    let split = view.role().is_split();
    let folder = view.shows_folder();
    // Searching from the Home page, the list's buttons join in once the keyboard leaves the box:
    // it would jump aside as the first letter is typed.
    let typing = view.at_home() && view.filter_box().read(cx).is_focused();
    let list = view.shows_list() && !typing;
    let folded = folds(view.role().mode);
    let filter_width = if split {
        metrics::SEARCH_WIDTH_SPLIT
    } else {
        metrics::SEARCH_WIDTH
    };
    h_flex()
        .flex_none()
        .h(metrics::TOOLBAR_HEIGHT)
        .px(dp(10.))
        .gap(dp(4.))
        .bg(c.surface)
        .border_b_1()
        .border_color(c.border)
        .child(with_history_menu(
            IconButton::new(
                "back",
                Icon::ArrowLeft,
                shortcut_list::tip(strings::TOOLTIP_BACK, &keymap::GoBack, cx),
            )
            .disabled(!history.can_go_back())
            .on_click(cx.listener(|view, _, window, cx| view.go_back(window, cx))),
            Direction::Back,
            history.can_go_back(),
            cx,
        ))
        .child(with_history_menu(
            IconButton::new(
                "forward",
                Icon::ArrowRight,
                shortcut_list::tip(strings::TOOLTIP_FORWARD, &keymap::GoForward, cx),
            )
            .disabled(!history.can_go_forward())
            .on_click(cx.listener(|view, _, window, cx| view.go_forward(window, cx))),
            Direction::Forward,
            history.can_go_forward(),
            cx,
        ))
        .child(
            IconButton::new(
                "up",
                Icon::ArrowUp,
                shortcut_list::tip(strings::TOOLTIP_UP, &keymap::GoUp, cx),
            )
            .disabled(!history.can_go_up())
            .on_click(cx.listener(|view, _, window, cx| view.go_up(window, cx))),
        )
        .child(
            h_flex()
                .flex_1()
                // When the toolbar is short of room, the filter box gives way first, so the
                // current folder's name stays readable.
                .min_w(metrics::ADDRESS_MIN_WIDTH)
                .pl(dp(6.))
                .child(view.address_bar().clone()),
        )
        .child(action_buttons::render(view, cx))
        .when(folded, |this| this.child(compact_filter::render(view, cx)))
        .when(!folded, |this| {
            this.child(
                div()
                    .relative()
                    .flex_shrink(1.)
                    .w(filter_width + dp(6.))
                    .min_w(metrics::SEARCH_MIN_WIDTH)
                    .pl(dp(6.))
                    .child(view.filter_box().clone())
                    .children(search_panel::layer(view, cx)),
            )
        })
        .when(list, |this| {
            this.child(div().pl(dp(2.)).child(sort_menu::button(cx.entity())))
        })
        .when(folder, |this| {
            this.child(view_options::button(cx.entity(), view.layout(cx)))
        })
        .when(!split && list, |this| {
            this.child(
                IconButton::new(
                    "preview-pane",
                    Icon::PanelRight,
                    shortcut_list::tip(
                        strings::TOOLTIP_PREVIEW_PANE,
                        &keymap::TogglePreviewPane,
                        cx,
                    ),
                )
                .on_click(|_, _, cx| preview_pane::toggle(cx)),
            )
        })
}

/// Whether the toolbar is short of room and folds things up: the file buttons into a "⋯" menu
/// ([`action_buttons`]) and the filter box into a button ([`compact_filter`]). Only while the
/// window is split side by side (owner, 2026-12-05); top / bottom sides are full width.
pub(super) fn folds(mode: SplitMode) -> bool {
    mode == SplitMode::LeftRight
}

/// A holder for the Back or Forward button that opens its history menu on right-click (only while
/// there is somewhere to go).
fn with_history_menu(
    button: IconButton,
    direction: Direction,
    enabled: bool,
    cx: &mut Context<ExplorerView>,
) -> AnyElement {
    if !enabled {
        return button.into_any_element();
    }
    let view = cx.entity();
    let id = match direction {
        Direction::Back => "back-menu",
        Direction::Forward => "forward-menu",
    };
    div()
        .id(id)
        .child(button)
        .context_menu(move |menu, _, cx| history_menu::build(&view, direction, menu, cx))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_fold_up_only_side_by_side() {
        assert!(folds(SplitMode::LeftRight));
        assert!(!folds(SplitMode::TopBottom));
        assert!(!folds(SplitMode::One));
    }
}
