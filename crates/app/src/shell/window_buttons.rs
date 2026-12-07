//! Minimise, maximise/restore and close (DESIGN.md: 40 × 30 each, at the title bar's top edge).
//!
//! Each button is marked as the matching native window-control area, so Windows itself handles the
//! click, and hovering the maximise button opens Windows 11's snap-layout flyout. The buttons only
//! draw the glyphs and the hover look.

use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    Styled as _, Window, WindowControlArea, div,
};
use gpui_component::h_flex;
use shile_ui::{ActiveColors as _, icons::Icon, metrics};

/// The three window buttons.
#[derive(IntoElement)]
pub struct WindowButtons;

impl RenderOnce for WindowButtons {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let maximise_icon = if window.is_maximized() {
            Icon::WindowRestore
        } else {
            Icon::WindowMaximize
        };
        h_flex()
            .child(button(
                "minimise",
                Icon::WindowMinimize,
                WindowControlArea::Min,
                cx,
            ))
            .child(button(
                "maximise",
                maximise_icon,
                WindowControlArea::Max,
                cx,
            ))
            .child(button(
                "close",
                Icon::WindowClose,
                WindowControlArea::Close,
                cx,
            ))
    }
}

fn button(id: &'static str, icon: Icon, area: WindowControlArea, cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    let (hover_bg, hover_fg) = match area {
        WindowControlArea::Close => (c.close_hover, c.close_hover_text),
        _ => (c.hover, c.text),
    };
    div()
        .id(ElementId::Name(id.into()))
        .group(id)
        .flex()
        .items_center()
        .justify_center()
        .w(metrics::WINDOW_BUTTON_WIDTH)
        .h(metrics::WINDOW_BUTTON_HEIGHT)
        .occlude()
        .window_control_area(area)
        .hover(move |s| s.bg(hover_bg))
        .child(
            Icon::render(icon, metrics::ICON_SIZE, c.muted)
                .group_hover(id, move |s| s.text_color(hover_fg)),
        )
}
