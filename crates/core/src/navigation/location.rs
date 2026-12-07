//! A folder location: a clean, absolute Windows path, made from what the user typed or pasted.
//!
//! [`Location::parse`] accepts what people actually type into an address bar: `c:` or `C:/Users`,
//! `\\server\share\folder`, just `\\server` (a computer on the network, whose items are its shared
//! folders), paths pasted with quotes around them, `%USERPROFILE%\Downloads`, `..\Pictures`
//! relative to the current folder, and the `\\?\` long-path form. It never touches the disk:
//! whether the folder exists is found out when it's listed.

use std::fmt;
use std::path::PathBuf;

/// Why typed text isn't a usable folder path.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// Nothing was typed.
    #[error("type a folder path")]
    Empty,
    /// A relative path, but there is no current folder to start from.
    #[error("that path is relative, but there is no current folder to start from")]
    Relative,
    /// A network path without a computer name (`\\` alone).
    #[error("a network path needs a computer name, like \\\\server or \\\\server\\share")]
    IncompleteNetworkPath,
    /// A character Windows doesn't allow in names.
    #[error("names can't contain the character {0:?}")]
    InvalidCharacter(char),
}

/// Where a location starts.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    /// A drive, by its (uppercase) letter: `C:\`.
    Drive(char),
    /// A computer on the network, whose items are its shared folders: `\\server`. A location with
    /// this root never has folder names below it (the first name below makes it a share).
    Server(String),
    /// A network share: `\\server\share`.
    Share {
        /// The server name.
        server: String,
        /// The share name.
        share: String,
    },
}

impl fmt::Display for Root {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Drive(letter) => write!(f, "{letter}:\\"),
            Self::Server(server) => write!(f, "\\\\{server}"),
            Self::Share { server, share } => write!(f, "\\\\{server}\\{share}"),
        }
    }
}

/// A clean, absolute folder path: a root and the folder names below it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Location {
    root: Root,
    parts: Vec<String>,
}

/// One clickable piece of a breadcrumb: its label and where it leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// What to show (`C:` for a drive, the folder name otherwise).
    pub label: String,
    /// Where clicking it goes.
    pub location: Location,
}

impl Location {
    /// The root of a drive, like `C:\`. `None` if `letter` isn't A–Z.
    pub fn drive(letter: char) -> Option<Self> {
        letter.is_ascii_alphabetic().then(|| Self {
            root: Root::Drive(letter.to_ascii_uppercase()),
            parts: Vec::new(),
        })
    }

    /// A computer on the network, `\\server` (leading backslashes are optional). `None` if the
    /// name is empty, has more than one part, or holds a character Windows doesn't allow.
    pub fn server(name: &str) -> Option<Self> {
        let name = name.trim_start_matches('\\');
        if name.is_empty() || name.contains(['\\', '/']) {
            return None;
        }
        validate(name).ok()?;
        Some(Self {
            root: Root::Server(name.to_owned()),
            parts: Vec::new(),
        })
    }

    /// Reads typed or pasted text as a folder path. Relative paths start from `current`.
    /// Environment variables like `%USERPROFILE%` are expanded from the real environment.
    pub fn parse(text: &str, current: Option<&Location>) -> Result<Self, ParseError> {
        Self::parse_with(text, current, &|name| std::env::var(name).ok())
    }

