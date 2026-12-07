//! Readers for searching inside files (Phase 5 task 6): they turn a file into plain text, handed
//! over piece by piece as it's read, so a search can stop at the first match and a big file never
//! has to fit in memory.
//!
//! - [`text`]: plain text and code in the common encodings; binary files are left at once.
//! - [`office`]: Word, Excel, PowerPoint and OpenDocument files (the text in the XML inside).
//! - [`pdf`]: PDF files. Reading one takes a big library and files come damaged or hostile, so
//!   Shile does it in a helper process (PLAN.md §5.5).
//!
//! The older Office formats (`.doc`, `.xls`, `.ppt`) aren't read.

pub mod office;
pub mod pdf;
pub mod text;

/// How a piece of text follows the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// A new line, paragraph or cell.
    Line,
    /// The same line going on (very long lines come in pieces).
    SameLine,
}

/// What reading a file came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Read to the end.
    Finished,
    /// The taker had enough.
    Enough,
    /// Not text after all.
    NotText,
    /// Damaged, protected by a password, or not what its name says.
    Unreadable,
    /// It took too long, or turned out too big.
    GaveUp,
}

/// Where text goes, and when to stop.
pub struct Taker<'a> {
    /// Takes the next piece; `true` means it has had enough.
    pub take: &'a mut dyn FnMut(&str, Piece) -> bool,
    /// Asked now and then: `true` means give up (too slow, or no longer wanted).
    pub over: &'a dyn Fn() -> bool,
}

impl std::fmt::Debug for Taker<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Taker").finish_non_exhaustive()
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::{Outcome, Piece, Taker};

    /// Everything a reader gives, lines joined up again.
    pub fn collect(read: impl FnOnce(&mut Taker<'_>) -> Outcome) -> (Outcome, Vec<String>) {
        let mut lines: Vec<String> = Vec::new();
        let outcome = read(&mut Taker {
            take: &mut |text, piece| {
                match (piece, lines.last_mut()) {
                    (Piece::SameLine, Some(last)) => last.push_str(text),
                    _ => lines.push(text.to_owned()),
                }
                false
            },
            over: &|| false,
        });
        (outcome, lines)
    }
}
