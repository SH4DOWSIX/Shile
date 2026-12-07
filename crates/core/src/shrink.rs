//! Shrinks a picture's pixels to a smaller square size, for Windows' file icons: they come in
//! fixed sizes (16, 32, 48 px…), and Shile draws them at whatever the UI scale and the screen's
//! scaling make (say 24 px), so the next bigger one is shrunk to fit exactly. Drawn at their exact
//! size they stay sharp; stretched up, they'd look soft.
//!
//! Each new pixel is the average of the old pixels it covers, weighted by how much of each it
//! covers ("area averaging", the usual best way to make pictures smaller). Colours are weighted by
//! their opacity, so the see-through edges of an icon don't pick up a dark fringe.

/// Shrinks `pixels` (`width` × `height`, 4 bytes each, colour channels then alpha last, rows from
/// the top) to `size` × `size`. A picture that isn't bigger than `size`, or whose byte count
/// doesn't match its size, comes back unchanged.
pub fn shrink_square(pixels: &[u8], width: u32, height: u32, size: u32) -> (Vec<u8>, u32, u32) {
    let (w, h, s) = (width as usize, height as usize, size as usize);
    if s == 0 || (w <= s && h <= s) || pixels.len() != w * h * 4 {
        return (pixels.to_vec(), width, height);
    }
    let (step_x, step_y) = (w as f32 / s as f32, h as f32 / s as f32);
    let mut out = vec![0u8; s * s * 4];
    for oy in 0..s {
        let (y0, y1) = (oy as f32 * step_y, (oy + 1) as f32 * step_y);
        for ox in 0..s {
            let (x0, x1) = (ox as f32 * step_x, (ox + 1) as f32 * step_x);
            // Opacity-weighted colour sums, opacity sum, and the area covered.
            let mut sum = [0f32; 4];
            let mut area = 0f32;
            for (sy, cover_y) in spans(y0, y1, h) {
                for (sx, cover_x) in spans(x0, x1, w) {
                    let cover = cover_x * cover_y;
                    let i = (sy * w + sx) * 4;
                    let alpha = f32::from(pixels[i + 3]) / 255.;
                    for c in 0..3 {
                        sum[c] += f32::from(pixels[i + c]) * alpha * cover;
                    }
                    sum[3] += alpha * cover;
                    area += cover;
                }
            }
            let o = (oy * s + ox) * 4;
            if sum[3] > 0. && area > 0. {
                for c in 0..3 {
                    out[o + c] = to_byte(sum[c] / sum[3]);
                }
                out[o + 3] = to_byte(sum[3] / area * 255.);
            }
        }
    }
    (out, size, size)
}

/// The old pixels from `start` to `end` along one side (`len` long), each with how much of it the
/// span covers (0 to 1).
fn spans(start: f32, end: f32, len: usize) -> impl Iterator<Item = (usize, f32)> {
    let first = start.floor() as usize;
    let last = (end.ceil() as usize).min(len);
    (first..last).filter_map(move |i| {
        let cover = (end.min(i as f32 + 1.) - start.max(i as f32)).max(0.);
        (cover > 0.).then_some((i, cover))
    })
}

fn to_byte(value: f32) -> u8 {
    value.round().clamp(0., 255.) as u8
}

/// How far a picture's visible part reaches from its top left corner: the larger of the right
/// and bottom edges of its pixels that aren't fully see-through (0 for a picture with none).
/// Windows hands out a small icon in the top left corner of a 256 px canvas when a file type has
/// no big icon; this tells those apart from real big ones.
pub fn visible_reach(bgra: &[u8], width: u32) -> u32 {
    let width = width.max(1) as usize;
    let mut reach = 0;
    for (i, px) in bgra.as_chunks::<4>().0.iter().enumerate() {
        if px[3] != 0 {
            let (x, y) = (i % width, i / width);
            reach = reach.max(x + 1).max(y + 1);
        }
    }
    u32::try_from(reach).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, px: [u8; 4]) -> Vec<u8> {
        px.repeat((width * height) as usize)
    }

    #[test]
    fn a_solid_picture_keeps_its_colour() {
        let (out, w, h) = shrink_square(&solid(32, 32, [10, 120, 250, 255]), 32, 32, 24);
        assert_eq!((w, h), (24, 24));
        assert_eq!(out.len(), 24 * 24 * 4);
        assert!(out.chunks(4).all(|p| p == [10, 120, 250, 255]));
    }

    #[test]
    fn halving_averages_each_block_of_four() {
        // Two opaque white pixels and two fully see-through black ones: half-opaque white, with
        // no grey from the see-through pixels' black.
        let pixels = [
            [255, 255, 255, 255],
            [0, 0, 0, 0],
            [0, 0, 0, 0],
            [255, 255, 255, 255],
        ]
        .concat();
        let (out, w, h) = shrink_square(&pixels, 2, 2, 1);
        assert_eq!((w, h), (1, 1));
        assert_eq!(out, [255, 255, 255, 128]);
    }

    #[test]
    fn small_enough_or_odd_pictures_come_back_unchanged() {
        let small = solid(16, 16, [1, 2, 3, 4]);
        assert_eq!(shrink_square(&small, 16, 16, 24), (small.clone(), 16, 16));
        assert_eq!(shrink_square(&small, 16, 16, 16), (small.clone(), 16, 16));
        assert_eq!(
            shrink_square(&small[..8], 16, 16, 8),
            (small[..8].to_vec(), 16, 16)
        );
    }

    #[test]
    fn a_fully_see_through_picture_stays_see_through() {
        let (out, ..) = shrink_square(&solid(48, 48, [200, 0, 0, 0]), 48, 48, 20);
        assert!(out.chunks(4).all(|p| p[3] == 0));
    }

    #[test]
    fn visible_reach_finds_the_furthest_visible_pixel() {
        // 4 × 4, see-through except the pixel at (2, 1).
        let mut px = vec![0u8; 4 * 4 * 4];
        px[(4 + 2) * 4 + 3] = 255;
        assert_eq!(visible_reach(&px, 4), 3);
        // And one at (0, 3): it reaches the bottom.
        px[(3 * 4) * 4 + 3] = 10;
        assert_eq!(visible_reach(&px, 4), 4);
        assert_eq!(visible_reach(&[0u8; 64], 4), 0);
    }
}
