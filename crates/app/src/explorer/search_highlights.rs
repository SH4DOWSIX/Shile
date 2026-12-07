//! A search result's name with the typed letters highlighted (Phase 5 task 3b; DESIGN.md
//! "Search"). Which letters they are comes from [`super::searching`].

use gpui::{HighlightStyle, StyledText};
use shile_ui::ActiveColors as _;

/// A search result's `name` with the characters at `typed` (counted in characters) in semibold
/// with a thin accent underline (DESIGN.md "Search").
pub(super) fn typed_highlights(name: String, typed: &[usize], cx: &gpui::App) -> StyledText {
    let style = HighlightStyle {
        font_weight: Some(gpui::FontWeight::SEMIBOLD),
        underline: Some(gpui::UnderlineStyle {
            thickness: gpui::px(1.),
            color: Some(cx.colors().accent),
            wavy: false,
        }),
        ..HighlightStyle::default()
    };
    let ranges: Vec<(std::ops::Range<usize>, HighlightStyle)> = name
        .char_indices()
        .enumerate()
        .filter(|(n, _)| typed.binary_search(n).is_ok())
        .map(|(_, (byte, ch))| (byte..byte + ch.len_utf8(), style))
        .collect();
    StyledText::new(name).with_highlights(ranges)
}
