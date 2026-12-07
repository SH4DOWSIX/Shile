//! Making archives (Phase 6 task 2c): [`pack`] asks a [`Giver`] for each file's contents and writes
//! the archive to wherever it's told. It opens no file itself.
//!
//! - Zip: each file packed on its own (Deflate), locked with AES-256. Exact dates beside the clock
//!   ones every program reads.
//! - 7z: files packed together ([`BLOCK`] bytes or so at a time, so taking one out of a big archive
//!   doesn't unpack all of it), LZMA2 on several threads. Locked with AES-256, names too.
//! - tar.gz: the plain kind every Linux and Mac reads. Can't be locked.

use std::cell::{Cell, RefCell};
use std::io::{BufWriter, Read, Seek, Write};
use std::num::NonZero;
use std::time::{SystemTime, UNIX_EPOCH};

use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options};
use sevenz_rust2::{
    ArchiveEntry, ArchiveWriter, EncoderConfiguration, NtTime, Password, SourceReader,
};
use zip::write::{FullFileOptions, SimpleFileOptions};
use zip::{AesMode, CompressionMethod, DateTime, ZipWriter};

use super::{Enough, Packing, Problem, Stamp};

/// How many bytes of files a 7z packs together before starting afresh.
const BLOCK: u64 = 1 << 30;

/// How hard 7z works its password into a key (2 to this power rounds), as 7-Zip does. The library's
/// own choice is 8, which makes passwords quick to guess.
const KEY_ROUNDS_POWER: u8 = 19;

/// Files this big need a zip's larger kind of entry (well under 4 GiB, as packing can add a little).
const LARGE: u64 = 0xF000_0000;

/// How many bytes are asked for at a time.
const PIECE: usize = 256 * 1024;

/// How hard to try to make it small.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Squeeze {
    Faster,
    Normal,
    Smallest,
}

/// One item to pack.
#[derive(Clone, Debug)]
pub struct NewItem {
    /// Its place, with `/` between folders.
    pub path: String,
    pub is_folder: bool,
    /// A file's size when it was found (it may have changed since: [`Giver::start`] says).
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// The same on the local clock ([`Stamp::Clock`]), which is what a zip keeps.
    pub clock: Option<Stamp>,
}

/// Gives [`pack`] the files' contents, one after the other. Any of them may answer [`Enough`] to stop;
/// whoever does knows why.
pub trait Giver {
    /// Begins the file at `index`; says how many bytes it will give.
    fn start(&mut self, index: usize) -> Result<u64, Enough>;
    /// Puts the next bytes in `into`, and says how many (0 only once all have been given).
    fn piece(&mut self, into: &mut [u8]) -> Result<usize, Enough>;
}

/// Packs `items` into `out`, which is empty. [`Problem::Stopped`] when `giver` had enough,
/// [`Problem::Io`] when `out` couldn't be written.
pub fn pack(
    out: impl Write + Seek,
    packing: Packing,
    squeeze: Squeeze,
    password: Option<&str>,
    items: &[NewItem],
    giver: &mut dyn Giver,
) -> Result<(), Problem> {
    let source = Source {
        giver: RefCell::new(giver),
        ahead: RefCell::new(Ahead {
            bytes: vec![0; PIECE],
            from: 0,
            to: 0,
        }),
        stopped: Cell::new(false),
    };
    let out = BufWriter::with_capacity(PIECE, out);
    let went = match packing {
        Packing::Zip => zip_up(out, squeeze, password, items, &source),
        Packing::SevenZip => seven(out, squeeze, password, items, &source),
        Packing::TarGz => tar_gz(out, squeeze, items, &source),
        Packing::Tar => Err(Problem::Unsupported),
    };
    // The libraries word the giver's stop as a read that failed.
    if source.stopped.get() {
        return Err(Problem::Stopped);
    }
    went
}

/// The giver, shared by the readers of all the files.
struct Source<'a> {
    giver: RefCell<&'a mut dyn Giver>,
    /// Bytes given and not read yet (7z reads a few at a time).
    ahead: RefCell<Ahead>,
    stopped: Cell<bool>,
}

struct Ahead {
    bytes: Vec<u8>,
    from: usize,
    to: usize,
}

impl Source<'_> {
    fn stop(&self) -> std::io::Error {
        self.stopped.set(true);
        std::io::Error::other("stopped")
    }

    fn start(&self, index: usize) -> std::io::Result<u64> {
        let started = self.giver.borrow_mut().start(index);
        started.map_err(|Enough| self.stop())
    }

    fn piece(&self, into: &mut [u8]) -> std::io::Result<usize> {
        let mut ahead = self.ahead.borrow_mut();
        if ahead.from == ahead.to {
            let given = self.giver.borrow_mut().piece(&mut ahead.bytes);
            ahead.to = given.map_err(|Enough| self.stop())?;
            ahead.from = 0;
        }
        let n = into.len().min(ahead.to - ahead.from);
        into[..n].copy_from_slice(&ahead.bytes[ahead.from..ahead.from + n]);
        ahead.from += n;
        Ok(n)
    }
}

