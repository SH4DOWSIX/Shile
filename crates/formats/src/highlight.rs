//! Code highlighting: which parts of a text are comments, strings, keywords and so on.
//!
//! The grammars are syntect's, from bat's collection (`two-face`: about two hundred languages).
//! They name what they match with long TextMate scope names (`keyword.control.rust`,
//! `string.quoted.double.json`); [`Token`] boils those down to the few kinds a preview colours,
//! so the colours themselves come from Shile's theme (`ui::palette`), not from a syntect theme.
//!
//! Highlighting has a time and size budget: a preview never waits long for colours, so a huge or
//! slow file is coloured only as far as the budget goes and the rest is shown plain.

use std::ops::Range;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

/// The grammars, read once (it takes tens of milliseconds) on first use.
static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);

/// The kinds of text a preview colours. Everything else is drawn in the normal text colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    /// Comments.
    Comment,
    /// Keywords and storage words (`fn`, `if`, `int`, `public`), Markdown headings.
    Keyword,
    /// Strings.
    String,
    /// Numbers.
    Number,
    /// Named constants (`true`, `null`), escapes inside strings.
    Constant,
    /// Function names, where they're defined or called.
    Function,
    /// Type and class names.
    Type,
    /// Markup tags (`<div>`), keys in YAML and TOML.
    Tag,
    /// Markup attributes (`class=`).
    Attribute,
    /// Added lines in a diff.
    Inserted,
    /// Removed lines in a diff.
    Deleted,
}

/// A coloured stretch of one line: byte offsets within the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// Where it is in the line, in bytes.
    pub range: Range<usize>,
    /// What it is.
    pub token: Token,
}

/// A language the highlighter knows.
#[derive(Clone, Copy)]
pub struct Language(&'static SyntaxReference);

impl std::fmt::Debug for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Language").field(&self.0.name).finish()
    }
}

impl Language {
    /// The language of a file, from its name (`main.rs`, `Makefile`, `.gitignore`) or, failing
    /// that, its first line (`#!/bin/sh`). `None` for plain text.
    pub fn for_file(file_name: &str, first_line: &str) -> Option<Self> {
        let set = &*SYNTAXES;
        let extension = file_name.rsplit_once('.').map_or("", |(_, ext)| ext);
        let found = set
            .find_syntax_by_extension(file_name)
            .or_else(|| set.find_syntax_by_extension(&extension.to_ascii_lowercase()))
            .or_else(|| set.find_syntax_by_first_line(first_line))?;
        Self::unless_plain(found)
    }

    /// The language a Markdown code block names after its opening fence (`rust`, `js`, `C++`).
    pub fn for_fence(name: &str) -> Option<Self> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let set = &*SYNTAXES;
        let found = set
            .find_syntax_by_token(name)
            .or_else(|| set.find_syntax_by_token(&name.to_ascii_lowercase()))?;
        Self::unless_plain(found)
    }

    fn unless_plain(found: &'static SyntaxReference) -> Option<Self> {
        (found.name != "Plain Text").then_some(Self(found))
    }

    /// The language's name ("Rust", "JSON").
    pub fn name(self) -> &'static str {
        &self.0.name
    }
}

/// Reads the grammars now (on a background thread), so the first highlight later is quick.
pub fn warm_up() {
    LazyLock::force(&SYNTAXES);
}

/// Colours every fenced code block of a Markdown text once and throws the result away (on a
/// background thread). A grammar gets its patterns ready the first time it meets text, which can
/// take longer than the [`Budget::CODE_BLOCK`] allowed while drawing; after this they're ready.
pub fn warm_up_code_blocks(markdown: &str) {
    for (language, code) in fenced_blocks(markdown) {
        if let Some(language) = Language::for_fence(&language) {
            highlight_lines(language, &code, Budget::PREVIEW);
        }
    }
}

