//! How each tab style looks (DESIGN.md, "Tab styles"): the row's layout ([`RowLook`]) and one tab's
//! shape and colours ([`TabLook`]). Only values; `components::tab_shape` draws them. The real tabs
//! and the settings page's small pictures both read them here, so a style is written down once.

use gpui::{FontWeight, Hsla, Rems};
use shile_core::tab_style::{InactiveFill, TabStyle};

use crate::metrics::{self, dp};
use crate::theme::Colors;

/// The outline of a tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabShape {
    /// Square corners.
    Square,
    /// Every corner rounded.
    Rounded(Rems),
    /// The top corners rounded; the bottom meets the toolbar.
    TopRounded(Rems),
    /// As [`Self::TopRounded`], and the bottom corners curve outwards, **outside** the tab.
    Flared(Rems),
    /// Both sides leaning to the right by this much, inside the tab.
    Slanted(Rems),
}

/// What is around the tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    /// Nothing.
    None,
    /// One rounded box around them all.
    Box,
    /// A line before the first tab and after each.
    Lines,
}

/// The layout of a row of tabs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLook {
    /// How high a tab is; `None` is the row's full height.
    pub height: Option<Rems>,
    /// Centred in the row, instead of on its lower edge.
    pub centred: bool,
    /// Space between tabs.
    pub gap: Rems,
    /// How far each tab reaches over the next one's left edge.
    pub overlap: Rems,
    /// Extra space after the pinned tabs.
    pub pinned_gap: Rems,
    /// Room at both ends of the row for what's drawn outside a tab.
    pub room: Rems,
    /// The narrowest a tab gets.
    pub min_width: Rems,
    /// Space before a tab's icon.
    pub padding_left: Rems,
    /// Space after a tab's ✕.
    pub padding_right: Rems,
    /// What is around the tabs.
    pub frame: Frame,
}

impl RowLook {
    /// The layout of `style`.
    pub fn of(style: TabStyle) -> Self {
        let joined = Self {
            height: Some(metrics::TAB_HEIGHT),
            centred: false,
            gap: metrics::TAB_GAP,
            overlap: dp(0.),
            pinned_gap: metrics::TAB_PINNED_GAP,
            room: dp(0.),
            min_width: metrics::TAB_MIN_WIDTH,
            padding_left: metrics::TAB_PADDING_LEFT,
            padding_right: metrics::TAB_PADDING_RIGHT,
            frame: Frame::None,
        };
        match style {
            TabStyle::Classic => joined,
            TabStyle::Browser => Self {
                room: metrics::TAB_RADIUS,
                ..joined
            },
            TabStyle::Floating | TabStyle::Tinted | TabStyle::Outline | TabStyle::Solid => Self {
                height: Some(metrics::TAB_FLOATING_HEIGHT),
                centred: true,
                gap: metrics::TAB_FLOATING_GAP,
                ..joined
            },
            TabStyle::Underline => Self {
                height: None,
                ..joined
            },
            TabStyle::Strip => Self {
                height: Some(metrics::TAB_STRIP_TAB_HEIGHT),
                centred: true,
                frame: Frame::Box,
                ..joined
            },
            TabStyle::Slanted => Self {
                gap: dp(0.),
                // The sides lean, so this leaves the usual gap between them.
                overlap: metrics::TAB_SLANT - metrics::TAB_GAP,
                // As much of it shows as of any other narrow tab.
                min_width: metrics::TAB_MIN_WIDTH + metrics::TAB_SLANT - metrics::TAB_GAP,
                padding_left: metrics::TAB_SLANTED_PADDING_LEFT,
                padding_right: metrics::TAB_SLANTED_PADDING_RIGHT,
                ..joined
            },
            TabStyle::Blocks => Self {
                height: None,
                gap: dp(0.),
                pinned_gap: dp(0.),
                frame: Frame::Lines,
                ..joined
            },
        }
    }
}

/// Which tab is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabState {
    /// The open tab of the side in use.
    Open,
    /// The open tab of the other side of a split window.
    OpenOtherSide,
    /// Any other tab.
    Inactive,
}

/// The open tab's line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabLine {
    /// Its colour.
    pub color: Hsla,
    /// Along the bottom, instead of the top.
    pub bottom: bool,
    /// How far in from the tab's sides it starts.
    pub inset: Rems,
}

