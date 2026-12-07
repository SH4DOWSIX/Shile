//! What Shile and its thumbnail helper say to each other.
//!
//! Shile writes one [`ThumbRequest`] per line on the helper's input (JSON, like the menu
//! helper's). The helper answers on its output with [`Reply`] frames in binary, because
//! thumbnails are big: a 256 × 256 one is 256 KB of pixels, which as text would be several
//! times that.
//!
//! A frame: the marker `SHTH`, the request's number (8 bytes), what it is (1 byte), width and
//! height (4 bytes each, little-endian), then for a picture `width × height × 4` bytes of pixels.
//! The marker lets Shile notice at once if anything else ever writes to the helper's output (an
//! add-on printing, say): it then stops that helper rather than misread pictures.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use super::{MAX_SIZE, Thumbnail};
use crate::exact_path::ExactPath;

/// Starts every frame.
const MARKER: [u8; 4] = *b"SHTH";

/// A frame's fixed part: marker, number, kind, width, height.
const HEADER_LEN: usize = 4 + 8 + 1 + 4 + 4;

/// No picture is bigger than this on a side (twice the biggest asked for, as some add-ons give
/// a little more than asked); anything bigger means the frame is garbled.
const MAX_SIDE: u32 = MAX_SIZE * 2;

/// Shile asks for one file's thumbnail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThumbRequest {
    /// Shile's number for it; the reply carries it back.
    pub id: u64,
    /// The file.
    pub path: ExactPath,
    /// The longest side wanted, in pixels.
    pub size: u32,
}

/// What the helper says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// It's started and waiting for requests.
    Ready,
    /// Request `id`'s thumbnail.
    Picture { id: u64, thumb: Thumbnail },
    /// Request `id`'s file has no thumbnail (or couldn't be read).
    Nothing { id: u64 },
}

/// The frame's kind byte.
const READY: u8 = 0;
const PICTURE: u8 = 1;
const NOTHING: u8 = 2;

/// Writes `reply` as one frame (not flushed).
pub fn write_reply(out: &mut impl Write, reply: &Reply) -> io::Result<()> {
    let (id, kind, width, height, pixels): (u64, u8, u32, u32, &[u8]) = match reply {
        Reply::Ready => (0, READY, 0, 0, &[]),
        Reply::Picture { id, thumb } => {
            if !thumb.is_whole() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the pixels don't fill the picture",
                ));
            }
            (*id, PICTURE, thumb.width, thumb.height, &thumb.bgra)
        }
        Reply::Nothing { id } => (*id, NOTHING, 0, 0, &[]),
    };
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(&MARKER);
    header[4..12].copy_from_slice(&id.to_le_bytes());
    header[12] = kind;
    header[13..17].copy_from_slice(&width.to_le_bytes());
    header[17..21].copy_from_slice(&height.to_le_bytes());
    out.write_all(&header)?;
    out.write_all(pixels)
}

/// Why a frame couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("couldn't read: {0}")]
    Io(#[from] io::Error),
    #[error("garbled frame: {0}")]
    Garbled(String),
}

/// Reads the next frame. `Ok(None)`: the helper's output ended cleanly between frames.
pub fn read_reply(input: &mut impl Read) -> Result<Option<Reply>, ReadError> {
    let mut header = [0u8; HEADER_LEN];
    let mut got = 0;
    while got < HEADER_LEN {
        match input.read(&mut header[got..]) {
            Ok(0) if got == 0 => return Ok(None),
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    if header[..4] != MARKER {
        return Err(ReadError::Garbled(format!(
            "no marker: {:?}",
            String::from_utf8_lossy(&header[..4])
        )));
    }
    let number = |range: std::ops::Range<usize>| {
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(&header[range]);
        u32::from_le_bytes(bytes)
    };
    let mut id_bytes = [0u8; 8];
    id_bytes.copy_from_slice(&header[4..12]);
    let id = u64::from_le_bytes(id_bytes);
    let (width, height) = (number(13..17), number(17..21));
    match header[12] {
        READY => Ok(Some(Reply::Ready)),
        NOTHING => Ok(Some(Reply::Nothing { id })),
        PICTURE => {
            if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
                return Err(ReadError::Garbled(format!("a {width} × {height} picture")));
            }
            let mut bgra = vec![0u8; width as usize * height as usize * 4];
            input.read_exact(&mut bgra)?;
            Ok(Some(Reply::Picture {
                id,
                thumb: Thumbnail {
                    width,
                    height,
                    bgra,
                },
            }))
        }
        other => Err(ReadError::Garbled(format!("unknown kind {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Reply {
        Reply::Picture {
            id: 7,
            thumb: Thumbnail {
                width: 2,
                height: 1,
                bgra: vec![1, 2, 3, 4, 5, 6, 7, 8],
            },
        }
    }

    #[test]
    fn frames_read_back_as_written() {
        let mut line = Vec::new();
        for reply in [Reply::Ready, picture(), Reply::Nothing { id: u64::MAX }] {
            write_reply(&mut line, &reply).expect("written");
        }
        let mut input = line.as_slice();
        assert_eq!(read_reply(&mut input).expect("read"), Some(Reply::Ready));
        assert_eq!(read_reply(&mut input).expect("read"), Some(picture()));
        assert_eq!(
            read_reply(&mut input).expect("read"),
            Some(Reply::Nothing { id: u64::MAX })
        );
        assert_eq!(read_reply(&mut input).expect("read"), None, "clean end");
    }

    #[test]
    fn stray_text_on_the_line_is_noticed() {
        let mut input: &[u8] = b"hello from an add-on, this isn't a frame";
        assert!(matches!(read_reply(&mut input), Err(ReadError::Garbled(_))));
    }

    #[test]
    fn a_frame_cut_short_is_an_error_not_an_end() {
        let mut line = Vec::new();
        write_reply(&mut line, &picture()).expect("written");
        line.truncate(line.len() - 1);
        assert!(read_reply(&mut line.as_slice()).is_err());
        assert!(read_reply(&mut &line[..10]).is_err());
    }

    #[test]
    fn huge_sizes_are_refused_before_reading_pixels() {
        let mut line = Vec::new();
        write_reply(&mut line, &picture()).expect("written");
        line[13..17].copy_from_slice(&100_000u32.to_le_bytes());
        assert!(matches!(
            read_reply(&mut line.as_slice()),
            Err(ReadError::Garbled(_))
        ));
    }

    #[test]
    fn pixels_that_dont_fill_the_picture_arent_sent() {
        let reply = Reply::Picture {
            id: 1,
            thumb: Thumbnail {
                width: 2,
                height: 2,
                bgra: vec![0; 4],
            },
        };
        assert!(write_reply(&mut Vec::new(), &reply).is_err());
    }

    #[test]
    fn requests_travel_as_json_lines() {
        let request = ThumbRequest {
            id: 3,
            path: ExactPath(vec![u16::from(b'a'), 0xD800]),
            size: 256,
        };
        let line = crate::shell_menu::encode(&request).expect("encoded");
        assert!(!line.contains('\n'));
        let back: ThumbRequest = crate::shell_menu::decode(&line).expect("decoded");
        assert_eq!(back, request);
    }
}
