//! Draws one entry of the painted menu: the hover highlight (rounded, inset from the menu's
//! edges), the icon or tick, the text, the shortcut and the submenu arrow; or a line.
//!
//! Ticks, dots and arrows are symbols from Windows' own icon font, so they stay smooth at every
//! size. Windows would draw its own submenu arrow over the entry afterwards; the entry is taken
//! out of the drawing area once done, which stops that.

use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, AlphaBlend, BITMAP, BLENDFUNCTION, DRAW_TEXT_FORMAT, DT_CENTER,
    DT_END_ELLIPSIS, DT_HIDEPREFIX, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DrawTextW, ExcludeClipRect, FillRect, GetObjectW, GetStockObject, HALFTONE, HDC, HGDIOBJ,
    NULL_PEN, RoundRect, SRCCOPY, SetBkMode, SetStretchBltMode, SetTextColor, StretchBlt,
    TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_CHECKED, ODS_DISABLED, ODS_GRAYED, ODS_NOACCEL, ODS_SELECTED,
};
use windows::Win32::UI::WindowsAndMessaging::WM_DRAWITEM;

use super::gdi::{MemoryDc, Selected, colour};
use super::{Entry, Forward, Icon, Kind, Painter, TextEntry, text_width};

/// Windows' icon font: a tick ("CheckMark").
const TICK: u16 = 0xE73E;
/// A dot, for one choice of several ("RadioBullet").
const DOT: u16 = 0xE915;
/// A submenu's arrow ("ChevronRight").
const ARROW: u16 = 0xE76C;

/// Draws `entry` as Windows asks in `item`.
pub(super) fn entry(painter: &Painter, entry: &Entry, item: &DRAWITEMSTRUCT, forward: Forward<'_>) {
    let dc = item.hDC;
    let area = item.rcItem;
    // SAFETY: Windows gave a live surface for this entry; the brush is the painter's.
    unsafe { FillRect(dc, &raw const area, painter.background.0) };
    match &entry.kind {
        Kind::Line => line(painter, dc, area),
        Kind::Text(text) => text_entry(painter, text, item, forward),
    }
    // SAFETY: the same surface; only its drawing area changes, for the rest of this drawing.
    let _left = unsafe { ExcludeClipRect(dc, area.left, area.top, area.right, area.bottom) };
}

/// A 1 px line across the middle (hairlines stay 1 px at every size).
fn line(painter: &Painter, dc: HDC, area: RECT) {
    let middle = area.top + (area.bottom - area.top) / 2;
    let rule = RECT {
        left: area.left,
        top: middle,
        right: area.right,
        bottom: middle + 1,
    };
    // SAFETY: a live surface and the painter's brush.
    unsafe { FillRect(dc, &raw const rule, painter.line.0) };
}

fn text_entry(painter: &Painter, text: &TextEntry, item: &DRAWITEMSTRUCT, forward: Forward<'_>) {
    let sizes = painter.sizes;
    let look = &painter.look;
    let dc = item.hDC;
    let area = item.rcItem;
    let state = item.itemState.0;
    let selected = state & ODS_SELECTED.0 != 0;
    let disabled = state & (ODS_GRAYED.0 | ODS_DISABLED.0) != 0;
    let checked = state & ODS_CHECKED.0 != 0;
    let keyboard_cues = state & ODS_NOACCEL.0 == 0;

    if selected {
        highlight(painter, dc, area);
    }
    let main = if disabled { look.faint } else { look.text };
    let quiet = if disabled { look.faint } else { look.muted };
    // SAFETY: a live surface; text is drawn over what's there.
    let _mode = unsafe { SetBkMode(dc, TRANSPARENT) };

    let left = area.left + sizes.inset + sizes.padding;
    let mut right = area.right - sizes.inset - sizes.padding;
    let icon = RECT {
        left,
        top: area.top,
        right: left + sizes.icon,
        bottom: area.bottom,
    };
    if checked {
        symbol(painter, dc, if text.radio { DOT } else { TICK }, icon, main);
    } else {
        match text.icon {
            Icon::None => {}
            Icon::Bitmap(bitmap) => picture(dc, bitmap, icon, sizes.icon),
            Icon::AddOnDraws => {
                // The add-on draws its own icon into the icon's square, given its own data back.
                let square = centred_square(icon, sizes.icon);
                let mut asked = *item;
                asked.rcItem = square;
                asked.itemData = text.data;
                let _answered = forward(
                    WM_DRAWITEM,
                    WPARAM(0),
                    LPARAM(std::ptr::from_ref(&asked) as isize),
                );
            }
        }
    }

    if text.arrow_column {
        let arrow = RECT {
            left: right - sizes.icon,
            top: area.top,
            right,
            bottom: area.bottom,
        };
        if text.submenu {
            symbol(painter, dc, ARROW, arrow, quiet);
        }
        right -= sizes.icon + sizes.gap;
    }
    let label_left = left + sizes.icon + sizes.gap;
    if !text.shortcut.is_empty() {
        let mut keys = RECT {
            left: label_left,
            top: area.top,
            right,
            bottom: area.bottom,
        };
        let _font = Selected::new(dc, HGDIOBJ(painter.text.0.0));
        write(dc, &text.shortcut, &mut keys, quiet, DT_RIGHT | DT_NOPREFIX);
        right -= text_width(&painter.text, &text.shortcut, true) + sizes.gap * 3;
    }
    let mut label = RECT {
        left: label_left,
        top: area.top,
        right: right.max(label_left),
        bottom: area.bottom,
    };
    let font = if text.bold {
        &painter.bold
    } else {
        &painter.text
    };
    let _font = Selected::new(dc, HGDIOBJ(font.0.0));
    let mut format = DT_LEFT | DT_END_ELLIPSIS;
    if !keyboard_cues {
        format |= DT_HIDEPREFIX;
    }
    write(dc, &text.label, &mut label, main, format);
}

