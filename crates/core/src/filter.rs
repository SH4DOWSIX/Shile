//! Filter as you type (Phase 1 task 12): which items of the current folder match what the user typed
//! in the filter box.
//!
//! Matching is fuzzy (the letters must appear in order, not necessarily side by side: `invc` finds
//! `Invoice.pdf`), ignores case and accents, and treats spaces as "and": every word must match.
//! A few markers narrow a word, the same as in Helix and other tools built on the same matcher:
//! `'word` must appear as typed (no gaps), `^word` must start the name, `word$` must end it, and
//! `!word` excludes names containing it.
//!
//! Matches keep the folder's sort order, so the list just thins out as you type.

use std::sync::Arc;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::entry::Entry;

/// What the user typed, ready to test names against.
pub struct NameFilter {
    query: String,
    pattern: Pattern,
}

impl std::fmt::Debug for NameFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NameFilter")
            .field("query", &self.query)
            .finish_non_exhaustive()
    }
}

impl NameFilter {
    /// A filter for `query`, or `None` when it is blank (blank shows everything).
    pub fn new(query: &str) -> Option<Self> {
        if query.trim().is_empty() {
            return None;
        }
        Some(Self {
            query: query.to_owned(),
            pattern: Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart),
        })
    }

    /// The text the filter was made from.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The entries whose names match, in their original order.
    pub fn apply(&self, entries: &[Entry]) -> Arc<[Entry]> {
        let mut scratch = Scratch::new();
        entries
            .iter()
            .filter(|e| self.matches_with(&e.name, &mut scratch))
            .cloned()
            .collect()
    }

    /// A test for many names in a row, reusing its working memory between them.
    pub fn matcher(&self) -> impl FnMut(&str) -> bool + '_ {
        let mut scratch = Scratch::new();
        move |name| self.matches_with(name, &mut scratch)
    }

    /// Whether `name` matches.
    pub fn matches(&self, name: &str) -> bool {
        self.matches_with(name, &mut Scratch::new())
    }

    fn matches_with(&self, name: &str, scratch: &mut Scratch) -> bool {
        let haystack = Utf32Str::new(name, &mut scratch.chars);
        self.pattern.score(haystack, &mut scratch.matcher).is_some()
    }
}

/// Working memory reused across names, so filtering a big folder doesn't allocate per name.
struct Scratch {
    matcher: Matcher,
    chars: Vec<char>,
}

impl Scratch {
    fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            chars: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(filter: &str, all: &[&str]) -> Vec<String> {
        let entries: Vec<Entry> = all.iter().map(|n| Entry::file(*n, 1)).collect();
        let Some(filter) = NameFilter::new(filter) else {
            return all.iter().map(|n| (*n).to_owned()).collect();
        };
        filter
            .apply(&entries)
            .iter()
            .map(|e| e.name.clone())
            .collect()
    }

    #[test]
    fn blank_filter_is_none() {
        assert!(NameFilter::new("").is_none());
        assert!(NameFilter::new("   ").is_none());
        assert!(NameFilter::new(" a ").is_some());
    }

    #[test]
    fn fuzzy_in_order_and_ignoring_case() {
        let all = ["Invoice.pdf", "notes.txt", "INVENTORY.xlsx", "vacation.jpg"];
        assert_eq!(names("invc", &all), ["Invoice.pdf"]);
        assert_eq!(names("INV", &all), ["Invoice.pdf", "INVENTORY.xlsx"]);
        // Letters out of order don't match.
        assert_eq!(names("cvni", &all), Vec::<String>::new());
    }

    #[test]
    fn keeps_the_folder_order() {
        let all = ["b-report", "a-report", "report"];
        assert_eq!(names("report", &all), all);
    }

    #[test]
    fn every_word_must_match() {
        let all = ["holiday 2024.jpg", "holiday 2023.png", "work 2024.docx"];
        assert_eq!(names("2024 jpg", &all), ["holiday 2024.jpg"]);
    }

    #[test]
    fn markers_narrow_a_word() {
        let all = ["photo.jpg", "jpeg-notes.txt", "my.photo.png"];
        assert_eq!(names("^photo", &all), ["photo.jpg"]);
        assert_eq!(names("png$", &all), ["my.photo.png"]);
        assert_eq!(names("!photo", &all), ["jpeg-notes.txt"]);
        assert_eq!(names("'pg", &all), ["photo.jpg"]);
    }

    #[test]
    fn accents_and_unicode() {
        let all = ["Café menu.pdf", "Résumé.docx", "日本語.txt"];
        assert_eq!(names("cafe", &all), ["Café menu.pdf"]);
        assert_eq!(names("resume", &all), ["Résumé.docx"]);
        assert_eq!(names("日本", &all), ["日本語.txt"]);
    }

    #[test]
    fn ten_thousand_names_filter_quickly() {
        let entries: Vec<Entry> = (0..10_000)
            .map(|i| Entry::file(format!("document {i} final version.txt"), 1))
            .collect();
        let filter = NameFilter::new("doc 99 fin").unwrap();
        let start = std::time::Instant::now();
        let matched = filter.apply(&entries);
        // Generous so slow test machines pass; in practice this takes about a millisecond.
        assert!(start.elapsed() < std::time::Duration::from_millis(200));
        assert!(!matched.is_empty() && matched.len() < entries.len());
    }
}