/// One tab's shape and colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabLook {
    /// Its outline.
    pub shape: TabShape,
    /// Its background.
    pub fill: Hsla,
    /// Its background under the mouse, if that's another.
    pub hover: Option<Hsla>,
    /// A 1 px outline.
    pub outline: Option<Hsla>,
    /// A 2 px line along an edge.
    pub line: Option<TabLine>,
    /// A small shadow under it.
    pub shadow: bool,
    /// Its name.
    pub name: Hsla,
    /// How bold the name is.
    pub weight: FontWeight,
    /// Its icon.
    pub icon: Hsla,
    /// Its ✕ and pin.
    pub small_icon: Hsla,
    /// The ✕ shows only under the mouse.
    pub close_on_hover: bool,
}

impl TabLook {
    /// The look of a tab of `style`; an inactive one's background shows as much as `inactive` says.
    pub fn of(style: TabStyle, state: TabState, inactive: InactiveFill, c: &Colors) -> Self {
        let shape = shape(style, state);
        if state == TabState::Inactive {
            let rest = inactive.share() * metrics::TAB_INACTIVE_MOST;
            return Self {
                shape,
                fill: c.tab_wash.opacity(rest),
                hover: Some(c.tab_wash.opacity(rest + metrics::TAB_INACTIVE_HOVER)),
                outline: (style == TabStyle::Outline).then_some(c.border),
                line: None,
                shadow: false,
                name: c.muted,
                weight: FontWeight::NORMAL,
                icon: c.muted,
                small_icon: c.muted,
                close_on_hover: style != TabStyle::Classic,
            };
        }
        let in_use = state == TabState::Open;
        // The accent marks the side in use; the other side has grey in its place.
        let mark = if in_use { c.accent } else { c.chip };
        let clear = gpui::transparent_black();
        let line = |bottom, inset| {
            Some(TabLine {
                color: mark,
                bottom,
                inset,
            })
        };
        let plain = Self {
            shape,
            fill: c.surface,
            hover: None,
            outline: None,
            line: None,
            shadow: false,
            name: c.text,
            weight: FontWeight::MEDIUM,
            icon: if in_use { c.accent } else { c.muted },
            small_icon: c.muted,
            close_on_hover: false,
        };
        match style {
            TabStyle::Classic | TabStyle::Blocks => Self {
                line: line(false, dp(0.)),
                weight: FontWeight::NORMAL,
                ..plain
            },
            TabStyle::Browser => Self {
                weight: FontWeight::NORMAL,
                ..plain
            },
            TabStyle::Slanted => Self {
                line: line(false, dp(0.)),
                ..plain
            },
            TabStyle::Floating => Self {
                fill: c.raised,
                ..plain
            },
            TabStyle::Strip => Self {
                fill: c.raised,
                shadow: true,
                ..plain
            },
            TabStyle::Underline => Self {
                fill: clear,
                line: line(true, metrics::TAB_UNDERLINE_INSET),
                weight: FontWeight::SEMIBOLD,
                ..plain
            },
            TabStyle::Tinted => Self {
                fill: mark.opacity(metrics::TAB_TINT),
                outline: Some(mark.opacity(metrics::TAB_TINT_OUTLINE)),
                ..plain
            },
            TabStyle::Outline => Self {
                fill: clear,
                outline: Some(mark),
                ..plain
            },
            TabStyle::Solid => {
                let ink = if in_use { c.on_accent } else { c.text };
                Self {
                    fill: mark,
                    name: ink,
                    icon: ink,
                    small_icon: ink,
                    weight: FontWeight::SEMIBOLD,
                    ..plain
                }
            }
        }
    }
}

