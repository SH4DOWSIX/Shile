//! Looking for the `content:` words in a file's text, line by line (Phase 5 task 6).
//!
//! A [`Finder`] is fed a file's lines as a reader gives them; once every word has turned up
//! (anywhere in the file, not necessarily on one line) it says so and reading stops. Case and
//! accents don't matter, as in names: `cafe` finds "Café", while `café` finds only "café". A
//! phrase (`content:"due date"`) also matches across a line break and any run of spaces.
//!
//! The line holding the most of the words becomes the [`Snippet`] shown under the file's name:
//! tidied (runs of spaces made one), cut around the first word found, with where the words are.

use std::ops::Range;

use nucleo_matcher::chars::{normalize, to_lower_case};
use serde::{Deserialize, Serialize};

/// The most characters of a line a snippet holds.
pub const SNIPPET_CHARS: usize = 200;
/// How many characters a snippet keeps before the first word found, so the word is in sight even
/// in a narrow column.
const SNIPPET_BEFORE: usize = 24;

/// How a piece of text follows the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// A new line (or paragraph, or cell).
    Line,
    /// The same line going on (a very long one read in pieces).
    Same,
}

/// The line shown under a file found by its contents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub text: String,
    /// Where the words are in `text`, in bytes, in order, never overlapping.
    pub hits: Vec<Range<usize>>,
}

impl Snippet {
    /// Whether the hits are in order and can be cut out of the text (one that came from a helper
    /// process is checked before it's drawn).
    pub fn is_sound(&self) -> bool {
        let mut at = 0;
        self.hits.iter().all(|hit| {
            let fits =
                hit.start >= at && hit.start < hit.end && self.text.get(hit.clone()).is_some();
            at = hit.end;
            fits
        })
    }
}

/// One word or phrase looked for.
#[derive(Clone, Debug)]
struct Word {
    /// Lowercase, spaces made single, without accents unless `accents`.
    text: String,
    /// Typed with accents, so only text with the same ones matches.
    accents: bool,
    found: bool,
}

/// Looks for words in one file's text.
#[derive(Debug)]
pub struct Finder {
    words: Vec<Word>,
    /// The longest word, in characters.
    longest: usize,
    /// Some word holds a space, so it can match across a line break.
    phrases: bool,
    /// The line so far that held the most words, and how many.
    best: Option<(usize, Snippet)>,
    /// The end of the previous piece (enough for a word started there).
    tail: String,
    /// Working memory: the line in lowercase, and without accents too.
    lower: String,
    bare: String,
}

/// Lowercase with spaces made single: what's compared. One character in gives one out, except
/// that runs of spaces shrink.
fn fold_into(out: &mut String, text: &str, accents: bool) {
    out.clear();
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
            continue;
        }
        space = false;
        let c = if accents { c } else { normalize(c) };
        out.push(to_lower_case(c));
    }
}

/// The last `count` characters of `text`.
fn last_chars(text: &str, count: usize) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take(count)
        .last()
        .map_or(text.len(), |(at, _)| at);
    &text[start..]
}

/// The first `count` characters of `text`.
fn first_chars(text: &str, count: usize) -> &str {
    let end = text
        .char_indices()
        .nth(count)
        .map_or(text.len(), |(at, _)| at);
    &text[..end]
}

impl Finder {
    /// A finder for `words` (the `content:` words of a query), all of which must turn up.
    pub fn new(words: &[String]) -> Self {
        let words: Vec<Word> = words
            .iter()
            .map(|word| {
                let word = word.trim();
                let accents = word.chars().any(|c| normalize(c) != c);
                let mut text = String::new();
                fold_into(&mut text, word, accents);
                Word {
                    text,
                    accents,
                    found: false,
                }
            })
            .filter(|w| !w.text.is_empty())
            .collect();
        Self {
            longest: words
                .iter()
                .map(|w| w.text.chars().count())
                .max()
                .unwrap_or(0),
            phrases: words.iter().any(|w| w.text.contains(' ')),
            words,
            best: None,
            tail: String::new(),
            lower: String::new(),
            bare: String::new(),
        }
    }

