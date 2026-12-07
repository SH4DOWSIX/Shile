//! Pieces shared by the sidebar and the Home page (DESIGN.md, "Sidebar" and "Home page"):
//!
//! - [`section_heading`]: the small uppercase heading over a section ("FAVORITES", "DRIVES").
//! - [`usage_bar`]: a drive's 4 px bar showing how full it is.

use crate::metrics::dp;
use gpui::{Div, ParentElement as _, Styled as _, div, relative};

use crate::{Colors, metrics};

/// A section's heading text: 11 px, weight 600, uppercase, `faint`. Callers add their own spacing.
pub fn section_heading(text: &str, c: &Colors) -> Div {
    div()
        .text_size(metrics::TEXT_HEADING)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(c.faint)
        .child(text.to_uppercase())
}

/// How full a drive is: `used` (0 to 1) of the bar in the accent over the `track` colour.
pub fn usage_bar(used: f32, c: &Colors) -> Div {
    div()
        .h(metrics::USAGE_BAR_HEIGHT)
        .w_full()
        .rounded(dp(2.))
        .bg(c.track)
        .child(
            div()
                .h_full()
                .w(relative(used.clamp(0., 1.)))
                .rounded(dp(2.))
                .bg(c.accent),
        )
}
