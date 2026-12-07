//! Translates Windows error codes into Shile's plain [`FsError`] kinds, so the UI can explain them.

use shile_core::FsError;

/// Windows error numbers we tell apart (from `winerror.h`).
mod code {
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const PATH_NOT_FOUND: u32 = 3;
    pub const ACCESS_DENIED: u32 = 5;
    pub const INVALID_NAME: u32 = 123;
    pub const SEM_TIMEOUT: u32 = 121;
    pub const DIRECTORY: u32 = 267;
    pub const TIMEOUT: u32 = 1460;
    // Network locations that can't be reached.
    pub const REM_NOT_LIST: u32 = 51;
    pub const BAD_NETPATH: u32 = 53;
    pub const NETWORK_BUSY: u32 = 54;
    pub const UNEXP_NET_ERR: u32 = 59;
    pub const NETNAME_DELETED: u32 = 64;
    pub const BAD_NET_NAME: u32 = 67;
    pub const CONNECTION_UNAVAIL: u32 = 1201;
    pub const NO_NET_OR_BAD_PATH: u32 = 1203;
    pub const NO_NETWORK: u32 = 1222;
    pub const CONNECTION_REFUSED: u32 = 1225;
    pub const NETWORK_UNREACHABLE: u32 = 1231;
    pub const HOST_UNREACHABLE: u32 = 1232;
    pub const HOST_DOWN: u32 = 1256;
    pub const NOT_CONNECTED: u32 = 2250;
    // Shared folders that want a (different) user name and password.
    pub const INVALID_PASSWORD: u32 = 86;
    pub const SMB_GUEST_LOGON_BLOCKED: u32 = 1272;
    pub const NO_SUCH_LOGON_SESSION: u32 = 1312;
    pub const LOGON_FAILURE: u32 = 1326;
    pub const ACCOUNT_RESTRICTION: u32 = 1327;
    pub const PASSWORD_EXPIRED: u32 = 1330;
    pub const LOGON_TYPE_NOT_GRANTED: u32 = 1385;
    pub const BAD_USERNAME: u32 = 2202;
    // Changing files.
    pub const SHARING_VIOLATION: u32 = 32;
    pub const LOCK_VIOLATION: u32 = 33;
    pub const HANDLE_DISK_FULL: u32 = 39;
    pub const FILE_EXISTS: u32 = 80;
    pub const DISK_FULL: u32 = 112;
    pub const ALREADY_EXISTS: u32 = 183;
    pub const CANCELLED: u32 = 1223;
}

/// The kind of error for one of Windows' copy-engine codes (`0x8027xxxx`), which file operations
/// report instead of plain Windows errors.
fn copy_engine_error(hr: windows::core::HRESULT) -> Option<FsError> {
    use windows::Win32::UI::Shell as F;
    let kind = match hr {
        F::COPYENGINE_E_USER_CANCELLED => FsError::Cancelled,
        F::COPYENGINE_E_DISK_FULL | F::COPYENGINE_E_DISK_FULL_CLEAN => FsError::DiskFull,
        F::COPYENGINE_E_ACCESS_DENIED_SRC | F::COPYENGINE_E_ACCESS_DENIED_DEST => {
            FsError::AccessDenied
        }
        F::COPYENGINE_E_SHARING_VIOLATION_SRC | F::COPYENGINE_E_SHARING_VIOLATION_DEST => {
            FsError::InUse
        }
        F::COPYENGINE_E_ALREADY_EXISTS_NORMAL
        | F::COPYENGINE_E_ALREADY_EXISTS_READONLY
        | F::COPYENGINE_E_ALREADY_EXISTS_SYSTEM
        | F::COPYENGINE_E_ALREADY_EXISTS_FOLDER => FsError::AlreadyExists,
        F::COPYENGINE_E_PATH_NOT_FOUND_SRC | F::COPYENGINE_E_PATH_NOT_FOUND_DEST => {
            FsError::NotFound
        }
        _ => return None,
    };
    Some(kind)
}

