//! The icons view's card sizes (Phase 4 task 2): a card's size and spacing, and how many cards
//! fit on a line. The grid laid out in lines (with group headings), the arrow keys and box
//! selection build on this in [`crate::card_lines`].
//!
//! Plain numbers only (pixels as `f32`), so it's tested without a window.

/// A key that moves the cursor in the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    /// One line up.
    Up,
    /// One line down.
    Down,
    /// This many lines up (Page Up).
    LinesUp(usize),
    /// This many lines down (Page Down).
    LinesDown(usize),
}

/// The grid's shape: how its cards sit, and how many there are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardGrid {
    /// A card's width and height.
    pub card_w: f32,
    pub card_h: f32,
    /// From one card's left edge to the next one's (the card's width plus the gap).
    pub pitch_x: f32,
    /// From one line's top to the next one's (the card's height plus the gap).
    pub pitch_y: f32,
    /// Where the first card's top left corner is, inside its line.
    pub inset_x: f32,
    pub inset_y: f32,
    /// How many cards a line holds (at least 1).
    pub per_line: usize,
    /// How many cards there are.
    pub count: usize,
}

/// How many cards of `card_w` fit across `width`, with `gap` between them and `inset` at the
/// left (and the same at the right). Always at least one.
pub fn per_line(width: f32, card_w: f32, gap: f32, inset: f32) -> usize {
    let room = width - 2.0 * inset + gap;
    let pitch = card_w + gap;
    if pitch <= 0.0 || room <= pitch {
        return 1;
    }
    (room / pitch).floor() as usize
}

/// How many lines `count` cards take, `per_line` to a line.
pub fn lines(count: usize, per_line: usize) -> usize {
    count.div_ceil(per_line.max(1))
}

/// The cards (by column or by line) that the stretch `from..=to` overlaps, along one direction
/// where card `k` covers `inset + k * pitch` to that plus `size`. `None` if it lies wholly in
/// gaps or before the first card. (Past the last one is cut off by the caller.)
pub(crate) fn span(
    from: f32,
    to: f32,
    inset: f32,
    pitch: f32,
    size: f32,
) -> Option<std::ops::RangeInclusive<usize>> {
    let (from, to) = (from - inset, to - inset);
    if to < 0.0 {
        return None;
    }
    // The first card whose far edge is past `from`, and the last whose near edge is before `to`.
    let first = if from <= 0.0 {
        0
    } else {
        ((from - size) / pitch).floor().max(-1.0) as i64 + 1
    };
    let first = first.max(0) as usize;
    let last = (to / pitch).floor() as usize;
    // A stretch ending in the gap before card `last + 1` still ends at `last`; one starting in
    // the gap after card `first - 1` starts at `first`.
    (first <= last && first as f32 * pitch <= to).then_some(first..=last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_per_line_fit_the_width() {
        // 4 cards and 3 gaps = 430, plus 16 each side = 462.
        assert_eq!(per_line(462.0, 100.0, 10.0, 16.0), 4);
        assert_eq!(per_line(461.0, 100.0, 10.0, 16.0), 3);
        // Never less than one, however narrow.
        assert_eq!(per_line(50.0, 100.0, 10.0, 16.0), 1);
        assert_eq!(lines(10, 4), 3);
        assert_eq!(lines(0, 4), 0);
        assert_eq!(lines(8, 4), 2);
    }
}
