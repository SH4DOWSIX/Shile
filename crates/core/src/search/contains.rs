//! Whether a name holds a typed word, ignoring case and accents, and where.
//!
//! Shile's own rather than nucleo's substring match (which does the "similar" names): nucleo 0.3.1
//! misses words at the very end of a name with any non-ASCII letter (`menü` in `das menü`) and
//! words starting with two or more characters that aren't letters (`2026-report` in
//! `2026-report.pdf`).
//!
//! Letters are compared as drawn: an accent written as a character of its own, or an emoji joined
//! from several, belongs to its letter. Case never matters; accents only when the word has some
//! (`cafe` finds `Café`, `café` doesn't find `cafe`).

use std::ops::Range;

use memchr::memchr2_iter;
use nucleo_matcher::chars::{normalize, to_lower_case};
use unicode_segmentation::UnicodeSegmentation as _;

/// A typed word to look for.
#[derive(Clone, Debug)]
pub(super) struct Word {
    /// Its letters, lowercase.
    letters: Vec<char>,
    /// The same in bytes, when they're all ASCII.
    ascii: Option<Vec<u8>>,
    /// Whether names are compared without their accents (the word has none).
    plain: bool,
}

/// A letter as compared: its first character, without its accent if `plain`, lowercase.
fn folded(letter: &str, plain: bool) -> Option<char> {
    // An accent that can be part of the letter is, so `e` + accent and `é` are the same.
    let mut chars = letter.chars();
    let first = chars.next()?;
    let first = match chars.next() {
        Some(mark) if !plain => composed(first, mark),
        _ => first,
    };
    Some(to_lower_case(if plain { normalize(first) } else { first }))
}

