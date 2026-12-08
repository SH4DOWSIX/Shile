//! Text for search (Phase 5; DESIGN.md "Search"): the search box's reach tag and hints, the
//! "Similar results" row, and what the list and status bar say about a search.

use shile_core::format;
use shile_core::search::inside::Inside;
use shile_core::search::{FilterGroup, Reach};

/// The tag in the box naming where it searches.
pub const TAG_THIS_FOLDER: &str = "This folder";
pub const TAG_SUBFOLDERS: &str = "Subfolders";
pub const TAG_WHOLE_PC: &str = "Whole PC";

/// Grey hint in the empty box while searching subfolders.
pub const PLACEHOLDER_SUBFOLDERS: &str = "Search here and below";
/// Grey hint in the empty box while searching the whole PC.
pub const PLACEHOLDER_WHOLE_PC: &str = "Search the whole PC";

/// The panel under the search box (DESIGN.md "Search"): its headings, the three reaches and
/// what each line under them says.
pub const PANEL_SEARCH_IN: &str = "Search in";
pub const PANEL_TRY: &str = "Try";
pub const REACH_THIS_FOLDER: &str = "This folder";
pub const REACH_THIS_FOLDER_LINE: &str = "Thins the list as you type";
/// "Documents and its subfolders".
pub fn reach_subfolders(folder: &str) -> String {
    format!("{folder} and its subfolders")
}
pub const REACH_SUBFOLDERS_LINE: &str = "Every folder below, searched as you type";
pub const REACH_WHOLE_PC: &str = "Whole PC";

/// The most characters of a search shown in the Back and Forward menus.
const LEFT_SEARCH_MAX: usize = 40;

/// A search in the Back and Forward menus: "Search: “garden” in Whole PC", or in the folder
/// `place`.
pub fn left_search(typed: &str, reach: Reach, place: &str) -> String {
    let typed = typed.trim();
    let mut shown: String = typed.chars().take(LEFT_SEARCH_MAX).collect();
    if typed.chars().count() > LEFT_SEARCH_MAX {
        shown.push('\u{2026}');
    }
    let reached = match reach {
        Reach::WholePc => REACH_WHOLE_PC,
        Reach::Subfolders | Reach::ThisFolder => place,
    };
    format!("Search: \u{201c}{shown}\u{201d} in {reached}")
}

/// What the index is doing, for the panel's Whole PC line and Settings ▸ Search.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexSummary {
    /// The index is turned on.
    pub on: bool,
    /// Names in every drive's list so far.
    pub items: usize,
    /// A drive being read (the first, if several), and the names read from it so far.
    pub reading: Option<(char, u64)>,
    /// A list that may have missed changes and is brought up to date shortly.
    pub catching_up: bool,
    /// Drives that couldn't be read or watched.
    pub trouble: Vec<char>,
}

/// "3.3 million names" / "412,000 names".
pub fn names(count: usize) -> String {
    if count >= 1_000_000 {
        // Shown to one decimal place; exactness doesn't matter at this size.
        #[allow(clippy::cast_precision_loss)]
        let millions = count as f64 / 1_000_000.0;
        format!("{millions:.1} million names")
    } else if count == 1 {
        "1 name".to_owned()
    } else {
        format!("{} names", format::count(count))
    }
}

/// The panel's line under Whole PC: "Index ready · 3.3 million names · up to date", "Index off
/// · turn it on in Settings ▸ Search"…
pub fn index_line(summary: &IndexSummary) -> String {
    if !summary.on {
        return "Index off \u{b7} turn it on in Settings \u{25b8} Search".to_owned();
    }
    let mut line = match (summary.items, summary.reading) {
        (0, Some((letter, read))) => format!(
            "Building the index \u{b7} {letter}: {} so far",
            names(usize::try_from(read).unwrap_or(usize::MAX))
        ),
        (0, None) => "Index loading\u{2026}".to_owned(),
        (items, Some((letter, _))) => {
            format!(
                "Index ready \u{b7} {} \u{b7} reading {letter}:",
                names(items)
            )
        }
        (items, None) if summary.catching_up => {
            format!("Index ready \u{b7} {} \u{b7} catching up", names(items))
        }
        (items, None) => format!("Index ready \u{b7} {} \u{b7} up to date", names(items)),
    };
    if !summary.trouble.is_empty() {
        line.push_str(&format!(
            " \u{b7} {} not read",
            drive_list(&summary.trouble)
        ));
    }
    line
}

