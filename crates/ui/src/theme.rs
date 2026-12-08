//! Shile's live theme: the user's Light / Dark / System and accent choices, resolved into ready-to-use
//! GPUI colours and kept as one app-wide value.
//!
//! Screens read colours with `cx.colors()` (the [`ActiveColors`] trait) and sizes from
//! [`crate::metrics`]. Changing the theme ([`set_choice`]) or Windows switching between light and
//! dark ([`follow_system`]) re-resolves everything, re-themes gpui-component to match
//! ([`crate::component_theme`]), and redraws every window.
//!
//! The Mica backdrop (Phase 2 task 13) shows only when the user wants it ([`want_backdrop`]) and
//! the window has found that Windows supports it ([`backdrop_supported`]); then the title bar is
//! drawn see-through and nothing solid is painted under it.
//!
//! The UI scale (Phase 2 task 13c, [`set_scale`]) lives here too: it sets gpui-component's base
//! text size, which becomes every window's rem size (see [`crate::metrics`]).

use gpui::{App, Global, Hsla, Subscription, Window, WindowAppearance, rgb};
use shile_core::tags::Tag;
use shile_core::{Accent, Brightness, ThemePreference, ui_scale::UiScale};

use crate::palette::{self, Wash};

/// Every colour a screen may use, resolved for the current brightness and accent.
/// Names match docs/DESIGN.md's colour tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// Title bar colour as a solid colour (overlays, the bottom side's tab row).
    pub chrome: Hsla,
    /// The title bar's own background: `chrome`, or mostly see-through over the Mica backdrop.
    pub title_bar: Hsla,
    /// What's painted under the whole window: `bg`, or nothing over the Mica backdrop (each part
    /// below the title bar paints its own background).
    pub window_base: Hsla,
    /// Main content background.
    pub bg: Hsla,
    /// Toolbar, active tab, status bar.
    pub surface: Hsla,
    /// Fields, preview box, popovers, current sidebar item.
    pub panel: Hsla,
    /// Selected segment in switchers.
    pub raised: Hsla,
    /// All 1 px dividers.
    pub border: Hsla,
    /// Window outline.
    pub frame: Hsla,
    /// Primary text.
    pub text: Hsla,
    /// Secondary text, icons.
    pub muted: Hsla,
    /// Headings, separators, disabled.
    pub faint: Hsla,
    /// Drive usage bar background.
    pub track: Hsla,
    /// Outline of file-type badges.
    pub chip: Hsla,
    /// Background of every other file row when alternate rows are shaded.
    pub stripe: Hsla,
    /// Hover wash, drawn over whatever is underneath.
    pub hover: Hsla,
    /// What the background of a tab that isn't open is a faint wash of ([`crate::tab_look`]).
    pub tab_wash: Hsla,
    /// The accent colour (active tab bar, folder icons, drive bars, focus rings, app mark).
    pub accent: Hsla,
    /// The accent at 20 % opacity: the fill inside folder icons.
    pub accent_fill: Hsla,
    /// Background of selected rows: the accent at 18 % (dark) or 14 % (light).
    pub selection: Hsla,
    /// Text of selected rows.
    pub selected_text: Hsla,
    /// Text on a solid accent background (the primary button).
    pub on_accent: Hsla,
    /// Background of the window's close button on hover.
    pub close_hover: Hsla,
    /// Glyph of the window's close button on hover.
    pub close_hover_text: Hsla,
    /// The "Delete permanently" button (gpui-component's danger buttons).
    pub danger: Hsla,
    /// [`Self::danger`] while hovered or pressed.
    pub danger_hover: Hsla,
    /// Text on [`Self::danger`].
    pub on_danger: Hsla,
    /// The warning sign in a "can't be undone" question.
    pub danger_icon: Hsla,
    /// The label "Only here" while comparing two folders.
    pub only_here: Hsla,
    /// The label "Newer" while comparing two folders.
    pub newer: Hsla,
    /// Colour tags' dots, in [`Tag::ALL`]'s order ([`Self::tag`]).
    tags: [Hsla; Tag::ALL.len()],
    /// Colours of code in previews.
    pub syntax: SyntaxColors,
}

