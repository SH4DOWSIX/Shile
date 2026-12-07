//! Ranking a short list of things against what the user typed, best match first (the command
//! palette, Phase 2 task 11).
//!
//! Matching follows the filter box's rules ([`crate::filter`]): fuzzy (letters in order, gaps
//! allowed), ignoring case and accents, spaces meaning "and", and the same `'exact ^start end$
//! !not` markers. Unlike the filter, which keeps a folder's own order, this puts the closest
//! matches first, and things whose shown name matches before those found only through other
//! words (a folder's path, another word for a command); of equal matches, the shorter name comes
//! first, then the original order.
//! It also says which letters of the name matched, so they can be highlighted.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// Something to rank: its name (what's shown, and what matters most) and other words that also
/// find it.
#[derive(Clone, Copy, Debug)]
pub struct Candidate<'a> {
    pub name: &'a str,
    pub extra: &'a str,
}

/// One candidate that matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked {
    /// Its position in the list given to [`rank`].
    pub index: usize,
    /// Which characters of its name matched (counted in `char`s, not bytes), in order, without
    /// repeats. Empty when nothing was typed or only its other words matched.
    pub positions: Vec<usize>,
}

/// The candidates matching `query`, best first. A blank query matches everything, in the order
/// given.
pub fn rank(query: &str, candidates: &[Candidate<'_>]) -> Vec<Ranked> {
    if query.trim().is_empty() {
        return (0..candidates.len())
            .map(|index| Ranked {
                index,
                positions: Vec::new(),
            })
            .collect();
    }
    let mut scorer = Scorer::new(query);
    // (found only through other words, score, what matched)
    let mut scored: Vec<(bool, u32, Ranked)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(index, candidate)| {
            if let Some((score, positions)) = scorer.score(candidate.name) {
                return Some((false, score, Ranked { index, positions }));
            }
            if candidate.extra.trim().is_empty() {
                return None;
            }
            let whole = format!("{} {}", candidate.name, candidate.extra);
            let (score, mut positions) = scorer.score(&whole)?;
            // Only letters inside the name are shown highlighted.
            let name_len = candidate.name.chars().count();
            positions.retain(|&p| p < name_len);
            Some((true, score, Ranked { index, positions }))
        })
        .collect();
    // Equal matches: the shorter name is the closer one ("New tab" before "Open … in a new
    // tab"); after that, the order given (the sort is stable).
    scored.sort_by_key(|(extra_only, score, ranked)| {
        let name_len = candidates[ranked.index].name.chars().count();
        (*extra_only, std::cmp::Reverse(*score), name_len)
    });
    scored.into_iter().map(|(_, _, ranked)| ranked).collect()
}

/// The parsed query and the matcher's working memory, reused across candidates.
struct Scorer {
    pattern: Pattern,
    matcher: Matcher,
    chars: Vec<char>,
    indices: Vec<u32>,
}

impl Scorer {
    fn new(query: &str) -> Self {
        Self {
            pattern: Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart),
            matcher: Matcher::new(Config::DEFAULT),
            chars: Vec::new(),
            indices: Vec::new(),
        }
    }

    /// How well `text` matches, and which characters matched; `None` if it doesn't.
    fn score(&mut self, text: &str) -> Option<(u32, Vec<usize>)> {
        self.indices.clear();
        let haystack = Utf32Str::new(text, &mut self.chars);
        let score = self
            .pattern
            .indices(haystack, &mut self.matcher, &mut self.indices)?;
        let mut positions: Vec<usize> = self.indices.iter().map(|&i| i as usize).collect();
        positions.sort_unstable();
        positions.dedup();
        Some((score, positions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(names: &[&'static str]) -> Vec<Candidate<'static>> {
        names
            .iter()
            .map(|name| Candidate { name, extra: "" })
            .collect()
    }

    fn order(query: &str, names: &[&'static str]) -> Vec<String> {
        rank(query, &plain(names))
            .into_iter()
            .map(|r| names[r.index].to_owned())
            .collect()
    }

    #[test]
    fn blank_keeps_everything_in_order() {
        let names = ["New tab", "Close tab", "Go back"];
        assert_eq!(order("", &names), names);
        assert_eq!(order("   ", &names), names);
        assert!(
            rank("", &plain(&names))
                .iter()
                .all(|r| r.positions.is_empty())
        );
    }

    #[test]
    fn closest_match_comes_first() {
        let names = [
            "Show or hide hidden items",
            "Go back",
            "Reopen closed tab",
            "Go back home",
        ];
        assert_eq!(order("back", &names), ["Go back", "Go back home"]);
        // A word start beats letters scattered through another name.
        let names = ["Switch side", "Split the window"];
        assert_eq!(order("split", &names)[0], "Split the window");
    }

    #[test]
    fn of_equal_matches_the_shorter_name_wins() {
        let names = ["Open the selected folder in a new tab", "New tab"];
        assert_eq!(order("new tab", &names)[0], "New tab");
    }

    #[test]
    fn equal_matches_keep_their_order() {
        let names = ["b tab", "a tab", "c tab"];
        assert_eq!(order("tab", &names), names);
    }

    #[test]
    fn same_rules_as_the_filter_box() {
        let names = ["Open settings", "Sidebar settings", "Café"];
        assert_eq!(order("SETT side", &names), ["Sidebar settings"]);
        assert_eq!(order("^open", &names), ["Open settings"]);
        assert_eq!(order("!sidebar sett", &names), ["Open settings"]);
        assert_eq!(order("cafe", &names), ["Café"]);
        assert!(order("xyz", &names).is_empty());
    }

    #[test]
    fn positions_count_characters_in_order() {
        let ranked = rank("tab", &plain(&["New tab"]));
        assert_eq!(ranked[0].positions, [4, 5, 6]);
        // Characters, not bytes: "é" is two bytes but one position.
        let ranked = rank("fo", &plain(&["Café folder"]));
        assert_eq!(ranked[0].positions, [5, 6]);
    }

    #[test]
    fn names_come_before_other_words() {
        let candidates = [
            Candidate {
                name: "Sidebar settings",
                extra: "drives windows",
            },
            Candidate {
                name: "Downloads",
                extra: r"C:\Users\me\Downloads",
            },
            Candidate {
                name: "Projects",
                extra: r"D:\Projects",
            },
        ];
        let ranked = rank("dow", &candidates);
        let names: Vec<&str> = ranked.iter().map(|r| candidates[r.index].name).collect();
        assert_eq!(names, ["Downloads", "Sidebar settings"]);
        // Found through its other words: nothing in the name to highlight.
        assert!(ranked[1].positions.is_empty());
        // Words can be split between the name and the other words.
        let ranked = rank("sidebar windows", &candidates);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].positions, (0..7).collect::<Vec<_>>());
    }
}
