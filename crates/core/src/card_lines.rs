//! The icons view laid out in lines (Phase 4 tasks 2 and 8b): each group's heading takes a line
//! of its own, then the group's cards fill lines of cards, `per_line` to a line, so every group
//! starts on a fresh line (as in Explorer). Not grouped, it's just the lines of cards.
//!
//! Lines differ in height (a heading is shorter than a line of cards), so each line's top is
//! worked out here and the view draws them with a list that takes those heights
//! (`shile_ui::components::varied_list`). Also here: where the arrow keys move to (Up and Down
//! cross from one group into the next) and which cards a box drawn with the mouse touches.
//! Plain numbers only (pixels as `f32`, in the grid's own coordinates: x from its left edge, y
//! from the top of the first line), so it's tested without a window.

use crate::box_select::Hit;
use crate::card_grid::{CardGrid, Step, span};
use crate::grouping::Group;

/// What one line of the grid holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridLine {
    /// A group's heading (its index in the arrangement's groups).
    Heading(usize),
    /// A line of cards: the rows `first..first + len`.
    Cards { first: usize, len: usize },
}

/// The grid as lines: headings and lines of cards, with where each line starts.
#[derive(Clone, Debug, PartialEq)]
pub struct CardLines {
    grid: CardGrid,
    lines: Vec<GridLine>,
    /// Each line's top, then the end of the last line (one more than `lines`).
    tops: Vec<f32>,
    /// The lines holding cards (their indices in `lines`), top to bottom.
    card_lines: Vec<usize>,
    /// How many cards there are (rows shown).
    rows: usize,
}

impl CardLines {
    /// Lays out `grid`'s cards under `groups` (an empty list: not grouped, every card in one run),
    /// each heading `heading_h` high and each line of cards `grid.pitch_y`. A folded group has
    /// its heading only.
    pub fn new(grid: CardGrid, heading_h: f32, groups: &[Group]) -> Self {
        let mut layout = Self {
            grid,
            lines: Vec::new(),
            tops: vec![0.0],
            card_lines: Vec::new(),
            rows: 0,
        };
        if groups.is_empty() {
            layout.add_cards(0, grid.count);
        } else {
            for (g, group) in groups.iter().enumerate() {
                layout.add_line(GridLine::Heading(g), heading_h);
                layout.add_cards(group.first_row, group.shown);
            }
        }
        layout
    }

    fn add_line(&mut self, line: GridLine, height: f32) {
        let top = self.tops.last().copied().unwrap_or(0.0);
        self.lines.push(line);
        self.tops.push(top + height);
    }

    /// The lines of cards for the rows `first..first + count`.
    fn add_cards(&mut self, first: usize, count: usize) {
        let n = self.grid.per_line.max(1);
        let end = first + count;
        for start in (first..end).step_by(n) {
            self.card_lines.push(self.lines.len());
            let line = GridLine::Cards {
                first: start,
                len: n.min(end - start),
            };
            self.add_line(line, self.grid.pitch_y);
        }
        self.rows += count;
    }

    /// The grid's card sizes and spacing.
    pub fn grid(&self) -> &CardGrid {
        &self.grid
    }

    /// How many lines there are.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Whether there are no lines at all.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// What line `i` holds (`None` past the end).
    pub fn line(&self, i: usize) -> Option<GridLine> {
        self.lines.get(i).copied()
    }

    /// Each line's top, then where the last line ends.
    pub fn tops(&self) -> &[f32] {
        &self.tops
    }

    /// The line row `row`'s card is on (the first line if there are no cards).
    pub fn line_of(&self, row: usize) -> usize {
        self.card_line_of(row)
            .map_or(0, |k| self.card_lines.get(k).copied().unwrap_or(0))
    }

    /// Which line of cards (counted among lines of cards only) holds `row`.
    fn card_line_of(&self, row: usize) -> Option<usize> {
        if row >= self.rows {
            return None;
        }
        self.card_lines
            .partition_point(|&line| self.cards(line).0 <= row)
            .checked_sub(1)
    }

    /// Line `line`'s first row and how many cards it holds (none for a heading).
    fn cards(&self, line: usize) -> (usize, usize) {
        match self.lines.get(line) {
            Some(&GridLine::Cards { first, len }) => (first, len),
            _ => (0, 0),
        }
    }