fn shape(style: TabStyle, state: TabState) -> TabShape {
    match style {
        TabStyle::Classic => TabShape::TopRounded(metrics::TAB_RADIUS),
        TabStyle::Browser if state == TabState::Inactive => {
            TabShape::TopRounded(metrics::TAB_RADIUS)
        }
        TabStyle::Browser => TabShape::Flared(metrics::TAB_RADIUS),
        TabStyle::Floating | TabStyle::Tinted | TabStyle::Outline => {
            TabShape::Rounded(metrics::TAB_RADIUS)
        }
        TabStyle::Solid => TabShape::Rounded(metrics::TAB_FLOATING_HEIGHT / 2.),
        TabStyle::Strip => TabShape::Rounded(metrics::TAB_STRIP_TAB_RADIUS),
        TabStyle::Underline | TabStyle::Blocks => TabShape::Square,
        TabStyle::Slanted => TabShape::Slanted(metrics::TAB_SLANT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::contrast;
    use gpui::Rgba;
    use shile_core::{Accent, Brightness};

    const BOTH: [Brightness; 2] = [Brightness::Dark, Brightness::Light];
    const STATES: [TabState; 3] = [TabState::Open, TabState::OpenOtherSide, TabState::Inactive];

    /// The look with the usual inactive background.
    fn usual(style: TabStyle, state: TabState, c: &Colors) -> TabLook {
        TabLook::of(style, state, InactiveFill::default(), c)
    }

    /// `top` drawn over the solid colour `under`, as `0xRRGGBB`.
    fn over(top: Hsla, under: Hsla) -> u32 {
        let (top, under) = (Rgba::from(top), Rgba::from(under));
        [(top.r, under.r), (top.g, under.g), (top.b, under.b)]
            .into_iter()
            .fold(0, |rgb, (t, u)| {
                let mixed = t * top.a + u * (1. - top.a);
                (rgb << 8) | (mixed * 255.).round() as u32
            })
    }

    /// What the tabs of `style` are drawn on.
    fn behind(style: TabStyle, c: &Colors) -> Hsla {
        if RowLook::of(style).frame == Frame::Box {
            c.panel
        } else {
            c.chrome
        }
    }

    #[test]
    fn every_tab_is_readable() {
        for b in BOTH {
            for accent in Accent::ALL {
                let c = Colors::resolve(b, accent);
                for style in TabStyle::ALL {
                    for state in STATES {
                        let most = InactiveFill::from_percent(InactiveFill::MAX);
                        let looks = [InactiveFill::default(), most]
                            .map(|inactive| TabLook::of(style, state, inactive, &c));
                        let fills = looks.iter().flat_map(|l| [Some(l.fill), l.hover]);
                        let look = looks[0];
                        for fill in fills.flatten() {
                            let bg = over(fill, behind(style, &c));
                            let what = format!("{style:?} {state:?}, {b:?} {accent:?}");
                            let name = contrast(over(look.name, c.bg), bg);
                            assert!(name >= 4.5, "{what}: name only {name:.2}:1");
                            for icon in [look.icon, look.small_icon] {
                                let icon = contrast(over(icon, c.bg), bg);
                                assert!(icon >= 3., "{what}: icon only {icon:.2}:1");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn inactive_tabs_show_a_faint_fill_unless_turned_off() {
        for b in BOTH {
            let c = Colors::resolve(b, Accent::Mint);
            for style in TabStyle::ALL {
                let look = usual(style, TabState::Inactive, &c);
                let under = behind(style, &c);
                let (bare, rest) = (over(under, under), over(look.fill, under));
                let hover = look.hover.map(|hover| over(hover, under));
                assert_ne!(bare, rest, "{style:?} {b:?}");
                assert_ne!(Some(rest), hover, "{style:?} {b:?}");
                assert!((look.fill.a - 0.012).abs() < 1e-4, "barely there (owner)");
                let none = InactiveFill::from_percent(0);
                let none = TabLook::of(style, TabState::Inactive, none, &c);
                assert_eq!(over(none.fill, under), bare, "nothing at 0 %");
            }
        }
    }

    #[test]
    fn only_the_side_in_use_shows_the_accent() {
        for b in BOTH {
            let c = Colors::resolve(b, Accent::Rose);
            let is_accent = |colour: Hsla| Hsla { a: 1., ..colour } == c.accent;
            for style in TabStyle::ALL {
                let uses = |state| {
                    let look = usual(style, state, &c);
                    [Some(look.fill), look.outline, look.line.map(|l| l.color)]
                        .into_iter()
                        .flatten()
                        .chain([look.icon])
                        .any(is_accent)
                };
                assert!(uses(TabState::Open), "{style:?}");
                assert!(!uses(TabState::OpenOtherSide), "{style:?}");
                assert!(!uses(TabState::Inactive), "{style:?}");
                let other = usual(style, TabState::OpenOtherSide, &c);
                let inactive = usual(style, TabState::Inactive, &c);
                assert!(
                    (other.fill, other.outline, other.line)
                        != (inactive.fill, inactive.outline, inactive.line),
                    "{style:?}: the open tab differs on the other side too"
                );
            }
        }
    }

    #[test]
    fn every_style_fits_the_bottom_sides_lower_row() {
        for style in TabStyle::ALL {
            if let Some(height) = RowLook::of(style).height {
                assert!(height.0 <= metrics::SIDE_TAB_ROW_HEIGHT.0, "{style:?}");
            }
        }
        let (strip, row) = (metrics::TAB_STRIP_HEIGHT, metrics::SIDE_TAB_ROW_HEIGHT);
        assert!(strip.0 <= row.0);
    }
}