/// The fenced code blocks of a Markdown text (` ``` ` or `~~~`): the first word after the opening
/// fence, and the lines up to the closing one.
fn fenced_blocks(markdown: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut open: Option<(String, String, String)> = None; // fence, language, code
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        match &mut open {
            Some((fence, _, code)) => {
                if trimmed.starts_with(fence.as_str()) && trimmed.trim_end() == *fence {
                    if let Some((_, language, code)) = open.take() {
                        blocks.push((language, code));
                    }
                } else {
                    code.push_str(line);
                    code.push('\n');
                }
            }
            None => {
                let marker = trimmed.chars().next().filter(|&c| c == '`' || c == '~');
                if let Some(marker) = marker {
                    let fence: String = trimmed.chars().take_while(|&c| c == marker).collect();
                    if fence.len() >= 3 {
                        let language = trimmed[fence.len()..]
                            .trim_start()
                            .split([',', ' ', '{'])
                            .next()
                            .unwrap_or_default()
                            .to_owned();
                        open = Some((fence, language, String::new()));
                    }
                }
            }
        }
    }
    blocks
}

/// How long and how much one call colours before showing the rest plain.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Time allowed.
    pub time: Duration,
    /// Bytes allowed.
    pub bytes: usize,
}

impl Budget {
    /// For a file preview, made on a background thread.
    pub const PREVIEW: Self = Self {
        time: Duration::from_millis(250),
        bytes: 512 * 1024,
    };
    /// For a code block in a Markdown preview, coloured while it's drawn (once: the result is
    /// kept), its grammar made ready beforehand by [`warm_up_code_blocks`].
    pub const CODE_BLOCK: Self = Self {
        time: Duration::from_millis(40),
        bytes: 32 * 1024,
    };
}

/// The coloured stretches of each line of `text` (lines separated by `\n`). The result may have
/// fewer lines than the text: the lines after it ran out of budget are plain.
pub fn highlight_lines(language: Language, text: &str, budget: Budget) -> Vec<Vec<Span>> {
    let set = &*SYNTAXES;
    let started = Instant::now();
    let mut state = ParseState::new(language.0);
    let mut stack = ScopeStack::new();
    let mut used = 0;
    let mut out = Vec::new();
    let mut with_ending = String::new();
    for line in text.split('\n') {
        used += line.len() + 1;
        if used > budget.bytes || started.elapsed() > budget.time {
            break;
        }
        // The grammars expect each line with its line ending.
        with_ending.clear();
        with_ending.push_str(line);
        with_ending.push('\n');
        let Ok(ops) = state.parse_line(&with_ending, set) else {
            log::debug!("highlighting stopped: a {} grammar failed", language.name());
            break;
        };
        let mut spans: Vec<Span> = Vec::new();
        let mut at = 0;
        for (offset, op) in ops {
            push_span(&mut spans, at..offset.min(line.len()), classify(&stack));
            at = offset.min(line.len());
            if stack.apply(&op).is_err() {
                log::debug!("highlighting stopped: a {} grammar failed", language.name());
                return out;
            }
        }
        push_span(&mut spans, at..line.len(), classify(&stack));
        out.push(spans);
    }
    out
}

/// The coloured stretches of a code block's text, as byte ranges in the whole text.
pub fn highlight_block(language: Language, code: &str, budget: Budget) -> Vec<Span> {
    let mut line_start = 0;
    let mut out = Vec::new();
    let lines = highlight_lines(language, code, budget);
    for (line, spans) in code.split('\n').zip(lines) {
        out.extend(spans.into_iter().map(|s| Span {
            range: s.range.start + line_start..s.range.end + line_start,
            token: s.token,
        }));
        line_start += line.len() + 1;
    }
    out
}

/// Adds a stretch, joining it to the one before when they're the same kind and touch.
fn push_span(spans: &mut Vec<Span>, range: Range<usize>, token: Option<Token>) {
    let Some(token) = token else { return };
    if range.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.token == token
        && last.range.end == range.start
    {
        last.range.end = range.end;
        return;
    }
    spans.push(Span { range, token });
}

/// Scope-name beginnings and what they're coloured as, most specific first. `None` means "plain,
/// whatever it's inside" (operators are keywords to the grammars, but colouring them is noise).
const RULES: &[(&str, Option<Token>)] = &[
    ("comment", Some(Token::Comment)),
    ("constant.character.escape", Some(Token::Constant)),
    ("string", Some(Token::String)),
    ("constant.numeric", Some(Token::Number)),
    ("constant", Some(Token::Constant)),
    ("keyword.operator", None),
    ("keyword", Some(Token::Keyword)),
    ("storage", Some(Token::Keyword)),
    ("markup.heading", Some(Token::Keyword)),
    ("entity.name.function", Some(Token::Function)),
    ("support.function", Some(Token::Function)),
    ("variable.function", Some(Token::Function)),
    ("entity.name.tag", Some(Token::Tag)),
    ("entity.other.attribute-name", Some(Token::Attribute)),
    ("entity.name", Some(Token::Type)),
    ("entity.other.inherited-class", Some(Token::Type)),
    ("support.type", Some(Token::Type)),
    ("support.class", Some(Token::Type)),
    ("markup.inserted", Some(Token::Inserted)),
    ("markup.deleted", Some(Token::Deleted)),
];

