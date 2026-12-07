//! The messages between Shile and its preview helper, one JSON object per line each way.
//!
//! Shile sends [`Command`]s; the helper answers with [`Reply`]s. Rectangles are in real pixels
//! inside Shile's window (its client area), as Windows places child windows.

use serde::{Deserialize, Serialize};

use crate::exact_path::ExactPath;

/// A rectangle in real pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PixelRect {
    /// Whether it covers nothing.
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// The part of `self` inside `other` (empty if they don't meet).
    pub fn intersect(&self, other: &PixelRect) -> PixelRect {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        if right <= left || bottom <= top {
            return PixelRect::default();
        }
        PixelRect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }
}

/// Where a preview goes, and whether it's seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    /// The whole preview.
    pub rect: PixelRect,
    /// The part of `rect` that may be seen (the rest is scrolled out of view); same coordinates.
    pub clip: PixelRect,
    /// `false` while something of Shile's (a menu, a dialog) is drawn over it: it's hidden.
    pub shown: bool,
}

/// Colours as Windows writes them (`0x00BBGGRR`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Colours {
    pub background: u32,
    pub text: u32,
}

/// What Shile asks of the helper.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Preview `path` with the previewer `handler` (its class id, `{…}`) in place `slot`, inside
    /// Shile's window `parent`. Anything already in that slot is closed first.
    Show {
        slot: u64,
        id: u64,
        path: ExactPath,
        handler: String,
        parent: i64,
        placement: Placement,
        colours: Colours,
    },
    /// Moves, resizes, hides or shows what's in `slot`.
    Place { slot: u64, placement: Placement },
    /// Closes what's in `slot`.
    Close { slot: u64 },
    /// "Are you still answering?"
    Ping { id: u64 },
}

/// What the helper tells Shile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    /// Started and listening.
    Ready,
    /// The preview asked for with `id` is showing.
    Shown { id: u64 },
    /// The preview asked for with `id` couldn't be made.
    Failed { id: u64, reason: String },
    /// The answer to a [`Command::Ping`].
    Pong { id: u64 },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_menu::{decode, encode};

    fn rect(x: i32, y: i32, width: i32, height: i32) -> PixelRect {
        PixelRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn rectangles_meet_where_they_overlap() {
        assert_eq!(
            rect(0, 0, 100, 100).intersect(&rect(50, 60, 100, 100)),
            rect(50, 60, 50, 40)
        );
        assert!(
            rect(0, 0, 10, 10)
                .intersect(&rect(20, 0, 10, 10))
                .is_empty()
        );
        assert!(rect(0, 0, 10, 0).is_empty());
    }

    #[test]
    fn messages_survive_the_trip() {
        let show = Command::Show {
            slot: 7,
            id: 1,
            path: ExactPath(vec![0x43, 0xD800, 0x3A]),
            handler: "{84F66100-FF7C-4fb4-B0C0-02CD7FB668FE}".to_owned(),
            parent: 0x1234,
            placement: Placement {
                rect: rect(10, 20, 300, 400),
                clip: rect(10, 20, 300, 200),
                shown: true,
            },
            colours: Colours {
                background: 0x0020_1c1b,
                text: 0x00ee_eeee,
            },
        };
        let line = encode(&show).expect("encoded");
        assert!(!line.contains('\n'));
        assert_eq!(decode::<Command>(&line), Ok(show));
        let failed = Reply::Failed {
            id: 3,
            reason: "no".to_owned(),
        };
        assert_eq!(
            decode::<Reply>(&encode(&failed).expect("encoded")),
            Ok(failed)
        );
    }
}
