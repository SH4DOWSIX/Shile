//! Splitting search text into its words, and the filter buttons' edits to that text.
//!
//! A word runs to the next space, except inside double quotes: `content:"due date"` and
//! `"two words"` are one word each (an unclosed quote runs to the end). The filter buttons
//! (Phase 5 task 4) change the text itself, through [`choose`] and [`toggle`], so what's typed and
//! what's clicked are always the same thing.

/// One word of the search text, as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Word<'a> {
    /// The word, quotes included.
    pub text: &'a str,
}

/// The words of `text`, in order.
pub(crate) fn split(text: &str) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    let mut start: Option<usize> = None;
    let mut quoted = false;
    for (i, ch) in text.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        }
        if ch.is_whitespace() && !quoted {
            if let Some(s) = start.take() {
                words.push(Word { text: &text[s..i] });
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        words.push(Word { text: &text[s..] });
    }
    words
}

/// `text` without its double quotes.
pub(crate) fn unquote(text: &str) -> String {
    text.chars().filter(|&c| c != '"').collect()
}

/// A word's `prefix:` (lower case, without the colon) and what follows it, when it starts with
/// letters and a colon. `C:\Users` has the prefix `c`, which no filter uses, so it stays a name.
pub(crate) fn prefixed(word: &str) -> Option<(String, &str)> {
    let colon = word.find(':')?;
    let prefix = &word[..colon];
    if prefix.is_empty() || !prefix.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some((prefix.to_ascii_lowercase(), &word[colon + 1..]))
}

/// A row of filter buttons in the search panel; each row holds one choice at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterGroup {
    /// `type:` (pictures, documents…).
    Type,
    /// `dm:` (date modified).
    Modified,
    /// `size:`.
    Size,
    /// `file:` / `folder:` (files only or folders only).
    Kind,
}

impl FilterGroup {
    /// Whether `word` is one of this row's filters.
    fn owns(self, word: &str) -> bool {
        let Some((prefix, _)) = prefixed(word) else {
            return false;
        };
        match self {
            Self::Type => prefix == "type",
            Self::Modified => prefix == "dm" || prefix == "datemodified",
            Self::Size => prefix == "size",
            Self::Kind => matches!(prefix.as_str(), "file" | "files" | "folder" | "folders"),
        }
    }
}

/// The filter of `group` written in `text` (the last one, as typed), if any: which of the row's
/// buttons shows as chosen.
pub fn chosen(text: &str, group: FilterGroup) -> Option<String> {
    split(text)
        .into_iter()
        .rev()
        .find(|w| group.owns(w.text))
        .map(|w| w.text.to_owned())
}

/// `text` with `group`'s filters replaced by `word` (or taken out when `word` is `None`); every
/// other word stays as typed. Ends with a space when anything is left, so typing can go on.
pub fn choose(text: &str, group: FilterGroup, word: Option<&str>) -> String {
    let mut kept: Vec<&str> = split(text)
        .into_iter()
        .filter(|w| !group.owns(w.text))
        .map(|w| w.text)
        .collect();
    if let Some(word) = word.filter(|w| !w.trim().is_empty()) {
        kept.push(word.trim());
    }
    if kept.is_empty() {
        String::new()
    } else {
        let mut out = kept.join(" ");
        out.push(' ');
        out
    }
}

/// A filter button's click: chooses `word` for its row, or takes it out when it is already the
/// row's choice (letter case ignored).
pub fn toggle(text: &str, group: FilterGroup, word: &str) -> String {
    let already = chosen(text, group).is_some_and(|c| c.eq_ignore_ascii_case(word.trim()));
    choose(text, group, (!already).then_some(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str) -> Vec<&str> {
        split(text).into_iter().map(|w| w.text).collect()
    }

    #[test]
    fn splits_on_spaces_but_not_inside_quotes() {
        assert_eq!(texts("  report  2026 "), ["report", "2026"]);
        assert_eq!(
            texts(r#"report content:"due date" "two words""#),
            ["report", r#"content:"due date""#, r#""two words""#]
        );
        // An unclosed quote runs to the end.
        assert_eq!(texts(r#"a content:"due da"#), ["a", r#"content:"due da"#]);
        assert!(texts("   ").is_empty());
    }

    #[test]
    fn unquotes() {
        assert_eq!(unquote(r#""due date""#), "due date");
        assert_eq!(unquote("plain"), "plain");
    }

    #[test]
    fn prefixes_are_letters_then_a_colon() {
        assert_eq!(prefixed("Size:>1mb"), Some(("size".to_owned(), ">1mb")));
        assert_eq!(prefixed("file:"), Some(("file".to_owned(), "")));
        assert_eq!(prefixed("report"), None);
        assert_eq!(prefixed(":x"), None);
        assert_eq!(prefixed("a1:x"), None);
        // A drive letter looks like a prefix; no filter is called "c".
        assert_eq!(prefixed(r"C:\Users"), Some(("c".to_owned(), r"\Users")));
    }

    #[test]
    fn chosen_finds_the_rows_filter() {
        let text = "report type:image size:>1mb";
        assert_eq!(
            chosen(text, FilterGroup::Type).as_deref(),
            Some("type:image")
        );
        assert_eq!(
            chosen(text, FilterGroup::Size).as_deref(),
            Some("size:>1mb")
        );
        assert_eq!(chosen(text, FilterGroup::Modified), None);
        assert_eq!(
            chosen("folders:", FilterGroup::Kind).as_deref(),
            Some("folders:")
        );
        assert_eq!(
            chosen("DM:today", FilterGroup::Modified).as_deref(),
            Some("DM:today")
        );
    }

    #[test]
    fn choose_replaces_and_keeps_the_rest() {
        assert_eq!(
            choose("report", FilterGroup::Type, Some("type:image")),
            "report type:image "
        );
        assert_eq!(
            choose(
                "report type:video 2026",
                FilterGroup::Type,
                Some("type:image")
            ),
            "report 2026 type:image "
        );
        assert_eq!(
            choose("report type:video", FilterGroup::Type, None),
            "report "
        );
        assert_eq!(choose("type:video", FilterGroup::Type, None), "");
        assert_eq!(
            choose("", FilterGroup::Size, Some("size:>1mb")),
            "size:>1mb "
        );
        // Quoted words survive as typed.
        assert_eq!(
            choose(
                r#"content:"due date""#,
                FilterGroup::Modified,
                Some("dm:7d")
            ),
            r#"content:"due date" dm:7d "#
        );
    }

    #[test]
    fn toggle_takes_out_a_second_click() {
        let once = toggle("report", FilterGroup::Modified, "dm:7d");
        assert_eq!(once, "report dm:7d ");
        assert_eq!(toggle(&once, FilterGroup::Modified, "dm:7d"), "report ");
        // Another button in the same row swaps.
        assert_eq!(
            toggle(&once, FilterGroup::Modified, "dm:today"),
            "report dm:today "
        );
        // Letter case doesn't matter.
        assert_eq!(toggle("DM:7D", FilterGroup::Modified, "dm:7d"), "");
    }
}
