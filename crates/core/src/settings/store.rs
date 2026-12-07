//! Where the settings are kept: `settings.json` in `%APPDATA%\Shile`, read and written by the
//! shared safe file store ([`crate::json_store`]: one-step replace, corrupt files backed up,
//! unreadable files never overwritten, newest revision wins, brief locks retried).
//!
//! Settings add one rule of their own: **nothing from a newer Shile is lost**. Settings this
//! version doesn't know are written back as they were, and the file keeps the higher version
//! number.

use super::{Settings, VERSION};
use crate::json_store::{Document, JsonStore};

pub use crate::json_store::{LoadOutcome, LoadProblem, SaveError};

/// The settings file's name inside the settings folder.
pub const FILE_NAME: &str = "settings.json";

/// The settings file at one location. Shared between threads (`Send + Sync`).
pub type SettingsStore = JsonStore<Settings>;

impl Document for Settings {
    const NAME: &'static str = "settings";

    fn before_saving(&mut self) {
        // Keep a newer version's number: its settings (in `unknown`) are written back too.
        self.version = self.version.max(VERSION);
        // A switch from one day's builds (2026-12-03), replaced by hiding the Home page's Recent
        // files section: no version ever needs it, so it isn't kept as an unknown setting.
        self.unknown.remove("hide_recent_files");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::{Accent, ThemePreference};
    use std::path::Path;

    fn temp_dir() -> tempfile::TempDir {
        match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(e) => panic!("no temp dir: {e}"),
        }
    }

    fn custom() -> Settings {
        Settings {
            theme: ThemePreference::Light,
            accent: Accent::Amber,
            ..Settings::default()
        }
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|items| {
                items
                    .filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn first_run_gives_defaults_and_creates_nothing() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path().join("Shile"));
        let outcome = store.load();
        assert_eq!(outcome.value, Settings::default());
        assert_eq!(outcome.problem, None);
        assert!(!dir.path().join("Shile").exists());
    }

