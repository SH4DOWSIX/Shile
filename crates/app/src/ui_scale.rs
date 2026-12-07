//! UI scale commands (Phase 2 task 13c): bigger (Ctrl+=), smaller (Ctrl+-) and back to 100 %
//! (Ctrl+0), from the keyboard, the command palette or the settings page. The scale is a setting;
//! applying it to every window is the theme's job (`shile_ui::theme::set_scale`, called whenever
//! the settings change).

use gpui::App;
use shile_core::ui_scale::UiScale;

use crate::settings;

/// Draws everything at `scale`.
pub fn set(scale: UiScale, cx: &mut App) {
    settings::update(cx, |s| s.ui_scale = scale);
}

/// One step bigger (stays at the biggest).
pub fn bigger(cx: &mut App) {
    settings::update(cx, |s| s.ui_scale = s.ui_scale.bigger());
}

/// One step smaller (stays at the smallest).
pub fn smaller(cx: &mut App) {
    settings::update(cx, |s| s.ui_scale = s.ui_scale.smaller());
}

/// Back to the design's own size.
pub fn reset(cx: &mut App) {
    set(UiScale::NORMAL, cx);
}