/// Colours of code in previews ([`palette::Syntax`] made ready to draw).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyntaxColors {
    /// Comments.
    pub comment: Hsla,
    /// Keywords, Markdown headings.
    pub keyword: Hsla,
    /// Strings.
    pub string: Hsla,
    /// Numbers.
    pub number: Hsla,
    /// Named constants, escapes.
    pub constant: Hsla,
    /// Function names.
    pub function: Hsla,
    /// Type names.
    pub type_name: Hsla,
    /// Markup tags, YAML and TOML keys.
    pub tag: Hsla,
    /// Markup attributes.
    pub attribute: Hsla,
    /// Added lines in a diff.
    pub inserted: Hsla,
    /// Removed lines in a diff.
    pub deleted: Hsla,
}

impl SyntaxColors {
    fn resolve(brightness: Brightness) -> Self {
        let s = palette::syntax(brightness);
        Self {
            comment: solid(s.comment),
            keyword: solid(s.keyword),
            string: solid(s.string),
            number: solid(s.number),
            constant: solid(s.constant),
            function: solid(s.function),
            type_name: solid(s.type_name),
            tag: solid(s.tag),
            attribute: solid(s.attribute),
            inserted: solid(s.inserted),
            deleted: solid(s.deleted),
        }
    }
}

impl Colors {
    /// Resolves the design's colours for a brightness and accent.
    pub fn resolve(brightness: Brightness, accent: Accent) -> Self {
        let p = palette::palette(brightness);
        let accent_rgb = palette::accent(accent, brightness);
        Self {
            chrome: solid(p.chrome),
            title_bar: solid(p.chrome),
            window_base: solid(p.bg),
            bg: solid(p.bg),
            surface: solid(p.surface),
            panel: solid(p.panel),
            raised: solid(p.raised),
            border: solid(p.border),
            frame: solid(p.frame),
            text: solid(p.text),
            muted: solid(p.muted),
            faint: solid(p.faint),
            track: solid(p.track),
            chip: solid(p.chip),
            stripe: solid(p.stripe),
            hover: wash(p.hover),
            tab_wash: solid(p.tab_wash),
            accent: solid(accent_rgb),
            accent_fill: wash(Wash {
                rgb: accent_rgb,
                alpha: 0.20,
            }),
            selection: wash(Wash {
                rgb: accent_rgb,
                alpha: p.selection_alpha,
            }),
            selected_text: solid(p.selected_text),
            on_accent: solid(palette::on_accent(accent, brightness)),
            close_hover: solid(palette::CLOSE_HOVER),
            close_hover_text: solid(palette::CLOSE_HOVER_TEXT),
            danger: solid(palette::DANGER),
            danger_hover: solid(palette::DANGER_HOVER),
            on_danger: solid(palette::ON_DANGER),
            danger_icon: solid(palette::danger_icon(brightness)),
            only_here: solid(palette::compare_labels(brightness).0),
            newer: solid(palette::compare_labels(brightness).1),
            tags: Tag::ALL.map(|tag| solid(palette::tag(tag, brightness))),
            syntax: SyntaxColors::resolve(brightness),
        }
    }
}

impl Colors {
    /// A colour tag's dot.
    pub fn tag(&self, tag: Tag) -> Hsla {
        self.tags[tag as usize]
    }

    /// The colours with the Mica backdrop showing through the title bar.
    pub fn over_backdrop(self, brightness: Brightness) -> Self {
        Self {
            title_bar: wash(Wash {
                rgb: palette::palette(brightness).chrome,
                alpha: palette::MICA_TITLE_BAR_ALPHA,
            }),
            window_base: gpui::transparent_black(),
            ..self
        }
    }
}