    /// Takes the next piece of the file's text. `true` once every word has been found: the rest
    /// of the file needn't be read.
    pub fn feed(&mut self, text: &str, join: Join) -> bool {
        let here = self.look(text);
        let mut across = 0;
        // A word begun at the end of the previous piece and finished in this one.
        if !self.tail.is_empty() && (self.phrases || join == Join::Same) && !self.all_found() {
            let mut seam = std::mem::take(&mut self.tail);
            if join == Join::Line {
                seam.push(' ');
            }
            seam.push_str(first_chars(text, SNIPPET_CHARS));
            across = self.look(&seam);
            if across > 0 {
                self.keep_best(across, &seam);
            }
        }
        if here > 0 && here >= across {
            self.keep_best(here, text);
        }
        self.tail.clear();
        // With some room for spaces that count once.
        self.tail.push_str(last_chars(text, self.longest * 2));
        self.all_found()
    }

    /// The snippet, if every word was found.
    pub fn finish(self) -> Option<Snippet> {
        if !self.all_found() {
            return None;
        }
        Some(self.best.map(|(_, snippet)| snippet).unwrap_or_default())
    }

    fn all_found(&self) -> bool {
        self.words.iter().all(|w| w.found)
    }

    /// How many of the words `text` holds, marking them found.
    fn look(&mut self, text: &str) -> usize {
        if text.is_ascii() && !self.phrases {
            // Plain text, the usual case: no accents to take off, spaces don't matter.
            self.lower.clear();
            self.lower.push_str(text);
            self.lower.make_ascii_lowercase();
            self.bare.clear();
        } else {
            fold_into(&mut self.lower, text, true);
            if text.is_ascii() {
                self.bare.clear();
            } else {
                fold_into(&mut self.bare, text, false);
            }
        }
        let mut count = 0;
        for word in &mut self.words {
            let within = if word.accents || self.bare.is_empty() {
                &self.lower
            } else {
                &self.bare
            };
            if within.contains(word.text.as_str()) {
                word.found = true;
                count += 1;
            }
        }
        count
    }

    fn keep_best(&mut self, count: usize, line: &str) {
        if self.best.as_ref().is_none_or(|(best, _)| count > *best) {
            self.best = Some((count, snippet(line, &self.words)));
        }
    }
}

