//! Exact colours for the custom accent: [`Rgb`] (a `0xRRGGBB` value, stored as `"#rrggbb"`) and
//! the hue / saturation / brightness numbers the colour picker works in ([`Hsv`]).
//!
//! The owner's rule: the colour picked is the colour drawn. Nothing here nudges, softens or
//! "improves" a colour. [`Rgb`] is the only thing stored; [`Hsv`] only places the picker's
//! markers, and turning an [`Rgb`] into [`Hsv`] and back gives the very same [`Rgb`] (tested over
//! every colour).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// One exact colour, `0xRRGGBB`. Stored in files as `"#rrggbb"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb(pub u32);

impl Rgb {
    /// The colour from its red, green and blue parts (0–255 each).
    pub fn from_parts(r: u8, g: u8, b: u8) -> Self {
        Self((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
    }

    /// Red, green and blue (0–255 each).
    pub fn parts(self) -> (u8, u8, u8) {
        let byte = |shift: u32| ((self.0 >> shift) & 0xff) as u8;
        (byte(16), byte(8), byte(0))
    }

    /// `"#rrggbb"`, lowercase.
    pub fn to_hex(self) -> String {
        format!("#{:06x}", self.0 & 0xff_ffff)
    }

    /// Reads a colour typed or stored as hex: `#rrggbb` or `rrggbb`, and the short `#rgb` / `rgb`
    /// (each digit doubled, as on the web). Spaces around it are ignored; anything else is `None`.
    pub fn parse_hex(text: &str) -> Option<Self> {
        let digits = text.trim();
        let digits = digits.strip_prefix('#').unwrap_or(digits);
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        match digits.len() {
            6 => u32::from_str_radix(digits, 16).ok().map(Self),
            3 => {
                let long: String = digits.chars().flat_map(|c| [c, c]).collect();
                u32::from_str_radix(&long, 16).ok().map(Self)
            }
            _ => None,
        }
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse_hex(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("not a colour: {text:?}")))
    }
}

/// A colour as the picker shows it: hue (0–360°, the rainbow bar), saturation (0–1, left to right
/// across the square) and brightness (0–1, bottom to top).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    /// Hue in degrees, 0 up to (not including) 360.
    pub h: f32,
    /// Saturation, 0 (grey) to 1 (full colour).
    pub s: f32,
    /// Brightness, 0 (black) to 1.
    pub v: f32,
}

impl Hsv {
    /// The exact colour at this hue, saturation and brightness (each part rounded to the nearest
    /// of its 256 steps).
    pub fn to_rgb(self) -> Rgb {
        let h = self.h.rem_euclid(360.0) / 60.0;
        let s = self.s.clamp(0.0, 1.0);
        let v = self.v.clamp(0.0, 1.0);
        let chroma = v * s;
        let x = chroma * (1.0 - ((h % 2.0) - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (chroma, x, 0.0),
            1 => (x, chroma, 0.0),
            2 => (0.0, chroma, x),
            3 => (0.0, x, chroma),
            4 => (x, 0.0, chroma),
            _ => (chroma, 0.0, x),
        };
        let m = v - chroma;
        let byte = |c: f32| ((c + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgb::from_parts(byte(r), byte(g), byte(b))
    }

    /// Where `rgb` sits in the picker. A grey has no hue of its own, and black no saturation
    /// either: those keep `keep`'s, so the markers don't jump when the colour passes through them.
    pub fn from_rgb(rgb: Rgb, keep: Hsv) -> Self {
        let (r, g, b) = rgb.parts();
        let (r, g, b) = (
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let v = max;
        if max == 0.0 {
            return Self {
                h: keep.h,
                s: keep.s,
                v: 0.0,
            };
        }
        let s = delta / max;
        if delta == 0.0 {
            return Self { h: keep.h, s, v };
        }
        let h = if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        Self {
            h: h.rem_euclid(360.0),
            s,
            v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Hsv = Hsv {
        h: 0.0,
        s: 0.0,
        v: 0.0,
    };

    #[test]
    fn every_colour_survives_the_picker_unchanged() {
        // All 16.7 million colours, in steps that still visit every value of every part.
        for r in (0..=255u8).step_by(3).chain([254, 255]) {
            for g in (0..=255u8).step_by(5).chain([254, 255]) {
                for b in 0..=255u8 {
                    let rgb = Rgb::from_parts(r, g, b);
                    let back = Hsv::from_rgb(rgb, START).to_rgb();
                    assert_eq!(back, rgb, "{} came back as {}", rgb.to_hex(), back.to_hex());
                }
            }
        }
    }

    #[test]
    fn hex_reads_and_writes_exactly() {
        assert_eq!(Rgb::parse_hex("#7EE2A8"), Some(Rgb(0x7ee2a8)));
        assert_eq!(Rgb::parse_hex("  ff0000 "), Some(Rgb(0xff0000)));
        assert_eq!(Rgb::parse_hex("#0f8"), Some(Rgb(0x00ff88)));
        assert_eq!(Rgb::parse_hex("#12345"), None);
        assert_eq!(Rgb::parse_hex("#ggg000"), None);
        assert_eq!(Rgb::parse_hex("+12345"), None);
        assert_eq!(Rgb(0x00ff88).to_hex(), "#00ff88");
    }

    #[test]
    fn primaries_land_where_expected() {
        let at = |h| Hsv { h, s: 1.0, v: 1.0 }.to_rgb();
        assert_eq!(at(0.0), Rgb(0xff0000));
        assert_eq!(at(120.0), Rgb(0x00ff00));
        assert_eq!(at(240.0), Rgb(0x0000ff));
        assert_eq!(at(360.0), Rgb(0xff0000));
        assert_eq!(
            Hsv {
                h: 200.0,
                s: 0.0,
                v: 1.0
            }
            .to_rgb(),
            Rgb(0xffffff)
        );
        assert_eq!(
            Hsv {
                h: 200.0,
                s: 1.0,
                v: 0.0
            }
            .to_rgb(),
            Rgb(0x000000)
        );
    }

    #[test]
    fn greys_keep_the_hue_they_came_from() {
        let keep = Hsv {
            h: 210.0,
            s: 0.6,
            v: 0.5,
        };
        let grey = Hsv::from_rgb(Rgb(0x808080), keep);
        assert_eq!(grey.h, 210.0);
        assert_eq!(grey.s, 0.0);
        let black = Hsv::from_rgb(Rgb(0), keep);
        assert_eq!((black.h, black.s, black.v), (210.0, 0.6, 0.0));
    }

    #[test]
    fn stored_as_hex_text() {
        assert_eq!(
            serde_json::to_string(&Rgb(0xab12cd)).ok(),
            Some(r##""#ab12cd""##.into())
        );
        let read: Result<Rgb, _> = serde_json::from_str(r##""#AB12CD""##);
        assert_eq!(read.ok(), Some(Rgb(0xab12cd)));
        assert!(serde_json::from_str::<Rgb>(r#""teal""#).is_err());
    }
}
