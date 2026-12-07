//! Putting a page's scraps of text together into words and lines, by where they're drawn.

/// Scraps further apart than this much of the text's size are separate words (a space is usually a
/// quarter of it).
const WORD_GAP: f32 = 0.17;
/// Scraps starting this far (of the text's size) above or below the last one are another line.
const LINE_STEP: f32 = 0.5;
/// A scrap starting this far back over the last one starts a line of its own.
const STEP_BACK: f32 = 0.6;

/// A place and size on the page, as PDFs write them: `[a b c d e f]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Matrix(pub [f32; 6]);

impl Matrix {
    pub const ONE: Self = Self([1., 0., 0., 1., 0., 0.]);

    /// Moved by `x`, `y`.
    pub fn moved(x: f32, y: f32) -> Self {
        Self([1., 0., 0., 1., x, y])
    }

    /// This one, then `outer`.
    pub fn then(self, outer: Self) -> Self {
        let ([a, b, c, d, e, f], [oa, ob, oc, od, oe, of]) = (self.0, outer.0);
        Self([
            a * oa + b * oc,
            a * ob + b * od,
            c * oa + d * oc,
            c * ob + d * od,
            e * oa + f * oc + oe,
            e * ob + f * od + of,
        ])
    }
}

/// Lines being put together.
#[derive(Debug, Default)]
pub(super) struct Layout {
    lines: Vec<String>,
    line: String,
    /// Where the last scrap ended.
    end: Option<(f32, f32)>,
}

impl Layout {
    /// Adds a scrap of text drawn from `start` to `end`, `size` high (before `start`'s scale).
    pub fn add(&mut self, text: &str, start: Matrix, end: Matrix, size: f32) {
        if text.is_empty() {
            return;
        }
        let [a, b, _, _, x, y] = start.0;
        let scale = a.hypot(b);
        let size = size * scale;
        if let Some((from_x, from_y)) = self.end
            && size > 0.
        {
            // How far the scrap is from the end of the last one: along the line of text, and
            // across it (so text drawn sideways works too).
            let (dx, dy) = (x - from_x, y - from_y);
            let along = (dx * a + dy * b) / scale;
            let across = (dy * a - dx * b) / scale;
            if across.abs() > size * LINE_STEP || along < -size * STEP_BACK {
                self.lines.push(std::mem::take(&mut self.line));
            } else if along > size * WORD_GAP && !self.line.ends_with(' ') {
                self.line.push(' ');
            }
        }
        self.line.push_str(text);
        self.end = Some((end.0[4], end.0[5]));
    }

    /// The lines put together since last asked; at the page's `end` the last one too.
    pub fn take_lines(&mut self, end: bool) -> Vec<String> {
        if end {
            self.lines.push(std::mem::take(&mut self.line));
            self.end = None;
        }
        let mut lines = std::mem::take(&mut self.lines);
        lines.retain(|line| !line.trim().is_empty());
        lines
    }
}
