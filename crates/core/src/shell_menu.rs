//! The right-click menu's messages (Phase 3 task 10): what Shile and its menu helper say to each
//! other, and which of Windows' menu entries Shile carries out itself.
//!
//! Windows' full right-click menu (with other programs' entries, such as 7-Zip's) is shown by a
//! separate helper process, `shile.exe --shell-host` (PLAN.md §5.5, S8), so an add-on that
//! crashes or hangs only takes the helper with it. Shile sends the helper one [`MenuRequest`] as
//! a line of text; the helper answers with [`HostMessage`]s, one per line.
//!
//! Some of Windows' entries are **taken** by Shile ([`TakenVerb`]): the helper doesn't run them
//! but tells Shile, which does the same thing its own way (with undo, its "name already exists"
//! question, the operations panel, and opening folders in Shile rather than Explorer). Others are
//! **hidden** ([`HIDDEN_VERBS`]): left out because one of Shile's own entries does the same, or
//! would be mistaken for one.
//!
//! Paths travel as their exact UTF-16 units ([`ExactPath`]), so a name that isn't valid Unicode
//! reaches the helper unchanged (PLAN.md §10, exact names).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub use crate::exact_path::ExactPath;

/// What Shile asks the helper to show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuRequest {
    /// The folder shown.
    pub folder: ExactPath,
    /// The items the menu is for, all in `folder`. Empty: the folder's own menu (a right-click
    /// on the list's empty space).
    pub items: Vec<ExactPath>,
    /// Where to show it, in screen pixels.
    pub x: i32,
    pub y: i32,
    /// Shift was held: Windows adds its extra entries (as in Explorer).
    pub extended: bool,
    /// Shile is drawn dark: the menu should be too.
    pub dark: bool,
    /// Shile's own entries, at the top of the menu, then a line.
    pub own: Vec<OwnItem>,
    /// Windows' entries Shile carries out itself (verbs; letter case doesn't matter).
    pub taken: Vec<String>,
    /// Windows' entries left out (verbs; letter case doesn't matter).
    pub hidden: Vec<String>,
    /// The Shile window to give the keyboard back to when the menu closes.
    pub return_to: isize,
    /// How to paint the menu so it looks like Shile's own; `None` leaves Windows' look.
    #[serde(default)]
    pub look: Option<MenuLook>,
    /// The menu is the Recycle Bin's (task 11d): `items` are where the Bin stores them (the
    /// `$R…` paths), found among the Bin's own items; none is the Bin's empty space. `folder`
    /// isn't used.
    #[serde(default)]
    pub bin: bool,
    /// Run this Windows entry (its verb, such as `properties`) at once, without showing the
    /// menu: the Properties card's "Windows' Properties…" button (Phase 4 task 6). The helper
    /// answers as if it had been picked, or picked nothing if the menu has no such entry.
    #[serde(default)]
    pub run: Option<String>,
}

/// How the helper paints Windows' menu in Shile's style (task 10c): the theme's colours, its font
/// and the menu's sizes. Colours are `0xRRGGBB`, solid (a wash already laid over the
/// background); sizes are design pixels, which the helper multiplies by `scale_percent` and the
/// screen's own scaling.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuLook {
    /// Behind the entries.
    pub background: u32,
    /// Behind the entry under the mouse or keyboard.
    pub highlight: u32,
    pub text: u32,
    /// Shortcuts and submenu arrows.
    pub muted: u32,
    /// Entries that can't be chosen now.
    pub faint: u32,
    /// The lines between groups.
    pub line: u32,
    /// Font family for the entries ("Inter").
    pub font: String,
    /// Shile's interface size (100 = normal).
    pub scale_percent: u32,
    /// Text size.
    pub text_size: u32,
    /// An entry's height.
    pub row_height: u32,
    /// Room left and right of an entry's content, inside its highlight.
    pub row_padding: u32,
    /// Room between the menu's edge and an entry's highlight.
    pub inset: u32,
    /// Radius of the highlight's corners.
    pub radius: u32,
    /// The column for icons and ticks.
    pub icon: u32,
    /// Space between the icon column, the text, the shortcut and the arrow.
    pub gap: u32,
    /// Height taken by a line between groups.
    pub line_height: u32,
    /// Narrowest an entry may be.
    pub min_width: u32,
}

