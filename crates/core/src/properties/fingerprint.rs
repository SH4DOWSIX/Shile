//! A file's SHA-256 fingerprint (the Properties card, Phase 4 task 6), to check a download is
//! the file its website meant: the site gives the fingerprint, the card works it out.
//!
//! Reads from any [`Read`], so the caller opens the file (on a helper thread: a big file takes
//! a while) and tests can use bytes in memory. It can be stopped part-way, and says how far it
//! has got.

use std::io::{ErrorKind, Read};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest as _, Sha256};

/// How much is read at a time.
const CHUNK: usize = 1 << 20;

/// The SHA-256 of everything `reader` holds, as 64 lowercase hex digits. `progress` hears how
/// many bytes have been read after each chunk. `Ok(None)` if `stop` was set before the end.
pub fn sha256(
    reader: &mut dyn Read,
    stop: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> std::io::Result<Option<String>> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut done = 0u64;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let chunk = buffer.get(..read).unwrap_or_default();
        hasher.update(chunk);
        done = done.saturating_add(read as u64);
        progress(done);
    }
    Ok(Some(hex(&hasher.finalize())))
}

/// Bytes as lowercase hex digits.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _infallible = write!(out, "{b:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn known_fingerprints() {
        let stop = AtomicBool::new(false);
        let abc = sha256(&mut Cursor::new(b"abc"), &stop, |_| {}).unwrap();
        assert_eq!(abc.as_deref(), Some(ABC));
        let empty = sha256(&mut Cursor::new(b""), &stop, |_| {}).unwrap();
        assert_eq!(empty.as_deref(), Some(EMPTY));
    }

    #[test]
    fn big_input_reports_progress_in_chunks() {
        let stop = AtomicBool::new(false);
        let data = vec![7u8; CHUNK * 2 + 5];
        let mut heard = Vec::new();
        let digest = sha256(&mut Cursor::new(&data), &stop, |n| heard.push(n)).unwrap();
        assert!(digest.is_some());
        assert_eq!(heard.last().copied(), Some(data.len() as u64));
        assert!(heard.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn stopping_gives_nothing() {
        let stop = AtomicBool::new(false);
        let data = vec![1u8; CHUNK * 3];
        let digest = sha256(&mut Cursor::new(&data), &stop, |_| {
            stop.store(true, Ordering::Relaxed);
        })
        .unwrap();
        assert_eq!(digest, None);
    }
}