/// A solid colour from `0xRRGGBB`.
pub fn solid(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// A see-through colour.
pub fn wash(w: Wash) -> Hsla {
    let mut c = solid(w.rgb);
    c.a = w.alpha;
    c
}

/// The app-wide theme: what the user chose, what that resolved to, and the colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Light, Dark or System, as chosen.
    pub preference: ThemePreference,
    /// The chosen accent preset.
    pub accent: Accent,
    /// Whether Windows itself is in dark mode (only matters for [`ThemePreference::System`]).
    pub system_is_dark: bool,
    /// What is actually drawn.
    pub brightness: Brightness,
    /// Whether the user wants the Mica backdrop.
    pub backdrop_wanted: bool,
    /// Whether the window found Windows can show it (Windows 11 22H2 and later).
    pub backdrop_supported: bool,
    /// How big everything is drawn.
    pub scale: UiScale,
    /// The resolved colours.
    pub colors: Colors,
}

impl Global for Theme {}

impl Theme {
    /// Resolves a theme from the user's choices and Windows' current mode.
    pub fn new(preference: ThemePreference, accent: Accent, system_is_dark: bool) -> Self {
        let brightness = preference.resolve(system_is_dark);
        Self {
            preference,
            accent,
            system_is_dark,
            brightness,
            backdrop_wanted: false,
            backdrop_supported: false,
            scale: UiScale::NORMAL,
            colors: Colors::resolve(brightness, accent),
        }
    }

    /// The same choices with the backdrop wished for / supported as given.
    fn with_backdrop(self, wanted: bool, supported: bool) -> Self {
        let colors = Colors::resolve(self.brightness, self.accent);
        Self {
            backdrop_wanted: wanted,
            backdrop_supported: supported,
            colors: if wanted && supported {
                colors.over_backdrop(self.brightness)
            } else {
                colors
            },
            ..self
        }
    }

    /// The same choices at another UI scale.
    fn with_scale(self, scale: UiScale) -> Self {
        Self { scale, ..self }
    }

    /// Whether the Mica backdrop shows.
    pub fn backdrop(&self) -> bool {
        self.backdrop_wanted && self.backdrop_supported
    }

    /// The current theme. [`crate::init`] installs it before any window opens.
    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }
}

/// Lets screens write `cx.colors()`.
pub trait ActiveColors {
    /// The current theme's colours.
    fn colors(&self) -> &Colors;
}

impl ActiveColors for App {
    fn colors(&self) -> &Colors {
        &Theme::global(self).colors
    }
}

/// Whether an appearance reported by Windows is a dark one.
pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Installs a theme app-wide, re-themes gpui-component, and redraws every window. Does nothing
/// when the theme hasn't actually changed, so repeated notifications from Windows are free.
fn install(theme: Theme, cx: &mut App) {
    if cx.has_global::<Theme>() && Theme::global(cx) == &theme {
        return;
    }
    let (brightness, colors, scale) = (theme.brightness, theme.colors, theme.scale);
    cx.set_global(theme);
    crate::component_theme::apply(brightness, &colors, scale.factor(), cx);
}

/// Sets up the theme for the first time, reading Windows' current mode.
pub(crate) fn init(preference: ThemePreference, accent: Accent, cx: &mut App) {
    let system_is_dark = is_dark(cx.window_appearance());
    install(Theme::new(preference, accent, system_is_dark), cx);
}

/// Changes the user's theme and accent choice (from the title-bar controls or settings).
pub fn set_choice(preference: ThemePreference, accent: Accent, cx: &mut App) {
    let current = Theme::global(cx);
    let theme = Theme::new(preference, accent, current.system_is_dark)
        .with_backdrop(current.backdrop_wanted, current.backdrop_supported)
        .with_scale(current.scale);
    install(theme, cx);
}

/// Changes the UI scale: every window redraws at the new size.
pub fn set_scale(scale: UiScale, cx: &mut App) {
    let current = Theme::global(cx).clone();
    install(current.with_scale(scale), cx);
}