/// The Windows error number inside an error result, if it is one.
pub fn win32_code(e: &windows::core::Error) -> Option<u32> {
    // Windows errors arrive wrapped as HRESULT 0x8007xxxx.
    let hr = e.code().0 as u32;
    (hr & 0xFFFF_0000 == 0x8007_0000).then_some(hr & 0xFFFF)
}

/// Shile's kind of error for a Windows error.
pub fn to_fs_error(e: &windows::core::Error) -> FsError {
    if let Some(kind) = copy_engine_error(e.code()) {
        return kind;
    }
    match win32_code(e) {
        Some(code::FILE_NOT_FOUND | code::PATH_NOT_FOUND | code::INVALID_NAME) => FsError::NotFound,
        Some(code::ACCESS_DENIED) => FsError::AccessDenied,
        Some(code::DIRECTORY) => FsError::NotADirectory,
        Some(code::SEM_TIMEOUT | code::TIMEOUT) => FsError::TimedOut,
        Some(code::SHARING_VIOLATION | code::LOCK_VIOLATION) => FsError::InUse,
        Some(code::DISK_FULL | code::HANDLE_DISK_FULL) => FsError::DiskFull,
        Some(code::FILE_EXISTS | code::ALREADY_EXISTS) => FsError::AlreadyExists,
        Some(code::CANCELLED) => FsError::Cancelled,
        Some(
            code::REM_NOT_LIST
            | code::BAD_NETPATH
            | code::NETWORK_BUSY
            | code::UNEXP_NET_ERR
            | code::NETNAME_DELETED
            | code::BAD_NET_NAME
            | code::CONNECTION_UNAVAIL
            | code::NO_NET_OR_BAD_PATH
            | code::NO_NETWORK
            | code::CONNECTION_REFUSED
            | code::NETWORK_UNREACHABLE
            | code::HOST_UNREACHABLE
            | code::HOST_DOWN
            | code::NOT_CONNECTED,
        ) => FsError::Unreachable,
        Some(
            code::INVALID_PASSWORD
            | code::SMB_GUEST_LOGON_BLOCKED
            | code::NO_SUCH_LOGON_SESSION
            | code::LOGON_FAILURE
            | code::ACCOUNT_RESTRICTION
            | code::PASSWORD_EXPIRED
            | code::LOGON_TYPE_NOT_GRANTED
            | code::BAD_USERNAME,
        ) => FsError::NeedsSignIn,
        _ => FsError::Other(e.message().trim().to_owned()),
    }
}

/// Shile's kind of error for an error result code (`HRESULT`), as file operations report them.
pub fn from_hresult(hr: windows::core::HRESULT) -> FsError {
    to_fs_error(&windows::core::Error::from(hr))
}

/// Shile's kind of error for a bare Windows error number (as network calls return them).
pub fn from_win32(code: u32) -> FsError {
    let hresult = windows::Win32::Foundation::WIN32_ERROR(code).to_hresult();
    to_fs_error(&windows::core::Error::from(hresult))
}

