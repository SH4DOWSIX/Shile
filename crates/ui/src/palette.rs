//! The raw colour values of the "Graphite Crisp" design (docs/DESIGN.md, "Colour tokens" and
//! "Theme and accent"), as `0xRRGGBB` numbers.
//!
//! This is the only place colour values are written down. [`crate::theme`] turns them into GPUI
//! colours; everything else asks the theme. Tests check the readability promises the design makes.

use shile_core::tags::Tag;
use shile_core::{Accent, Brightness};

/// A colour with transparency: `0xRRGGBB` plus an opacity from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wash {
    /// The colour.
    pub rgb: u32,
    /// How opaque it is (0 = invisible, 1 = solid).
    pub alpha: f32,
}

/// Every named colour of one brightness (dark or light).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Title bar.
    pub chrome: u32,
    /// Main content background.
    pub bg: u32,
    /// Toolbar, active tab, status bar.
    pub surface: u32,
    /// Fields, preview box, popovers, current sidebar item.
    pub panel: u32,
    /// Selected segment in switchers.
    pub raised: u32,
    /// All 1 px dividers.
    pub border: u32,
    /// Window outline.
    pub frame: u32,
    /// Primary text.
    pub text: u32,
    /// Secondary text, icons.
    pub muted: u32,
    /// Headings, separators, disabled.
    pub faint: u32,
    /// Drive usage bar background.
    pub track: u32,
    /// Outline of file-type badges.
    pub chip: u32,
    /// Background of every other row when alternate rows are shaded.
    pub stripe: u32,
    /// Hover wash drawn over whatever is underneath.
    pub hover: Wash,
    /// What the background of a tab that isn't open is a faint wash of.
    pub tab_wash: u32,
    /// Text colour of a selected row.
    pub selected_text: u32,
    /// Opacity of the accent tint behind selected rows.
    pub selection_alpha: f32,
}

/// The dark palette.
pub const DARK: Palette = Palette {
    chrome: 0x0a0b0d,
    bg: 0x0f1012,
    surface: 0x141518,
    panel: 0x1b1c20,
    raised: 0x2a2c31,
    border: 0x23252a,
    frame: 0x2c2f35,
    text: 0xe6e7ea,
    muted: 0x9ba0aa,
    faint: 0x80858f,
    track: 0x25272c,
    chip: 0x3a3d44,
    stripe: 0x15161a,
    hover: Wash {
        rgb: 0xffffff,
        alpha: 0.045,
    },
    tab_wash: 0xffffff,
    selected_text: 0xffffff,
    selection_alpha: 0.18,
};

/// The light palette.
pub const LIGHT: Palette = Palette {
    chrome: 0xe9ebef,
    bg: 0xffffff,
    surface: 0xf6f7f9,
    panel: 0xeceef2,
    raised: 0xffffff,
    border: 0xe1e3e8,
    frame: 0xcfd3da,
    text: 0x17181c,
    muted: 0x555a64,
    faint: 0x656a74,
    track: 0xe1e3e8,
    chip: 0xb9bdc6,
    stripe: 0xf5f6f8,
    hover: Wash {
        rgb: 0x000000,
        alpha: 0.04,
    },
    tab_wash: 0x000000,
    selected_text: 0x0b0c0e,
    selection_alpha: 0.14,
};

/// How opaque the title bar's own colour is over the Mica backdrop (the rest lets Mica through).
/// Mica is itself a dim (dark) or pale (light) tint of the desktop, so text keeps its contrast.
pub const MICA_TITLE_BAR_ALPHA: f32 = 0.4;

/// Background of the window's close button on hover: Windows' own close red, so it reads as
/// "close" at a glance. Same in light and dark. White text on it is 5.9:1.
pub const CLOSE_HOVER: u32 = 0xc42b1c;
/// Glyph colour on [`CLOSE_HOVER`].
pub const CLOSE_HOVER_TEXT: u32 = 0xffffff;

/// The "Delete permanently" button: a red that reads as "this can't be undone", same in light
/// and dark. White text on it is 5.0:1 (on the hover shade, more).
pub const DANGER: u32 = 0xc93b3b;
/// [`DANGER`] while hovered or pressed.
pub const DANGER_HOVER: u32 = 0xb33232;
/// Text on [`DANGER`].
pub const ON_DANGER: u32 = 0xffffff;

/// The warning sign beside a "can't be undone" question, on `panel`: a soft red in dark mode,
/// a deep one in light mode.
pub fn danger_icon(brightness: Brightness) -> u32 {
    match brightness {
        Brightness::Dark => 0xff8a8a,
        Brightness::Light => 0xb42318,
    }
}

/// Comparing two folders: the labels "Only here" (amber) and "Newer" (blue), drawn over a wash of
/// the same colour.
pub fn compare_labels(brightness: Brightness) -> (u32, u32) {
    match brightness {
        Brightness::Dark => (0xf0c27a, 0x9cc2ff),
        Brightness::Light => (0x7a4b00, 0x2350b8),
    }
}

