use super::*;

fn at(year: i32, month: u8, day: u8) -> LocalTime {
    LocalTime {
        year,
        month,
        day,
        hour: 12,
        minute: 0,
    }
}

/// Sunday 6 December 2026, noon.
fn now() -> LocalTime {
    at(2026, 12, 6)
}

struct Item {
    name: &'static str,
    folder: &'static str,
    is_dir: bool,
    size: Option<u64>,
    modified: Option<LocalTime>,
}

fn file(name: &'static str, folder: &'static str, size: u64, modified: LocalTime) -> Item {
    Item {
        name,
        folder,
        is_dir: false,
        size: Some(size),
        modified: Some(modified),
    }
}

fn dir(name: &'static str, folder: &'static str, modified: LocalTime) -> Item {
    Item {
        name,
        folder,
        is_dir: true,
        size: None,
        modified: Some(modified),
    }
}

impl Item {
    fn facts(&self) -> Facts<'_> {
        Facts {
            name: self.name,
            folder: self.folder,
            is_dir: self.is_dir,
            size: self.size,
            modified: self.modified,
        }
    }
}

const DOCS: &str = r"C:\Users\Sam\Documents";
const Q3: &str = r"C:\Users\Sam\Documents\Work\Q3";

fn items() -> Vec<Item> {
    vec![
        dir("Reports", DOCS, at(2026, 12, 6)),
        file("report-2026.pdf", DOCS, 1_258_291, at(2026, 12, 3)),
        file("Quarterly report.docx", Q3, 253_952, at(2026, 11, 24)),
        file("report-cover.png", Q3, 2_516_582, at(2026, 11, 24)),
        file("repo-port-notes.txt", DOCS, 2_048, at(2026, 12, 1)),
        file("Café menu.pdf", DOCS, 90_000, at(2025, 6, 1)),
        file("empty.txt", DOCS, 0, at(2026, 12, 6)),
        Item {
            name: "undated.pdf",
            folder: DOCS,
            is_dir: false,
            size: None,
            modified: None,
        },
    ]
}

/// The names found as typed, and those found as similar (when asked for), in list order.
fn search(text: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    let query = Query::parse(text);
    let mut m = ItemMatcher::new(&query, now());
    let (mut typed, mut similar) = (Vec::new(), Vec::new());
    for item in items() {
        match m.check(&item.facts(), true) {
            Some(Found::AsTyped) => typed.push(item.name),
            Some(Found::Similar) => similar.push(item.name),
            None => {}
        }
    }
    (typed, similar)
}

fn typed(text: &str) -> Vec<&'static str> {
    search(text).0
}

#[test]
fn names_as_typed_ignore_case_and_accents() {
    assert_eq!(
        typed("REPORT"),
        [
            "Reports",
            "report-2026.pdf",
            "Quarterly report.docx",
            "report-cover.png"
        ]
    );
    assert_eq!(typed("cafe"), ["Café menu.pdf"]);
    // Every word must be there.
    assert_eq!(typed("report pdf"), ["report-2026.pdf"]);
}

#[test]
fn near_misses_are_similar_not_typed() {
    let (typed, similar) = search("report");
    assert!(!typed.contains(&"repo-port-notes.txt"));
    assert_eq!(similar, ["repo-port-notes.txt"]);
    // Nothing as typed: the fuzzy ones are all similar.
    let (typed, similar) = search("rprt");
    assert!(typed.is_empty());
    assert!(similar.contains(&"report-2026.pdf") && similar.contains(&"repo-port-notes.txt"));
}

#[test]
fn similar_is_only_looked_for_when_asked() {
    let query = Query::parse("rprt");
    let mut m = ItemMatcher::new(&query, now());
    let item = file("report.pdf", DOCS, 1, now());
    assert_eq!(m.check(&item.facts(), false), None);
    assert_eq!(m.check(&item.facts(), true), Some(Found::Similar));
}

#[test]
fn exact_words_are_never_similar() {
    let (typed, similar) = search("'rprt");
    assert!(typed.is_empty() && similar.is_empty());
    // An exact word next to a loose one: the exact one must still be there.
    let (_, similar) = search("'notes rprt");
    assert_eq!(similar, ["repo-port-notes.txt"]);
}

