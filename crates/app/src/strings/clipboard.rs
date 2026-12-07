//! Text about copy, cut and paste and Copy path (`crate::clipboard`,
//! `crate::explorer::copy_paste`).

use shile_platform::clipboard::ClipboardError;

/// Title when files or text couldn't be put on the clipboard.
pub const COULDNT_COPY: &str = "Couldn't copy to the clipboard";
/// Title when the clipboard couldn't be read for a paste.
pub const COULDNT_PASTE: &str = "Couldn't paste";

/// Why the clipboard couldn't be used, as a sentence.
pub fn reason(e: &ClipboardError) -> String {
    match e {
        ClipboardError::Busy => {
            "Another program is using the clipboard. Try again in a moment.".to_owned()
        }
        ClipboardError::Windows(why) => format!("Windows said: {why}"),
    }
}

/// Ctrl+V when the clipboard holds no files.
pub const NOTHING_TO_PASTE: &str = "There are no files or folders on the clipboard to paste.";
/// Ctrl+C / Ctrl+X / Ctrl+V in a computer's list of shared folders.
pub const CANT_COPY_HERE: &str =
    "Shared folders can't be copied, cut or pasted here. Open one of them first.";

/// After Copy path: "Copied the path of “a.txt”." / "Copied 3 paths.".
pub fn copied_paths(one: Option<&str>, count: usize) -> String {
    match one {
        Some(name) => format!("Copied the path of “{name}”."),
        None => format!("Copied {count} paths."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wording() {
        assert_eq!(
            copied_paths(Some("a.txt"), 1),
            "Copied the path of “a.txt”."
        );
        assert_eq!(copied_paths(None, 3), "Copied 3 paths.");
    }
}