/// A colour tag's dot: bright in dark mode, deeper in light mode. Each stands out (3:1) on every
/// background it's drawn on, except yellow in light mode: one that dark is brown, and hard to tell
/// from orange.
pub fn tag(tag: Tag, brightness: Brightness) -> u32 {
    let (dark, light) = match tag {
        Tag::Red => (0xf0616d, 0xd93a48),
        Tag::Orange => (0xf5a04c, 0xd9660f),
        Tag::Yellow => (0xf2d65c, 0xdcae00),
        Tag::Green => (0x58c07a, 0x24874a),
        Tag::Blue => (0x5b9df5, 0x2f74d8),
        Tag::Purple => (0xb58af2, 0x8a55d8),
    };
    match brightness {
        Brightness::Dark => dark,
        Brightness::Light => light,
    }
}

/// Colours of code in previews (one per `formats::highlight::Token`), drawn on `panel`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Syntax {
    /// Comments.
    pub comment: u32,
    /// Keywords, Markdown headings.
    pub keyword: u32,
    /// Strings.
    pub string: u32,
    /// Numbers.
    pub number: u32,
    /// Named constants, escapes.
    pub constant: u32,
    /// Function names.
    pub function: u32,
    /// Type names.
    pub type_name: u32,
    /// Markup tags, YAML and TOML keys.
    pub tag: u32,
    /// Markup attributes.
    pub attribute: u32,
    /// Added lines in a diff.
    pub inserted: u32,
    /// Removed lines in a diff.
    pub deleted: u32,
}

/// Code colours for a brightness: soft shades in dark mode, deep ones in light mode.
pub fn syntax(brightness: Brightness) -> Syntax {
    match brightness {
        Brightness::Dark => Syntax {
            comment: 0x8a909b,
            keyword: 0xc49bff,
            string: 0x9fd99a,
            number: 0xf0b072,
            constant: 0x7fd0e0,
            function: 0x8ab4ff,
            type_name: 0xe8cf7d,
            tag: 0xf28fa0,
            attribute: 0xf0b072,
            inserted: 0x7ee2a8,
            deleted: 0xff8a8a,
        },
        Brightness::Light => Syntax {
            comment: 0x5f6570,
            keyword: 0x7a3fc4,
            string: 0x2f7a2a,
            number: 0x9a4f00,
            constant: 0x0b6a7a,
            function: 0x2557c7,
            type_name: 0x7d5800,
            tag: 0xb8234a,
            attribute: 0x9a4f00,
            inserted: 0x0f6e49,
            deleted: 0xb42318,
        },
    }
}

/// The palette for a brightness.
pub fn palette(brightness: Brightness) -> &'static Palette {
    match brightness {
        Brightness::Dark => &DARK,
        Brightness::Light => &LIGHT,
    }
}

/// The accent shade for a brightness. Light shades are darker so they stay readable on white.
pub fn accent(accent: Accent, brightness: Brightness) -> u32 {
    let (dark, light) = match accent {
        Accent::Mint => (0x7ee2a8, 0x13865a),
        Accent::Blue => (0x8ab4ff, 0x2f5fd0),
        Accent::Amber => (0xffb86b, 0xb45f00),
        Accent::Rose => (0xf28fb6, 0xc2306d),
        Accent::Violet => (0xb79cff, 0x6a46d1),
        Accent::Teal => (0x6ad8e0, 0x0b7c86),
        // The user's own colour, exactly as picked, in both light and dark (owner's rule).
        Accent::Custom(rgb) => (rgb.0, rgb.0),
    };
    match brightness {
        Brightness::Dark => dark,
        Brightness::Light => light,
    }
}

/// Text drawn on a solid accent background (the primary button): near-black on the bright dark-mode
/// shades, white on the deep light-mode shades. On a custom accent, whichever of the two reads
/// better on it (the accent itself is never changed).
pub fn on_accent(accent: Accent, brightness: Brightness) -> u32 {
    if let Accent::Custom(rgb) = accent {
        let (dark, light) = (DARK.chrome, 0xffffff);
        return if contrast(dark, rgb.0) >= contrast(light, rgb.0) {
            dark
        } else {
            light
        };
    }
    match brightness {
        Brightness::Dark => DARK.chrome,
        Brightness::Light => 0xffffff,
    }
}

