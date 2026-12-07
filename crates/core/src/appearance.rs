//! The user's appearance choices: Light / Dark / System theme and the accent colour (a preset, or
//! a custom colour of the user's own).
//!
//! These are plain values the settings file stores. The `ui` crate turns presets into actual
//! colours (docs/DESIGN.md, "Theme and accent"); a custom accent is drawn exactly as chosen, in
//! both light and dark (owner's rule: nothing adjusts it).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::colour::Rgb;

/// Which theme the user picked. Stored in the settings file as `"light"`, `"dark"` or `"system"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    /// Always light.
    Light,
    /// Always dark.
    Dark,
    /// Follow Windows' app mode, switching live when it changes.
    #[default]
    System,
}

impl ThemePreference {
    /// Every choice, in the order the UI offers them.
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::System];

    /// The brightness to draw with, given whether Windows is currently in dark mode.
    pub fn resolve(self, system_is_dark: bool) -> Brightness {
        match self {
            Self::Light => Brightness::Light,
            Self::Dark => Brightness::Dark,
            Self::System if system_is_dark => Brightness::Dark,
            Self::System => Brightness::Light,
        }
    }

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::System => "System",
        }
    }

    /// The choice whose [`label`](Self::label) is `label` (a menu hands back the label picked).
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.label() == label)
    }
}

/// Whether the app is currently drawn light or dark (a resolved [`ThemePreference`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Brightness {
    /// Light surfaces, dark text.
    Light,
    /// Dark surfaces, light text.
    #[default]
    Dark,
}

impl Brightness {
    /// Whether this is the dark variant.
    pub fn is_dark(self) -> bool {
        self == Self::Dark
    }
}

/// The accent colour: a preset (each with a dark-mode and a light-mode shade, chosen in the `ui`
/// crate) or the user's own colour. Stored in the settings file by lowercase name (`"mint"`,
/// `"blue"`, …) or, for a custom colour, as `"#rrggbb"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Accent {
    /// Mint green, the default.
    #[default]
    Mint,
    /// Blue.
    Blue,
    /// Amber.
    Amber,
    /// Rose.
    Rose,
    /// Violet.
    Violet,
    /// Teal.
    Teal,
    /// The user's own colour, used exactly as picked in both light and dark.
    Custom(Rgb),
}

impl Accent {
    /// Every preset (not the custom colour), in the order the UI offers them.
    pub const ALL: [Self; 6] = [
        Self::Mint,
        Self::Blue,
        Self::Amber,
        Self::Rose,
        Self::Violet,
        Self::Teal,
    ];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Mint => "Mint",
            Self::Blue => "Blue",
            Self::Amber => "Amber",
            Self::Rose => "Rose",
            Self::Violet => "Violet",
            Self::Teal => "Teal",
            Self::Custom(_) => "Custom",
        }
    }

    /// The name stored in the settings file (`"mint"`, or `"#rrggbb"` for a custom colour).
    fn stored_name(self) -> String {
        match self {
            Self::Custom(rgb) => rgb.to_hex(),
            preset => preset.label().to_lowercase(),
        }
    }

    /// The accent stored as `name`, if it is one.
    fn from_stored_name(name: &str) -> Option<Self> {
        if name.starts_with('#') {
            return Rgb::parse_hex(name).map(Self::Custom);
        }
        Self::ALL
            .into_iter()
            .find(|preset| preset.label().eq_ignore_ascii_case(name))
    }
}

impl Serialize for Accent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.stored_name())
    }
}

impl<'de> Deserialize<'de> for Accent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_stored_name(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("not an accent: {name:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_follows_windows_and_fixed_choices_do_not() {
        assert_eq!(ThemePreference::System.resolve(true), Brightness::Dark);
        assert_eq!(ThemePreference::System.resolve(false), Brightness::Light);
        for system_is_dark in [true, false] {
            assert_eq!(
                ThemePreference::Light.resolve(system_is_dark),
                Brightness::Light
            );
            assert_eq!(
                ThemePreference::Dark.resolve(system_is_dark),
                Brightness::Dark
            );
        }
    }

    #[test]
    fn theme_labels_lead_back_to_their_choice() {
        for choice in ThemePreference::ALL {
            assert_eq!(ThemePreference::from_label(choice.label()), Some(choice));
        }
        assert_eq!(ThemePreference::from_label("Sepia"), None);
    }

    #[test]
    fn defaults_match_the_design() {
        assert_eq!(ThemePreference::default(), ThemePreference::System);
        assert_eq!(Accent::default(), Accent::Mint);
    }

    #[test]
    fn accents_are_stored_by_name_or_exact_colour() {
        let stored = |accent: Accent| serde_json::to_string(&accent).ok();
        assert_eq!(stored(Accent::Teal), Some(r#""teal""#.into()));
        assert_eq!(
            stored(Accent::Custom(Rgb(0x12ab9f))),
            Some(r##""#12ab9f""##.into())
        );
        for accent in Accent::ALL
            .into_iter()
            .chain([Accent::Custom(Rgb(0xfe0001))])
        {
            let text = serde_json::to_string(&accent).unwrap_or_default();
            assert_eq!(serde_json::from_str::<Accent>(&text).ok(), Some(accent));
        }
        assert!(serde_json::from_str::<Accent>(r#""chartreuse""#).is_err());
        assert!(serde_json::from_str::<Accent>(r##""#12""##).is_err());
    }
}