/// Reads the file started last.
struct Contents<'a, 'b>(&'a Source<'b>);

impl Read for Contents<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.piece(buf)
    }
}

fn copy(source: &Source, out: &mut impl Write) -> std::io::Result<()> {
    let mut piece = vec![0; PIECE];
    loop {
        match source.piece(&mut piece)? {
            0 => return Ok(()),
            n => out.write_all(&piece[..n])?,
        }
    }
}

fn zip_up(
    out: impl Write + Seek,
    squeeze: Squeeze,
    password: Option<&str>,
    items: &[NewItem],
    source: &Source,
) -> Result<(), Problem> {
    let level = deflate_level(squeeze);
    let mut zip = ZipWriter::new(out);
    for (i, item) in items.iter().enumerate() {
        let options = dated(item)?;
        if item.is_folder {
            zip.add_directory(&item.path, options)
                .map_err(zip_problem)?;
            continue;
        }
        let size = source.start(i).map_err(Problem::Io)?;
        let options = options
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(level.into()))
            .large_file(size >= LARGE);
        let options = match password {
            Some(password) => options.with_aes_encryption(AesMode::Aes256, password),
            None => options,
        };
        zip.start_file(&item.path, options).map_err(zip_problem)?;
        copy(source, &mut zip).map_err(Problem::Io)?;
    }
    let mut out = zip.finish().map_err(zip_problem)?;
    out.flush().map_err(Problem::Io)
}

/// A zip entry's dates.
fn dated<'a>(item: &NewItem) -> Result<FullFileOptions<'a, 'a>, Problem> {
    let mut options = SimpleFileOptions::default();
    if let Some(Stamp::Clock {
        year,
        month,
        day,
        hour,
        minute,
        second,
    }) = item.clock
        // A zip knows no date before 1980.
        && let Ok(at) = DateTime::from_date_and_time(year, month, day, hour, minute, second)
    {
        options = options.last_modified_time(at);
    }
    // Kept as a number that programs read as signed: only until 2038.
    let exact = seconds(item.modified).filter(|&s| i32::try_from(s).is_ok());
    match exact.and_then(|s| u32::try_from(s).ok()) {
        Some(exact) => options
            .with_extended_timestamp(Some(exact), None, None)
            .map_err(zip_problem),
        None => Ok(options.into_full_options()),
    }
}

fn zip_problem(e: zip::result::ZipError) -> Problem {
    match e {
        zip::result::ZipError::Io(e) => Problem::Io(e),
        other => Problem::Io(std::io::Error::other(other.to_string())),
    }
}

fn seven(
    out: impl Write + Seek,
    squeeze: Squeeze,
    password: Option<&str>,
    items: &[NewItem],
    source: &Source,
) -> Result<(), Problem> {
    let mut seven = ArchiveWriter::new(out).map_err(seven_problem)?;
    // Made afresh for each block: what's random in a lock mustn't be used twice.
    let methods = |size: u64| {
        let mut methods: Vec<EncoderConfiguration> = Vec::new();
        if let Some(password) = password {
            let mut lock = AesEncoderOptions::new(Password::from(password));
            lock.num_cycles_power = KEY_ROUNDS_POWER;
            methods.push(lock.into());
        }
        methods.push(lzma(squeeze, size).into());
        methods
    };
    let mut files = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if !item.is_folder && item.size > 0 {
            files.push(i);
            continue;
        }
        // Folders and empty files have no contents to pack together.
        let has_grown = !item.is_folder && source.start(i).map_err(Problem::Io)? > 0;
        if has_grown {
            seven.set_content_methods(methods(0));
        }
        let contents = has_grown.then_some(Contents(source));
        let mut entry = seven_entry(item);
        entry.has_stream = has_grown;
        seven
            .push_archive_entry(entry, contents)
            .map_err(seven_problem)?;
    }
    let mut rest = files.as_slice();
    while !rest.is_empty() {
        let (count, size) = block_of(rest.iter().map(|&i| items[i].size));
        let (block, after) = rest.split_at(count);
        rest = after;
        seven.set_content_methods(methods(size));
        let entries = block.iter().map(|&i| seven_entry(&items[i])).collect();
        let readers = block
            .iter()
            .map(|&index| {
                SourceReader::new(InTurn {
                    source,
                    index,
                    at: At::Before,
                })
            })
            .collect();
        seven
            .push_archive_entries(entries, readers)
            .map_err(seven_problem)?;
    }
    // The list of names is locked too.
    seven.set_content_methods(methods(0));
    let mut out = seven.finish().map_err(Problem::Io)?;
    out.flush().map_err(Problem::Io)
}