/// `line` tidied for showing, cut around the first word in it, with where the words are.
fn snippet(line: &str, words: &[Word]) -> Snippet {
    // Tidy characters, and the same ones as they're compared: side by side, one for one.
    let mut shown: Vec<char> = Vec::new();
    for c in line.trim().chars() {
        if c.is_whitespace() {
            if shown.last() != Some(&' ') {
                shown.push(' ');
            }
        } else if !c.is_control() {
            shown.push(c);
        }
    }
    let lower: Vec<char> = shown.iter().map(|&c| to_lower_case(c)).collect();
    let bare: Vec<char> = shown.iter().map(|&c| to_lower_case(normalize(c))).collect();
    let mut marked = vec![false; shown.len()];
    for word in words {
        let letters: Vec<char> = word.text.chars().collect();
        let within = if word.accents { &lower } else { &bare };
        for at in 0..(within.len() + 1).saturating_sub(letters.len()) {
            if within[at..at + letters.len()] == letters[..] {
                marked[at..at + letters.len()].fill(true);
            }
        }
    }
    let first = marked.iter().position(|&m| m).unwrap_or(0);
    // From a little before the first word found, at the start of a word if there is one.
    let start = match first.saturating_sub(SNIPPET_BEFORE) {
        0 => 0,
        about => (about..first)
            .find(|&at| shown[at - 1] == ' ')
            .unwrap_or(about),
    };
    let end = shown.len().min(start + SNIPPET_CHARS);
    let mut text = String::new();
    let mut hits: Vec<Range<usize>> = Vec::new();
    if start > 0 {
        text.push('…');
    }
    for at in start..end {
        let from = text.len();
        text.push(shown[at]);
        if marked[at] {
            match hits.last_mut() {
                Some(hit) if hit.end == from => hit.end = text.len(),
                _ => hits.push(from..text.len()),
            }
        }
    }
    if end < shown.len() {
        text.push('…');
    }
    Snippet { text, hits }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // a list of one range is what's meant
mod tests {
    use super::*;

    fn finder(words: &[&str]) -> Finder {
        Finder::new(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>())
    }

    fn find(words: &[&str], lines: &[&str]) -> Option<Snippet> {
        let mut finder = finder(words);
        for line in lines {
            if finder.feed(line, Join::Line) {
                break;
            }
        }
        finder.finish()
    }

    /// The words marked in a snippet.
    fn marked(s: &Snippet) -> Vec<&str> {
        s.hits.iter().map(|h| &s.text[h.clone()]).collect()
    }

    #[test]
    fn finds_words_whatever_their_case_and_accents() {
        let s = find(&["budget"], &["first", "  The BUDGET\tfor 2026 "]).expect("found");
        assert_eq!(s.text, "The BUDGET for 2026");
        assert_eq!(marked(&s), ["BUDGET"]);
        assert_eq!(
            marked(&find(&["cafe"], &["au Café noir"]).expect("found")),
            ["Café"]
        );
        assert_eq!(
            find(&["café"], &["au cafe noir"]),
            None,
            "typed with accents"
        );
        assert!(find(&["café"], &["au CAFÉ noir"]).is_some());
        assert!(find(&["привет"], &["Привет, мир"]).is_some());
        assert_eq!(find(&["budget"], &["nothing here"]), None);
    }

    #[test]
    fn every_word_must_turn_up_and_the_fullest_line_is_shown() {
        assert_eq!(find(&["alpha", "beta"], &["alpha only"]), None);
        let s = find(
            &["alpha", "beta"],
            &["alpha first", "then beta", "beta alpha"],
        )
        .expect("found");
        // Both were there by the second line: reading stopped.
        assert_eq!(s.text, "alpha first");
        let s = find(&["a1", "b1", "c1"], &["a1", "a1 and b1", "c1"]).expect("found");
        assert_eq!(s.text, "a1 and b1");
        assert_eq!(marked(&s), ["a1", "b1"]);
    }

    #[test]
    fn phrases_match_across_spaces_and_line_breaks() {
        assert!(find(&["due date"], &["the due \t  date"]).is_some());
        let s = find(&["due date"], &["pay before the due", "date shown"]).expect("found");
        assert_eq!(marked(&s), ["due date"]);
        assert_eq!(find(&["due date"], &["due", "", "soon date"]), None);
        // A single word never matches across a line break.
        assert_eq!(find(&["duedate"], &["due", "date"]), None);
        // The line alone is shown when it holds the phrase itself.
        let s = find(&["due date"], &["before", "the due date"]).expect("found");
        assert_eq!(s.text, "the due date");
    }

    #[test]
    fn a_word_cut_by_reading_a_long_line_in_pieces_is_found() {
        let mut f = finder(&["needle"]);
        assert!(!f.feed("xxxxnee", Join::Line));
        assert!(f.feed("dlexxxx", Join::Same));
        assert_eq!(marked(&f.finish().expect("found")), ["needle"]);
    }

    #[test]
    fn long_lines_are_cut_around_the_word() {
        let line = format!("{}needle {}", "é".repeat(500), "y".repeat(500));
        let s = find(&["needle"], &[&line]).expect("found");
        assert!(s.text.starts_with('…') && s.text.ends_with('…'));
        assert_eq!(s.text.chars().count(), SNIPPET_CHARS + 2);
        assert_eq!(marked(&s), ["needle"]);
        assert!(s.is_sound());
        // Cut at a word's start where there is one.
        let s = find(
            &["needle"],
            &["some words before the sought after needle here"],
        );
        assert_eq!(
            s.expect("found").text,
            "…before the sought after needle here"
        );
    }

    #[test]
    fn unsound_snippets_are_noticed() {
        let bad = |hits: Vec<Range<usize>>| Snippet {
            text: "é ab".to_owned(),
            hits,
        };
        assert!(bad(vec![0..2, 3..5]).is_sound());
        for hits in [vec![0..1], vec![3..9], vec![3..5, 0..2]] {
            assert!(!bad(hits.clone()).is_sound(), "{hits:?}");
        }
    }
}