/// The one character for `letter` with the accent `mark` after it, for the accents of Western
/// European languages; `letter` itself for any other.
fn composed(letter: char, mark: char) -> char {
    let (from, to) = match mark {
        '\u{300}' => ("aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        '\u{301}' => ("aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
        '\u{302}' => ("aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        '\u{303}' => ("anoANO", "ãñõÃÑÕ"),
        '\u{308}' => ("aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        '\u{30A}' => ("aA", "åÅ"),
        '\u{327}' => ("cC", "çÇ"),
        _ => return letter,
    };
    from.chars()
        .zip(to.chars())
        .find_map(|(f, t)| (f == letter).then_some(t))
        .unwrap_or(letter)
}

impl Word {
    pub(super) fn new(text: &str) -> Self {
        let letters: Vec<char> = text
            .graphemes(true)
            .filter_map(|letter| folded(letter, false))
            .collect();
        Self {
            ascii: letters
                .iter()
                .map(|c| c.is_ascii().then_some(*c as u8))
                .collect(),
            plain: letters.iter().all(|&c| normalize(c) == c),
            letters,
        }
    }

    /// Whether `name` holds it. `letters` is working memory.
    pub(super) fn is_in(&self, name: &str, letters: &mut Vec<char>) -> bool {
        if name.is_ascii() {
            return self.in_ascii(name.as_bytes(), |_| true).is_some();
        }
        self.fold(name, letters);
        self.in_letters(letters, |_| true).is_some()
    }

    /// Where `name` holds it, counted in letters as drawn: at the start of a word if it can be,
    /// else the first place.
    fn find(&self, name: &str, letters: &mut Vec<char>) -> Option<Range<usize>> {
        let at = if name.is_ascii() {
            let name = name.as_bytes();
            let starts = |at: usize| at == 0 || !name[at - 1].is_ascii_alphanumeric();
            self.in_ascii(name, starts)
                .or_else(|| self.in_ascii(name, |_| true))
        } else {
            self.fold(name, letters);
            let starts = |at: usize| at == 0 || !letters[at - 1].is_alphanumeric();
            self.in_letters(letters, starts)
                .or_else(|| self.in_letters(letters, |_| true))
        }?;
        Some(at..at + self.letters.len())
    }

    fn fold(&self, name: &str, letters: &mut Vec<char>) {
        letters.clear();
        letters.extend(name.graphemes(true).filter_map(|l| folded(l, self.plain)));
    }

    /// The first place in an ASCII `name` that `fits`.
    fn in_ascii(&self, name: &[u8], fits: impl Fn(usize) -> bool) -> Option<usize> {
        let word = self.ascii.as_deref()?;
        let Some(&first) = word.first() else {
            return Some(0);
        };
        // Past the last place it would still fit, there's nothing to look at.
        let places = name.len().checked_sub(word.len())? + 1;
        memchr2_iter(first, first.to_ascii_uppercase(), &name[..places])
            .find(|&at| name[at..at + word.len()].eq_ignore_ascii_case(word) && fits(at))
    }

    /// The first place in `letters` that `fits`.
    fn in_letters(&self, letters: &[char], fits: impl Fn(usize) -> bool) -> Option<usize> {
        if self.letters.is_empty() {
            return Some(0);
        }
        letters
            .windows(self.letters.len())
            .enumerate()
            .find_map(|(at, place)| (place == self.letters && fits(at)).then_some(at))
    }
}

/// Which characters of `name` (counted in `char`s, in order) hold `words`; empty unless it holds
/// them all.
pub(super) fn positions(words: &[Word], name: &str, letters: &mut Vec<char>) -> Vec<usize> {
    let mut places = Vec::with_capacity(words.len());
    for word in words {
        let Some(place) = word.find(name, letters) else {
            return Vec::new();
        };
        places.push(place);
    }
    let mut found = Vec::new();
    let mut first_char = 0;
    for (n, letter) in name.graphemes(true).enumerate() {
        let next = first_char + letter.chars().count();
        if places.iter().any(|place| place.contains(&n)) {
            found.extend(first_char..next);
        }
        first_char = next;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(name: &str, word: &str) -> bool {
        let found = Word::new(word).is_in(name, &mut Vec::new());
        let places = positions(&[Word::new(word)], name, &mut Vec::new());
        assert_eq!(found, !places.is_empty(), "{word} in {name}");
        found
    }

    /// What nucleo's substring match misses.
    #[test]
    fn words_are_found_wherever_they_are() {
        for (name, word) in [
            ("das menü", "menü"),
            ("das menü", "menu"),
            ("Überplan", "plan"),
            ("année", "née"),
            ("2026-report.pdf", "2026-report"),
            ("2026-Report.pdf", "2026-report"),
            ("file 12AB", "12ab"),
            ("Invoice 10.PDF", "10.pdf"),
            ("a", "a"),
            ("é", "é"),
        ] {
            assert!(holds(name, word), "{word} in {name}");
        }
    }

    /// Every piece of a name is found in it, whatever the case.
    #[test]
    fn every_piece_of_a_name_is_found() {
        for name in [
            "2026-Report (1).PDF",
            "é 12-Überplan.Ñandú",
            "Пример 10.txt",
        ] {
            let chars: Vec<char> = name.chars().collect();
            for from in 0..chars.len() {
                for to in from + 1..=chars.len() {
                    let piece: String = chars[from..to].iter().collect();
                    assert!(holds(name, &piece), "{piece} in {name}");
                    assert!(holds(name, &piece.to_lowercase()), "{piece} in {name}");
                    assert!(holds(name, &piece.to_uppercase()), "{piece} in {name}");
                }
            }
        }
    }

    #[test]
    fn other_words_are_not_found() {
        assert!(!holds("report.pdf", "reports"));
        assert!(!holds("rep", "report"));
        assert!(!holds("é rep", "report"));
        assert!(!holds("", "a"));
    }

    #[test]
    fn accents_matter_only_when_typed() {
        assert!(holds("Café.txt", "cafe"));
        assert!(holds("Cafe\u{301}.txt", "cafe"));
        assert!(holds("Cafe\u{301}.txt", "café"));
        assert!(holds("Café.txt", "cafe\u{301}"));
        assert!(!holds("cafe.txt", "café"));
        assert!(!holds("é cafe.txt", "café"));
    }

    #[test]
    fn the_start_of_a_word_is_preferred() {
        let at = |name: &str| positions(&[Word::new("art")], name, &mut Vec::new());
        assert_eq!(at("party art"), [6, 7, 8]);
        assert_eq!(at("é party art"), [8, 9, 10]);
        assert_eq!(at("party"), [1, 2, 3]);
    }
}
