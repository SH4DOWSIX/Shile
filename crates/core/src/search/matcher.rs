//! Testing items against a [`Query`]: the filters, then the name.
//!
//! A name matches **as typed** when it holds every name word (ignoring case and accents:
//! `cafe` finds `Café.txt`). It is **similar** when it doesn't, but the words' letters appear in
//! it in order with gaps (`rprt` finds `report.pdf`; `'exact` words must still be there as
//! typed). Similar names go behind the "Similar results" row, so they are only looked for when
//! asked ([`ItemMatcher::check`]'s `similar_too`), which keeps the usual search cheap.
//!
//! `content:` isn't tested here: reading inside files is task 6's job, for the items that pass.

use nucleo_matcher::pattern::{Atom, AtomKind, CaseMatching, Normalization};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use super::contains::{self, Word};
use super::date::Window;
use super::query::{Only, Query};
use crate::format::LocalTime;

/// What's known about an item when it's tested.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    /// Its name, extension included.
    pub name: &'a str,
    /// The path of the folder holding it (for `folder\name`).
    pub folder: &'a str,
    pub is_dir: bool,
    /// Its size in bytes; `None` for folders and when unknown.
    pub size: Option<u64>,
    /// When it was last changed, in local time.
    pub modified: Option<LocalTime>,
}

impl Facts<'_> {
    /// The extension without the dot ("" for folders and names without one).
    fn extension(&self) -> &str {
        if self.is_dir {
            return "";
        }
        match self.name.rfind('.') {
            Some(dot) if dot > 0 => &self.name[dot + 1..],
            _ => "",
        }
    }
}

/// How an item matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// Its name holds every word as typed (or there are no words).
    AsTyped,
    /// Only near enough: shown under "Similar results".
    Similar,
}

/// Tests many items against one query, reusing its working memory.
pub struct ItemMatcher<'q> {
    query: &'q Query,
    windows: Vec<Window>,
    typed: Vec<Word>,
    /// For "similar": the `'exact` words, which must still be there as typed…
    exact: Vec<Word>,
    /// … and the others, whose letters may have gaps between them.
    loose: Vec<Atom>,
    folders: Vec<Word>,
    matcher: Matcher,
    chars: Vec<char>,
}

impl std::fmt::Debug for ItemMatcher<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemMatcher")
            .field("query", &self.query)
            .finish_non_exhaustive()
    }
}

fn loose(text: &str) -> Atom {
    Atom::new(
        text,
        CaseMatching::Ignore,
        Normalization::Smart,
        AtomKind::Fuzzy,
        false,
    )
}

impl<'q> ItemMatcher<'q> {
    /// A matcher for `query`, with dates seen from `now` (local time).
    pub fn new(query: &'q Query, now: LocalTime) -> Self {
        Self {
            query,
            windows: query.dates.iter().map(|d| d.window(now)).collect(),
            typed: query.names.iter().map(|w| Word::new(&w.text)).collect(),
            exact: query
                .names
                .iter()
                .filter(|w| w.exact)
                .map(|w| Word::new(&w.text))
                .collect(),
            loose: query
                .names
                .iter()
                .filter(|w| !w.exact)
                .map(|w| loose(&w.text))
                .collect(),
            folders: query.folders.iter().map(|f| Word::new(f)).collect(),
            matcher: Matcher::new(Config::DEFAULT),
            chars: Vec::new(),
        }
    }

    /// How `item` matches, or `None`. Similar names are only looked for when `similar_too`.
    pub fn check(&mut self, item: &Facts<'_>, similar_too: bool) -> Option<Found> {
        if !self.passes_filters(item) || !self.folder_matches(item.folder) {
            return None;
        }
        self.name_found(item.name, similar_too)
    }

    /// Whether the query has `folder\name` words, so [`Facts::folder`] is needed (the index
    /// puts a folder's path together only then).
    pub fn needs_folder(&self) -> bool {
        !self.folders.is_empty()
    }

    /// Whether the query has date words, so [`Facts::modified`] is needed.
    pub fn needs_dates(&self) -> bool {
        !self.windows.is_empty()
    }

    /// Whether `folder` (the path of the folder holding an item) holds every `folder\name`
    /// word's folder part.
    pub fn folder_matches(&mut self, folder: &str) -> bool {
        self.folders
            .iter()
            .all(|word| word.is_in(folder, &mut self.chars))
    }

    /// How `name` alone matches the name words, filters aside: as typed, similar (only looked
    /// for when `similar_too`), or not at all. The index asks once per distinct name.
    pub fn name_found(&mut self, name: &str, similar_too: bool) -> Option<Found> {
        if self.typed.is_empty() {
            return Some(Found::AsTyped);
        }
        if self
            .typed
            .iter()
            .all(|word| word.is_in(name, &mut self.chars))
        {
            return Some(Found::AsTyped);
        }
        if !similar_too
            || !self.query.can_be_similar()
            || !self
                .exact
                .iter()
                .all(|word| word.is_in(name, &mut self.chars))
        {
            return None;
        }
        let haystack = Utf32Str::new(name, &mut self.chars);
        self.loose
            .iter()
            .all(|a| a.score(haystack, &mut self.matcher).is_some())
            .then_some(Found::Similar)
    }

    /// The filters alone (everything but the name and `content:`).
    pub fn passes_filters(&self, item: &Facts<'_>) -> bool {
        let q = self.query;
        match q.only {
            Some(Only::Files) if item.is_dir => return false,
            Some(Only::Folders) if !item.is_dir => return false,
            _ => {}
        }
        let ext = item.extension();
        if !q.extensions.is_empty()
            && (item.is_dir || !q.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
        {
            return false;
        }
        if !q.types.is_empty() && !q.types.iter().any(|t| t.takes(item.is_dir, ext)) {
            return false;
        }
        if !q.sizes.is_empty() {
            // Folders have no size here (module docs of `size`).
            let Some(size) = item.size.filter(|_| !item.is_dir) else {
                return false;
            };
            if !q.sizes.iter().all(|r| r.accepts(size)) {
                return false;
            }
        }
        if !q.content.is_empty() && item.is_dir {
            return false;
        }
        self.windows.iter().all(|w| w.accepts(item.modified))
    }
}

/// Finds which letters of a name hold the typed words, to draw them highlighted. Unlike
/// [`ItemMatcher`] it owns what it needs, so the list can keep one while results are shown.
#[derive(Debug)]
pub struct Highlighter {
    typed: Vec<Word>,
    letters: Vec<char>,
}

impl Highlighter {
    /// A highlighter for `query`'s name words.
    pub fn new(query: &Query) -> Self {
        Self {
            typed: query.names.iter().map(|w| Word::new(&w.text)).collect(),
            letters: Vec::new(),
        }
    }

    /// Which characters of `name` (counted in `char`s) hold the typed words; empty when they
    /// aren't all there as typed (a near-miss) or nothing was typed.
    pub fn positions(&mut self, name: &str) -> Vec<usize> {
        contains::positions(&self.typed, name, &mut self.letters)
    }
}

#[cfg(test)]
#[path = "matcher_tests.rs"]
mod tests;
