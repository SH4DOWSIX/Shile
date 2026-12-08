//! The user's settings: what they are ([`Settings`]) and how they are kept on disk ([`store`]).
//!
//! Settings live in one documented place, `%APPDATA%\Shile\settings.json` (safety rule S10). The
//! file is plain JSON so it is easy to read and back up. Reading is forgiving: a missing or
//! unreadable value falls back to its default on its own, without losing the other settings.

pub mod store;

use serde::{Deserialize, Deserializer, Serialize};

use crate::lenient::lenient;

use crate::appearance::{Accent, ThemePreference};
use crate::colour::Rgb;
use crate::columns::ColumnLayout;
use crate::favorites::Favorites;
use crate::grouping::GroupBy;
use crate::home_layout::HomeLayout;
use crate::launch::OpenOutside;
use crate::pane_widths::PaneWidths;
use crate::row_density::RowDensity;
use crate::search::index::IndexChoice;
use crate::session::{NewTabShows, StartIn};
use crate::shortcuts::CustomKeys;
use crate::sidebar_layout::SidebarLayout;
use crate::sort::SortOrder;
use crate::tab_style::{InactiveFill, TabStyle};
use crate::ui_scale::UiScale;
use crate::view_layout::{IconSize, Layout};
use crate::visibility::Visibility;

pub use store::{LoadOutcome, LoadProblem, SettingsStore};

/// The settings file format version, written into every file so future versions can migrate.
pub const VERSION: u32 = 1;

