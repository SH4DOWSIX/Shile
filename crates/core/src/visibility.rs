//! What a folder view shows (Phase 1 task 13): whether hidden items and protected system files
//! appear, and whether file names are written with their extensions.
//!
//! Windows has two levels of "hidden", and Shile keeps Explorer's meaning for both:
//!
//! - **Hidden items** have the hidden attribute (`AppData`, `desktop.ini`'s friends, dot-folders
//!   some tools mark hidden).
//! - **Protected system files** have the hidden *and* system attributes (`pagefile.sys`,
//!   `$Recycle.Bin`, `System Volume Information`). They have their own switch, so showing hidden
//!   items doesn't also show Windows' own files.
//!
//! Items with only the system attribute aren't hidden by Windows, so they always show.
//!
//! The switches are independent and live in the settings. All three are off by default except
//! extensions, which show: hiding them lets `invoice.pdf.exe` pass for a PDF.

use std::sync::Arc;

use crate::Entry;

/// The three "show" switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Visibility {
    /// Show items with the hidden attribute.
    pub hidden: bool,
    /// Show items with both the hidden and system attributes.
    pub protected: bool,
    /// Write file names with their extensions.
    pub extensions: bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            hidden: false,
            protected: false,
            extensions: true,
        }
    }
}

impl Visibility {
    /// Whether `entry` appears in the list.
    pub fn shows(&self, entry: &Entry) -> bool {
        let a = entry.attributes;
        match (a.hidden, a.system) {
            (true, true) => self.protected,
            (true, false) => self.hidden,
            (false, _) => true,
        }
    }

    /// Whether these switches show and hide the same items as `other` (extensions don't count).
    pub fn same_items_as(&self, other: &Self) -> bool {
        self.hidden == other.hidden && self.protected == other.protected
    }

    /// The items of `entries` that appear, in the same order, and how many were left out. When
    /// nothing is left out the same list is returned (shared, not copied).
    pub fn apply(&self, entries: &Arc<[Entry]>) -> (Arc<[Entry]>, usize) {
        let left_out = entries.iter().filter(|e| !self.shows(e)).count();
        if left_out == 0 {
            return (entries.clone(), 0);
        }
        let shown = entries.iter().filter(|e| self.shows(e)).cloned().collect();
        (shown, left_out)
    }

