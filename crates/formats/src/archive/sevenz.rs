//! What a 7z file holds, from the list at its end, and its files unpacked.

use std::io::{Read, Seek};
use std::time::{Duration, UNIX_EPOCH};

use sevenz_rust2::{Archive, BlockDecoder, Error, NtTime, Password};

use super::{HandOver, Item, Problem, Receiver, Stamp, What, check, hand_over, is_disk};

/// The most memory a file may ask for to be unpacked, in KiB (a hostile one can ask for any).
const MEMORY_KIB: usize = 2 * 1024 * 1024;

pub fn list(
    mut file: impl Read + Seek,
    password: Option<&str>,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Vec<Item>, Problem> {
    let archive = read(&mut file, password)?;
    let mut items = Vec::new();
    for item in &archive.files {
        check(&items, go_on)?;
        items.push(Item {
            path: item.name.clone(),
            what: if item.is_anti_item {
                What::Other
            } else if item.is_directory {
                What::Folder
            } else {
                What::File
            },
            size: item.size,
            modified: item
                .has_last_modified_date
                .then(|| moment(item.last_modified_date))
                .flatten(),
        });
    }
    Ok(items)
}

fn read(file: &mut (impl Read + Seek), password: Option<&str>) -> Result<Archive, Problem> {
    let key = password.map_or_else(Password::empty, Password::from);
    Archive::read_with_memory_limit(file, &key, MEMORY_KIB).map_err(|e| match problem(e) {
        // A list unlocked with the wrong password is nonsense.
        Problem::Damaged if password.is_some() => Problem::Locked,
        other => other,
    })
}

pub fn unpack(
    mut file: impl Read + Seek,
    password: Option<&str>,
    receiver: &mut dyn Receiver,
) -> Result<(), Problem> {
    let archive = read(&mut file, password)?;
    let is_wanted = |receiver: &dyn Receiver, i: usize| {
        let item = &archive.files[i];
        !item.is_directory && !item.is_anti_item && receiver.wants(i)
    };
    if password.is_none()
        && (0..archive.files.len()).any(|i| archive.is_file_encrypted(i) && is_wanted(receiver, i))
    {
        return Err(Problem::NeedsPassword);
    }
    let key = password.map_or_else(Password::empty, Password::from);
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| u32::try_from(n.get()).unwrap_or(1))
        .min(16);
    let mut in_a_block = vec![false; archive.files.len()];
    // Blocks come in their files' order, so each one's first file is after the last one's.
    let mut next = 0;
    for block in 0..archive.blocks.len() {
        let decoder = BlockDecoder::new_with_memory_limit(
            threads, MEMORY_KIB, block, &archive, &key, &mut file,
        );
        // Files are packed together in blocks; each is told by being the very one in the list.
        let entries = decoder.entries();
        let Some(first) = entries.first().and_then(|e| {
            (next..archive.files.len()).find(|&i| std::ptr::eq(&archive.files[i], e))
        }) else {
            continue;
        };
        let count = entries.len();
        in_a_block[first..first + count].fill(true);
        next = first + count;
        let Some(last) = (first..first + count)
            .rev()
            .find(|&i| is_wanted(receiver, i))
        else {
            continue;
        };
        let locked = archive.is_file_encrypted(last);
        let mut at = first;
        let mut failed = None;
        let went = decoder.for_each_entries(&mut |_, contents| {
            let this = at;
            at += 1;
            let done = if is_wanted(receiver, this) {
                hand_over(this, contents, receiver)
            } else {
                read_past(contents, receiver)
            };
            if let Err(why) = done {
                failed = Some(why);
                return Ok(false);
            }
            // Nothing more is wanted from this block: the rest isn't unpacked.
            Ok(this < last)
        });
        let nonsense = if locked {
            Problem::WrongPassword
        } else {
            Problem::Damaged
        };
        match (failed, went) {
            (Some(HandOver::Enough), _) => return Err(Problem::Stopped),
            (Some(HandOver::Read(e)), _) if is_disk(&e) => return Err(Problem::Io(e)),
            (Some(HandOver::Read(_)), _) => return Err(nonsense),
            (None, Err(e)) => {
                return Err(match problem(e) {
                    Problem::Damaged | Problem::Locked => nonsense,
                    other => other,
                });
            }
            (None, Ok(_)) => {}
        }
    }
    // Empty files aren't in any block.
    for (i, in_a_block) in in_a_block.into_iter().enumerate() {
        if !in_a_block && is_wanted(receiver, i) {
            receiver.start(i)?;
            receiver.finish()?;
        }
    }
    Ok(())
}

/// Reads to the end of a file that isn't wanted (those after it can't be unpacked without it),
/// stopping when told.
fn read_past(contents: &mut dyn Read, receiver: &dyn Receiver) -> Result<(), HandOver> {
    let mut piece = vec![0; 256 * 1024];
    loop {
        if receiver.stopped() {
            return Err(HandOver::Enough);
        }
        match contents.read(&mut piece) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(HandOver::Read(e)),
        }
    }
}

/// Windows' own time (tenths of microseconds since 1601); `None` before 1970 or absurdly late (the
/// library's own conversion panics on those).
fn moment(time: NtTime) -> Option<Stamp> {
    const UNIX_OFFSET: u64 = 116_444_736_000_000_000;
    let ticks = u64::from(time).checked_sub(UNIX_OFFSET)?;
    let since = Duration::new(ticks / 10_000_000, (ticks % 10_000_000) as u32 * 100);
    UNIX_EPOCH.checked_add(since).map(Stamp::Moment)
}

fn problem(e: Error) -> Problem {
    match e {
        Error::Io(e, _) | Error::FileOpen(e, _) if is_disk(&e) => Problem::Io(e),
        Error::PasswordRequired | Error::MaybeBadPassword(_) => Problem::Locked,
        // How a locked list looks to a reader that can't unlock it.
        Error::UnsupportedCompressionMethod(method) if method.contains("AES") => Problem::Locked,
        Error::UnsupportedCompressionMethod(_)
        | Error::Unsupported(_)
        | Error::UnsupportedVersion { .. }
        | Error::ExternalUnsupported
        | Error::MaxMemLimited { .. } => Problem::Unsupported,
        Error::EntryLimitExceeded { .. } => Problem::TooMany,
        _ => Problem::Damaged,
    }
}