/// Everything the user can set. New fields must have a sensible default and the
/// `#[serde(deserialize_with = "lenient")]` attribute, so older files keep loading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Format version of the file this was read from or will be written as.
    #[serde(deserialize_with = "lenient_version")]
    pub version: u32,
    /// Light, Dark or System.
    #[serde(deserialize_with = "lenient")]
    pub theme: ThemePreference,
    /// Accent colour: a preset or the user's own colour.
    #[serde(deserialize_with = "lenient")]
    pub accent: Accent,
    /// The last custom accent colour picked, kept while a preset is in use so the custom swatch
    /// still offers it.
    #[serde(deserialize_with = "lenient")]
    pub custom_accent: Option<Rgb>,
    /// Show items with the hidden attribute.
    #[serde(deserialize_with = "lenient")]
    pub show_hidden: bool,
    /// Show protected operating-system files (hidden *and* system attributes).
    #[serde(deserialize_with = "lenient")]
    pub show_protected_files: bool,
    /// Write file names without their extensions. Worded as "hide" so that the default (and the
    /// fallback for an unusable value) is `false`, which shows them.
    #[serde(deserialize_with = "lenient")]
    pub hide_extensions: bool,
    /// Hide the preview pane at the right of folder views. Worded as "hide" so the default (and
    /// the fallback for an unusable value) shows it.
    #[serde(deserialize_with = "lenient")]
    pub hide_preview_pane: bool,
    /// Don't measure folders for the Size column (Phase 4 task 7). Worded as "hide" so the
    /// default (and the fallback for an unusable value) measures them.
    #[serde(deserialize_with = "lenient")]
    pub hide_folder_sizes: bool,
    /// Show Windows 11's Mica backdrop (the desktop's colours, softly blurred) through the title
    /// bar. Windows 10 and early Windows 11 keep the solid title bar.
    #[serde(deserialize_with = "lenient")]
    pub mica: bool,
    /// How tabs look.
    #[serde(deserialize_with = "lenient")]
    pub tab_style: TabStyle,
    /// How much the background of the tabs that aren't open shows.
    #[serde(deserialize_with = "lenient")]
    pub inactive_tab_fill: InactiveFill,
    /// How tightly the file list's rows are packed.
    #[serde(deserialize_with = "lenient")]
    pub row_density: RowDensity,
    /// Shade every other row of the file list, so a row is easy to follow across.
    #[serde(deserialize_with = "lenient")]
    pub shade_alternate_rows: bool,
    /// Folders in the details list get an arrow that opens them in place, their items shown
    /// under them, indented (Phase 4 task 9). Off: the list is flat, as in Explorer.
    #[serde(deserialize_with = "lenient")]
    pub expand_folders_in_list: bool,
    /// How big everything is drawn (80 % to 150 %).
    #[serde(deserialize_with = "lenient")]
    pub ui_scale: UiScale,
    /// The details list's column order and widths, for every folder without its own
    /// (`crate::folder_views`).
    #[serde(deserialize_with = "lenient")]
    pub columns: ColumnLayout,
    /// The sort order of every folder without its own (`crate::folder_views`).
    #[serde(deserialize_with = "lenient")]
    pub sort: SortOrder,
    /// The layout (details or icons) of every folder without its own (`crate::folder_views`).
    #[serde(deserialize_with = "lenient")]
    pub layout: Layout,
    /// The icons view's picture size in every folder without its own (`crate::folder_views`).
    #[serde(deserialize_with = "lenient")]
    pub icon_size: IconSize,
    /// What the details list is grouped by in every folder without its own
    /// (`crate::folder_views`).
    #[serde(deserialize_with = "lenient")]
    pub group_by: GroupBy,
    /// What the first window opens with: the Home page, last time's tabs, the user's folder or
    /// `start_folder`.
    #[serde(deserialize_with = "lenient")]
    pub start_in: StartIn,
    /// What a new tab shows: the Home page or the user's folder.
    #[serde(deserialize_with = "lenient")]
    pub new_tab: NewTabShows,
    /// Folders open with Shile instead of File Explorer. Only `app::replace_explorer` changes it,
    /// once Windows is changed too.
    #[serde(deserialize_with = "lenient")]
    pub replace_explorer: bool,
    /// Where a folder opened from outside appears while Shile runs: a new tab or a new window.
    #[serde(deserialize_with = "lenient")]
    pub open_outside: OpenOutside,
    /// The Home page's arrangement: section order and hidden sections (hiding Recent files
    /// also stops Shile reading Windows' Recent list).
    #[serde(deserialize_with = "lenient")]
    pub home: HomeLayout,
    /// The folder for "Start in: A chosen folder" (its full path), if one was chosen.
    #[serde(deserialize_with = "lenient")]
    pub start_folder: Option<String>,
    /// The sidebar's favorites, in order (Windows' main folders until the user changes them).
    #[serde(deserialize_with = "lenient")]
    pub favorites: Favorites,
    /// The sidebar's arrangement: section order, hidden sections and hidden places.
    #[serde(deserialize_with = "lenient")]
    pub sidebar: SidebarLayout,
    /// The sidebar's folder tree opens only by hand: it doesn't open by itself to the folder
    /// being shown. Worded so the default (and the fallback for an unusable value) follows.
    #[serde(deserialize_with = "lenient")]
    pub keep_tree_closed: bool,
    /// The whole-PC name index: off until turned on, and the drives left out (Phase 5 task 5).
    #[serde(deserialize_with = "lenient")]
    pub search_index: IndexChoice,
    /// Don't remember what's opened, nor list it first in searches (`crate::search::opened`).
    /// Worded so the default (and the fallback for an unusable value) remembers.
    #[serde(deserialize_with = "lenient")]
    pub forget_opened: bool,
    /// Compare every copy with its original once it's made (`crate::file_ops::verify`).
    #[serde(deserialize_with = "lenient")]
    pub check_copies: bool,
    /// Closing the last window leaves Shile running, with an icon in the system tray.
    #[serde(deserialize_with = "lenient")]
    pub keep_running: bool,
    /// The user was told, the first time, that Shile was still running.
    #[serde(deserialize_with = "lenient")]
    pub told_still_running: bool,
    /// The keyboard shortcuts the user changed (`crate::shortcuts`).
    #[serde(deserialize_with = "lenient")]
    pub shortcuts: CustomKeys,
    /// How wide the sidebar and the preview pane are.
    #[serde(deserialize_with = "lenient")]
    pub pane_widths: PaneWidths,
    /// Settings this version doesn't know (written by a newer Shile). Kept and written back
    /// unchanged, so running an older version never deletes them.
    #[serde(flatten)]
    pub unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            theme: ThemePreference::default(),
            accent: Accent::default(),
            custom_accent: None,
            show_hidden: false,
            show_protected_files: false,
            hide_extensions: false,
            hide_preview_pane: false,
            hide_folder_sizes: false,
            mica: false,
            tab_style: TabStyle::default(),
            inactive_tab_fill: InactiveFill::default(),
            row_density: RowDensity::default(),
            shade_alternate_rows: false,
            expand_folders_in_list: false,
            ui_scale: UiScale::default(),
            columns: ColumnLayout::default(),
            sort: SortOrder::default(),
            layout: Layout::default(),
            icon_size: IconSize::default(),
            group_by: GroupBy::default(),
            start_in: StartIn::default(),
            new_tab: NewTabShows::default(),
            replace_explorer: false,
            open_outside: OpenOutside::default(),
            home: HomeLayout::default(),
            start_folder: None,
            favorites: Favorites::default(),
            sidebar: SidebarLayout::default(),
            keep_tree_closed: false,
            search_index: IndexChoice::default(),
            forget_opened: false,
            check_copies: false,
            keep_running: false,
            told_still_running: false,
            shortcuts: CustomKeys::default(),
            pane_widths: PaneWidths::default(),
            unknown: serde_json::Map::new(),
        }
    }
}

