//! Windows' thumbnail pixels made ready to draw.
//!
//! Windows hands thumbnails over as 32-bit pixels whose colours are already multiplied by their
//! transparency ("premultiplied"), and a picture with no transparency at all (a photo) often
//! comes with every alpha byte at 0. [`straighten`] turns both into plain colours with a separate
//! alpha, the form Shile draws: no alpha at all means fully solid.

/// Straightens `bgra` (4 bytes per pixel: blue, green, red, alpha) in place: all-zero alpha
/// becomes solid, otherwise the colours are divided back out of the alpha.
pub fn straighten(bgra: &mut [u8]) {
    let (pixels, _rest) = bgra.as_chunks_mut::<4>();
    if pixels.iter().all(|px| px[3] == 0) {
        for px in pixels {
            px[3] = u8::MAX;
        }
        return;
    }
    for px in pixels {
        let alpha = u32::from(px[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut px[..3] {
            let straight = (u32::from(*channel) * 255 + alpha / 2) / alpha;
            *channel = u8::try_from(straight).unwrap_or(u8::MAX);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_without_alpha_becomes_solid() {
        let mut px = vec![10, 20, 30, 0, 40, 50, 60, 0];
        straighten(&mut px);
        assert_eq!(px, vec![10, 20, 30, 255, 40, 50, 60, 255]);
    }

    #[test]
    fn half_see_through_colours_are_divided_back_out() {
        // Pure red at half strength, premultiplied: 128 of 255 red, alpha 128.
        let mut px = vec![0, 0, 128, 128, 0, 0, 0, 0, 1, 2, 3, 255];
        straighten(&mut px);
        assert_eq!(px, vec![0, 0, 255, 128, 0, 0, 0, 0, 1, 2, 3, 255]);
    }

    #[test]
    fn colours_brighter_than_their_alpha_are_capped() {
        // Not valid premultiplied, but Windows' add-ons aren't always tidy.
        let mut px = vec![200, 0, 0, 100];
        straighten(&mut px);
        assert_eq!(px, vec![255, 0, 0, 100]);
    }
}