/// One of Shile's own items in the menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OwnItem {
    Entry(OwnEntry),
    /// An entry that opens more ("Sort by ▸").
    Submenu {
        label: String,
        items: Vec<OwnItem>,
    },
    /// A line between groups.
    Line,
}

/// One of Shile's own entries in the menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnEntry {
    /// Comes back in [`Choice::Own`] when it's chosen.
    pub id: u32,
    pub label: String,
    /// Its shortcut, written at the right ("Ctrl+Shift+C").
    pub keys: Option<String>,
    /// How it's marked as on.
    pub mark: Mark,
}

/// How an entry shows that it's on: a tick for a switch, a dot for one choice of several.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    #[default]
    None,
    Tick,
    Dot,
}

impl OwnEntry {
    pub fn new(id: u32, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            keys: None,
            mark: Mark::None,
        }
    }

    /// With its shortcut written at the right.
    #[must_use]
    pub fn keys(mut self, keys: Option<String>) -> Self {
        self.keys = keys;
        self
    }

    /// Ticked when `on` (a switch).
    #[must_use]
    pub fn ticked(mut self, on: bool) -> Self {
        self.mark = if on { Mark::Tick } else { Mark::None };
        self
    }

    /// Dotted when `on` (one choice of several).
    #[must_use]
    pub fn dotted(mut self, on: bool) -> Self {
        self.mark = if on { Mark::Dot } else { Mark::None };
        self
    }
}

impl From<OwnEntry> for OwnItem {
    fn from(entry: OwnEntry) -> Self {
        Self::Entry(entry)
    }
}

/// What the helper tells Shile, in order: [`Ready`](Self::Ready) once it can show a menu, then
/// for the request [`Shown`](Self::Shown), [`Alive`](Self::Alive) every second while the menu is
/// open, and [`Chose`](Self::Chose); or [`Failed`](Self::Failed).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostMessage {
    Ready,
    /// The menu is on screen (Windows and its add-ons answered).
    Shown,
    /// The menu is still open and answering (an add-on that hangs it stops these).
    Alive,
    /// The menu closed. Sent before a Windows entry is run, so Shile never waits on it.
    Chose(Choice),
    /// The menu couldn't be made (the items vanished, say).
    Failed(String),
}

/// How the menu closed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    /// Closed without a choice (Escape, a click elsewhere).
    Nothing,
    /// One of Shile's own entries, by its [`OwnEntry::id`].
    Own(u32),
    /// One of Windows' entries that Shile carries out itself (its verb, as Windows gave it).
    Taken(String),
    /// One of Windows' entries, run by the helper (its verb if it has one, for the log).
    Windows(String),
}

/// One message as a line of text (without its line break).
pub fn encode<T: Serialize>(message: &T) -> Result<String, String> {
    serde_json::to_string(message).map_err(|e| e.to_string())
}

/// A message read back from a line of text (a byte-order mark before it, as some programs write
/// at the start of a pipe, is skipped).
pub fn decode<T: DeserializeOwned>(line: &str) -> Result<T, String> {
    let line = line.trim_start_matches('\u{feff}').trim_end();
    serde_json::from_str(line).map_err(|e| e.to_string())
}

/// Windows' menu entries that Shile carries out itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakenVerb {
    /// "Open" (and a folder's "Explore"): folders open in Shile, files as a double-click would.
    Open,
    Cut,
    Copy,
    Paste,
    /// To the Recycle Bin, as the Del key.
    Delete,
    /// Typed in place in the list.
    Rename,
    /// "New ▸ Folder": named in place in the list.
    NewFolder,
}

