//! What a zip file holds, from the list at its end, and its files unpacked.

use std::io::{Read, Seek};
use std::time::{Duration, UNIX_EPOCH};

use zip::result::ZipError;
use zip::{ExtraField, ZipArchive};

use super::{HandOver, Item, Problem, Receiver, Stamp, What, check, hand_over, is_disk};

pub fn list(file: impl Read + Seek, go_on: &mut dyn FnMut() -> bool) -> Result<Vec<Item>, Problem> {
    let mut archive = ZipArchive::new(file).map_err(problem)?;
    let mut items = Vec::new();
    for i in 0..archive.len() {
        check(&items, go_on)?;
        // Raw: only its details, so a locked or oddly packed file is listed too.
        let item = archive.by_index_raw(i).map_err(problem)?;
        let exact = item.extra_data_fields().find_map(|field| match field {
            ExtraField::ExtendedTimestamp(times) => times.mod_time(),
            _ => None,
        });
        let modified = match exact {
            Some(seconds) => Some(Stamp::Moment(
                UNIX_EPOCH + Duration::from_secs(seconds.into()),
            )),
            None => item.last_modified().map(|at| Stamp::Clock {
                year: at.year(),
                month: at.month(),
                day: at.day(),
                hour: at.hour(),
                minute: at.minute(),
                second: at.second(),
            }),
        };
        items.push(Item {
            path: match item.name() {
                Ok(name) => name.into_owned(),
                Err(_) => String::from_utf8_lossy(item.name_raw()).into_owned(),
            },
            what: if item.is_symlink() {
                What::Other
            } else if item.is_dir() {
                What::Folder
            } else {
                What::File
            },
            size: item.size(),
            modified,
        });
    }
    Ok(items)
}

pub fn unpack(
    file: impl Read + Seek,
    password: Option<&str>,
    receiver: &mut dyn Receiver,
) -> Result<(), Problem> {
    let mut archive = ZipArchive::new(file).map_err(problem)?;
    let mut wanted = Vec::new();
    for i in 0..archive.len() {
        if receiver.wants(i) {
            let item = archive.by_index_raw(i).map_err(problem)?;
            if item.is_dir() || item.is_symlink() {
                continue;
            }
            let locked = item.encrypted();
            // Said before anything is unpacked, not when the first locked one is reached.
            if locked && password.is_none() {
                return Err(Problem::NeedsPassword);
            }
            wanted.push((i, locked));
        }
    }
    for (i, locked) in wanted {
        let mut item = match password {
            Some(password) if locked => archive.by_index_decrypt(i, password.as_bytes()),
            _ => archive.by_index(i),
        }
        .map_err(problem)?;
        hand_over(i, &mut item, receiver).map_err(|e| match e {
            HandOver::Enough => Problem::Stopped,
            HandOver::Read(e) if is_disk(&e) => Problem::Io(e),
            // The old way of locking lets one wrong password in 256 through: then it's nonsense.
            HandOver::Read(_) if locked => Problem::WrongPassword,
            HandOver::Read(_) => Problem::Damaged,
        })?;
    }
    Ok(())
}

fn problem(e: ZipError) -> Problem {
    match e {
        ZipError::Io(e) if is_disk(&e) => Problem::Io(e),
        ZipError::InvalidPassword => Problem::WrongPassword,
        ZipError::UnsupportedArchive(_) | ZipError::CompressionMethodNotSupported(_) => {
            Problem::Unsupported
        }
        _ => Problem::Damaged,
    }
}
