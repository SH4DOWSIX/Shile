//! Shile's look: the "Graphite Crisp" theme from docs/DESIGN.md and, later, the shared interface
//! components built on it.
//!
//! - [`palette`]: the raw colour values (the only place they are written).
//! - [`metrics`]: every fixed size and font size.
//! - [`fonts`]: the bundled Inter and JetBrains Mono.
//! - [`theme`]: the live theme (Light / Dark / System, accent), read with `cx.colors()`.
//! - [`tab_look`]: how each tab style looks.
//! - `component_theme`: makes gpui-component's controls match.
//! - [`icons`]: every icon by name, and the [`icons::Assets`] source GPUI loads them from.
//! - [`logo`]: Shile's logo, in its own colours.
//! - [`components`]: shared controls (icon button, …).
//! - [`windows_menu`]: how the menu helper paints Windows' right-click menu in Shile's style.

mod component_theme;
pub mod components;
pub mod fonts;
pub mod icons;
pub mod logo;
pub mod metrics;
pub mod palette;
pub mod tab_look;
pub mod theme;
pub mod windows_menu;

pub use theme::{ActiveColors, Colors, Theme};

use gpui::App;
use shile_core::{Accent, ThemePreference};

/// Sets up gpui-component, the fonts and the theme. Call once at start-up, before opening windows,
/// then call [`theme::follow_system`] for each window.
pub fn init(preference: ThemePreference, accent: Accent, cx: &mut App) {
    gpui_component::init(cx);
    fonts::register(cx);
    theme::init(preference, accent, cx);
}
