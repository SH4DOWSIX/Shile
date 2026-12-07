//! What Shile and its PDF helper say to each other ([`super`]; PLAN.md §5.5): one JSON line each
//! way per file ([`crate::shell_menu::encode`]).

use serde::{Deserialize, Serialize};

use super::{Looked, Snippet};
use crate::exact_path::ExactPath;

/// Shile asks the helper to look for words in a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfRequest {
    pub path: ExactPath,
    /// Every one of them must be there.
    pub words: Vec<String>,
}

/// The helper's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PdfReply {
    Found(Snippet),
    NotFound,
    Unreadable,
}

impl From<Looked> for PdfReply {
    fn from(looked: Looked) -> Self {
        match looked {
            Looked::Found(snippet) => Self::Found(snippet),
            Looked::NotFound => Self::NotFound,
            Looked::Skipped => Self::Unreadable,
        }
    }
}

impl From<PdfReply> for Looked {
    fn from(reply: PdfReply) -> Self {
        match reply {
            PdfReply::Found(snippet) if snippet.is_sound() => Self::Found(snippet),
            PdfReply::NotFound => Self::NotFound,
            // A garbled answer is no answer.
            PdfReply::Found(_) | PdfReply::Unreadable => Self::Skipped,
        }
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // a list of one range is what's meant
mod tests {
    use super::*;
    use crate::shell_menu::{decode, encode};

    #[test]
    fn answers_travel_as_one_line_and_bad_ones_are_dropped() {
        let hit = |hits| Snippet {
            text: "a\u{2028}é".to_owned(),
            hits,
        };
        let reply = PdfReply::from(Looked::Found(hit(vec![0..1])));
        let line = encode(&reply).expect("encoded");
        assert!(!line.contains('\n'));
        let back: PdfReply = decode(&line).expect("decoded");
        assert_eq!(Looked::from(back), Looked::Found(hit(vec![0..1])));
        // Not on a character's edge: drawing it would panic.
        assert_eq!(
            Looked::from(PdfReply::Found(hit(vec![0..5]))),
            Looked::Skipped
        );
    }
}