/// Whether the error means "no such file or folder".
pub fn is_not_found(e: &windows::core::Error) -> bool {
    matches!(
        win32_code(e),
        Some(code::FILE_NOT_FOUND | code::PATH_NOT_FOUND)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_BAD_NET_NAME, ERROR_BAD_NETPATH, ERROR_CONNECTION_REFUSED,
        ERROR_DIRECTORY, ERROR_FILE_NOT_FOUND, ERROR_HOST_DOWN, ERROR_HOST_UNREACHABLE,
        ERROR_NETNAME_DELETED, ERROR_NETWORK_BUSY, ERROR_NETWORK_UNREACHABLE,
        ERROR_NO_NET_OR_BAD_PATH, ERROR_NO_NETWORK, ERROR_NOT_CONNECTED, ERROR_NOT_SUPPORTED,
        ERROR_PATH_NOT_FOUND, ERROR_REM_NOT_LIST, ERROR_SEM_TIMEOUT, ERROR_SHARING_VIOLATION,
        ERROR_UNEXP_NET_ERR,
    };

    fn err(code: windows::Win32::Foundation::WIN32_ERROR) -> windows::core::Error {
        windows::core::Error::from(code.to_hresult())
    }

    #[test]
    fn common_errors_map_to_their_kinds() {
        assert_eq!(to_fs_error(&err(ERROR_FILE_NOT_FOUND)), FsError::NotFound);
        assert_eq!(to_fs_error(&err(ERROR_PATH_NOT_FOUND)), FsError::NotFound);
        assert_eq!(
            to_fs_error(&err(ERROR_ACCESS_DENIED)),
            FsError::AccessDenied
        );
        assert_eq!(to_fs_error(&err(ERROR_DIRECTORY)), FsError::NotADirectory);
        assert_eq!(to_fs_error(&err(ERROR_SEM_TIMEOUT)), FsError::TimedOut);
        assert!(is_not_found(&err(ERROR_FILE_NOT_FOUND)));
        assert!(!is_not_found(&err(ERROR_ACCESS_DENIED)));
        assert_eq!(from_win32(ERROR_ACCESS_DENIED.0), FsError::AccessDenied);
        assert_eq!(from_win32(ERROR_BAD_NETPATH.0), FsError::Unreachable);
        for code in [86, 1272, 1312, 1326, 1327, 1330, 1385, 2202] {
            assert_eq!(from_win32(code), FsError::NeedsSignIn, "{code}");
        }
    }

    #[test]
    fn file_operation_errors_map_to_their_kinds() {
        use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_DISK_FULL};
        use windows::Win32::UI::Shell as F;
        assert_eq!(to_fs_error(&err(ERROR_SHARING_VIOLATION)), FsError::InUse);
        assert_eq!(to_fs_error(&err(ERROR_DISK_FULL)), FsError::DiskFull);
        assert_eq!(
            to_fs_error(&err(ERROR_ALREADY_EXISTS)),
            FsError::AlreadyExists
        );
        assert_eq!(to_fs_error(&err(ERROR_CANCELLED)), FsError::Cancelled);
        assert_eq!(
            from_hresult(F::COPYENGINE_E_USER_CANCELLED),
            FsError::Cancelled
        );
        assert_eq!(from_hresult(F::COPYENGINE_E_DISK_FULL), FsError::DiskFull);
        assert_eq!(
            from_hresult(F::COPYENGINE_E_SHARING_VIOLATION_SRC),
            FsError::InUse
        );
        assert_eq!(
            from_hresult(F::COPYENGINE_E_ALREADY_EXISTS_FOLDER),
            FsError::AlreadyExists
        );
    }

    #[test]
    fn network_failures_mean_unreachable() {
        for code in [
            ERROR_REM_NOT_LIST,
            ERROR_BAD_NETPATH,
            ERROR_NETWORK_BUSY,
            ERROR_UNEXP_NET_ERR,
            ERROR_NETNAME_DELETED,
            ERROR_BAD_NET_NAME,
            ERROR_NO_NET_OR_BAD_PATH,
            ERROR_NO_NETWORK,
            ERROR_CONNECTION_REFUSED,
            ERROR_NETWORK_UNREACHABLE,
            ERROR_HOST_UNREACHABLE,
            ERROR_HOST_DOWN,
            ERROR_NOT_CONNECTED,
        ] {
            assert_eq!(to_fs_error(&err(code)), FsError::Unreachable, "{code:?}");
        }
    }

    #[test]
    fn other_errors_keep_windows_own_message() {
        let FsError::Other(message) = to_fs_error(&err(ERROR_NOT_SUPPORTED)) else {
            panic!("expected Other");
        };
        assert!(!message.is_empty());
    }
}
