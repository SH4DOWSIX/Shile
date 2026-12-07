//! SVG pictures drawn into pixels for previews (Windows makes no thumbnails for SVG files).
//!
//! Drawn by resvg, the library GPUI itself uses, scaled to fit a given size. An SVG can refer to
//! other files and web addresses for its pictures; only pictures written inside the SVG itself
//! (`data:` addresses) are drawn, so previewing one never reads another file or goes online
//! (S7). Text in an SVG is drawn with the fonts installed in Windows, found once on first use.

use std::sync::{Arc, LazyLock};

use resvg::{tiny_skia, usvg};

/// Installed fonts, found once (it takes a moment), for text inside SVGs.
static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

/// A drawn picture: straight (not premultiplied) blue-green-red-alpha pixels, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width × height × 4` bytes.
    pub bgra: Vec<u8>,
}

/// Why an SVG couldn't be drawn.
#[derive(Debug, PartialEq, Eq)]
pub enum SvgError {
    /// It isn't a readable SVG.
    Unreadable,
    /// It has no size to draw.
    Empty,
}

/// Draws `data` (an SVG file, or a compressed `.svgz` one) so its longer side is `side` pixels
/// (smaller pictures are scaled up, so icons fill the space too).
pub fn render(data: &[u8], side: u32) -> Result<Picture, SvgError> {
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            // Files and web addresses: not followed.
            resolve_string: Box::new(|_, _| None),
        },
        fontdb: FONTS.clone(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(data, &options).map_err(|e| {
        log::debug!("SVG not drawn: {e}");
        SvgError::Unreadable
    })?;
    let size = tree.size();
    let longer = size.width().max(size.height());
    if longer.is_nan() || longer <= 0.0 || side == 0 {
        return Err(SvgError::Empty);
    }
    let scale = side as f32 / longer;
    let width = ((size.width() * scale).round() as u32).clamp(1, side);
    let height = ((size.height() * scale).round() as u32).clamp(1, side);
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(SvgError::Empty)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(Picture {
        width,
        height,
        bgra: straight_bgra(pixmap.data()),
    })
}

/// Premultiplied red-green-blue-alpha (tiny-skia's) to straight blue-green-red-alpha.
fn straight_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
        let un = |c: u8| -> u8 {
            if a == 0 {
                0
            } else {
                ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
            }
        };
        out.extend_from_slice(&[un(b), un(g), un(r), a]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
        <rect width="20" height="10" fill="#ff0000"/></svg>"##;

    #[test]
    fn draws_scaled_to_fit_in_blue_green_red_order() {
        let p = render(SQUARE.as_bytes(), 64).expect("drawn");
        assert_eq!((p.width, p.height), (64, 32));
        assert_eq!(p.bgra.len(), 64 * 32 * 4);
        assert_eq!(&p.bgra[..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn half_see_through_colours_stay_true() {
        assert_eq!(straight_bgra(&[100, 50, 0, 128]), [0, 100, 199, 128]);
        assert_eq!(straight_bgra(&[0, 0, 0, 0]), [0, 0, 0, 0]);
    }

    #[test]
    fn rubbish_is_refused() {
        assert_eq!(render(b"not an svg", 64), Err(SvgError::Unreadable));
        let empty = r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0"/>"#;
        assert!(render(empty.as_bytes(), 64).is_err());
    }

    /// A solid 8×8 picture (SVG, since this build of resvg reads no PNG), and the same written
    /// as a `data:` address.
    const DOT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>"#;
    const DOT_DATA: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='8' height='8'%3E%3Crect width='8' height='8'/%3E%3C/svg%3E";

    fn picture_svg(href: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
                width="8" height="8"><image width="8" height="8" xlink:href="{href}"/></svg>"#
        )
    }

    #[test]
    fn pictures_inside_the_svg_are_drawn_but_other_files_are_not_read() {
        let inside = render(picture_svg(DOT_DATA).as_bytes(), 8).expect("drawn");
        assert!(inside.bgra.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        // The same picture as a file beside it: left out.
        let dir = tempfile::tempdir().expect("temp folder");
        let file = dir.path().join("dot.svg");
        std::fs::write(&file, DOT).expect("written");
        let outside = render(picture_svg(&file.to_string_lossy()).as_bytes(), 8).expect("drawn");
        assert!(outside.bgra.iter().all(|&b| b == 0));
    }
}
