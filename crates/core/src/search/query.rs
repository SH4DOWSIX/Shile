//! Reading search text into a [`Query`]: the name words and the filters.
//!
//! - Plain words are looked for in names (every word must be there); `"two words"` is one word.
//! - `'word` must be in the name as typed: no "Similar results" for it.
//! - `folder\name`: the part before the last `\` must be in the path of the folder holding the
//!   item (`work\report`, `C:\Users\report`); the part after is a name word (may be empty).
//! - Filters: `ext:pdf;docx` and `*.pdf`, `size:` ([`SizeRange`]), `dm:` ([`DateSpec`]),
//!   `type:` ([`TypeGroup`]), `file:` / `folder:` (also `files:` / `folders:`; anything after the
//!   colon is a name word), `content:` (words inside files, read in task 6).
//! - A prefix no filter uses (`xyz:abc`, `C:`) is part of the name.
//! - A filter with nothing after it yet (`size:`) does nothing, so half-typed text never
//!   empties the list; one that isn't understood (`size:big`) does nothing either and is listed
//!   in [`Query::problems`], so the panel can say so.
//!
//! Filters of the same kind: `ext:` and `type:` add choices (any of them will do); `size:`,
//! `dm:` and `content:` must all hold.

use super::date::DateSpec;
use super::kinds::TypeGroup;
use super::size::SizeRange;
use super::words::{prefixed, split, unquote};

/// A word to look for in names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameWord {
    pub text: String,
    /// Written with `'`: only names holding it as typed match.
    pub exact: bool,
}

/// `file:` or `folder:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Only {
    Files,
    Folders,
}

/// Which filter a word that wasn't understood was meant for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    Size,
    Date,
    Type,
}

/// A filter that wasn't understood, and so does nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The word as typed.
    pub word: String,
    pub kind: ProblemKind,
}

/// Search text, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub(crate) names: Vec<NameWord>,
    pub(crate) folders: Vec<String>,
    pub(crate) only: Option<Only>,
    pub(crate) extensions: Vec<String>,
    pub(crate) types: Vec<TypeGroup>,
    pub(crate) sizes: Vec<SizeRange>,
    pub(crate) dates: Vec<DateSpec>,
    pub(crate) content: Vec<String>,
    pub(crate) problems: Vec<Problem>,
}

impl Query {
    /// Reads `text`.
    pub fn parse(text: &str) -> Self {
        let mut query = Self::default();
        for word in split(text) {
            query.take(word.text);
        }
        query
    }

    fn take(&mut self, word: &str) {
        if let Some((prefix, value)) = prefixed(word) {
            let value = unquote(value);
            let value = value.trim();
            match prefix.as_str() {
                "ext" => {
                    self.add_extensions(value);
                    return;
                }
                "size" => {
                    if !value.is_empty() {
                        match SizeRange::parse(value) {
                            Some(range) => self.sizes.push(range),
                            None => self.problem(word, ProblemKind::Size),
                        }
                    }
                    return;
                }
                "dm" | "datemodified" => {
                    if !value.is_empty() {
                        match DateSpec::parse(value) {
                            Some(spec) => self.dates.push(spec),
                            None => self.problem(word, ProblemKind::Date),
                        }
                    }
                    return;
                }
                "type" => {
                    for part in value.split([';', ',']).filter(|p| !p.trim().is_empty()) {
                        match TypeGroup::named(part) {
                            Some(group) if !self.types.contains(&group) => self.types.push(group),
                            Some(_) => {}
                            None => self.problem(word, ProblemKind::Type),
                        }
                    }
                    return;
                }
                "file" | "files" | "folder" | "folders" => {
                    self.only = Some(if prefix.starts_with("file") {
                        Only::Files
                    } else {
                        Only::Folders
                    });
                    let rest = &word[word.find(':').map_or(word.len(), |c| c + 1)..];
                    if !rest.is_empty() {
                        self.take_name(rest);
                    }
                    return;
                }
                "content" => {
                    if !value.is_empty() {
                        self.content.push(value.to_owned());
                    }
                    return;
                }
                _ => {}
            }
        }
        if let Some(list) = word.strip_prefix("*.")
            && !list.is_empty()
            && !list.contains(['*', '\\', '?'])
        {
            self.add_extensions(list);
            return;
        }
        self.take_name(word);
    }

    fn take_name(&mut self, word: &str) {
        let (exact, word) = match word.strip_prefix('\'') {
            Some(rest) => (true, rest),
            None => (false, word),
        };
        let word = unquote(word);
        let name = match word.rfind('\\') {
            Some(slash) => {
                let folder = word[..slash].trim_matches('\\');
                if !folder.is_empty() {
                    self.folders.push(folder.to_owned());
                }
                &word[slash + 1..]
            }
            None => word.as_str(),
        };
        if !name.trim().is_empty() {
            self.names.push(NameWord {
                text: name.to_owned(),
                exact,
            });
        }
    }

    fn add_extensions(&mut self, list: &str) {
        for part in unquote(list).split([';', ',']) {
            let ext = part.trim().trim_start_matches('*').trim_start_matches('.');
            let ext = ext.to_ascii_lowercase();
            if !ext.is_empty() && !self.extensions.contains(&ext) {
                self.extensions.push(ext);
            }
        }
    }

