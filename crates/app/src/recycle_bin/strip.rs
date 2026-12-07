//! The slim strip above the Recycle Bin's list (owner, 2026-12-04; DESIGN.md "Recycle Bin"):
//! **Restore** at its left (the selected items, or every item shown when none is, saying which),
//! and **Empty Recycle Bin** at its right (task 11c; asks first). The right-click menu, which
//! offers the same, is [`super::menu`].

use gpui::{Context, IntoElement, ParentElement as _, Styled as _, div};
use gpui_component::h_flex;
use shile_ui::components::LabelButton;
use shile_ui::metrics::dp;
use shile_ui::{Colors, icons::Icon, metrics};

use super::RecycleBinPage;
use crate::strings;
use crate::strings::file_ops as file_ops_text;

impl RecycleBinPage {
    /// The strip: Restore at the left, Empty Recycle Bin at the right.
    pub(super) fn strip(&self, c: &Colors, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let restore = strip_button(
            "bin-restore",
            Icon::Restore,
            self.restore_label(),
            strings::recycle_bin::RESTORE_TOOLTIP,
            self.can_restore(),
        )
        .on_click(cx.listener(|page, _, window, cx| page.restore(window, cx)));
        let empty = strip_button(
            "bin-empty",
            Icon::Delete,
            file_ops_text::EMPTY_BIN,
            strings::recycle_bin::EMPTY_TOOLTIP,
            self.can_empty(),
        )
        .on_click(cx.listener(|page, _, window, cx| page.ask_empty(window, cx)));
        h_flex()
            .flex_none()
            .h(metrics::BIN_STRIP_HEIGHT)
            .px(dp(8.))
            .gap(dp(4.))
            .bg(c.bg)
            .border_b_1()
            .border_color(c.border)
            .child(restore)
            .child(div().flex_1())
            .child(empty)
    }
}

/// A button in the strip: an icon and its words (14 px icon, 26 px high), greyed out when it
/// can't be used.
fn strip_button(
    id: &'static str,
    icon: Icon,
    label: impl Into<gpui::SharedString>,
    tooltip: &'static str,
    enabled: bool,
) -> LabelButton {
    LabelButton::new(id, icon, label, tooltip)
        .height(metrics::BIN_STRIP_BUTTON_HEIGHT)
        .icon_size(dp(14.))
        .disabled(!enabled)
}