/// The current UI scale.
pub fn scale(cx: &App) -> UiScale {
    Theme::global(cx).scale
}

/// Records whether the user wants the Mica backdrop (the setting).
pub fn want_backdrop(wanted: bool, cx: &mut App) {
    let current = Theme::global(cx).clone();
    let supported = current.backdrop_supported;
    install(current.with_backdrop(wanted, supported), cx);
}

/// Records whether Windows can show the backdrop (the window finds out when it styles its frame).
pub fn backdrop_supported(supported: bool, cx: &mut App) {
    let current = Theme::global(cx).clone();
    let wanted = current.backdrop_wanted;
    install(current.with_backdrop(wanted, supported), cx);
}

/// Keeps the theme in step with Windows' light/dark app mode while the window is open. Keep the
/// returned subscription alive for as long as the window.
pub fn follow_system(window: &Window, cx: &mut App) -> Subscription {
    // Windows may have changed mode between start-up and the window opening.
    sync_with_window(window, cx);
    window.observe_window_appearance(|window, cx| sync_with_window(window, cx))
}

fn sync_with_window(window: &Window, cx: &mut App) {
    let current = Theme::global(cx);
    let theme = Theme::new(
        current.preference,
        current.accent,
        is_dark(window.appearance()),
    )
    .with_backdrop(current.backdrop_wanted, current.backdrop_supported)
    .with_scale(current.scale);
    install(theme, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_preference_follows_windows() {
        let dark = Theme::new(ThemePreference::System, Accent::Mint, true);
        let light = Theme::new(ThemePreference::System, Accent::Mint, false);
        assert_eq!(dark.brightness, Brightness::Dark);
        assert_eq!(light.brightness, Brightness::Light);
        assert_eq!(dark.colors.bg, solid(palette::DARK.bg));
        assert_eq!(light.colors.bg, solid(palette::LIGHT.bg));
    }

    #[test]
    fn the_backdrop_shows_only_when_wanted_and_supported() {
        let plain = Theme::new(ThemePreference::Dark, Accent::Mint, true);
        for (wanted, supported, shows) in [
            (false, false, false),
            (true, false, false),
            (false, true, false),
            (true, true, true),
        ] {
            let theme = plain.clone().with_backdrop(wanted, supported);
            assert_eq!(theme.backdrop(), shows);
            if shows {
                assert!(
                    theme.colors.title_bar.a < 1.0,
                    "the title bar lets Mica through"
                );
                assert_eq!(theme.colors.window_base.a, 0.0, "nothing solid under it");
                assert_eq!(theme.colors.bg, plain.colors.bg, "the rest stays solid");
            } else {
                assert_eq!(theme.colors, plain.colors);
            }
        }
    }

    #[test]
    fn scale_survives_backdrop_changes() {
        let big = Theme::new(ThemePreference::Dark, Accent::Mint, true)
            .with_scale(UiScale::from_percent(130))
            .with_backdrop(true, true);
        assert_eq!(big.scale.percent(), 130);
    }

    #[test]
    fn accent_uses_the_shade_for_the_brightness() {
        let dark = Colors::resolve(Brightness::Dark, Accent::Blue);
        let light = Colors::resolve(Brightness::Light, Accent::Blue);
        assert_eq!(dark.accent, solid(0x8ab4ff));
        assert_eq!(light.accent, solid(0x2f5fd0));
    }

    #[test]
    fn washes_keep_the_design_opacity() {
        let dark = Colors::resolve(Brightness::Dark, Accent::Mint);
        let light = Colors::resolve(Brightness::Light, Accent::Mint);
        assert!((dark.selection.a - 0.18).abs() < 1e-6);
        assert!((light.selection.a - 0.14).abs() < 1e-6);
        assert!((dark.accent_fill.a - 0.20).abs() < 1e-6);
        assert!((dark.hover.a - 0.045).abs() < 1e-6);
        assert!((light.hover.a - 0.04).abs() < 1e-6);
    }
}