    /// Where the cursor lands after `step` from `cursor`, or `None` with no cards. With no
    /// cursor yet, any step lands on the first card. Left and Right run on from card to card
    /// (across lines and groups); Up and Down keep to the column, going on into the next or
    /// previous group, to a line's last card when it's shorter (as in Explorer), and staying put
    /// at the top and bottom.
    pub fn target(&self, cursor: Option<usize>, step: Step) -> Option<usize> {
        let last = self.rows.checked_sub(1)?;
        let Some(at) = cursor.map(|at| at.min(last)) else {
            return Some(0);
        };
        Some(match step {
            Step::Left => at.saturating_sub(1),
            Step::Right => (at + 1).min(last),
            Step::Up => self.vertical(at, -1),
            Step::Down => self.vertical(at, 1),
            Step::LinesUp(lines) => self.vertical(at, -signed(lines.max(1))),
            Step::LinesDown(lines) => self.vertical(at, signed(lines.max(1))),
        })
    }

    /// The card `delta` lines of cards up (negative) or down from `at`, in the same column.
    fn vertical(&self, at: usize, delta: isize) -> usize {
        let Some(k) = self.card_line_of(at) else {
            return at;
        };
        let column = at - self.cards(self.card_lines[k]).0;
        let highest = self.card_lines.len().saturating_sub(1);
        let to = k.saturating_add_signed(delta).min(highest);
        if to == k {
            return at;
        }
        let (first, len) = self.cards(self.card_lines[to]);
        first + column.min(len.saturating_sub(1))
    }

    /// The cards a box with corners `a` and `b` (in either order; `(x, y)`) touches, or `None` if
    /// it touches none (it's all in the gaps, on headings or in the empty space). The anchor is
    /// the touched card nearest where the box started (`a`), the cursor the one nearest its
    /// moving corner.
    pub fn hit(&self, a: (f32, f32), b: (f32, f32)) -> Option<Hit> {
        let g = &self.grid;
        if self.rows == 0 || g.pitch_x <= 0.0 || g.pitch_y <= 0.0 {
            return None;
        }
        let (left, right) = (a.0.min(b.0), a.0.max(b.0));
        let (top, bottom) = (a.1.min(b.1), a.1.max(b.1));
        let columns = span(left, right, g.inset_x, g.pitch_x, g.card_w)?;
        let last_column = g.per_line.max(1) - 1;
        let columns = *columns.start()..=(*columns.end()).min(last_column);
        // From the line the box's top is in, down to the last line starting above its bottom.
        let from = self.tops.partition_point(|&t| t <= top).saturating_sub(1);
        let mut items = Vec::new();
        for (i, line) in self.lines.iter().enumerate().skip(from) {
            if self.tops[i] > bottom {
                break;
            }
            let GridLine::Cards { first, len } = *line else {
                continue;
            };
            let card_top = self.tops[i] + g.inset_y;
            if card_top + g.card_h <= top || card_top > bottom {
                continue;
            }
            items.extend(columns.clone().filter(|&c| c < len).map(|c| first + c));
        }
        let nearest = |to: (f32, f32)| {
            items.iter().copied().min_by(|&x, &y| {
                self.distance(x, to)
                    .partial_cmp(&self.distance(y, to))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        };
        let anchor = nearest(a)?;
        let cursor = nearest(b)?;
        Some(Hit {
            items,
            anchor,
            cursor,
        })
    }

    /// How far row `row`'s card middle is from `to` (squared; only compared).
    fn distance(&self, row: usize, to: (f32, f32)) -> f32 {
        let g = &self.grid;
        let line = self.line_of(row);
        let column = row.saturating_sub(self.cards(line).0);
        let x = g.inset_x + column as f32 * g.pitch_x + g.card_w / 2.0;
        let y = self.tops.get(line).copied().unwrap_or(0.0) + g.inset_y + g.card_h / 2.0;
        (x - to.0).powi(2) + (y - to.1).powi(2)
    }
}

/// A count of lines as a signed step (huge counts capped).
fn signed(lines: usize) -> isize {
    isize::try_from(lines).unwrap_or(isize::MAX)
}

#[cfg(test)]
mod tests;
