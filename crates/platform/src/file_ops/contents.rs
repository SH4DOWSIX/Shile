//! Opening files to check copies against their originals ([`shile_core::file_ops::verify`]). Only
//! ever reads.
//!
//! A copy just made is still in Windows' memory, so reading it the usual way would compare the
//! original with what Windows *meant* to write. [`Uncached`] asks for the drive's own data instead
//! (`FILE_FLAG_NO_BUFFERING`; Windows first writes out what's still waiting). Such reads must start
//! at, and go into memory at, multiples of the drive's sector size, so it reads in big aligned
//! blocks and hands out pieces. A place that doesn't offer this (some network drives) is read the
//! usual way, and the log says so.

use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;

use shile_core::FsError;
use shile_core::file_ops::verify::Contents;

use crate::{errors, file_start, long_path};

/// `FILE_FLAG_NO_BUFFERING`.
const NO_BUFFERING: u32 = 0x2000_0000;
/// `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`: no other program is kept waiting.
const SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
/// `ERROR_INVALID_PARAMETER` and `ERROR_NOT_SUPPORTED`: unbuffered reading isn't offered here.
const NOT_OFFERED: [i32; 2] = [87, 50];
/// Every drive's sector size divides this.
const ALIGNMENT: usize = 4096;
/// How much is read at a time.
const BLOCK: usize = 1 << 20;

/// Opens real files.
pub struct DiskContents;

impl Contents for DiskContents {
    fn original(&self, path: &Path) -> Result<Box<dyn Read>, FsError> {
        match file_start::open_whole(path)? {
            Some(file) => Ok(Box::new(file)),
            // Reading it would download it (S7).
            None => Err(FsError::Other("its contents are only online".to_owned())),
        }
    }

    fn copy(&self, path: &Path) -> Result<Box<dyn Read>, FsError> {
        match Uncached::open(path) {
            Ok(reader) => Ok(Box::new(reader)),
            Err(e) if e.raw_os_error().is_some_and(|c| NOT_OFFERED.contains(&c)) => {
                log::warn!("a copy can't be read past Windows' memory here: {e}");
                let usual = File::open(long_path::long(path)).map_err(|e| self.error(e))?;
                Ok(Box::new(usual))
            }
            Err(e) => Err(self.error(e)),
        }
    }

    fn error(&self, error: std::io::Error) -> FsError {
        match error.raw_os_error().and_then(|c| u32::try_from(c).ok()) {
            Some(code) => errors::from_win32(code),
            None => error.into(),
        }
    }
}

/// A file read from the drive itself, not from Windows' memory.
struct Uncached {
    file: File,
    /// Room for a block and for starting it at a multiple of [`ALIGNMENT`].
    buffer: Vec<u8>,
    /// Where the block starts in `buffer`.
    start: usize,
    /// How much of the block holds data, and how much of that was handed out.
    filled: usize,
    given: usize,
    /// The last block was short: there's no more.
    ended: bool,
}

impl Uncached {
    /// Opens `path` and reads its first block (so a place that can't do this says so here).
    fn open(path: &Path) -> std::io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_ALL)
            .custom_flags(NO_BUFFERING)
            .open(long_path::long(path))?;
        let buffer = vec![0u8; BLOCK + ALIGNMENT];
        let start = buffer.as_ptr().align_offset(ALIGNMENT);
        let mut this = Self {
            file,
            buffer,
            start,
            filled: 0,
            given: 0,
            ended: false,
        };
        this.next_block()?;
        Ok(this)
    }

    fn next_block(&mut self) -> std::io::Result<()> {
        self.given = 0;
        self.filled = 0;
        if self.ended {
            return Ok(());
        }
        let block = self
            .buffer
            .get_mut(self.start..self.start + BLOCK)
            .ok_or_else(|| std::io::Error::other("no room for a block"))?;
        self.filled = self.file.read(block)?;
        // Only the file's end gives an uneven amount; the next read couldn't start there.
        self.ended = self.filled == 0 || !self.filled.is_multiple_of(ALIGNMENT);
        Ok(())
    }
}

impl Read for Uncached {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.given == self.filled {
            self.next_block()?;
        }
        let from = self.start + self.given;
        let mut rest = self
            .buffer
            .get(from..self.start + self.filled)
            .unwrap_or_default();
        let n = rest.read(out)?;
        self.given += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(reader: &mut dyn Read) -> Vec<u8> {
        let mut all = Vec::new();
        reader
            .read_to_end(&mut all)
            .unwrap_or_else(|e| panic!("{e}"));
        all
    }

    /// Sizes around the edges of sectors and blocks come back whole, however they're read.
    #[test]
    fn every_size_is_read_whole_from_the_drive() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("file.bin");
        for size in [
            0,
            1,
            511,
            512,
            513,
            ALIGNMENT,
            ALIGNMENT + 1,
            BLOCK - 1,
            BLOCK,
            BLOCK + 1,
            BLOCK * 2 + ALIGNMENT + 7,
        ] {
            let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            std::fs::write(&path, &bytes).unwrap_or_else(|e| panic!("{e}"));
            let mut direct = Uncached::open(&path).unwrap_or_else(|e| panic!("{size}: {e}"));
            assert!(read(&mut direct) == bytes, "{size} bytes, unbuffered");
            let mut original = DiskContents
                .original(&path)
                .unwrap_or_else(|e| panic!("{e}"));
            assert!(read(&mut original) == bytes, "{size} bytes");
        }
    }

    #[test]
    fn errors_are_told_in_shiles_words() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let missing = DiskContents.copy(&dir.path().join("no.txt")).err();
        assert_eq!(missing, Some(FsError::NotFound));
        let path = dir.path().join("held.txt");
        std::fs::write(&path, "x").unwrap_or_else(|e| panic!("{e}"));
        let _held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(DiskContents.copy(&path).err(), Some(FsError::InUse));
    }
}