    #[test]
    fn saved_settings_load_back_and_the_folder_is_created() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path().join("Shile"));
        assert!(matches!(store.save(1, &custom()), Ok(true)));
        let again = SettingsStore::in_dir(dir.path().join("Shile")).load();
        assert_eq!(again.value, custom());
        assert_eq!(again.problem, None);
        assert_eq!(files_in(&dir.path().join("Shile")), ["settings.json"]);
    }

    #[test]
    fn older_revisions_never_overwrite_newer_ones() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        assert!(matches!(store.save(5, &custom()), Ok(true)));
        assert!(matches!(store.save(4, &Settings::default()), Ok(false)));
        assert!(matches!(store.save(5, &Settings::default()), Ok(false)));
        assert_eq!(store.load().value, custom());
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_used() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        let garbage = b"{ this is not json";
        assert!(std::fs::write(store.path(), garbage).is_ok());

        let outcome = store.load();
        assert_eq!(outcome.value, Settings::default());
        let Some(LoadProblem::Corrupt {
            backup: Some(backup),
        }) = outcome.problem
        else {
            panic!(
                "expected a backed-up corrupt file, got {:?}",
                outcome.problem
            );
        };
        // The broken bytes are kept exactly, and saving works again afterwards.
        assert_eq!(std::fs::read(&backup).ok().as_deref(), Some(&garbage[..]));
        assert!(matches!(store.save(1, &custom()), Ok(true)));
        assert_eq!(store.load().value, custom());
    }

    #[test]
    fn repeated_corruption_never_overwrites_an_earlier_backup() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        for content in ["first broken", "second broken", "third broken"] {
            assert!(std::fs::write(store.path(), content).is_ok());
            assert!(matches!(
                store.load().problem,
                Some(LoadProblem::Corrupt { backup: Some(_) })
            ));
        }
        let backups: Vec<String> = files_in(dir.path())
            .into_iter()
            .filter(|n| n.starts_with("settings.corrupt-"))
            .collect();
        assert_eq!(backups.len(), 3, "{backups:?}");
        let mut contents: Vec<String> = backups
            .iter()
            .filter_map(|n| std::fs::read_to_string(dir.path().join(n)).ok())
            .collect();
        contents.sort();
        assert_eq!(contents, ["first broken", "second broken", "third broken"]);
    }

    #[test]
    fn a_file_saved_with_a_byte_order_mark_still_loads() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        assert!(std::fs::write(store.path(), "\u{feff}{\"accent\": \"rose\"}").is_ok());
        let outcome = store.load();
        assert_eq!(outcome.problem, None);
        assert_eq!(outcome.value.accent, Accent::Rose);
    }

    #[test]
    fn non_utf8_and_wrong_shape_files_count_as_corrupt() {
        for content in [&b"\xff\xfe\x00junk"[..], b"null", b"[1, 2, 3]", b"\"dark\""] {
            let dir = temp_dir();
            let store = SettingsStore::in_dir(dir.path());
            assert!(std::fs::write(store.path(), content).is_ok());
            let outcome = store.load();
            assert_eq!(outcome.value, Settings::default());
            assert!(
                matches!(outcome.problem, Some(LoadProblem::Corrupt { .. })),
                "{content:?}"
            );
        }
    }

    #[test]
    fn an_unreadable_file_is_never_overwritten() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        // A folder where the file should be: it exists but can't be read as a file.
        assert!(std::fs::create_dir(store.path()).is_ok());
        let outcome = store.load();
        assert_eq!(outcome.value, Settings::default());
        assert!(matches!(outcome.problem, Some(LoadProblem::Unreadable(_))));
        assert!(matches!(store.save(1, &custom()), Err(SaveError::Disabled)));
        assert!(store.path().is_dir());
    }

    #[test]
    fn a_failed_save_leaves_the_old_file_and_no_temp_file() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        assert!(matches!(store.save(1, &custom()), Ok(true)));
        // Block the temporary file's name with a folder so the write fails.
        assert!(std::fs::create_dir(store.path().with_extension("json.tmp")).is_ok());
        assert!(matches!(
            store.save(2, &Settings::default()),
            Err(SaveError::Io(_))
        ));
        assert_eq!(store.load().value, custom());
    }

    #[test]
    fn saving_never_loses_settings_from_a_newer_version() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        let newer = r#"{"version": 7, "theme": "dark", "font_smoothing": 1.25}"#;
        assert!(std::fs::write(store.path(), newer).is_ok());

        let mut settings = store.load().value;
        settings.accent = Accent::Teal;
        assert!(matches!(store.save(1, &settings), Ok(true)));

        let text = std::fs::read_to_string(store.path()).unwrap_or_default();
        let saved: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(saved["font_smoothing"], 1.25, "{text}");
        assert_eq!(saved["version"], 7, "{text}");
        assert_eq!(saved["accent"], "teal", "{text}");
        assert_eq!(saved["theme"], "dark", "{text}");
    }

    #[test]
    fn the_old_recent_files_switch_is_dropped_on_saving() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        let old = r#"{"version": 1, "hide_recent_files": false, "font_smoothing": 1.25}"#;
        assert!(std::fs::write(store.path(), old).is_ok());
        let settings = store.load().value;
        assert!(matches!(store.save(1, &settings), Ok(true)));
        let text = std::fs::read_to_string(store.path()).unwrap_or_default();
        assert!(!text.contains("hide_recent_files"), "{text}");
        assert!(text.contains("font_smoothing"), "{text}");
    }

    #[test]
    fn the_file_is_readable_json_with_a_version() {
        let dir = temp_dir();
        let store = SettingsStore::in_dir(dir.path());
        let mut old = custom();
        old.version = 0;
        assert!(matches!(store.save(1, &old), Ok(true)));
        let text = std::fs::read_to_string(store.path()).unwrap_or_default();
        assert!(text.contains("\"version\": 1"), "{text}");
        assert!(text.contains("\"accent\": \"amber\""), "{text}");
    }
}
