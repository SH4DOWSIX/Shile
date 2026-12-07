//! How Windows' right-click menu is painted to look like Shile's own menus (Phase 3 task 10c;
//! docs/DESIGN.md, "Right-click menu").
//!
//! The menu helper is a separate process that can't read the theme, so Shile sends it a
//! [`MenuLook`] with each menu: the palette's colours (the hover wash already laid over the
//! menu's background, as Windows needs solid colours), the interface font, the interface size
//! and the sizes below. They match Shile's popup menus: `panel` background, the hover wash
//! behind the entry under the mouse with the controls' 6 px radius, `border` lines.

use shile_core::Brightness;
use shile_core::shell_menu::MenuLook;
use shile_core::ui_scale::UiScale;

use crate::fonts::UI_FAMILY;
use crate::palette::{self, Wash};

/// Text size of an entry, in design pixels (the interface's base size).
const TEXT_SIZE: u32 = 13;
/// Height of an entry.
const ROW_HEIGHT: u32 = 28;
/// Room left and right of an entry's content, inside its highlight.
const ROW_PADDING: u32 = 8;
/// Room between the menu's edge and an entry's highlight.
const INSET: u32 = 4;
/// Radius of the highlight (the controls' radius, `metrics::RADIUS`).
const RADIUS: u32 = 6;
/// The column for icons, ticks and dots.
const ICON: u32 = 16;
/// Space between the icon column, the text, the shortcut and the submenu arrow.
const GAP: u32 = 8;
/// Height of a line between groups (a 1 px line with room above and below).
const LINE_HEIGHT: u32 = 9;
/// Narrowest an entry may be.
const MIN_WIDTH: u32 = 180;

/// The look to send with a menu, for this brightness and interface size.
pub fn look(brightness: Brightness, scale: UiScale) -> MenuLook {
    let colours = palette::palette(brightness);
    MenuLook {
        background: colours.panel,
        highlight: laid_over(colours.hover, colours.panel),
        text: colours.text,
        muted: colours.muted,
        faint: colours.faint,
        line: colours.border,
        font: UI_FAMILY.to_owned(),
        scale_percent: u32::from(scale.percent()),
        text_size: TEXT_SIZE,
        row_height: ROW_HEIGHT,
        row_padding: ROW_PADDING,
        inset: INSET,
        radius: RADIUS,
        icon: ICON,
        gap: GAP,
        line_height: LINE_HEIGHT,
        min_width: MIN_WIDTH,
    }
}

/// The solid colour `wash` makes over `under`.
fn laid_over(wash: Wash, under: u32) -> u32 {
    let alpha = wash.alpha.clamp(0., 1.);
    [16, 8, 0].iter().fold(0, |rgb, &shift| {
        let top = f32::from(u8::try_from((wash.rgb >> shift) & 0xff).unwrap_or(0));
        let bottom = f32::from(u8::try_from((under >> shift) & 0xff).unwrap_or(0));
        // Rounded and kept within a byte, so the cast can't wrap.
        let mixed = (top * alpha + bottom * (1. - alpha))
            .round()
            .clamp(0., 255.) as u32;
        rgb | (mixed << shift)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wash_is_laid_over_the_background() {
        let none = Wash {
            rgb: 0xffffff,
            alpha: 0.,
        };
        let full = Wash {
            rgb: 0xffffff,
            alpha: 1.,
        };
        let half = Wash {
            rgb: 0xffffff,
            alpha: 0.5,
        };
        assert_eq!(laid_over(none, 0x102030), 0x102030);
        assert_eq!(laid_over(full, 0x102030), 0xffffff);
        assert_eq!(laid_over(half, 0x000000), 0x808080);
    }

    #[test]
    fn the_highlight_differs_from_the_background_in_both_brightnesses() {
        for brightness in [Brightness::Dark, Brightness::Light] {
            let look = look(brightness, UiScale::NORMAL);
            assert_ne!(look.highlight, look.background);
            assert_eq!(look.background, palette::palette(brightness).panel);
            assert!(palette::contrast(look.text, look.highlight) >= 4.5);
            assert!(palette::contrast(look.muted, look.highlight) >= 4.5);
        }
    }
}