/// How many of the files with these `sizes` are packed together, and how big they are.
fn block_of(sizes: impl Iterator<Item = u64>) -> (usize, u64) {
    let (mut count, mut total) = (0, 0u64);
    for size in sizes {
        if count > 0 && total.saturating_add(size) > BLOCK {
            break;
        }
        count += 1;
        total = total.saturating_add(size);
    }
    (count, total)
}

fn seven_entry(item: &NewItem) -> ArchiveEntry {
    let mut entry = if item.is_folder {
        ArchiveEntry::new_directory(&item.path)
    } else {
        ArchiveEntry::new_file(&item.path)
    };
    if let Some(modified) = item.modified.and_then(|at| NtTime::try_from(at).ok()) {
        entry.has_last_modified_date = true;
        entry.last_modified_date = modified;
    }
    entry
}

/// How to pack a block of `size` bytes. Each thread takes about eleven times the dictionary in memory,
/// so the harder it tries, the fewer there are.
fn lzma(squeeze: Squeeze, size: u64) -> Lzma2Options {
    const MIB: u64 = 1 << 20;
    let (level, dictionary, most) = match squeeze {
        Squeeze::Faster => (1, MIB, 8),
        Squeeze::Normal => (6, 8 * MIB, 8),
        Squeeze::Smallest => (8, 32 * MIB, 2),
    };
    let chunk = dictionary * 4;
    let threads = std::thread::available_parallelism()
        .map_or(1, NonZero::get)
        .min(most);
    let mut options = if size > chunk && threads > 1 {
        Lzma2Options::from_level_mt(level, u32::try_from(threads).unwrap_or(1), chunk)
    } else {
        Lzma2Options::from_level(level)
    };
    // No bigger than what there is to look back on.
    let needed = size.next_power_of_two().clamp(MIB / 4, dictionary);
    options.set_dictionary_size(u32::try_from(needed).unwrap_or(u32::MAX));
    options
}

/// One of the files packed together: begun when the one before it has been read.
struct InTurn<'a, 'b> {
    source: &'a Source<'b>,
    index: usize,
    at: At,
}

enum At {
    Before,
    Reading,
    Done,
}

impl Read for InTurn<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if matches!(self.at, At::Before) {
            self.source.start(self.index)?;
            self.at = At::Reading;
        }
        if matches!(self.at, At::Done) || buf.is_empty() {
            return Ok(0);
        }
        let n = self.source.piece(buf)?;
        if n == 0 {
            self.at = At::Done;
        }
        Ok(n)
    }
}

fn seven_problem(e: sevenz_rust2::Error) -> Problem {
    match e {
        sevenz_rust2::Error::Io(e, _) => Problem::Io(e),
        other => Problem::Io(std::io::Error::other(other.to_string())),
    }
}

fn tar_gz(
    out: impl Write,
    squeeze: Squeeze,
    items: &[NewItem],
    source: &Source,
) -> Result<(), Problem> {
    let level = flate2::Compression::new(deflate_level(squeeze));
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(out, level));
    for (i, item) in items.iter().enumerate() {
        let mut header = tar::Header::new_gnu();
        header.set_mtime(seconds(item.modified).unwrap_or(0));
        let added = if item.is_folder {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_mode(0o755);
            header.set_size(0);
            let path = format!("{}/", item.path);
            tar.append_data(&mut header, path, std::io::empty())
        } else {
            header.set_entry_type(tar::EntryType::Regular);
            header.set_mode(0o644);
            header.set_size(source.start(i).map_err(Problem::Io)?);
            tar.append_data(&mut header, &item.path, Contents(source))
        };
        added.map_err(Problem::Io)?;
    }
    let mut out = tar
        .into_inner()
        .and_then(flate2::write::GzEncoder::finish)
        .map_err(Problem::Io)?;
    out.flush().map_err(Problem::Io)
}

/// Deflate's level, for zips and tar.gz files.
fn deflate_level(squeeze: Squeeze) -> u32 {
    match squeeze {
        Squeeze::Faster => 1,
        Squeeze::Normal => 6,
        Squeeze::Smallest => 9,
    }
}

/// Seconds since 1970 (`None` before).
fn seconds(at: Option<SystemTime>) -> Option<u64> {
    Some(at?.duration_since(UNIX_EPOCH).ok()?.as_secs())
}
