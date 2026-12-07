//! Fetching one address from the web, with Windows' own web client (WinHTTP): its proxy settings and
//! its certificate checks. The only network code in Shile (safety rule S7), used only by
//! `app::updates` after the user asks; a source fence holds both.
//!
//! Only `https` (debug builds also take `http://127.0.0.1`, for trying things out), also after being
//! sent on to another address. Nothing about the user or the PC is sent: the client is "Shile", with
//! no version, cookies or sign-in.
//!
//! **Blocks**: call off the UI thread.

use core::ffi::c_void;

use windows::Win32::Foundation::GetLastError;
use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR, ERROR_WINHTTP_NAME_NOT_RESOLVED,
    ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{Error, HSTRING, PCWSTR, w};

use crate::errors::win32_code;

/// How long each step (finding the server, connecting, each piece of the answer) may take, in ms.
const PATIENCE_MS: i32 = 15_000;
const CHUNK: usize = 64 * 1024;

/// Why an address couldn't be fetched.
#[derive(Debug, thiserror::Error)]
pub enum WebError {
    /// The server couldn't be reached, or stopped answering.
    #[error("no connection ({0})")]
    Unreachable(String),
    /// The connection can't be trusted (a wrong certificate, or not `https`).
    #[error("the connection isn't secure")]
    NotSecure,
    /// The server answered with this number instead (404: not there).
    #[error("the server answered {0}")]
    Refused(u32),
    /// More than the caller allowed.
    #[error("the answer is too long")]
    TooLong,
    /// The caller stopped it, or couldn't use a piece.
    #[error("{0}")]
    Stopped(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

impl From<Error> for WebError {
    fn from(error: Error) -> Self {
        match win32_code(&error) {
            Some(
                ERROR_WINHTTP_NAME_NOT_RESOLVED
                | ERROR_WINHTTP_CANNOT_CONNECT
                | ERROR_WINHTTP_CONNECTION_ERROR
                | ERROR_WINHTTP_TIMEOUT,
            ) => Self::Unreachable(format!("{:#x}", error.code().0)),
            Some(ERROR_WINHTTP_SECURE_FAILURE) => Self::NotSecure,
            _ => Self::Other(format!("Windows' web client: {:#x}", error.code().0)),
        }
    }
}

/// One of WinHTTP's handles, closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, WebError> {
        if handle.is_null() {
            // SAFETY: reads this thread's last error, set by the call that gave no handle.
            let code = unsafe { GetLastError() };
            return Err(Error::from(code).into());
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle WinHTTP gave, closed once.
        if let Err(e) = unsafe { WinHttpCloseHandle(self.0) } {
            log::debug!("couldn't close a web handle: {e}");
        }
    }
}

/// An address taken apart.
#[derive(Debug, PartialEq, Eq)]
struct Address<'a> {
    secure: bool,
    server: &'a str,
    port: u16,
    path: &'a str,
}

/// Takes `url` apart. `None` if Shile won't fetch it.
fn address(url: &str) -> Option<Address<'_>> {
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None => (false, url.strip_prefix("http://")?),
    };
    let (host, path) = rest.split_at(rest.find('/')?);
    let (server, port) = match host.split_once(':') {
        Some((server, port)) => (server, port.parse().ok()?),
        None => (host, if secure { 443 } else { 80 }),
    };
    let allowed = secure || (cfg!(debug_assertions) && server == "127.0.0.1");
    (allowed && !server.is_empty()).then_some(Address {
        secure,
        server,
        port,
        path,
    })
}