/// WCAG contrast ratio between two solid colours (1 = none, 21 = black on white).
pub fn contrast(a: u32, b: u32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// WCAG relative luminance of a `0xRRGGBB` colour.
fn luminance(rgb: u32) -> f32 {
    let channel = |shift: u32| {
        let c = ((rgb >> shift) & 0xff) as f32 / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: [Brightness; 2] = [Brightness::Dark, Brightness::Light];

    #[test]
    fn close_button_glyph_is_readable() {
        assert!(contrast(CLOSE_HOVER_TEXT, CLOSE_HOVER) >= 4.5);
    }

    #[test]
    fn danger_colours_are_readable() {
        assert!(contrast(ON_DANGER, DANGER) >= 4.5);
        assert!(contrast(ON_DANGER, DANGER_HOVER) >= 4.5);
        for b in BOTH {
            assert!(contrast(danger_icon(b), palette(b).panel) >= 4.5, "{b:?}");
        }
    }

    #[test]
    fn code_colours_are_readable_in_the_preview_box() {
        for b in BOTH {
            let s = syntax(b);
            for (name, colour) in [
                ("comment", s.comment),
                ("keyword", s.keyword),
                ("string", s.string),
                ("number", s.number),
                ("constant", s.constant),
                ("function", s.function),
                ("type", s.type_name),
                ("tag", s.tag),
                ("attribute", s.attribute),
                ("inserted", s.inserted),
                ("deleted", s.deleted),
            ] {
                let ratio = contrast(colour, palette(b).panel);
                assert!(ratio >= 4.5, "{b:?}: {name} only {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn compare_labels_are_readable_on_their_wash() {
        for b in BOTH {
            let (only, newer) = compare_labels(b);
            for colour in [only, newer] {
                let bg = palette(b).bg;
                let mixed = [16, 8, 0].into_iter().fold(0, |rgb, shift| {
                    let part = |c: u32| ((c >> shift) & 0xff) as f32;
                    let wash = crate::metrics::COMPARE_LABEL_WASH;
                    let mix = part(colour) * wash + part(bg) * (1.0 - wash);
                    rgb | ((mix as u32) << shift)
                });
                assert!(contrast(colour, mixed) >= 4.5, "{b:?} {colour:x}");
            }
        }
    }

    #[test]
    fn every_tag_stands_out() {
        for b in BOTH {
            let p = palette(b);
            for t in Tag::ALL {
                for bg in [p.bg, p.surface, p.panel, p.stripe] {
                    let ratio = contrast(tag(t, b), bg);
                    let least = match (t, b) {
                        (Tag::Yellow, Brightness::Light) => 1.7,
                        _ => 3.0,
                    };
                    assert!(ratio >= least, "{b:?}: {t:?} only {ratio:.2}:1");
                }
            }
        }
    }

    #[test]
    fn contrast_formula_matches_known_values() {
        assert!((contrast(0x000000, 0xffffff) - 21.0).abs() < 0.01);
        assert!((contrast(0x777777, 0x777777) - 1.0).abs() < 0.001);
    }

    /// docs/DESIGN.md: "All text colours meet WCAG AA (4.5:1) on their backgrounds."
    #[test]
    fn every_text_colour_is_readable_on_every_background() {
        for b in BOTH {
            let p = palette(b);
            for (text_name, text) in [("text", p.text), ("muted", p.muted), ("faint", p.faint)] {
                for (bg_name, bg) in [
                    ("chrome", p.chrome),
                    ("bg", p.bg),
                    ("surface", p.surface),
                    ("panel", p.panel),
                    ("stripe", p.stripe),
                ] {
                    let ratio = contrast(text, bg);
                    assert!(
                        ratio >= 4.5,
                        "{b:?}: {text_name} on {bg_name} is only {ratio:.2}:1"
                    );
                }
            }
        }
    }

    /// Accents mark icons, bars and focus rings, which need 3:1 against the background (WCAG
    /// non-text contrast), and the primary button's label must be readable on them.
    #[test]
    fn every_accent_stands_out_and_carries_its_label() {
        for b in BOTH {
            let p = palette(b);
            for a in Accent::ALL {
                let shade = accent(a, b);
                for bg in [p.bg, p.surface, p.panel] {
                    let ratio = contrast(shade, bg);
                    assert!(ratio >= 3.0, "{b:?} {a:?}: accent only {ratio:.2}:1");
                }
                let label = contrast(on_accent(a, b), shade);
                assert!(label >= 4.5, "{b:?} {a:?}: button label only {label:.2}:1");
            }
        }
    }

    /// A custom accent is drawn exactly as picked, in both brightnesses, and its button label is
    /// the more readable of near-black and white.
    #[test]
    fn a_custom_accent_is_used_exactly() {
        use shile_core::colour::Rgb;
        for hex in [0x000000, 0xffffff, 0xff0000, 0x123456, 0xc0ffee, 0x808080] {
            let custom = Accent::Custom(Rgb(hex));
            for b in BOTH {
                assert_eq!(accent(custom, b), hex);
                let label = on_accent(custom, b);
                let other = if label == 0xffffff {
                    DARK.chrome
                } else {
                    0xffffff
                };
                assert!(contrast(label, hex) >= contrast(other, hex));
            }
        }
    }
}