#[test]
fn folder_part_looks_in_the_folder_path() {
    assert_eq!(
        typed(r"q3\report"),
        ["Quarterly report.docx", "report-cover.png"]
    );
    assert_eq!(
        typed(r"work\q3\"),
        ["Quarterly report.docx", "report-cover.png"]
    );
    assert!(typed(r"music\report").is_empty());
    // Folder words are never fuzzy.
    assert!(search(r"wrk\report").1.is_empty());
}

#[test]
fn extension_and_type_filters() {
    assert_eq!(
        typed("*.pdf"),
        ["report-2026.pdf", "Café menu.pdf", "undated.pdf"]
    );
    assert_eq!(
        typed("report ext:PNG;docx"),
        ["Quarterly report.docx", "report-cover.png"]
    );
    assert_eq!(typed("type:image"), ["report-cover.png"]);
    assert_eq!(typed("report type:folder"), ["Reports"]);
    assert_eq!(
        typed("report type:image;folder"),
        ["Reports", "report-cover.png"]
    );
}

#[test]
fn files_or_folders_only() {
    assert_eq!(typed("report folder:"), ["Reports"]);
    assert_eq!(typed("reports file:").len(), 0);
}

#[test]
fn size_filters_list_files_only() {
    assert_eq!(
        typed("report size:>1mb"),
        ["report-2026.pdf", "report-cover.png"]
    );
    assert_eq!(typed("size:empty"), ["empty.txt"]);
    // Two sizes must both hold.
    assert_eq!(typed("size:>1mb size:<2mb"), ["report-2026.pdf"]);
    // Unknown size and folders never match.
    assert!(!typed("size:>=0").contains(&"undated.pdf"));
    assert!(!typed("size:>=0").contains(&"Reports"));
}

#[test]
fn date_filters() {
    assert_eq!(typed("dm:today"), ["Reports", "empty.txt"]);
    assert_eq!(
        typed("dm:7d"),
        [
            "Reports",
            "report-2026.pdf",
            "repo-port-notes.txt",
            "empty.txt"
        ]
    );
    assert_eq!(
        typed("report dm:2026-11"),
        ["Quarterly report.docx", "report-cover.png"]
    );
    assert_eq!(typed("dm:<2026"), ["Café menu.pdf"]);
    // No date never matches.
    assert!(!typed("dm:..2030").contains(&"undated.pdf"));
}

#[test]
fn content_filter_leaves_folders_out() {
    // The words inside are read later; here only folders are left out.
    assert_eq!(
        typed(r#"report content:"due date""#),
        [
            "report-2026.pdf",
            "Quarterly report.docx",
            "report-cover.png"
        ]
    );
}

#[test]
fn not_understood_filters_do_nothing() {
    assert_eq!(typed("report size:big"), typed("report"));
}

#[test]
fn a_name_with_no_extension() {
    let query = Query::parse("*.txt");
    let m = ItemMatcher::new(&query, now());
    assert!(!m.passes_filters(&file("README", DOCS, 1, now()).facts()));
    // A leading dot is part of the name, not an extension.
    assert!(!m.passes_filters(&file(".txt", DOCS, 1, now()).facts()));
    assert!(m.passes_filters(&file("a.TXT", DOCS, 1, now()).facts()));
}

#[test]
fn highlights_the_typed_letters() {
    let query = Query::parse("port 2026");
    let mut m = Highlighter::new(&query);
    assert_eq!(m.positions("report-2026.pdf"), [2, 3, 4, 5, 7, 8, 9, 10]);
    assert!(m.positions("notes.txt").is_empty());
    // Counted in characters, not bytes.
    let query = Query::parse("menu");
    let mut m = Highlighter::new(&query);
    assert_eq!(m.positions("Café menu.pdf"), [5, 6, 7, 8]);
    // An accent written as a character of its own (files from a Mac), alone and beside a letter
    // that isn't ASCII; an emoji joined from five characters.
    assert_eq!(m.positions("Cafe\u{301} menu.pdf"), [6, 7, 8, 9]);
    assert_eq!(m.positions("é Cafe\u{301} menu.pdf"), [8, 9, 10, 11]);
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    assert_eq!(m.positions(&format!("{family} menu.pdf")), [6, 7, 8, 9]);
    // The accent is highlighted with its letter.
    let mut m = Highlighter::new(&Query::parse("fe"));
    assert_eq!(m.positions("é Cafe\u{301}"), [4, 5, 6]);
}