/// Fetches `url`, handing over the answer piece by piece. Gives up after `most` bytes, or when `take`
/// returns an error. The answer may end early without an error: the caller checks what it got.
pub fn fetch(
    url: &str,
    most: u64,
    mut take: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<(), WebError> {
    let to = address(url).ok_or(WebError::NotSecure)?;
    // SAFETY: plain strings that outlive the call; the handle is checked and closed by `Handle`.
    let session = Handle::new(unsafe {
        WinHttpOpen(
            w!("Shile"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    })?;
    // SAFETY: an open session handle.
    unsafe {
        WinHttpSetTimeouts(
            session.0,
            PATIENCE_MS,
            PATIENCE_MS,
            PATIENCE_MS,
            PATIENCE_MS,
        )
    }?;
    let server = HSTRING::from(to.server);
    // SAFETY: an open session and a string that outlives the call.
    let connection = Handle::new(unsafe { WinHttpConnect(session.0, &server, to.port, 0) })?;
    let path = HSTRING::from(to.path);
    let flags = if to.secure {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    // SAFETY: an open connection and strings that outlive the call; no list of accepted types.
    let request = Handle::new(unsafe {
        WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        )
    })?;
    let without = (WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION).to_ne_bytes();
    let mut status = 0u32;
    let mut size = size_of::<u32>() as u32;
    // Being sent on from https to http is refused by WinHTTP itself (its usual policy).
    // SAFETY: an open request, used in WinHTTP's order; `status` is the number asked for, with its
    // true size, and everything outlives the calls.
    unsafe {
        WinHttpSetOption(
            Some(request.0.cast_const()),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&without),
        )?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &raw mut size,
            std::ptr::null_mut(),
        )?;
    }
    if status != 200 {
        return Err(WebError::Refused(status));
    }
    let mut buffer = vec![0u8; CHUNK];
    let mut total = 0u64;
    loop {
        let mut read = 0u32;
        // SAFETY: `buffer` is writable for the length given, and outlives the call.
        unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                CHUNK as u32,
                &raw mut read,
            )
        }?;
        if read == 0 {
            return Ok(());
        }
        total += u64::from(read);
        if total > most {
            return Err(WebError::TooLong);
        }
        take(buffer.get(..read as usize).unwrap_or_default())?;
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::*;

    /// A server on this PC that answers once with `answer`; gives its address and what it was asked.
    fn serve(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}/newest", listener.local_addr().expect("address"));
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("asked");
            let mut request = vec![0; 4096];
            let read = stream.read(&mut request).expect("a request");
            stream.write_all(answer.as_bytes()).expect("answered");
            String::from_utf8_lossy(&request[..read]).into_owned()
        });
        (url, asked)
    }

    fn get(url: &str, most: u64) -> Result<Vec<u8>, WebError> {
        let mut all = Vec::new();
        fetch(url, most, |piece| {
            all.extend_from_slice(piece);
            Ok(())
        })?;
        Ok(all)
    }

    #[test]
    fn only_secure_addresses_are_fetched() {
        assert_eq!(
            address("https://example.com/a/b?c"),
            Some(Address {
                secure: true,
                server: "example.com",
                port: 443,
                path: "/a/b?c"
            })
        );
        for wrong in [
            "http://example.com/",
            "http://127.0.0.1.example.com/",
            "https:///x",
            "ftp://a/",
            "https://a",
        ] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn an_answer_is_fetched_and_nothing_personal_is_sent() {
        let (url, asked) =
            serve("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
        assert_eq!(get(&url, 5).expect("fetched"), b"hello");
        let asked = asked.join().expect("served");
        assert!(asked.starts_with("GET /newest HTTP/1.1\r\n"), "{asked}");
        for line in asked.lines().skip(1).filter(|l| !l.is_empty()) {
            let known = ["Connection: ", "User-Agent: Shile", "Host: 127.0.0.1"];
            assert!(known.iter().any(|k| line.starts_with(k)), "{line}");
        }
    }

    #[test]
    fn refusals_long_answers_and_a_stop_are_told_apart() {
        let (url, _asked) =
            serve("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        assert!(matches!(get(&url, 5), Err(WebError::Refused(404))));
        let long = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello";
        let (url, _asked) = serve(long);
        assert!(matches!(get(&url, 4), Err(WebError::TooLong)));
        let (url, _asked) = serve(long);
        let stopped = fetch(&url, 5, |_| Err(std::io::ErrorKind::Interrupted.into()));
        assert!(matches!(stopped, Err(WebError::Stopped(_))));
    }

    #[test]
    fn a_server_that_is_not_there_is_unreachable() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}/", listener.local_addr().expect("address"));
        drop(listener);
        assert!(matches!(get(&url, 5), Err(WebError::Unreachable(_))));
    }
}