impl TakenVerb {
    const SPELLINGS: [(&'static str, Self); 8] = [
        ("open", Self::Open),
        ("explore", Self::Open),
        ("cut", Self::Cut),
        ("copy", Self::Copy),
        ("paste", Self::Paste),
        ("delete", Self::Delete),
        ("rename", Self::Rename),
        ("newfolder", Self::NewFolder),
    ];

    /// The verb Windows gave, if Shile takes it (letter case doesn't matter).
    pub fn from_verb(verb: &str) -> Option<Self> {
        Self::SPELLINGS
            .iter()
            .find(|(spelling, _)| spelling.eq_ignore_ascii_case(verb))
            .map(|&(_, taken)| taken)
    }

    /// Every verb Shile takes, for [`MenuRequest::taken`].
    pub fn all_verbs() -> Vec<String> {
        Self::SPELLINGS
            .iter()
            .map(|(spelling, _)| (*spelling).to_owned())
            .collect()
    }
}

/// Windows' entries in the Recycle Bin's menu that Shile carries out itself (task 11d), so they
/// ask first, show their progress and can be undone as the Bin's own buttons do. Its other
/// entries (Cut, Properties) are Windows'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinVerb {
    /// "Restore": the selected items go back where they came from.
    Restore,
    /// "Delete": the selected items deleted for good, asked first.
    Delete,
    /// "Empty Recycle Bin", on its empty space; asked first.
    Empty,
}