    fn problem(&mut self, word: &str, kind: ProblemKind) {
        if !self.problems.iter().any(|p| p.word == word) {
            self.problems.push(Problem {
                word: word.to_owned(),
                kind,
            });
        }
    }

    /// Nothing to search for: no words and no filters.
    pub fn is_blank(&self) -> bool {
        !self.has_name()
            && self.only.is_none()
            && self.extensions.is_empty()
            && self.types.is_empty()
            && self.sizes.is_empty()
            && self.dates.is_empty()
            && self.content.is_empty()
    }

    /// Whether there's anything to look for in names or folders.
    pub fn has_name(&self) -> bool {
        !self.names.is_empty() || !self.folders.is_empty()
    }

    /// Filters but no name: results are listed newest first.
    pub fn lists_newest_first(&self) -> bool {
        !self.has_name() && !self.is_blank()
    }

    /// The name words.
    pub fn names(&self) -> &[NameWord] {
        &self.names
    }

    /// The words to find inside files (`content:`), all of which must be there.
    pub fn content(&self) -> &[String] {
        &self.content
    }

    /// Filters that weren't understood.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Whether "Similar results" can find anything: some name word isn't `'exact`.
    pub fn can_be_similar(&self) -> bool {
        self.names.iter().any(|w| !w.exact)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::size::SizeRange;

    fn names(q: &Query) -> Vec<(&str, bool)> {
        q.names.iter().map(|w| (w.text.as_str(), w.exact)).collect()
    }

    #[test]
    fn plain_and_quoted_words() {
        let q = Query::parse(r#"report "tax year" 'final"#);
        assert_eq!(
            names(&q),
            [("report", false), ("tax year", false), ("final", true)]
        );
        assert!(q.can_be_similar());
        assert!(!Query::parse("'only").can_be_similar());
        assert!(!Query::parse("'only").is_blank());
    }

    #[test]
    fn blank_text() {
        assert!(Query::parse("").is_blank());
        assert!(Query::parse("   ").is_blank());
        // Half-typed filters do nothing yet.
        assert!(Query::parse("size: dm: content:").is_blank());
        assert!(Query::parse("size:").problems().is_empty());
    }

    #[test]
    fn folder_and_name() {
        let q = Query::parse(r"work\q3\report");
        assert_eq!(q.folders, ["work\\q3"]);
        assert_eq!(names(&q), [("report", false)]);
        let q = Query::parse(r"photos\");
        assert_eq!(q.folders, ["photos"]);
        assert!(q.names.is_empty() && q.has_name());
        let q = Query::parse(r"C:\Users\report");
        assert_eq!(q.folders, [r"C:\Users"]);
        assert_eq!(names(&q), [("report", false)]);
        let q = Query::parse(r"'docs\report");
        assert_eq!(q.folders, ["docs"]);
        assert_eq!(names(&q), [("report", true)]);
    }

    #[test]
    fn extensions() {
        let q = Query::parse("*.PDF ext:docx;.xlsx,*.md *.pdf");
        assert_eq!(q.extensions, ["pdf", "docx", "xlsx", "md"]);
        assert!(q.names.is_empty());
        assert!(q.lists_newest_first());
        // A star elsewhere is just a name.
        assert_eq!(names(&Query::parse("*.p*f")), [("*.p*f", false)]);
    }

    #[test]
    fn sizes_dates_types() {
        let q = Query::parse("size:>1mb SIZE:<10mb dm:7d type:image;video type:pictures");
        assert_eq!(q.sizes.len(), 2);
        assert_eq!(q.sizes[0], SizeRange::parse(">1mb").unwrap_or(q.sizes[1]));
        assert_eq!(q.dates.len(), 1);
        assert_eq!(q.types, [TypeGroup::Picture, TypeGroup::Video]);
        assert!(q.problems.is_empty());
    }

    #[test]
    fn not_understood_filters_are_listed_and_do_nothing() {
        let q = Query::parse("report size:big dm:soon type:spreadsheet;image");
        assert_eq!(names(&q), [("report", false)]);
        assert!(q.sizes.is_empty() && q.dates.is_empty());
        assert_eq!(q.types, [TypeGroup::Picture]);
        let kinds: Vec<ProblemKind> = q.problems.iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            [ProblemKind::Size, ProblemKind::Date, ProblemKind::Type]
        );
        assert_eq!(q.problems[0].word, "size:big");
    }

    #[test]
    fn files_or_folders() {
        assert_eq!(Query::parse("folder:").only, Some(Only::Folders));
        assert_eq!(Query::parse("files:").only, Some(Only::Files));
        let q = Query::parse("file:report");
        assert_eq!(q.only, Some(Only::Files));
        assert_eq!(names(&q), [("report", false)]);
        // The last one written wins.
        assert_eq!(Query::parse("file: folder:").only, Some(Only::Folders));
    }

    #[test]
    fn content_words() {
        let q = Query::parse(r#"report content:"due date" content:Sam"#);
        assert_eq!(q.content(), ["due date", "Sam"]);
        assert_eq!(names(&q), [("report", false)]);
        assert!(Query::parse(r#"content:"due date""#).lists_newest_first());
    }

    #[test]
    fn unknown_prefixes_are_names() {
        assert_eq!(names(&Query::parse("xyz:abc")), [("xyz:abc", false)]);
        assert_eq!(names(&Query::parse("Re:")), [("Re:", false)]);
    }
}