    /// [`Location::parse`] with environment variables looked up through `env` (for tests).
    pub fn parse_with(
        text: &str,
        current: Option<&Location>,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, ParseError> {
        let trimmed = text.trim();
        let unquoted = trimmed
            .strip_prefix('"')
            .and_then(|t| t.strip_suffix('"'))
            .unwrap_or(trimmed)
            .trim();
        if unquoted.is_empty() {
            return Err(ParseError::Empty);
        }
        let expanded = expand_variables(unquoted, env).replace('/', "\\");
        let text = expanded.as_str();
        // The long-path forms people sometimes paste.
        let text = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = text.strip_prefix(r"\\?\") {
            rest.to_owned()
        } else {
            text.to_owned()
        };

        let (start, rest) = if let Some(unc) = text.strip_prefix(r"\\") {
            let mut pieces = unc.split('\\').filter(|p| !p.is_empty());
            let Some(server) = pieces.next() else {
                return Err(ParseError::IncompleteNetworkPath);
            };
            validate(server)?;
            // The share, if any, is the first name in the rest: `child` turns it into one.
            let start = Self {
                root: Root::Server(server.to_owned()),
                parts: Vec::new(),
            };
            (start, pieces.collect::<Vec<_>>().join("\\"))
        } else if let Some((letter, rest)) = drive_prefix(&text) {
            // `C:folder` (drive-relative) is taken as `C:\folder`.
            let start = Self {
                root: Root::Drive(letter),
                parts: Vec::new(),
            };
            (start, rest.to_owned())
        } else if let Some(rest) = text.strip_prefix('\\') {
            // `\folder`: from the root of the current folder's drive or share.
            let current = current.ok_or(ParseError::Relative)?;
            let start = Self {
                root: current.root.clone(),
                parts: Vec::new(),
            };
            (start, rest.to_owned())
        } else {
            let current = current.ok_or(ParseError::Relative)?;
            (current.clone(), text.clone())
        };

        let mut location = start;
        for part in rest.split('\\') {
            match part {
                "" | "." => {}
                // Going above the top just stays there, as in Explorer. Above a share is its
                // computer.
                ".." => {
                    if let Some(parent) = location.parent() {
                        location = parent;
                    }
                }
                name => {
                    validate(name)?;
                    // `validate` passed and the name has no separators, so `child` can't refuse
                    // it; the error is only a fallback.
                    location = location.child(name).ok_or(ParseError::Empty)?;
                }
            }
        }
        Ok(location)
    }

    /// The full path.
    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.to_string())
    }

    /// The drive, computer or share this location is on.
    pub fn root(&self) -> &Root {
        &self.root
    }

    /// Whether there's nothing above: a drive root or a computer. (A share's root isn't the top:
    /// its computer is above it.)
    pub fn is_root(&self) -> bool {
        self.parent().is_none()
    }

    /// Whether this is a computer on the network (`\\server`), whose items are its shares.
    pub fn is_server(&self) -> bool {
        matches!(self.root, Root::Server(_))
    }

    /// The folder above, or `None` at the top. Above a share's root is its computer.
    pub fn parent(&self) -> Option<Self> {
        let mut parts = self.parts.clone();
        if parts.pop().is_some() {
            return Some(Self {
                root: self.root.clone(),
                parts,
            });
        }
        match &self.root {
            Root::Share { server, .. } => Some(Self {
                root: Root::Server(server.clone()),
                parts,
            }),
            Root::Drive(_) | Root::Server(_) => None,
        }
    }

    /// The folder `name` inside this one (inside a computer: its share `name`). `None` if `name`
    /// isn't a single valid folder name.
    pub fn child(&self, name: &str) -> Option<Self> {
        if name.is_empty() || name == "." || name == ".." || name.contains(['\\', '/']) {
            return None;
        }
        validate(name).ok()?;
        if let Root::Server(server) = &self.root {
            return Some(Self {
                root: Root::Share {
                    server: server.clone(),
                    share: name.to_owned(),
                },
                parts: Vec::new(),
            });
        }
        let mut parts = self.parts.clone();
        parts.push(name.to_owned());
        Some(Self {
            root: self.root.clone(),
            parts,
        })
    }

    /// The last folder's name; for a root, `C:`, `\\server` or `\\server\share`. Used for tab
    /// titles.
    pub fn name(&self) -> String {
        self.parts
            .last()
            .cloned()
            .unwrap_or_else(|| root_label(&self.root))
    }

    /// The name this folder is listed under in the folder above (a share's root is listed in its
    /// computer by the share's name alone). `None` at the top.
    pub fn name_in_parent(&self) -> Option<String> {
        match (self.parts.last(), &self.root) {
            (Some(last), _) => Some(last.clone()),
            (None, Root::Share { share, .. }) => Some(share.clone()),
            (None, Root::Drive(_) | Root::Server(_)) => None,
        }
    }

    /// The breadcrumb: the root, then each folder down to this one. A share starts with its
    /// computer (`\\server`, then the share's name), so the computer is one click away.
    pub fn segments(&self) -> Vec<Segment> {
        let mut out = Vec::with_capacity(self.parts.len() + 2);
        let mut location = Self {
            root: self.root.clone(),
            parts: Vec::new(),
        };
        if let Root::Share { server, share } = &self.root {
            out.push(Segment {
                label: format!("\\\\{server}"),
                location: Self {
                    root: Root::Server(server.clone()),
                    parts: Vec::new(),
                },
            });
            out.push(Segment {
                label: share.clone(),
                location: location.clone(),
            });
        } else {
            out.push(Segment {
                label: root_label(&self.root),
                location: location.clone(),
            });
        }
        for part in &self.parts {
            location.parts.push(part.clone());
            out.push(Segment {
                label: part.clone(),
                location: location.clone(),
            });
        }
        out
    }

    /// Whether both are the same folder. Windows names ignore case, so this does too.
    pub fn same_folder(&self, other: &Self) -> bool {
        self.to_string().to_lowercase() == other.to_string().to_lowercase()
    }
}

impl Default for Location {
    /// The root of drive C, where Windows lives: a safe place to start when nothing else is known.
    fn default() -> Self {
        Self {
            root: Root::Drive('C'),
            parts: Vec::new(),
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.root)?;
        match self.root {
            // A drive root already ends in `\`.
            Root::Drive(_) => write!(f, "{}", self.parts.join("\\")),
            Root::Server(_) | Root::Share { .. } => {
                self.parts.iter().try_for_each(|p| write!(f, "\\{p}"))
            }
        }
    }
}

fn root_label(root: &Root) -> String {
    match root {
        Root::Drive(letter) => format!("{letter}:"),
        Root::Server(server) => format!("\\\\{server}"),
        Root::Share { server, share } => format!("\\\\{server}\\{share}"),
    }
}

/// `C:` at the start of the text: the uppercase letter and what follows the colon.
fn drive_prefix(text: &str) -> Option<(char, &str)> {
    let mut chars = text.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    let rest = chars.as_str().strip_prefix(':')?;
    Some((letter.to_ascii_uppercase(), rest))
}

/// Checks one folder name for characters Windows doesn't allow.
fn validate(name: &str) -> Result<(), ParseError> {
    match name
        .chars()
        .find(|&c| (c as u32) < 0x20 || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        Some(c) => Err(ParseError::InvalidCharacter(c)),
        None => Ok(()),
    }
}

/// Replaces `%NAME%` with the variable's value. Unknown names are left as typed (a `%` is a valid
/// character in file names), as Explorer does.
fn expand_variables(text: &str, env: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        let Some(len) = after.find('%') else {
            break;
        };
        let name = &after[..len];
        let valid_name = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '(' | ')'));
        match valid_name.then(|| env(name)).flatten() {
            Some(value) => {
                out.push_str(&rest[..start]);
                out.push_str(&value);
                rest = &after[len + 1..];
            }
            None => {
                // Keep the first `%` and look for a variable starting at the next one.
                out.push_str(&rest[..=start]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
#[path = "location_tests.rs"]
mod tests;