impl BinVerb {
    const SPELLINGS: [(&'static str, Self); 3] = [
        ("undelete", Self::Restore),
        ("delete", Self::Delete),
        ("empty", Self::Empty),
    ];

    /// The verb Windows gave, if Shile takes it (letter case doesn't matter).
    pub fn from_verb(verb: &str) -> Option<Self> {
        Self::SPELLINGS
            .iter()
            .find(|(spelling, _)| spelling.eq_ignore_ascii_case(verb))
            .map(|&(_, taken)| taken)
    }

    /// Every verb Shile takes in the Bin's menu, for [`MenuRequest::taken`].
    pub fn all_verbs() -> Vec<String> {
        Self::SPELLINGS
            .iter()
            .map(|(spelling, _)| (*spelling).to_owned())
            .collect()
    }
}

/// Windows' entries left out of the menu, so no entry repeats another's job (owner, 2026-12-04):
/// Windows 11's "Open in new tab" (Shile's own entry does it in Shile, not in an Explorer tab);
/// "Copy as path" (Shile's own "Copy path", on every menu, does the same); Explorer's Quick access
/// and Home pins ("Pin to Quick access", a file's "Add to favourites", and their "Unpin" / "Remove"
/// partners: Shile's own favorites entries stand for them); and Explorer's
/// own Undo, Redo and Refresh, in case a folder's menu offers them (they'd act on Explorer's
/// history, not Shile's).
pub const HIDDEN_VERBS: &[&str] = &[
    "opennewtab",
    "copyaspath",
    "pintohome",
    "pintohomefile",
    "unpinfromhome",
    "undo",
    "redo",
    "refresh",
];

/// Whether `verb` is one of `list` (letter case doesn't matter; an empty verb never is).
pub fn verb_listed(list: &[String], verb: &str) -> bool {
    !verb.is_empty() && list.iter().any(|v| v.eq_ignore_ascii_case(verb))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn request() -> MenuRequest {
        MenuRequest {
            folder: ExactPath::new(Path::new(r"C:\sandbox")),
            items: vec![ExactPath::new(Path::new(r"C:\sandbox\a.txt"))],
            x: -1200,
            y: 300,
            extended: true,
            dark: true,
            own: vec![
                OwnItem::Submenu {
                    label: "Sort by".into(),
                    items: vec![
                        OwnEntry::new(10, "Name").dotted(true).into(),
                        OwnItem::Line,
                        OwnEntry::new(11, "Show hidden items").ticked(true).into(),
                    ],
                },
                OwnEntry::new(3, "Copy path")
                    .keys(Some("Ctrl+Shift+C".into()))
                    .into(),
            ],
            taken: TakenVerb::all_verbs(),
            hidden: HIDDEN_VERBS.iter().map(|v| (*v).to_owned()).collect(),
            return_to: 0x1234,
            look: Some(MenuLook {
                background: 0x1b1c20,
                font: "Inter".into(),
                scale_percent: 120,
                row_height: 26,
                ..MenuLook::default()
            }),
            bin: true,
            run: Some("properties".into()),
        }
    }

    #[test]
    fn a_request_without_a_look_keeps_windows_look() {
        let mut line = encode(&request()).expect("encoded");
        let start = line.find(",\"look\"").expect("a look");
        line.replace_range(start..line.len() - 1, "");
        let read = decode::<MenuRequest>(&line).expect("decoded");
        assert_eq!(read.look, None);
        assert_eq!(read.return_to, 0x1234);
    }

    #[test]
    fn messages_survive_a_round_trip_on_one_line() {
        let line = encode(&request()).expect("encoded");
        assert!(!line.contains('\n'));
        assert_eq!(
            decode::<MenuRequest>(&format!("{line}\r\n")).expect("decoded"),
            request()
        );
        for message in [
            HostMessage::Ready,
            HostMessage::Shown,
            HostMessage::Alive,
            HostMessage::Chose(Choice::Nothing),
            HostMessage::Chose(Choice::Own(7)),
            HostMessage::Chose(Choice::Taken("Delete".into())),
            HostMessage::Chose(Choice::Windows(String::new())),
            HostMessage::Failed("gone\nreally".into()),
        ] {
            let line = encode(&message).expect("encoded");
            assert!(!line.contains('\n'));
            assert_eq!(decode::<HostMessage>(&line).expect("decoded"), message);
        }
        assert!(decode::<HostMessage>("not a message").is_err());
        assert_eq!(
            decode::<HostMessage>("\u{feff}\"Ready\"\n"),
            Ok(HostMessage::Ready)
        );
    }

    #[cfg(windows)]
    #[test]
    fn names_that_arent_valid_unicode_travel_exactly() {
        use std::os::windows::ffi::OsStringExt as _;
        let odd =
            PathBuf::from(r"C:\x").join(std::ffi::OsString::from_wide(&[u16::from(b'a'), 0xD800]));
        let line = encode(&ExactPath::new(&odd)).expect("encoded");
        let back: ExactPath = decode(&line).expect("decoded");
        assert_eq!(back.to_path_buf(), odd);
    }

    #[test]
    fn verbs_shile_takes_are_matched_whatever_their_case() {
        assert_eq!(TakenVerb::from_verb("Delete"), Some(TakenVerb::Delete));
        assert_eq!(
            TakenVerb::from_verb("NewFolder"),
            Some(TakenVerb::NewFolder)
        );
        assert_eq!(TakenVerb::from_verb("explore"), Some(TakenVerb::Open));
        assert_eq!(TakenVerb::from_verb("properties"), None);
        assert_eq!(TakenVerb::from_verb(""), None);
        let taken = TakenVerb::all_verbs();
        assert!(verb_listed(&taken, "PASTE"));
        assert!(!verb_listed(&taken, "pastelink"));
        assert!(!verb_listed(&taken, ""));
        for verb in &taken {
            assert!(TakenVerb::from_verb(verb).is_some());
        }
    }

    #[test]
    fn the_bins_restore_delete_and_empty_are_shiles() {
        assert_eq!(BinVerb::from_verb("undelete"), Some(BinVerb::Restore));
        assert_eq!(BinVerb::from_verb("Delete"), Some(BinVerb::Delete));
        assert_eq!(BinVerb::from_verb("EMPTY"), Some(BinVerb::Empty));
        // Cut and Properties stay Windows'.
        assert_eq!(BinVerb::from_verb("cut"), None);
        assert_eq!(BinVerb::from_verb("properties"), None);
        for verb in BinVerb::all_verbs() {
            assert!(BinVerb::from_verb(&verb).is_some());
        }
    }

    #[test]
    fn windows_entries_that_repeat_shiles_are_hidden_not_taken() {
        let hidden: Vec<String> = HIDDEN_VERBS.iter().map(|v| (*v).to_owned()).collect();
        for verb in [
            "opennewtab",
            "CopyAsPath",
            "pintohome",
            "pintohomefile",
            "unpinfromhome",
        ] {
            assert!(verb_listed(&hidden, verb), "{verb} should be hidden");
        }
        for verb in TakenVerb::all_verbs() {
            assert!(
                !verb_listed(&hidden, &verb),
                "{verb} is both taken and hidden"
            );
        }
    }
}
