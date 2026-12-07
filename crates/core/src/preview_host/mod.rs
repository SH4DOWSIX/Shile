//! Live previews by Windows' own previewers (Phase 4 task 4; PLAN.md §5.5, S8).
//!
//! PDF, Word, Excel, Outlook mail and other formats are previewed by the previewer (preview
//! handler) their program gives Windows, the same one Explorer's preview pane uses. Previewers
//! are other programs' add-ons, so they run in a helper process, `shile.exe --preview-host`,
//! whose window is placed inside Shile's preview pane.
//!
//! - [`protocol`]: the messages between Shile and the helper.
//! - [`slots`]: Shile's record of what each preview pane shows, turning each frame into the few
//!   messages that change something, and the files that can't be previewed.
//! - [`cover_samples`]: the points checked to see whether something of Shile's (a menu, a
//!   dialog) is drawn over a preview, which then hides (a window can't be drawn over).

pub mod protocol;
pub mod slots;

/// Points spread over a rectangle (`x`, `y`, `width`, `height`), `across` × `down` of them,
/// including points just inside its edges: where to check whether anything covers it.
pub fn cover_samples(
    (x, y, width, height): (f32, f32, f32, f32),
    across: u32,
    down: u32,
) -> Vec<(f32, f32)> {
    let across = across.max(2);
    let down = down.max(2);
    // Half a pixel in, so a point on the edge counts as inside.
    let inset = 0.5_f32.min(width / 2.0).min(height / 2.0);
    let (left, top) = (x + inset, y + inset);
    let (w, h) = (width - 2.0 * inset, height - 2.0 * inset);
    let mut points = Vec::with_capacity((across * down) as usize);
    for row in 0..down {
        for column in 0..across {
            points.push((
                left + w * column as f32 / (across - 1) as f32,
                top + h * row as f32 / (down - 1) as f32,
            ));
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_reach_every_edge_and_stay_inside() {
        let points = cover_samples((10.0, 20.0, 100.0, 50.0), 3, 2);
        assert_eq!(points.len(), 6);
        assert_eq!(points[0], (10.5, 20.5));
        assert_eq!(points[2], (109.5, 20.5));
        assert_eq!(points[5], (109.5, 69.5));
        for (x, y) in points {
            assert!((10.0..110.0).contains(&x) && (20.0..70.0).contains(&y));
        }
    }
}