/// "C:, D: and E:".
pub fn drive_list(letters: &[char]) -> String {
    let named: Vec<String> = letters.iter().map(|l| format!("{l}:")).collect();
    match named.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The card shown in the list while Whole PC is chosen and the index is off.
pub const WHOLE_PC_CARD_TITLE: &str = "Search the whole PC in an instant";
pub const WHOLE_PC_CARD_TEXT: &str = "Shile can keep a list of every file and folder name on \
    your PC's own drives, so a search finds them at once. Building it takes a minute or so in the \
    background. After that Shile follows changes, and catches up when it starts. The list uses \
    about 40 MB of memory per million names. USB and network drives are never included.";
pub const WHOLE_PC_CARD_BUTTON: &str = "Turn on in Settings \u{25b8} Search";
/// The list while Whole PC is chosen and no drive's list is ready yet.
pub const WHOLE_PC_NOT_READY: &str =
    "The index is still being built. Results show as soon as the first drive is ready.";
/// The examples a click writes into the box.
pub const EXAMPLES: [&str; 5] = [
    "report ext:pdf",
    "'invoice",
    "dm:7d",
    "size:>100mb",
    "content:\"due date\"",
];
/// The panel's last line.
pub const PANEL_REMINDER: &str =
    "The buttons write into the box, so typing and clicking always agree.";

/// The FILTERS heading in the panel.
pub const PANEL_FILTERS: &str = "Filters";
/// One row of filter buttons: its name, the row it edits, and each button's name and the word
/// it writes into the box (the owner's mockup R1).
pub struct FilterRow {
    pub name: &'static str,
    pub group: FilterGroup,
    pub buttons: &'static [(&'static str, &'static str)],
}
/// The panel's filter rows, top to bottom.
pub const FILTER_ROWS: [FilterRow; 3] = [
    FilterRow {
        name: "Type",
        group: FilterGroup::Type,
        buttons: &[
            ("Documents", "type:document"),
            ("Pictures", "type:image"),
            ("Videos", "type:video"),
            ("Folders", "type:folder"),
        ],
    },
    FilterRow {
        name: "Date",
        group: FilterGroup::Modified,
        buttons: &[
            ("Today", "dm:today"),
            ("Last 7 days", "dm:7d"),
            ("Last 30 days", "dm:30d"),
        ],
    },
    FilterRow {
        name: "Size",
        group: FilterGroup::Size,
        buttons: &[
            ("Under 1 MB", "size:<1mb"),
            ("Over 1 MB", "size:>1mb"),
            ("Over 100 MB", "size:>100mb"),
        ],
    },
];

/// The heading over near-misses.
pub const SIMILAR: &str = "Similar results";
/// The same heading when nothing matches as typed (the group opens by itself then).
pub fn similar_only(text: &str) -> String {
    format!("No names contain “{}” · {SIMILAR}", text.trim())
}

/// The list while a search has found nothing yet.
pub const SEARCHING: &str = "Searching…";
/// The list when a search found nothing.
pub fn nothing_found(text: &str, folder: &str) -> String {
    format!(
        "Nothing matching “{}” in {folder} or its subfolders. Press Esc to go back.",
        text.trim()
    )
}
/// The list when a whole-PC search found nothing.
pub fn nothing_found_whole_pc(text: &str) -> String {
    format!(
        "Nothing on the whole PC matches \u{201c}{}\u{201d}. Press Esc to go back.",
        text.trim()
    )
}
/// The status bar while searching inside files (`content:`): "3 found in Documents and its
/// subfolders · looked inside 1,204 files in 2.1 s" (`place` is where, [`inside_folder`] or
/// [`INSIDE_WHOLE_PC`]; `seconds` only once it's done).
pub fn status_inside(
    found: usize,
    place: &str,
    inside: &Inside,
    seconds: Option<f64>,
    capped: bool,
) -> String {
    let count = |n: u64| format::count(usize::try_from(n).unwrap_or(usize::MAX));
    let looked = count(inside.looked);
    let files = if inside.looked == 1 { "file" } else { "files" };
    let newest = if inside.newest_only {
        "the newest "
    } else {
        ""
    };
    let progress = match (seconds, inside.total) {
        (Some(s), _) => format!("looked inside {newest}{looked} {files} in {s:.1} s"),
        (None, Some(total)) => format!(
            "searching\u{2026} looked inside {looked} of {newest}{} files",
            count(total)
        ),
        (None, None) => format!("searching\u{2026} looked inside {looked} {files} so far"),
    };
    let mut text = format!("{} found {place} \u{b7} {progress}", format::count(found));
    if inside.skipped > 0 {
        text.push_str(&format!(
            " \u{b7} {} couldn't be read",
            count(inside.skipped)
        ));
    }
    if capped {
        text.push_str(" \u{b7} stopped at the first 50,000: add words to narrow it down");
    } else if inside.newest_only && seconds.is_some() {
        text.push_str(" \u{b7} add a name or a filter to look further back");
    }
    text
}
/// Where a search inside files looked: a folder.
pub fn inside_folder(folder: &str) -> String {
    format!("in {folder} and its subfolders")
}
/// Where a search inside files looked: everywhere.
pub const INSIDE_WHOLE_PC: &str = "on the whole PC";

/// The status bar during and after a subfolder search: "8 found in Documents and its subfolders
/// · 1,204 folders in 0.4 s" (`seconds` only once it's done).
pub fn status(
    found: usize,
    folder: &str,
    folders: u64,
    seconds: Option<f64>,
    unreadable: u64,
    capped: bool,
) -> String {
    let folders = usize::try_from(folders).unwrap_or(usize::MAX);
    let walked = match seconds {
        Some(s) => format!("{} folders in {s:.1} s", format::count(folders)),
        None => format!("searching… {} folders so far", format::count(folders)),
    };
    let mut text = format!(
        "{} found in {folder} and its subfolders · {walked}",
        format::count(found)
    );
    if unreadable > 0 {
        let unreadable = usize::try_from(unreadable).unwrap_or(usize::MAX);
        text.push_str(&format!(
            " · {} couldn't be read",
            format::count(unreadable)
        ));
    }
    if capped {
        text.push_str(" · stopped at the first 50,000: add words to narrow it down");
    }
    text
}

/// The status bar after a whole-PC search: "8 found on the whole PC · from the index (C: and
/// D:) in 0.05 s", plus drives not ready yet.
pub fn status_whole_pc(
    found: usize,
    drives: &[char],
    seconds: Option<f64>,
    capped: bool,
    not_ready: &[char],
) -> String {
    let mut text = format!("{} found on the whole PC", format::count(found));
    match seconds {
        Some(s) => text.push_str(&format!(
            " \u{b7} from the index ({}) in {s:.2} s",
            drive_list(drives)
        )),
        None => text.push_str(" \u{b7} searching\u{2026}"),
    }
    if !not_ready.is_empty() {
        text.push_str(&format!(" \u{b7} {} not ready yet", drive_list(not_ready)));
    }
    if capped {
        text.push_str(" \u{b7} stopped at the first 50,000: add words to narrow it down");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_left_behind_names_its_words_and_where() {
        assert_eq!(
            left_search("garden ", Reach::WholePc, "Documents"),
            "Search: \u{201c}garden\u{201d} in Whole PC"
        );
        assert_eq!(
            left_search("garden", Reach::Subfolders, "Documents"),
            "Search: \u{201c}garden\u{201d} in Documents"
        );
        let long = left_search(&"x".repeat(80), Reach::WholePc, "");
        assert!(long.contains(&format!("{}\u{2026}\u{201d}", "x".repeat(40))));
    }

    #[test]
    fn status_says_what_was_searched() {
        assert_eq!(
            status(8, "Documents", 1204, Some(0.42), 0, false),
            "8 found in Documents and its subfolders · 1,204 folders in 0.4 s"
        );
        assert_eq!(
            status(3, "Work", 12, None, 2, false),
            "3 found in Work and its subfolders · searching… 12 folders so far · 2 couldn't be read"
        );
    }

    #[test]
    fn status_inside_files_says_how_far_it_is() {
        let mut inside = Inside {
            looked: 812,
            total: None,
            skipped: 0,
            newest_only: false,
        };
        let place = inside_folder("Work");
        let running = |inside: &Inside| status_inside(3, &place, inside, None, false);
        assert_eq!(
            running(&inside),
            "3 found in Work and its subfolders \u{b7} searching\u{2026} looked inside 812 files so far"
        );
        inside.total = Some(3400);
        assert!(running(&inside).ends_with("looked inside 812 of 3,400 files"));
        inside.newest_only = true;
        inside.skipped = 2;
        assert_eq!(
            status_inside(1, INSIDE_WHOLE_PC, &inside, Some(2.14), false),
            "1 found on the whole PC \u{b7} looked inside the newest 812 files in 2.1 s \u{b7} 2 \
             couldn't be read \u{b7} add a name or a filter to look further back"
        );
    }

    #[test]
    fn whole_pc_status_names_the_drives() {
        assert_eq!(
            status_whole_pc(8, &['C', 'D', 'E'], Some(0.051), false, &[]),
            "8 found on the whole PC \u{b7} from the index (C:, D: and E:) in 0.05 s"
        );
        assert_eq!(
            status_whole_pc(1, &['C'], Some(0.2), false, &['F']),
            "1 found on the whole PC \u{b7} from the index (C:) in 0.20 s \u{b7} F: not ready yet"
        );
    }

    #[test]
    fn the_index_line_says_what_it_is_doing() {
        let off = IndexSummary::default();
        assert!(index_line(&off).starts_with("Index off"));
        let ready = IndexSummary {
            on: true,
            items: 3_312_000,
            ..IndexSummary::default()
        };
        assert_eq!(
            index_line(&ready),
            "Index ready \u{b7} 3.3 million names \u{b7} up to date"
        );
        let building = IndexSummary {
            on: true,
            reading: Some(('C', 412_000)),
            trouble: vec!['G'],
            ..IndexSummary::default()
        };
        assert_eq!(
            index_line(&building),
            "Building the index \u{b7} C: 412,000 names so far \u{b7} G: not read"
        );
        assert_eq!(names(1), "1 name");
    }

    /// Every filter button writes a word the search understands as a filter of its own row, so
    /// a button always shows as chosen after its click and never searches for a name instead.
    #[test]
    fn filter_buttons_write_filters_of_their_row() {
        use shile_core::search::{Query, chosen};
        for row in &FILTER_ROWS {
            for &(name, word) in row.buttons {
                let query = Query::parse(word);
                assert!(query.problems().is_empty(), "{name}: {word} not understood");
                assert!(!query.is_blank() && !query.has_name(), "{name}: {word}");
                assert_eq!(chosen(word, row.group).as_deref(), Some(word), "{name}");
            }
        }
    }
}

/// Settings ▸ Search (Phase 5 task 5c).
pub mod settings {
    /// The category's name in the settings page.
    pub const CATEGORY: &str = "Search";
    /// Its group.
    pub const GROUP_INDEX: &str = "Whole PC";
    pub const INDEX: &str = "Instant search of the whole PC";
    pub const INDEX_ABOUT: &str = "Keeps a list of every file name, on this PC only. It follows \
        changes while Shile runs, and catches up when Shile starts. Uses about 40 MB of memory per \
        million names.";
    pub const INDEX_KEYWORDS: [&str; 4] = ["index", "whole pc", "everything", "instant"];
    pub const DRIVES: &str = "Drives included";
    pub const DRIVES_ABOUT: &str =
        "Your PC's own drives. USB, card and network drives are never included.";
    pub const DRIVES_FINDING: &str = "Looking for drives\u{2026}";
    pub const DRIVES_NONE: &str = "No internal drives found.";
    pub const STATUS: &str = "Read the drives again";
    pub const REBUILD: &str = "Rebuild now";
    /// A drive's line while it's left out.
    pub const DRIVE_NOT_INDEXED: &str = "Not included";

    /// The group about what's opened (Phase 5 task 7).
    pub const GROUP_OPENED: &str = "What you open";
    pub const OPENED: &str = "Put what you open most first";
    pub const OPENED_ABOUT: &str =
        "Files and folders you open in Shile come first in searches. Remembered only on this PC.";
    pub const OPENED_KEYWORDS: [&str; 4] = ["history", "often", "recent", "privacy"];
    pub const OPENED_CLEAR: &str = "Remembered so far";
    pub const OPENED_CLEAR_ABOUT: &str =
        "Clearing only forgets the list. Your files aren't touched.";
    pub const CLEAR: &str = "Clear";

    /// How much is remembered: "Nothing yet", "1 file or folder", "212 files and folders".
    pub fn opened_count(count: usize) -> String {
        match count {
            0 => "Nothing yet".to_owned(),
            1 => "1 file or folder".to_owned(),
            n => format!("{n} files and folders"),
        }
    }

    /// What one drive's list is doing, for its line.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum DriveLine {
        Loading,
        /// Being read: names read so far.
        Reading(u64),
        Current,
        CatchingUp,
        /// Couldn't be read or watched: why.
        Trouble(String),
    }

    /// A drive's line: "1.3 million names · up to date", "Reading… 412,000 names so far"…
    /// (`items`: names in its list now).
    pub fn drive_line(items: usize, line: &DriveLine) -> String {
        let names = super::names(items);
        match line {
            DriveLine::Loading => "Loading\u{2026}".to_owned(),
            DriveLine::Reading(read) if items == 0 => format!(
                "Reading\u{2026} {} so far",
                super::names(usize::try_from(*read).unwrap_or(usize::MAX))
            ),
            DriveLine::Reading(_) => format!("{names} \u{b7} reading again\u{2026}"),
            DriveLine::Current => format!("{names} \u{b7} up to date"),
            DriveLine::CatchingUp => format!("{names} \u{b7} catching up"),
            DriveLine::Trouble(why) if items == 0 => format!("Couldn't be read: {why}"),
            DriveLine::Trouble(why) => format!("{names} \u{b7} {why}"),
        }
    }
}
