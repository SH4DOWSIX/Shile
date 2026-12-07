//! What changed in a version of Shile (Phase 7 task 7): `CHANGELOG.md`, and the same text as it comes
//! back from a newer version's GitHub page, as lines to show in Settings ▸ About.
//!
//! The text from GitHub is only ever shown as plain words: no links, pictures or other Markdown.

use crate::update::Version;

/// Every version's changes up to this one.
const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// The most that's shown: a page of changes, not a book.
const MAX_LINES: usize = 60;
const MAX_LETTERS: usize = 300;

/// One line about a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Heading(String),
    Point(String),
    Text(String),
}

/// What changed in `version`, if this Shile's own list says.
pub fn of(version: Version) -> Vec<Line> {
    read(section(CHANGELOG, version))
}

/// The part of `changelog` about `version`, without its heading.
fn section(changelog: &str, version: Version) -> &str {
    let heading = format!("## {version}");
    let mut start = None;
    let mut at = 0;
    for line in changelog.split_inclusive('\n') {
        match start {
            None if line.trim_end() == heading => start = Some(at + line.len()),
            Some(start) if line.starts_with("## ") => {
                return changelog.get(start..at).unwrap_or_default();
            }
            _ => {}
        }
        at += line.len();
    }
    start
        .and_then(|start| changelog.get(start..))
        .unwrap_or_default()
}

/// Reads a version's text.
pub fn read(text: &str) -> Vec<Line> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(MAX_LINES)
        .map(|line| {
            let heading = line.trim_start_matches('#');
            if heading.len() < line.len() && heading.starts_with(' ') {
                Line::Heading(words(heading))
            } else if let Some(point) = line.strip_prefix("- ").or(line.strip_prefix("* ")) {
                Line::Point(words(point))
            } else {
                Line::Text(words(line))
            }
        })
        .collect()
}

/// `text` without Markdown's bold and code marks and anything that isn't a visible letter, cut if
/// it's very long.
fn words(text: &str) -> String {
    let plain = text.trim().replace("**", "").replace('`', "");
    let mut letters = plain.chars().filter(|c| !c.is_control());
    let mut words: String = letters.by_ref().take(MAX_LETTERS).collect();
    if letters.next().is_some() {
        words.push('…');
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).expect("a version")
    }

    #[test]
    fn this_version_says_what_changed() {
        let lines = of(version(env!("CARGO_PKG_VERSION")));
        assert!(!lines.is_empty(), "add this version to CHANGELOG.md");
        assert!(lines.len() < MAX_LINES);
    }

    #[test]
    fn a_versions_part_ends_at_the_next() {
        let log = "# New\n\n## 0.2.0\r\n- b\n### More\n\n## 0.1.0\n- a\n";
        assert_eq!(
            read(section(log, version("0.2.0"))),
            [Line::Point("b".into()), Line::Heading("More".into())]
        );
        assert_eq!(
            read(section(log, version("0.1.0"))),
            [Line::Point("a".into())]
        );
        assert_eq!(section(log, version("0.3.0")), "");
    }

    #[test]
    fn text_from_elsewhere_stays_plain_and_short() {
        assert_eq!(
            read("* **Fast** `x`\r\n\r\n#tag\nhi\u{7}"),
            [
                Line::Point("Fast x".into()),
                Line::Text("#tag".into()),
                Line::Text("hi".into())
            ]
        );
        let long = read(&"é".repeat(MAX_LETTERS + 1));
        let Some(Line::Text(long)) = long.first() else {
            panic!("a line");
        };
        assert_eq!(long.chars().count(), MAX_LETTERS + 1);
        assert_eq!(read(&"a\n".repeat(500)).len(), MAX_LINES);
    }
}
