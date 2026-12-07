//! The sidebar's section headings (FAVORITES, TAGS, DRIVES, NETWORK). A click collapses the
//! section to just its heading, or opens it again (Phase 6 task 5b); the arrow before the name,
//! in the folder tree's arrow column, shows which. Remembered in the settings
//! (`shile_core::sidebar_layout`) and the same in every window. A right-click moves or hides the
//! section, which is separate from collapsing it ([`super::sections`]).

use gpui::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div,
};
use gpui_component::h_flex;
use gpui_component::menu::ContextMenuExt as _;
use shile_core::sidebar_layout::Section;
use shile_ui::components::section_heading;
use shile_ui::metrics::dp;
use shile_ui::{Colors, icons::Icon, metrics};

use super::sections;
use crate::strings;

/// Whether `section` is collapsed to just its heading.
pub fn is_collapsed(section: Section, cx: &App) -> bool {
    sections::layout(cx).is_collapsed(section)
}

/// A section's heading with its right-click menu.
pub fn with_menu(section: Section, c: &Colors, cx: &App) -> impl IntoElement + use<> {
    div()
        .id(("section-heading-menu", section as usize))
        .flex_none()
        .child(heading(section, c, cx))
        .context_menu(move |menu, _, cx| crate::arrangement::heading_menu(menu, section, cx))
}

/// A section's arrow and name; a click collapses or opens it. For sections whose heading does
/// more (drops, a button, a longer menu); the others use [`with_menu`].
pub fn heading(section: Section, c: &Colors, cx: &App) -> gpui::Stateful<gpui::Div> {
    let collapsed = is_collapsed(section, cx);
    let icon = if collapsed {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    let hover = c.hover;
    h_flex()
        .id(("section-heading", section as usize))
        .flex_1()
        .min_w_0()
        .h(metrics::SIDEBAR_HEADING_HEIGHT)
        .pr(dp(8.))
        .rounded(metrics::SIDEBAR_ITEM_RADIUS)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(
            div()
                .flex_none()
                .w(metrics::SIDEBAR_ARROW_COLUMN)
                .flex()
                .justify_center()
                .child(icon.render(metrics::SIDEBAR_ARROW_SIZE, c.faint)),
        )
        .child(section_heading(strings::sidebar_section(section), c))
        .on_click(move |_, _, cx| {
            sections::change(cx, |layout| layout.set_collapsed(section, !collapsed));
        })
}
