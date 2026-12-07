//! An archive's contents as the preview pane and Quick Look list them (Phase 6 task 2d; DESIGN.md,
//! "Preview pane"): a line per item, indented by the folders it's in, with files' sizes at the right.
//! Only to look at: opening the archive is what goes inside.

use std::sync::Arc;

use gpui::{
    AnyElement, ElementId, IntoElement as _, ParentElement as _, Styled as _, div,
    prelude::FluentBuilder as _, uniform_list,
};
use gpui_component::h_flex;
use shile_core::archive::{Outline, outline::Line};
use shile_core::format;
use shile_ui::{Colors, fonts, metrics};

use super::{card_parts, preview_content};
use crate::strings::preview as text;

/// Items deeper than this aren't indented any further, so their names keep some room.
const DEEPEST: usize = 6;

/// The list, filling the pane's free height like text.
pub(super) fn render(outline: &Arc<Outline>, key: u64, c: &Colors) -> AnyElement {
    let (shown, colors) = (outline.clone(), *c);
    let list = uniform_list(
        ElementId::NamedInteger("preview-archive".into(), key),
        outline.lines.len(),
        move |range, _, _| range.map(|i| line(&shown.lines[i], &colors)).collect(),
    )
    .flex_1()
    .w_full()
    .text_size(metrics::TEXT_SMALL)
    .text_color(c.text);
    let more = (outline.more > 0).then(|| text::more_items(outline.more).into());
    preview_content::text_box(list.into_any_element(), more, c)
}

fn line(line: &Line, c: &Colors) -> gpui::Div {
    let entry = &line.entry;
    h_flex()
        .w_full()
        .h(metrics::PREVIEW_ARCHIVE_LINE_HEIGHT)
        .gap(metrics::PREVIEW_ARCHIVE_GAP)
        .pl(metrics::PREVIEW_ARCHIVE_INDENT * line.depth.min(DEEPEST) as f32)
        .child(card_parts::icon(entry))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(entry.name.clone()),
        )
        .when(!entry.is_dir(), |this| {
            this.child(
                div()
                    .flex_none()
                    .font_family(fonts::MONO_FAMILY)
                    .text_size(metrics::TEXT_MONO_SMALL)
                    .text_color(c.muted)
                    .child(format::size(entry.size)),
            )
        })
}