impl Settings {
    /// What folder views show, from the three "show" settings.
    pub fn visibility(&self) -> Visibility {
        Visibility {
            hidden: self.show_hidden,
            protected: self.show_protected_files,
            extensions: !self.hide_extensions,
        }
    }
}

/// Reads the format version, falling back to the current [`VERSION`] if it's unusable.
fn lenient_version<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(u32::deserialize(value).unwrap_or(VERSION))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let settings = Settings {
            theme: ThemePreference::Dark,
            accent: Accent::Violet,
            ..Settings::default()
        };
        let json = serde_json::to_string(&settings).unwrap_or_default();
        assert_eq!(serde_json::from_str::<Settings>(&json).ok(), Some(settings));
    }

    #[test]
    fn writes_readable_names() {
        let json = serde_json::to_string(&Settings::default()).unwrap_or_default();
        assert!(json.contains(r#""theme":"system""#), "{json}");
        assert!(json.contains(r#""accent":"mint""#), "{json}");
        assert!(json.contains(r#""version":1"#), "{json}");
    }

    #[test]
    fn a_custom_accent_is_kept_exactly() {
        let settings: Settings =
            serde_json::from_str(r##"{"accent":"#3a7bd5","custom_accent":"#3a7bd5"}"##)
                .unwrap_or_default();
        assert_eq!(settings.accent, Accent::Custom(Rgb(0x3a7bd5)));
        assert_eq!(settings.custom_accent, Some(Rgb(0x3a7bd5)));
        let json = serde_json::to_string(&settings).unwrap_or_default();
        assert!(json.contains(r##""accent":"#3a7bd5""##), "{json}");
        let bad: Settings = serde_json::from_str(r#"{"custom_accent":"blue"}"#).unwrap_or_default();
        assert_eq!(bad.custom_accent, None);
    }

    #[test]
    fn missing_values_take_their_defaults() {
        let settings: Settings = serde_json::from_str(r#"{"accent":"teal"}"#).unwrap_or_default();
        assert_eq!(settings.accent, Accent::Teal);
        assert_eq!(settings.theme, ThemePreference::System);
        assert_eq!(settings.version, VERSION);
    }

    #[test]
    fn one_bad_value_does_not_lose_the_others() {
        let settings: Settings =
            serde_json::from_str(r#"{"theme":"dark","accent":"chartreuse","version":"x"}"#)
                .unwrap_or_default();
        assert_eq!(settings.theme, ThemePreference::Dark);
        assert_eq!(settings.accent, Accent::Mint);
        assert_eq!(settings.version, VERSION);
    }

    #[test]
    fn visibility_defaults_and_bad_values() {
        assert_eq!(Settings::default().visibility(), Visibility::default());
        let settings: Settings = serde_json::from_str(
            r#"{"show_hidden":true,"show_protected_files":"yes","hide_extensions":true}"#,
        )
        .unwrap_or_default();
        let v = settings.visibility();
        assert!(v.hidden);
        assert!(!v.protected, "an unusable value falls back to hiding");
        assert!(!v.extensions);
    }

    #[test]
    fn the_preview_pane_shows_unless_hidden() {
        assert!(!Settings::default().hide_preview_pane);
        let settings: Settings =
            serde_json::from_str(r#"{"hide_preview_pane":"maybe"}"#).unwrap_or_default();
        assert!(
            !settings.hide_preview_pane,
            "an unusable value shows the pane"
        );
        let settings: Settings =
            serde_json::from_str(r#"{"hide_preview_pane":true}"#).unwrap_or_default();
        assert!(settings.hide_preview_pane);
    }

    #[test]
    fn row_density_and_shading_are_kept_and_bad_values_reset() {
        let settings: Settings =
            serde_json::from_str(r#"{"row_density":"compact","shade_alternate_rows":true}"#)
                .unwrap_or_default();
        assert_eq!(settings.row_density, RowDensity::Compact);
        assert!(settings.shade_alternate_rows);
        assert!(!settings.mica, "Mica is off unless switched on");
        let settings: Settings = serde_json::from_str(r#"{"mica":true}"#).unwrap_or_default();
        assert!(settings.mica);
        let settings: Settings = serde_json::from_str(
            r#"{"row_density":"roomy","shade_alternate_rows":1,"theme":"dark"}"#,
        )
        .unwrap_or_default();
        assert_eq!(settings.row_density, RowDensity::Standard);
        assert!(!settings.shade_alternate_rows);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn the_tab_style_is_kept_and_a_missing_or_bad_one_is_classic() {
        let read = |text: &str| serde_json::from_str::<Settings>(text).ok();
        let old = read(r#"{"theme":"dark"}"#);
        assert_eq!(old.map(|s| s.tab_style), Some(TabStyle::Classic));
        let bad = read(r#"{"tab_style":"wobbly","inactive_tab_fill":"lots","theme":"dark"}"#);
        assert_eq!(
            bad.as_ref().map(|s| s.inactive_tab_fill),
            Some(InactiveFill::default())
        );
        assert_eq!(
            bad.map(|s| (s.tab_style, s.theme)),
            Some((TabStyle::Classic, ThemePreference::Dark))
        );
        for tab_style in TabStyle::ALL {
            let settings = Settings {
                tab_style,
                inactive_tab_fill: InactiveFill::from_percent(60),
                ..Settings::default()
            };
            let text = serde_json::to_string(&settings).unwrap_or_default();
            assert_eq!(read(&text), Some(settings));
        }
    }

    #[test]
    fn ui_scale_is_kept_snapped_and_a_bad_one_resets() {
        assert_eq!(Settings::default().ui_scale.percent(), 100);
        let settings: Settings = serde_json::from_str(r#"{"ui_scale":120}"#).unwrap_or_default();
        assert_eq!(settings.ui_scale.percent(), 120);
        let settings: Settings = serde_json::from_str(r#"{"ui_scale":999}"#).unwrap_or_default();
        assert_eq!(settings.ui_scale.percent(), 150);
        let settings: Settings =
            serde_json::from_str(r#"{"ui_scale":"huge","theme":"dark"}"#).unwrap_or_default();
        assert_eq!(settings.ui_scale.percent(), 100);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn column_layout_is_kept_and_a_bad_one_resets() {
        let settings: Settings =
            serde_json::from_str(r#"{"columns":[{"id":"size","width":90}]}"#).unwrap_or_default();
        assert_eq!(
            settings.columns.columns()[0].id,
            crate::columns::ColumnId::Size
        );
        let settings: Settings =
            serde_json::from_str(r#"{"columns":"wide","theme":"dark"}"#).unwrap_or_default();
        assert_eq!(settings.columns, ColumnLayout::default());
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn default_sort_is_kept_and_a_bad_one_resets() {
        use crate::sort::SortKey;
        assert_eq!(Settings::default().sort, SortOrder::default());
        let settings: Settings =
            serde_json::from_str(r#"{"sort":{"key":"size","descending":true}}"#)
                .unwrap_or_default();
        assert_eq!(settings.sort.key, SortKey::Size);
        assert!(settings.sort.descending);
        let settings: Settings =
            serde_json::from_str(r#"{"sort":{"key":"moon"},"theme":"dark"}"#).unwrap_or_default();
        assert_eq!(settings.sort, SortOrder::default());
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn start_in_and_its_folder_are_kept_and_bad_values_reset() {
        let settings: Settings =
            serde_json::from_str(r#"{"start_in":"folder","start_folder":"D:\\Work"}"#)
                .unwrap_or_default();
        assert_eq!(settings.start_in, StartIn::Folder);
        assert_eq!(settings.start_folder.as_deref(), Some(r"D:\Work"));
        let settings: Settings =
            serde_json::from_str(r#"{"start_in":"moon","start_folder":7}"#).unwrap_or_default();
        assert_eq!(settings.start_in, StartIn::HomePage);
        assert_eq!(settings.start_folder, None);
    }

    #[test]
    fn new_tabs_and_home_layout_are_kept_and_bad_values_reset() {
        use crate::home_layout::HomeSection;
        let settings: Settings = serde_json::from_str(
            r#"{"new_tab":"user_folder",
                "home":{"order":["recent","favorites","drives"],"hidden":["drives"]},
                "theme":"dark"}"#,
        )
        .unwrap_or_default();
        assert_eq!(settings.new_tab, NewTabShows::UserFolder);
        assert_eq!(
            settings.home.sections(),
            [
                HomeSection::Recent,
                HomeSection::Favorites,
                HomeSection::Drives
            ]
        );
        assert!(!settings.home.is_shown(HomeSection::Drives));
        let settings: Settings =
            serde_json::from_str(r#"{"new_tab":"moon","home":7}"#).unwrap_or_default();
        assert_eq!(settings.new_tab, NewTabShows::HomePage);
        assert_eq!(settings.home, HomeLayout::default());
    }

    #[test]
    fn where_outside_folders_open_is_kept_and_a_bad_value_resets() {
        let settings: Settings =
            serde_json::from_str(r#"{"open_outside":"new_window"}"#).unwrap_or_default();
        assert_eq!(settings.open_outside, OpenOutside::NewWindow);
        let settings: Settings =
            serde_json::from_str(r#"{"open_outside":"moon"}"#).unwrap_or_default();
        assert_eq!(settings.open_outside, OpenOutside::NewTab);
    }

    #[test]
    fn favorites_default_to_the_known_folders_and_are_kept() {
        assert_eq!(Settings::default().favorites, Favorites::default());
        let settings: Settings =
            serde_json::from_str(r#"{"favorites":[{"folder":"D:\\Work"}],"theme":"dark"}"#)
                .unwrap_or_default();
        assert_eq!(settings.favorites.list().len(), 1);
        assert_eq!(settings.theme, ThemePreference::Dark);
        let settings: Settings =
            serde_json::from_str(r#"{"favorites":{"x":1}}"#).unwrap_or_default();
        assert_eq!(settings.favorites, Favorites::default());
    }

    #[test]
    fn sidebar_layout_and_tree_switch_are_kept_and_bad_values_reset() {
        let settings: Settings = serde_json::from_str(
            r#"{"sidebar":{"order":["drives","favorites"]},"keep_tree_closed":true}"#,
        )
        .unwrap_or_default();
        assert_eq!(
            settings.sidebar.sections()[0],
            crate::sidebar_layout::Section::Drives
        );
        assert!(settings.keep_tree_closed);
        let settings: Settings =
            serde_json::from_str(r#"{"sidebar":[1],"keep_tree_closed":"no","theme":"dark"}"#)
                .unwrap_or_default();
        assert_eq!(settings.sidebar, SidebarLayout::default());
        assert!(!settings.keep_tree_closed);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn changed_shortcuts_are_kept_and_a_bad_list_resets() {
        let json = r#"{"shortcuts":{"NewTab":["ctrl-j"]},"theme":"dark"}"#;
        let settings: Settings = serde_json::from_str(json).unwrap_or_default();
        assert_ne!(settings.shortcuts, CustomKeys::default());
        let back = serde_json::to_string(&settings).unwrap_or_default();
        assert!(back.contains(r#""shortcuts":{"NewTab":["ctrl-j"]}"#));
        let settings: Settings =
            serde_json::from_str(r#"{"shortcuts":"none","theme":"dark"}"#).unwrap_or_default();
        assert_eq!(settings.shortcuts, CustomKeys::default());
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn settings_from_newer_versions_are_kept_and_written_back() {
        let settings: Settings = serde_json::from_str(
            r#"{"version":2,"theme":"light","font_smoothing":1.25,"tabs":{"pinned":["Downloads"]}}"#,
        )
        .unwrap_or_default();
        assert_eq!(settings.theme, ThemePreference::Light);
        assert_eq!(settings.unknown.len(), 2);

        let json = serde_json::to_string(&settings).unwrap_or_default();
        let back: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back["font_smoothing"], 1.25);
        assert_eq!(back["tabs"]["pinned"][0], "Downloads");
        assert_eq!(back["version"], 2);
    }
}
