//! Which Windows this is, by build number (10.0.18362 is Windows 10 version 1903; 22000 and up
//! is Windows 11), for features that only some builds have.
//!
//! Read from the registry, because Windows' own version calls answer "8" to programs that don't
//! declare newer versions in their manifest.

use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::w;

/// Windows' build number, or `None` if it can't be read.
pub fn build() -> Option<u32> {
    let mut text = [0u16; 32];
    let mut size = u32::try_from(std::mem::size_of_val(&text)).ok()?;
    // SAFETY: the key and value names are constants; `text` and `size` are locals the call writes
    // at most `size` bytes into.
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if read.is_err() {
        log::debug!("couldn't read Windows' build number: {read:?}");
        return None;
    }
    parse(&text)
}

/// The number in a nul-terminated UTF-16 text.
fn parse(text: &[u16]) -> Option<u32> {
    let end = text.iter().position(|&u| u == 0).unwrap_or(text.len());
    String::from_utf16(text.get(..end)?)
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_number_is_read() {
        let wide = |s: &str| s.encode_utf16().chain([0, 55]).collect::<Vec<u16>>();
        assert_eq!(parse(&wide("26100")), Some(26100));
        assert_eq!(parse(&wide("")), None);
        assert_eq!(parse(&wide("x")), None);
        // This PC runs Windows 10 or 11.
        assert!(build().is_some_and(|b| b >= 10240));
    }
}