/// [`RULES`] as scopes, made once.
static RULE_SCOPES: LazyLock<Vec<(Scope, Option<Token>)>> = LazyLock::new(|| {
    RULES
        .iter()
        .filter_map(|&(name, token)| Some((Scope::new(name).ok()?, token)))
        .collect()
});

/// What the innermost scope with a rule says (comments inside strings and the like are rare
/// enough that innermost-wins is right).
fn classify(stack: &ScopeStack) -> Option<Token> {
    let rules = &*RULE_SCOPES;
    stack.as_slice().iter().rev().find_map(|&scope| {
        rules
            .iter()
            .find(|(prefix, _)| prefix.is_prefix_of(scope))
            .map(|&(_, token)| token)
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(language: Language, text: &str) -> Vec<Vec<(String, Token)>> {
        highlight_lines(language, text, Budget::PREVIEW)
            .into_iter()
            .zip(text.split('\n'))
            .map(|(spans, line)| {
                spans
                    .into_iter()
                    .map(|s| (line[s.range].to_owned(), s.token))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn languages_come_from_names_and_first_lines() {
        let name = |file, first| Language::for_file(file, first).map(Language::name);
        assert_eq!(name("main.rs", ""), Some("Rust"));
        assert_eq!(name("DATA.JSON", ""), Some("JSON"));
        assert_eq!(name("Makefile", ""), Some("Makefile"));
        assert_eq!(
            name("run", "#!/bin/bash"),
            Some("Bourne Again Shell (bash)")
        );
        assert_eq!(name("notes.txt", ""), None);
        assert_eq!(name("mystery", "hello"), None);
        assert_eq!(
            Language::for_fence("JS").map(Language::name),
            Some("JavaScript")
        );
        assert!(Language::for_fence("").is_none());
    }

    #[test]
    fn rust_is_coloured_by_kind() {
        let rust = Language::for_file("a.rs", "").expect("rust");
        let lines = tokens(rust, "// hi\nfn main() { let x = \"s\\n\"; 42 }");
        assert_eq!(lines[0], [("// hi".to_owned(), Token::Comment)]);
        let second = &lines[1];
        assert!(second.contains(&("fn".to_owned(), Token::Keyword)));
        assert!(second.contains(&("main".to_owned(), Token::Function)));
        assert!(second.contains(&("42".to_owned(), Token::Number)));
        assert!(second.contains(&("\\n".to_owned(), Token::Constant)));
        // The quotes belong to the string around them; the `=` stays plain.
        assert!(second.contains(&("\"s".to_owned(), Token::String)));
        assert!(second.iter().all(|(text, _)| text != "="));
    }

    #[test]
    fn code_blocks_give_ranges_in_the_whole_text() {
        let json = Language::for_fence("json").expect("json");
        let code = "{\n  \"a\": 1\n}";
        let spans = highlight_block(json, code, Budget::CODE_BLOCK);
        let one = spans
            .iter()
            .find(|s| s.token == Token::Number)
            .expect("a number");
        assert_eq!(&code[one.range.clone()], "1");
    }

    #[test]
    fn fenced_code_blocks_are_found() {
        let md = "# T\n```rust,ignore\nfn a() {}\n```\ntext\n~~~~ js\nlet x;\n~~~~\n```\nnone\n```";
        assert_eq!(
            fenced_blocks(md),
            [
                ("rust".to_owned(), "fn a() {}\n".to_owned()),
                ("js".to_owned(), "let x;\n".to_owned()),
                ("".to_owned(), "none\n".to_owned()),
            ]
        );
    }

    #[test]
    fn the_budget_leaves_the_rest_plain() {
        let rust = Language::for_file("a.rs", "").expect("rust");
        let text = "let a = 1;\n".repeat(100);
        let small = Budget {
            time: Duration::from_secs(5),
            bytes: 55,
        };
        assert_eq!(highlight_lines(rust, &text, small).len(), 5);
    }
}
