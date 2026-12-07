//! Windows' "downloaded from the internet" note (Mark of the Web): a small text kept beside a
//! file's contents (its `Zone.Identifier` stream) by browsers and mail programs. Windows warns
//! before running such a file, Office opens it read-only, and previewers aren't given it.
//!
//! Only reading the note's words lives here; reading and changing it on the disk is the
//! platform's job (and [`crate::fs::Fs::download_note`]). Unblocking takes the note away; undo
//! puts back exactly the bytes it had ([`crate::file_ops`]).

use crate::fs::FsError;

/// The note's zone at or above which a file counts as blocked: 3 is "Internet", 4 "Restricted
/// sites". (1 and 2, "Local intranet" and "Trusted sites", aren't warned about.)
pub const INTERNET_ZONE: u32 = 3;

/// The longest note read (real ones are a few hundred bytes; a longer stream isn't a note
/// Shile would take away and put back).
pub const MAX_LEN: usize = 64 * 1024;

/// What reading a note longer than [`MAX_LEN`] reports.
pub const TOO_LONG: &str = "the download note is too long";

/// The zone number written in a note (`ZoneId=3`), if it says one.
pub fn zone_of(note: &[u8]) -> Option<u32> {
    String::from_utf8_lossy(note).lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("ZoneId")
            .then(|| value.trim().parse().ok())?
    })
}

/// Whether a file with this note is blocked (came from the Internet or a restricted site).
pub fn blocks(note: &[u8]) -> bool {
    zone_of(note).is_some_and(|zone| zone >= INTERNET_ZONE)
}

/// Whether a file counts as blocked, given what reading its note gave (`read`). A note that's
/// there but can't be read (access denied, in use, too long, no answer) counts as blocked, so a
/// downloaded file is never handed to a previewer by mistake. Only "no note", "no file" and the
/// drive not keeping notes at all (a USB stick, some shares: Windows calls the name invalid)
/// count as not blocked.
pub fn blocked_by(read: &Result<Option<Vec<u8>>, FsError>) -> bool {
    match read {
        Ok(Some(note)) => blocks(note),
        Ok(None) | Err(FsError::NotFound | FsError::NotADirectory) => false,
        Err(FsError::Other(why)) => why == TOO_LONG,
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zone_is_read_from_the_note() {
        assert_eq!(
            zone_of(b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/a.pdf\r\n"),
            Some(3)
        );
        assert_eq!(zone_of(b"[ZoneTransfer]\nzoneid = 4\n"), Some(4));
        assert_eq!(zone_of(b"[ZoneTransfer]\nReferrerUrl=x\n"), None);
    }

    #[test]
    fn only_the_internet_and_restricted_zones_block() {
        assert!(blocks(b"[ZoneTransfer]\r\nZoneId=3\r\n"));
        assert!(blocks(b"[ZoneTransfer]\r\nZoneId=4\r\n"));
        assert!(!blocks(b"[ZoneTransfer]\r\nZoneId=2\r\n"));
        assert!(!blocks(b"[ZoneTransfer]\r\n"));
        assert!(!blocks(b""));
    }

    #[test]
    fn a_note_that_cannot_be_read_counts_as_blocked() {
        assert!(blocked_by(&Ok(Some(
            b"[ZoneTransfer]
ZoneId=3
"
            .to_vec()
        ))));
        assert!(!blocked_by(&Ok(Some(
            b"[ZoneTransfer]
ZoneId=1
"
            .to_vec()
        ))));
        assert!(!blocked_by(&Ok(None)));
        assert!(!blocked_by(&Err(FsError::NotFound)));
        assert!(blocked_by(&Err(FsError::AccessDenied)));
        assert!(blocked_by(&Err(FsError::InUse)));
        assert!(blocked_by(&Err(FsError::Other(TOO_LONG.to_owned()))));
        // A drive that can't keep notes (FAT): Windows says the stream's name is invalid.
        assert!(!blocked_by(&Err(FsError::Other(
            "The filename, directory name, or volume label syntax is incorrect.".to_owned()
        ))));
    }
}
