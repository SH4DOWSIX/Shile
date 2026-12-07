//! What kind of preview a file gets, from its name alone (nothing is read).

/// How a file is previewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Markdown, shown formatted.
    Markdown,
    /// An SVG picture, drawn.
    Svg,
    /// Known to be text (code, settings, logs): shown as text, coloured if its language is known.
    Text,
    /// Not known by name: it's shown as text if its first bytes turn out to be text.
    Unknown,
}

/// Extensions of text files the highlighter has no grammar for (or that are plain), so they'd
/// otherwise only be tried as text by sniffing.
const PLAIN_TEXT: &[&str] = &[
    "txt",
    "text",
    "log",
    "csv",
    "tsv",
    "ini",
    "cfg",
    "conf",
    "config",
    "inf",
    "nfo",
    "env",
    "properties",
    "gitignore",
    "gitattributes",
    "editorconfig",
    "srt",
    "vtt",
    "reg",
    "url",
];

/// Extensions of Markdown files.
const MARKDOWN: &[&str] = &["md", "markdown", "mdown", "mkd", "mkdn"];

impl Kind {
    /// The kind of preview a file named `name` gets.
    pub fn of(name: &str) -> Self {
        let ext = name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if MARKDOWN.contains(&ext.as_str()) {
            Self::Markdown
        } else if ext == "svg" || ext == "svgz" {
            Self::Svg
        } else if PLAIN_TEXT.contains(&ext.as_str())
            || crate::highlight::Language::for_file(name, "").is_some()
        {
            Self::Text
        } else {
            Self::Unknown
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_come_from_the_name() {
        assert_eq!(Kind::of("README.md"), Kind::Markdown);
        assert_eq!(Kind::of("logo.SVG"), Kind::Svg);
        assert_eq!(Kind::of("main.rs"), Kind::Text);
        assert_eq!(Kind::of("notes.txt"), Kind::Text);
        assert_eq!(Kind::of("Dockerfile"), Kind::Text);
        assert_eq!(Kind::of("photo.jpg"), Kind::Unknown);
        assert_eq!(Kind::of("LICENSE"), Kind::Unknown);
    }
}
