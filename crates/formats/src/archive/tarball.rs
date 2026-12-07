//! What a tar file holds, and its files, read from end to end (unpacked on the way if it's a
//! `.tar.gz`).

use std::cell::Cell;
use std::io::Read;
use std::time::{Duration, UNIX_EPOCH};

use super::{HandOver, Item, Problem, Receiver, Stamp, What, check, hand_over, is_disk};

/// A reader that stops when it's told not to go on, even in the middle of one big file.
struct Asking<'a, R> {
    inner: R,
    go_on: &'a mut dyn FnMut() -> bool,
    reads: u32,
    stopped: &'a Cell<bool>,
}

impl<R: Read> Read for Asking<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.reads = self.reads.wrapping_add(1);
        if self.reads.is_multiple_of(64) && !(self.go_on)() {
            self.stopped.set(true);
            return Err(std::io::Error::other("stopped"));
        }
        self.inner.read(buf)
    }
}

pub fn list(file: impl Read, go_on: &mut dyn FnMut() -> bool) -> Result<Vec<Item>, Problem> {
    let stopped = Cell::new(false);
    let problem = |e: std::io::Error| {
        if stopped.get() {
            Problem::Stopped
        } else if is_disk(&e) {
            Problem::Io(e)
        } else {
            Problem::Damaged
        }
    };
    let mut archive = tar::Archive::new(Asking {
        inner: file,
        go_on,
        reads: 0,
        stopped: &stopped,
    });
    let mut items = Vec::new();
    for item in archive.entries().map_err(problem)? {
        let item = item.map_err(problem)?;
        check(&items, &mut || true)?;
        let kind = item.header().entry_type();
        // Notes about the whole archive, not items.
        if kind.is_pax_global_extensions() {
            continue;
        }
        let modified = item.header().mtime().ok().and_then(|seconds| {
            UNIX_EPOCH
                .checked_add(Duration::from_secs(seconds))
                .map(Stamp::Moment)
        });
        items.push(Item {
            path: String::from_utf8_lossy(&item.path_bytes()).into_owned(),
            what: what(kind),
            size: item.size(),
            modified,
        });
    }
    Ok(items)
}

fn what(kind: tar::EntryType) -> What {
    if kind.is_dir() {
        What::Folder
    } else if kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse() {
        What::File
    } else {
        What::Other
    }
}

pub fn unpack(file: impl Read, receiver: &mut dyn Receiver) -> Result<(), Problem> {
    let problem = |e: std::io::Error| {
        if is_disk(&e) {
            Problem::Io(e)
        } else {
            Problem::Damaged
        }
    };
    // Between pieces: the receiver can't be asked while it's being handed one.
    let receiver = std::cell::RefCell::new(receiver);
    let stopped = Cell::new(false);
    let mut go_on = || receiver.try_borrow().map_or(true, |r| !r.stopped());
    let mut archive = tar::Archive::new(Asking {
        inner: file,
        go_on: &mut go_on,
        reads: 0,
        stopped: &stopped,
    });
    let told = |e| {
        if stopped.get() {
            Problem::Stopped
        } else {
            problem(e)
        }
    };
    // Counted exactly as `list` does.
    let mut index = 0;
    for item in archive.entries().map_err(told)? {
        let mut item = item.map_err(told)?;
        let kind = item.header().entry_type();
        if kind.is_pax_global_extensions() {
            continue;
        }
        let this = index;
        index += 1;
        if what(kind) != What::File || !receiver.borrow().wants(this) {
            continue;
        }
        hand_over(this, &mut item, &mut **receiver.borrow_mut()).map_err(|e| match e {
            HandOver::Enough => Problem::Stopped,
            HandOver::Read(e) => told(e),
        })?;
    }
    Ok(())
}