/// The hover highlight: inset from the menu's sides, a little short of the entry's top and
/// bottom so neighbours keep a gap, with rounded corners.
fn highlight(painter: &Painter, dc: HDC, area: RECT) {
    let sizes = painter.sizes;
    let edge = (sizes.inset / 4).max(1);
    let corner = sizes.radius * 2;
    // SAFETY: a live surface; the pen and brush are put back before returning. With no pen,
    // RoundRect stops 1 px short on the right and bottom, so those edges are pushed out by one.
    unsafe {
        let _pen = Selected::new(dc, GetStockObject(NULL_PEN));
        let _brush = Selected::new(dc, HGDIOBJ(painter.highlight.0.0));
        let _drawn = RoundRect(
            dc,
            area.left + sizes.inset,
            area.top + edge,
            area.right - sizes.inset + 1,
            area.bottom - edge + 1,
            corner,
            corner,
        );
    }
}

/// One symbol from Windows' icon font, centred in `place`.
fn symbol(painter: &Painter, dc: HDC, glyph: u16, mut place: RECT, rgb: u32) {
    let _font = Selected::new(dc, HGDIOBJ(painter.symbols.0.0));
    write(dc, &[glyph], &mut place, rgb, DT_CENTER | DT_NOPREFIX);
}

/// Writes `text` on one line, centred top to bottom in `place`.
fn write(dc: HDC, text: &[u16], place: &mut RECT, rgb: u32, format: DRAW_TEXT_FORMAT) {
    let mut copy = text.to_vec();
    // SAFETY: a live surface with a font selected; `copy` and `place` are the caller's.
    unsafe {
        let _was = SetTextColor(dc, colour(rgb));
        DrawTextW(
            dc,
            &mut copy,
            std::ptr::from_mut(place),
            format | DT_SINGLELINE | DT_VCENTER,
        );
    }
}

/// A `size` × `size` square centred in `place`.
fn centred_square(place: RECT, size: i32) -> RECT {
    let left = place.left + (place.right - place.left - size) / 2;
    let top = place.top + (place.bottom - place.top - size) / 2;
    RECT {
        left,
        top,
        right: left + size,
        bottom: top + size,
    }
}

/// Draws an add-on's icon picture centred in `place`: at its own size if it fits (no blur),
/// shrunk to `size` if it's bigger. 32-bit pictures keep their see-through parts.
fn picture(dc: HDC, bitmap: HBITMAP, place: RECT, size: i32) {
    let mut info = BITMAP::default();
    let length = i32::try_from(std::mem::size_of::<BITMAP>()).unwrap_or(0);
    // SAFETY: `info` is a local of the size given.
    let read = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            length,
            Some(std::ptr::from_mut(&mut info).cast()),
        )
    };
    if read == 0 {
        return;
    }
    let (width, height) = (info.bmWidth, info.bmHeight.abs());
    if width <= 0 || height <= 0 {
        return;
    }
    let shrink = (size as f32 / width.max(height) as f32).min(1.);
    // Rounded and no bigger than the picture, so the casts can't wrap.
    let (drawn_w, drawn_h) = (
        ((width as f32 * shrink).round() as i32).max(1),
        ((height as f32 * shrink).round() as i32).max(1),
    );
    let x = place.left + (place.right - place.left - drawn_w) / 2;
    let y = place.top + (place.bottom - place.top - drawn_h) / 2;
    let Some(source) = MemoryDc::new() else {
        return;
    };
    let _picture = source.select(HGDIOBJ(bitmap.0));
    // SAFETY: both surfaces are live; the picture is selected into `source`.
    unsafe {
        if info.bmBitsPixel == 32 {
            let blend = BLENDFUNCTION {
                BlendOp: u8::try_from(AC_SRC_OVER).unwrap_or(0),
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: u8::try_from(AC_SRC_ALPHA).unwrap_or(1),
            };
            let _drawn = AlphaBlend(
                dc, x, y, drawn_w, drawn_h, source.0, 0, 0, width, height, blend,
            );
        } else {
            let _mode = SetStretchBltMode(dc, HALFTONE);
            let _drawn = StretchBlt(
                dc,
                x,
                y,
                drawn_w,
                drawn_h,
                Some(source.0),
                0,
                0,
                width,
                height,
                SRCCOPY,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_is_centred() {
        let place = RECT {
            left: 10,
            top: 100,
            right: 26,
            bottom: 128,
        };
        assert_eq!(
            centred_square(place, 16),
            RECT {
                left: 10,
                top: 106,
                right: 26,
                bottom: 122
            }
        );
    }
}
