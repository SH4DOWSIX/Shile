//! Names for new and renamed items: which names Windows allows, the names Explorer gives when two
//! items would share one ("report (2).pdf", "report - Copy.pdf"), and finding a free one.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, Prefix};

/// Why Windows won't accept a name. The UI explains each in plain words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BadName {
    /// Nothing typed (or only spaces).
    #[error("a name can't be empty")]
    Empty,
    /// More than Windows' 255 characters.
    #[error("that name is too long")]
    TooLong,
    /// Holds one of `\ / : * ? " < > |` or an invisible control character.
    #[error("a name can't contain {0}")]
    BadCharacter(char),
    /// Ends in a space or a full stop, which Windows quietly drops.
    #[error("a name can't end with a space or a full stop")]
    BadEnding,
    /// One of the old device names Windows keeps for itself (CON, NUL, COM1…), or `.` / `..`.
    #[error("Windows keeps that name for itself")]
    Reserved,
}

/// The longest name Windows allows, in UTF-16 units.
pub const MAX_LEN: usize = 255;

/// Device names Windows reserves, with or without an extension ("nul.txt" is reserved too),
/// as Microsoft lists them (ports numbered 0 and with superscript digits included). Windows 11
/// accepts some of these now, but Windows 10 and many programs still trip over them.
const RESERVED: [&str; 30] = [
    "con",
    "prn",
    "aux",
    "nul",
    "com0",
    "com1",
    "com2",
    "com3",
    "com4",
    "com5",
    "com6",
    "com7",
    "com8",
    "com9",
    "com\u{b9}",
    "com\u{b2}",
    "com\u{b3}",
    "lpt0",
    "lpt1",
    "lpt2",
    "lpt3",
    "lpt4",
    "lpt5",
    "lpt6",
    "lpt7",
    "lpt8",
    "lpt9",
    "lpt\u{b9}",
    "lpt\u{b2}",
    "lpt\u{b3}",
];

/// Checks a name the user typed for a new or renamed item.
pub fn check(name: &str) -> Result<(), BadName> {
    if name.trim().is_empty() {
        return Err(BadName::Empty);
    }
    if name.encode_utf16().count() > MAX_LEN {
        return Err(BadName::TooLong);
    }
    if let Some(c) = name
        .chars()
        .find(|&c| c < ' ' || r#"\/:*?"<>|"#.contains(c))
    {
        return Err(BadName::BadCharacter(c));
    }
    if name == "." || name == ".." {
        return Err(BadName::Reserved);
    }
    if name.ends_with([' ', '.']) {
        return Err(BadName::BadEnding);
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_lowercase();
    if RESERVED.contains(&base.as_str()) {
        return Err(BadName::Reserved);
    }
    Ok(())
}

/// Splits a file name into its stem and extension (with its dot): "a.tar.gz" → ("a.tar", ".gz").
/// Folders, names without a dot and names that only start with one (".gitignore") have no
/// extension. A name that isn't valid Unicode is all stem.
fn split(name: &OsStr, is_dir: bool) -> (OsString, &str) {
    let Some(text) = name.to_str() else {
        return (name.to_os_string(), "");
    };
    let stem = stem_len(text, is_dir);
    (text[..stem].into(), &text[stem..])
}

/// How many bytes of `name` come before its extension (what a name field selects, as Explorer
/// does): all of it for folders, names without a dot and names that only start with one.
pub fn stem_len(name: &str, is_dir: bool) -> usize {
    match name.rfind('.') {
        Some(dot) if dot > 0 && !is_dir => dot,
        _ => name.len(),
    }
}

fn with_suffix(name: &OsStr, is_dir: bool, suffix: &str) -> OsString {
    let (mut stem, ext) = split(name, is_dir);
    stem.push(suffix);
    stem.push(ext);
    stem
}

/// The `n`th "keep both" name, as Explorer writes it: `n` = 2 gives "report (2).pdf".
pub fn numbered(name: &OsStr, is_dir: bool, n: u32) -> OsString {
    with_suffix(name, is_dir, &format!(" ({n})"))
}

/// The `n`th name for a copy made in the same folder: "report - Copy.pdf", then
/// "report - Copy (2).pdf" and so on.
pub fn copy_name(name: &OsStr, is_dir: bool, n: u32) -> OsString {
    if n <= 1 {
        with_suffix(name, is_dir, " - Copy")
    } else {
        with_suffix(name, is_dir, &format!(" - Copy ({n})"))
    }
}

/// The `n`th name for a shortcut to `item`, as Explorer writes it: "report.pdf - Shortcut.lnk",
/// then "report.pdf - Shortcut (2).lnk" and so on. The item's whole name is kept, so shortcuts to
/// "report.pdf" and "report.docx" never share one. A drive is "Drive (D)", a computer's share
/// "media (nas)" (a name can't hold `:` or `\`).
pub fn shortcut_name(item: &Path, n: u32) -> OsString {
    let mut name = item
        .file_name()
        .map_or_else(|| root_name(item), OsStr::to_os_string);
    name.push(" - Shortcut");
    if n > 1 {
        name.push(format!(" ({n})"));
    }
    name.push(".lnk");
    name
}

/// What a drive or share is called in a shortcut's name.
fn root_name(root: &Path) -> OsString {
    let Some(Component::Prefix(prefix)) = root.components().next() else {
        return "Item".into();
    };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            format!("Drive ({})", char::from(letter).to_ascii_uppercase()).into()
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            let mut name = share.to_os_string();
            name.push(" (");
            name.push(server);
            name.push(")");
            name
        }
        Prefix::Verbatim(_) | Prefix::DeviceNS(_) => "Item".into(),
    }
}

