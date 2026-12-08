//! Asking the change journal and reading it, as an ordinary user (nothing here can change it).

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_DESCRIPTOR,
    FILE_ID_DESCRIPTOR_0, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdType, GETFINALPATHNAMEBYHANDLE_FLAGS,
    GetFileInformationByHandle, GetFinalPathNameByHandleW, OPEN_EXISTING, OpenFileById,
    SYNCHRONIZE,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0,
    USN_JOURNAL_DATA_V0,
};
use windows::core::HSTRING;

/// A handle closed when dropped.
pub struct Handle(pub HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this program and is closed once.
        if let Err(e) = unsafe { CloseHandle(self.0) } {
            eprintln!("not closed: {e}");
        }
    }
}

pub fn open(path: &str, access: u32) -> windows::core::Result<Handle> {
    // SAFETY: the path is a valid string for the call; nothing is created (OPEN_EXISTING).
    unsafe {
        CreateFileW(
            &HSTRING::from(path),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map(Handle)
}

pub fn root_handle(letter: char) -> windows::core::Result<Handle> {
    open(
        &format!("{letter}:\\"),
        (FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE).0,
    )
}

/// The journal's number and positions.
pub fn query(handle: &Handle) -> windows::core::Result<USN_JOURNAL_DATA_V0> {
    let mut data = USN_JOURNAL_DATA_V0::default();
    let mut got = 0;
    // SAFETY: the output buffer is `data`, its size given; the call only reads the journal's state.
    unsafe {
        DeviceIoControl(
            handle.0,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some((&raw mut data).cast::<c_void>()),
            size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&mut got),
            None,
        )?;
    }
    Ok(data)
}

/// One record.
#[derive(Clone, Debug)]
pub struct Record {
    pub id: u64,
    pub folder: u64,
    /// 100 ns steps since 1601.
    pub time: i64,
    pub reason: u32,
    pub name: String,
}

/// One read from `start`: the next position, and the records.
pub fn read(
    handle: &Handle,
    code: u32,
    journal: u64,
    start: i64,
    buffer: &mut [u64],
) -> windows::core::Result<(i64, Vec<Record>)> {
    let ask = READ_USN_JOURNAL_DATA_V0 {
        StartUsn: start,
        ReasonMask: u32::MAX,
        ReturnOnlyOnClose: 0,
        Timeout: 0,
        BytesToWaitFor: 0,
        UsnJournalID: journal,
    };
    let mut got = 0;
    // SAFETY: both buffers are valid for their given sizes during the call, which only reads.
    unsafe {
        DeviceIoControl(
            handle.0,
            code,
            Some((&raw const ask).cast::<c_void>()),
            size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            size_of_val(buffer) as u32,
            Some(&mut got),
            None,
        )?;
    }
    let bytes: Vec<u8> = buffer
        .iter()
        .flat_map(|word| word.to_ne_bytes())
        .take(got as usize)
        .collect();
    Ok(parse(&bytes, start))
}

/// The next position and the records (version 2, the one asked for) in what a read gave.
pub fn parse(bytes: &[u8], start: i64) -> (i64, Vec<Record>) {
    fn at<const N: usize>(bytes: &[u8], from: usize) -> [u8; N] {
        bytes
            .get(from..from + N)
            .and_then(|b| b.try_into().ok())
            .unwrap_or([0; N])
    }
    if bytes.len() < 8 {
        return (start, Vec::new());
    }
    let next = i64::from_le_bytes(at(bytes, 0));
    let mut records = Vec::new();
    let mut rest = &bytes[8..];
    while rest.len() >= 60 {
        let len = u32::from_le_bytes(at(rest, 0)) as usize;
        if len < 60 || len > rest.len() {
            break;
        }
        let record = &rest[..len];
        if u16::from_le_bytes(at(record, 4)) == 2 {
            let name_len = u16::from_le_bytes(at(record, 56)) as usize;
            let name_at = u16::from_le_bytes(at(record, 58)) as usize;
            let name: Vec<u16> = record
                .get(name_at..name_at + name_len)
                .unwrap_or_default()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .collect();
            records.push(Record {
                id: u64::from_le_bytes(at(record, 8)),
                folder: u64::from_le_bytes(at(record, 16)),
                time: i64::from_le_bytes(at(record, 32)),
                reason: u32::from_le_bytes(at(record, 40)),
                name: String::from_utf16_lossy(&name),
            });
        } else {
            println!("  a record of another version");
        }
        rest = &rest[len..];
    }
    (next, records)
}

/// Every record from `start` until there are no more.
pub fn read_all(
    handle: &Handle,
    journal: u64,
    mut start: i64,
) -> windows::core::Result<(i64, Vec<Record>)> {
    let mut buffer = vec![0_u64; 1 << 17];
    let mut all = Vec::new();
    loop {
        let (next, records) = read(
            handle,
            FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
            journal,
            start,
            &mut buffer,
        )?;
        let done = next == start;
        all.extend(records);
        start = next;
        if done {
            return Ok((start, all));
        }
    }
}

/// The path of the item with ID `id` on `root`'s drive.
pub fn path_of(root: &Handle, id: u64) -> windows::core::Result<PathBuf> {
    let which = FILE_ID_DESCRIPTOR {
        dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: FileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            FileId: id.cast_signed(),
        },
    };
    // SAFETY: `which` is valid for the call; only the item's attributes are asked for.
    let item = Handle(unsafe {
        OpenFileById(
            root.0,
            &which,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            FILE_FLAG_BACKUP_SEMANTICS,
        )?
    });
    let mut text = vec![0_u16; 1024];
    loop {
        // SAFETY: the handle is open and the buffer's length is passed with it.
        let len = unsafe {
            GetFinalPathNameByHandleW(item.0, &mut text, GETFINALPATHNAMEBYHANDLE_FLAGS(0))
        } as usize;
        if len == 0 {
            return Err(windows::core::Error::from_thread());
        }
        if len < text.len() {
            return Ok(PathBuf::from(String::from_utf16_lossy(&text[..len])));
        }
        text.resize(len + 1, 0);
    }
}

/// The ID of the folder at `path`.
pub fn id_of(path: &Path) -> windows::core::Result<u64> {
    let handle = open(&path.to_string_lossy(), FILE_READ_ATTRIBUTES.0)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open and `info` is valid for the call to fill.
    unsafe { GetFileInformationByHandle(handle.0, &mut info)? };
    Ok(u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow))
}