    /// The name as the list writes it: without the extension for files when extensions are off.
    /// Folders (and links to them) always show their full name, since a dot in a folder name
    /// isn't an extension.
    pub fn display_name<'a>(&self, entry: &'a Entry) -> &'a str {
        let ext = entry.extension();
        if self.extensions || entry.opens_as_folder() || ext.is_empty() {
            return &entry.name;
        }
        // `extension` found a dot with text after it, so this slice keeps at least one character.
        &entry.name[..entry.name.len() - ext.len() - 1]
    }

    /// What a rename field starts with for `entry`, and how much of it (in bytes, from the start)
    /// is selected, as in Explorer: a file's name up to its extension, ready to type over, or all
    /// of it for folders, names without an extension, and when extensions are hidden (the field
    /// then holds the shown name, and [`Self::typed_name`] puts the extension back).
    pub fn rename_text(&self, entry: &Entry) -> (String, usize) {
        let shown = self.display_name(entry);
        let ext = entry.extension();
        let selected =
            if shown.len() == entry.name.len() && !entry.opens_as_folder() && !ext.is_empty() {
                shown.len() - ext.len() - 1
            } else {
                shown.len()
            };
        (shown.to_owned(), selected)
    }

    /// The full new name for `entry` when the user typed `typed` into its rename field: with
    /// extensions hidden, the extension the field didn't show is put back (Explorer's rule, so
    /// hiding extensions can't change a file's type by accident).
    pub fn typed_name(&self, entry: &Entry, typed: &str) -> String {
        // Nothing typed stays nothing (refused as an empty name), never just ".pdf".
        if typed.trim().is_empty() {
            return typed.to_owned();
        }
        let shown = self.display_name(entry);
        // The shown name is the start of the real one; whatever it leaves off is the extension.
        let hidden_part = entry.name.get(shown.len()..).unwrap_or_default();
        format!("{typed}{hidden_part}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EntryKind;

    #[test]
    fn rename_text_selects_the_name_before_the_extension() {
        let shown = Visibility::default();
        assert_eq!(
            shown.rename_text(&Entry::file("report.final.pdf", 1)),
            ("report.final.pdf".to_owned(), 12)
        );
        assert_eq!(
            shown.rename_text(&Entry::file(".gitignore", 1)),
            (".gitignore".to_owned(), 10)
        );
        assert_eq!(
            shown.rename_text(&Entry::file("README", 1)),
            ("README".to_owned(), 6)
        );
        assert_eq!(
            shown.rename_text(&Entry::dir("v1.2")),
            ("v1.2".to_owned(), 4),
            "a dot in a folder name isn't an extension"
        );
        assert_eq!(
            shown.typed_name(&Entry::file("report.pdf", 1), "notes.txt"),
            "notes.txt"
        );
    }

    #[test]
    fn with_extensions_hidden_renaming_keeps_the_extension() {
        let hiding = Visibility {
            extensions: false,
            ..Visibility::default()
        };
        let pdf = Entry::file("report.pdf", 1);
        assert_eq!(hiding.rename_text(&pdf), ("report".to_owned(), 6));
        assert_eq!(hiding.typed_name(&pdf, "summary"), "summary.pdf");
        assert_eq!(
            hiding.typed_name(&pdf, "summary.txt"),
            "summary.txt.pdf",
            "as in Explorer: the hidden extension always stays"
        );
        let folder = Entry::dir("v1.2");
        assert_eq!(hiding.typed_name(&folder, "v1.3"), "v1.3");
        assert_eq!(
            hiding.typed_name(&pdf, " "),
            " ",
            "an empty name stays empty, to be refused, never becoming \".pdf\""
        );
    }

    fn hidden(mut e: Entry) -> Entry {
        e.attributes.hidden = true;
        e
    }

    fn system(mut e: Entry) -> Entry {
        e.attributes.system = true;
        e
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    fn sample() -> Arc<[Entry]> {
        vec![
            hidden(system(Entry::dir("$Recycle.Bin"))),
            hidden(Entry::dir("AppData")),
            Entry::dir("Documents"),
            system(Entry::file("only-system.dat", 1)),
            hidden(system(Entry::file("pagefile.sys", 1))),
            hidden(Entry::file("secret.txt", 1)),
            Entry::file("notes.txt", 1),
        ]
        .into()
    }

    #[test]
    fn defaults_hide_hidden_and_protected_but_show_extensions() {
        let v = Visibility::default();
        let (shown, left_out) = v.apply(&sample());
        assert_eq!(
            names(&shown),
            ["Documents", "only-system.dat", "notes.txt"],
            "system-only items aren't hidden by Windows, so they show"
        );
        assert_eq!(left_out, 4);
        assert!(v.extensions);
    }

    #[test]
    fn hidden_switch_does_not_show_protected_files() {
        let v = Visibility {
            hidden: true,
            ..Visibility::default()
        };
        let (shown, left_out) = v.apply(&sample());
        assert_eq!(
            names(&shown),
            [
                "AppData",
                "Documents",
                "only-system.dat",
                "secret.txt",
                "notes.txt"
            ]
        );
        assert_eq!(left_out, 2);
    }

    #[test]
    fn protected_switch_alone_shows_only_protected_files() {
        let v = Visibility {
            protected: true,
            ..Visibility::default()
        };
        let (shown, _) = v.apply(&sample());
        assert_eq!(
            names(&shown),
            [
                "$Recycle.Bin",
                "Documents",
                "only-system.dat",
                "pagefile.sys",
                "notes.txt"
            ]
        );
    }

    #[test]
    fn showing_everything_shares_the_list() {
        let v = Visibility {
            hidden: true,
            protected: true,
            extensions: true,
        };
        let entries = sample();
        let (shown, left_out) = v.apply(&entries);
        assert_eq!(left_out, 0);
        assert!(
            Arc::ptr_eq(&shown, &entries),
            "no copy when nothing is left out"
        );
    }

    #[test]
    fn names_without_extensions() {
        let v = Visibility {
            extensions: false,
            ..Visibility::default()
        };
        let name = |e: Entry| v.display_name(&e).to_owned();
        assert_eq!(name(Entry::file("Report 2023.pdf", 1)), "Report 2023");
        assert_eq!(name(Entry::file("archive.tar.gz", 1)), "archive.tar");
        assert_eq!(name(Entry::file("invoice.pdf.exe", 1)), "invoice.pdf");
        assert_eq!(name(Entry::file(".gitignore", 1)), ".gitignore");
        assert_eq!(name(Entry::file("README", 1)), "README");
        assert_eq!(name(Entry::file("trailing.", 1)), "trailing.");
        assert_eq!(name(Entry::file("é.txt", 1)), "é");
        assert_eq!(name(Entry::dir("v1.2")), "v1.2", "folders keep dots");
        let mut folder_link = Entry::dir("Docs.old");
        folder_link.kind = EntryKind::Link;
        assert_eq!(name(folder_link), "Docs.old");
        let mut file_link = Entry::file("tool.exe", 1);
        file_link.kind = EntryKind::Link;
        assert_eq!(name(file_link), "tool");
    }

    #[test]
    fn names_with_extensions_are_untouched() {
        let v = Visibility::default();
        assert_eq!(v.display_name(&Entry::file("a.pdf", 1)), "a.pdf");
    }

    #[test]
    fn extensions_do_not_change_which_items_show() {
        let a = Visibility::default();
        let b = Visibility {
            extensions: false,
            ..a
        };
        assert!(a.same_items_as(&b));
        assert!(!a.same_items_as(&Visibility { hidden: true, ..a }));
    }
}