/// The `n`th temporary name used while replacing an item (the new one waits under it until the
/// old one is in the Recycle Bin). Short, so it fits however long the real name is.
pub fn temporary(name: &OsStr, is_dir: bool, n: u32) -> OsString {
    let (_, ext) = split(name, is_dir);
    format!("~shile-replacing-{n}{ext}").into()
}

/// The most names [`first_free`] tries before giving up.
const MAX_TRIES: u32 = 10_000;

/// The first of `candidate(1)`, `candidate(2)`… that `taken` says is free. `None` only if ten
/// thousand are all taken.
pub fn first_free(
    candidate: impl Fn(u32) -> OsString,
    mut taken: impl FnMut(&OsStr) -> bool,
) -> Option<OsString> {
    (1..=MAX_TRIES).map(candidate).find(|name| !taken(name))
}

/// The first free "keep both" name for `name`: "report (2).pdf", "report (3).pdf"…
pub fn free_numbered(
    name: &OsStr,
    is_dir: bool,
    taken: impl FnMut(&OsStr) -> bool,
) -> Option<OsString> {
    first_free(|n| numbered(name, is_dir, n + 1), taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_names() {
        for name in [
            "report.pdf",
            "My Folder",
            ".gitignore",
            "a..b",
            " leading space",
            "con-tract",
        ] {
            assert_eq!(check(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn refuses_what_windows_refuses() {
        assert_eq!(check(""), Err(BadName::Empty));
        assert_eq!(check("   "), Err(BadName::Empty));
        assert_eq!(check("a/b"), Err(BadName::BadCharacter('/')));
        assert_eq!(check("what?"), Err(BadName::BadCharacter('?')));
        assert_eq!(check("tab\there"), Err(BadName::BadCharacter('\t')));
        assert_eq!(check("name."), Err(BadName::BadEnding));
        assert_eq!(check("name "), Err(BadName::BadEnding));
        assert_eq!(check(".."), Err(BadName::Reserved));
        assert_eq!(check("CON"), Err(BadName::Reserved));
        assert_eq!(check("nul.txt"), Err(BadName::Reserved));
        assert_eq!(check("com1"), Err(BadName::Reserved));
        for name in ["com0.txt", "LPT0", "COM\u{b9}", "lpt\u{b3}.log"] {
            assert_eq!(check(name), Err(BadName::Reserved), "{name}");
        }
        assert_eq!(check("com10"), Ok(()));
        assert_eq!(check("conin$.txt"), Ok(()), "not on Microsoft's list");
        assert_eq!(check(&"x".repeat(255)), Ok(()));
        assert_eq!(check(&"x".repeat(256)), Err(BadName::TooLong));
    }

    #[test]
    fn numbered_and_copy_names_follow_explorer() {
        let n = |name: &str, dir, i| numbered(OsStr::new(name), dir, i);
        assert_eq!(n("report.pdf", false, 2), "report (2).pdf");
        assert_eq!(n("archive.tar.gz", false, 3), "archive.tar (3).gz");
        assert_eq!(n(".gitignore", false, 2), ".gitignore (2)");
        assert_eq!(n("v1.2", true, 2), "v1.2 (2)");
        assert_eq!(stem_len("New text document.txt", false), 17);
        assert_eq!(stem_len("v1.2", true), 4);
        assert_eq!(stem_len(".gitignore", false), 10);
        let c = |name: &str, i| copy_name(OsStr::new(name), false, i);
        assert_eq!(c("report.pdf", 1), "report - Copy.pdf");
        assert_eq!(c("report.pdf", 2), "report - Copy (2).pdf");
        assert_eq!(
            temporary(OsStr::new("a.docx"), false, 1),
            "~shile-replacing-1.docx"
        );
    }

    #[test]
    fn shortcut_names_follow_explorer() {
        let s = |path: &str, n| shortcut_name(Path::new(path), n);
        assert_eq!(s(r"C:\a\report.pdf", 1), "report.pdf - Shortcut.lnk");
        assert_eq!(s(r"C:\a\report.pdf", 2), "report.pdf - Shortcut (2).lnk");
        assert_eq!(s(r"C:\a\Photos", 1), "Photos - Shortcut.lnk");
        assert_eq!(s(r"d:\", 1), "Drive (D) - Shortcut.lnk");
        assert_eq!(s(r"\\nas\media", 1), "media (nas) - Shortcut.lnk");
        // A "keep both" name made at the last moment keeps the ".lnk" too.
        let taken = s(r"C:\a\x.txt", 1);
        assert_eq!(numbered(&taken, false, 2), "x.txt - Shortcut (2).lnk");
    }

    #[test]
    fn free_name_skips_taken_ones() {
        let taken = ["a (2).txt", "a (3).txt"];
        let free = free_numbered(OsStr::new("a.txt"), false, |n| {
            taken.iter().any(|t| OsStr::new(t) == n)
        });
        assert_eq!(free, Some("a (4).txt".into()));
        assert_eq!(first_free(|_| "x".into(), |_| true), None);
    }
}
