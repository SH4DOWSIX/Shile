//! The small marks after an item's name, in every layout: its colour tags' dots ([`crate::tags`])
//! and a little tray while it's gathered ([`crate::tray`]).

use std::path::Path;

use gpui::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _};
use gpui_component::h_flex;
use shile_core::tags::TagSet;
use shile_ui::ActiveColors as _;
use shile_ui::components::tag_dots;
use shile_ui::icons::Icon;
use shile_ui::metrics;

/// What's marked after a name (nothing by default).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct NameMarks {
    tags: TagSet,
    in_tray: bool,
}

impl NameMarks {
    /// The marks of the item at `path`.
    pub(super) fn of(path: &Path, cx: &App) -> Self {
        Self {
            tags: crate::tags::of(path, cx),
            in_tray: crate::tray::current(cx).contains(path),
        }
    }

    /// The marks in a row (`None` without any).
    pub(super) fn render(self, cx: &App) -> Option<AnyElement> {
        if self.tags.is_empty() && !self.in_tray {
            return None;
        }
        let tray = self
            .in_tray
            .then(|| Icon::Tray.render(metrics::TRAY_MARK_SIZE, cx.colors().accent));
        Some(
            h_flex()
                .flex_none()
                .gap(metrics::TAG_DOT_GAP)
                .children(tag_dots(self.tags, cx))
                .children(tray)
                .into_any_element(),
        )
    }
}
