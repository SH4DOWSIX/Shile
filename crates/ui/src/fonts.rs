//! The bundled fonts: Inter for the interface and JetBrains Mono for numbers and paths
//! (docs/DESIGN.md, "Type"). Both are SIL Open Font License; the licence texts sit next to the
//! font files in `assets/fonts`. They are compiled into the exe so Shile looks the same on every PC.

use std::borrow::Cow;

use gpui::App;

/// Family name of the interface font.
pub const UI_FAMILY: &str = "Inter";
/// Family name of the monospace font.
pub const MONO_FAMILY: &str = "JetBrains Mono";

/// The font files, one per weight the design uses (400, 500, 600 for Inter; 400 for mono). The
/// right-click menu's helper loads them too, to paint Windows' menu in Inter.
pub const FILES: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

/// Hands the bundled fonts to GPUI. If that fails the app still works, falling back to the system
/// font (Segoe UI), so the failure is only logged.
pub fn register(cx: &App) {
    let fonts = FILES.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        log::error!("could not load the bundled fonts, using the system font: {e:#}");
    }
}
