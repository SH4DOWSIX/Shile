//! A pretend cloud drive, for tests and for trying Shile by hand (`examples/cloud_folder.rs`): a
//! scratch folder really registered with Windows as OneDrive's is, holding online-only files, files
//! on this PC, files always kept and one waiting to be sent.
//!
//! It **writes down every file Windows asks it to download** ([`PretendCloud::downloads`]), so a
//! test can say "looking at this folder downloaded nothing" and mean it. What's asked for is sent
//! as a run of `x`s. Dropping it takes the registration away again. Never part of Shile itself.

use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Win32::Foundation::{HANDLE, STATUS_SUCCESS};
use windows::Win32::Storage::CloudFilters::{
    CF_CALLBACK_INFO, CF_CALLBACK_PARAMETERS, CF_CALLBACK_REGISTRATION,
    CF_CALLBACK_TYPE_FETCH_DATA, CF_CALLBACK_TYPE_FETCH_PLACEHOLDERS, CF_CALLBACK_TYPE_NONE,
    CF_CONNECT_FLAG_REQUIRE_FULL_FILE_PATH, CF_CONNECT_FLAG_REQUIRE_PROCESS_INFO,
    CF_CONNECTION_KEY, CF_CONVERT_FLAG_MARK_IN_SYNC, CF_CONVERT_FLAG_NONE, CF_CREATE_FLAG_NONE,
    CF_FS_METADATA, CF_HARDLINK_POLICY_NONE, CF_HYDRATION_POLICY, CF_HYDRATION_POLICY_FULL,
    CF_INSYNC_POLICY_TRACK_ALL, CF_OPERATION_INFO, CF_OPERATION_PARAMETERS,
    CF_OPERATION_PARAMETERS_0, CF_OPERATION_PARAMETERS_0_0, CF_OPERATION_PARAMETERS_0_4,
    CF_OPERATION_TRANSFER_PLACEHOLDERS_FLAG_DISABLE_ON_DEMAND_POPULATION,
    CF_OPERATION_TYPE_TRANSFER_DATA, CF_OPERATION_TYPE_TRANSFER_PLACEHOLDERS, CF_PIN_STATE_PINNED,
    CF_PLACEHOLDER_CREATE_FLAG_DISABLE_ON_DEMAND_POPULATION,
    CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC, CF_PLACEHOLDER_CREATE_INFO, CF_POPULATION_POLICY,
    CF_POPULATION_POLICY_FULL, CF_REGISTER_FLAG_DISABLE_ON_DEMAND_POPULATION_ON_ROOT,
    CF_SET_PIN_FLAG_NONE, CF_SYNC_POLICIES, CF_SYNC_REGISTRATION, CfConnectSyncRoot,
    CfConvertToPlaceholder, CfCreatePlaceholders, CfDisconnectSyncRoot, CfExecute,
    CfRegisterSyncRoot, CfSetPinState, CfUnregisterSyncRoot,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS,
};
use windows::core::{GUID, HSTRING, PCWSTR, Result, w};

/// 2026-01-01 in Windows' file time.
const A_DATE: i64 = 134_116_992_000_000_000;

/// What Windows asked for, in every pretend cloud of this program: the item's path on its drive and
/// the program that made it.
static ASKED: Mutex<Vec<Asked>> = Mutex::new(Vec::new());

/// Something Windows asked the pretend cloud for.
#[derive(Clone, Debug)]
pub struct Asked {
    /// The item, without its drive letter.
    pub path: String,
    /// The program that wanted it.
    pub by: String,
    /// A folder's list was wanted (not a file's contents).
    pub list: bool,
}

/// A scratch folder registered as a cloud drive.
pub struct PretendCloud {
    root: PathBuf,
    key: CF_CONNECTION_KEY,
}

impl PretendCloud {
    /// Turns `root` (an existing empty folder on an NTFS drive) into a cloud drive.
    pub fn new(root: &Path) -> Result<Self> {
        let path = HSTRING::from(root.as_os_str());
        let registration = CF_SYNC_REGISTRATION {
            StructSize: size_of::<CF_SYNC_REGISTRATION>() as u32,
            ProviderName: w!("Shile test"),
            ProviderVersion: w!("1"),
            SyncRootIdentity: std::ptr::null(),
            SyncRootIdentityLength: 0,
            FileIdentity: std::ptr::null(),
            FileIdentityLength: 0,
            ProviderId: GUID::from_u128(0x6d0c_3d1e_2f0b_4d5e_9a54_5c1b_77f3_9a01),
        };
        let policies = CF_SYNC_POLICIES {
            StructSize: size_of::<CF_SYNC_POLICIES>() as u32,
            Hydration: CF_HYDRATION_POLICY {
                Primary: CF_HYDRATION_POLICY_FULL,
                ..Default::default()
            },
            Population: CF_POPULATION_POLICY {
                Primary: CF_POPULATION_POLICY_FULL,
                ..Default::default()
            },
            InSync: CF_INSYNC_POLICY_TRACK_ALL,
            HardLink: CF_HARDLINK_POLICY_NONE,
            ..Default::default()
        };
        let callbacks = [
            CF_CALLBACK_REGISTRATION {
                Type: CF_CALLBACK_TYPE_FETCH_DATA,
                Callback: Some(send_file),
            },
            CF_CALLBACK_REGISTRATION {
                Type: CF_CALLBACK_TYPE_FETCH_PLACEHOLDERS,
                Callback: Some(send_list),
            },
            CF_CALLBACK_REGISTRATION {
                Type: CF_CALLBACK_TYPE_NONE,
                Callback: None,
            },
        ];
        // SAFETY: every record and string outlives the calls; the callback list ends with the
        // "none" record Windows looks for, and the callbacks are functions of this program.
        unsafe {
            CfRegisterSyncRoot(
                &path,
                &raw const registration,
                &raw const policies,
                CF_REGISTER_FLAG_DISABLE_ON_DEMAND_POPULATION_ON_ROOT,
            )?;
            let key = CfConnectSyncRoot(
                &path,
                callbacks.as_ptr(),
                None,
                CF_CONNECT_FLAG_REQUIRE_FULL_FILE_PATH | CF_CONNECT_FLAG_REQUIRE_PROCESS_INFO,
            );
            match key {
                Ok(key) => Ok(Self {
                    root: root.to_owned(),
                    key,
                }),
                Err(e) => {
                    CfUnregisterSyncRoot(&path)?;
                    Err(e)
                }
            }
        }
    }

    /// Adds an online-only file of `size` bytes, called `name`, in the folder `below` ("" for the
    /// drive itself).
    pub fn add_online_file(&self, below: &str, name: &str, size: i64) -> Result<()> {
        self.add(below, name, Some(size), false)
    }

    /// Adds a folder. `listed`: what's in it is known (a folder that isn't asks the cloud for its
    /// list when first opened).
    pub fn add_folder(&self, below: &str, name: &str, listed: bool) -> Result<()> {
        self.add(below, name, None, listed)
    }

    fn add(&self, below: &str, name: &str, size: Option<i64>, listed: bool) -> Result<()> {
        let dir = HSTRING::from(self.root.join(below).as_os_str());
        let wide = HSTRING::from(name);
        let mut flags = CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC;
        if listed {
            flags |= CF_PLACEHOLDER_CREATE_FLAG_DISABLE_ON_DEMAND_POPULATION;
        }
        let attributes = if size.is_some() {
            FILE_ATTRIBUTE_NORMAL
        } else {
            FILE_ATTRIBUTE_DIRECTORY
        };
        let mut items = [CF_PLACEHOLDER_CREATE_INFO {
            RelativeFileName: PCWSTR(wide.as_ptr()),
            FsMetadata: CF_FS_METADATA {
                BasicInfo: FILE_BASIC_INFO {
                    CreationTime: A_DATE,
                    LastAccessTime: A_DATE,
                    LastWriteTime: A_DATE,
                    ChangeTime: A_DATE,
                    FileAttributes: attributes.0,
                },
                FileSize: size.unwrap_or(0),
            },
            // Windows wants every item to have some identity of the cloud's own.
            FileIdentity: wide.as_ptr().cast(),
            FileIdentityLength: (wide.len() * 2) as u32,
            Flags: flags,
            ..Default::default()
        }];
        // SAFETY: the names and the list outlive the call.
        unsafe { CfCreatePlaceholders(&dir, &mut items, CF_CREATE_FLAG_NONE, None)? };
        items[0].Result.ok()
    }

    /// Makes the ordinary item at `path` part of the cloud drive: sent already (`in_sync`) or
    /// waiting to be; `kept`: "Always keep on this device".
    pub fn adopt(&self, path: &Path, in_sync: bool, kept: bool) -> Result<()> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(path)?;
        let handle = HANDLE(file.as_raw_handle());
        let identity = b"id";
        let flags = if in_sync {
            CF_CONVERT_FLAG_MARK_IN_SYNC
        } else {
            CF_CONVERT_FLAG_NONE
        };
        // SAFETY: the file is open for both calls, and the identity outlives its call.
        unsafe {
            CfConvertToPlaceholder(
                handle,
                Some(identity.as_ptr().cast()),
                identity.len() as u32,
                flags,
                None,
                None,
            )?;
            if kept {
                CfSetPinState(handle, CF_PIN_STATE_PINNED, CF_SET_PIN_FLAG_NONE, None)?;
            }
        }
        Ok(())
    }

    /// Everything Windows has asked this cloud for so far.
    pub fn asked(&self) -> Vec<Asked> {
        let root = self.root.to_string_lossy().to_lowercase();
        // Windows gives paths without the drive letter.
        let root = root.get(2..).unwrap_or_default();
        ASKED
            .lock()
            .map(|asked| {
                asked
                    .iter()
                    .filter(|a| a.path.to_lowercase().starts_with(root))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Drop for PretendCloud {
    fn drop(&mut self) {
        let path = HSTRING::from(self.root.as_os_str());
        // SAFETY: the connection was made in `new` and ends only here; the path outlives the call.
        let ended =
            unsafe { CfDisconnectSyncRoot(self.key).and_then(|()| CfUnregisterSyncRoot(&path)) };
        if let Err(e) = ended {
            eprintln!("the pretend cloud wasn't taken away: {e}");
        }
    }
}

/// Writes down what was asked for, and by which program.
///
/// # Safety
/// `info` is the record Windows hands a cloud callback.
unsafe fn note(info: &CF_CALLBACK_INFO, list: bool) {
    // SAFETY: the strings and the process record Windows passes are valid for the callback.
    let (path, by) = unsafe {
        let by = info.ProcessInfo.as_ref().map(|p| p.ImagePath.to_string());
        (info.NormalizedPath.to_string(), by)
    };
    if let Ok(mut asked) = ASKED.lock() {
        asked.push(Asked {
            path: path.unwrap_or_default(),
            by: by.and_then(std::result::Result::ok).unwrap_or_default(),
            list,
        });
    }
}

/// What every answer starts with.
fn answer_to(
    info: &CF_CALLBACK_INFO,
    kind: windows::Win32::Storage::CloudFilters::CF_OPERATION_TYPE,
) -> CF_OPERATION_INFO {
    CF_OPERATION_INFO {
        StructSize: size_of::<CF_OPERATION_INFO>() as u32,
        Type: kind,
        ConnectionKey: info.ConnectionKey,
        TransferKey: info.TransferKey,
        RequestKey: info.RequestKey,
        ..Default::default()
    }
}

/// Sends a file's contents: a run of `x`s.
unsafe extern "system" fn send_file(
    info: *const CF_CALLBACK_INFO,
    parameters: *const CF_CALLBACK_PARAMETERS,
) {
    // SAFETY: Windows passes valid records, and this callback's are the fetch-data kind.
    let (info, wanted) = unsafe { (&*info, (*parameters).Anonymous.FetchData) };
    // SAFETY: the record is the one Windows passed.
    unsafe { note(info, false) };
    let (offset, length) = (wanted.RequiredFileOffset, wanted.RequiredLength);
    let bytes = vec![b'x'; usize::try_from(length).unwrap_or_default()];
    let answer = answer_to(info, CF_OPERATION_TYPE_TRANSFER_DATA);
    let mut sent = CF_OPERATION_PARAMETERS {
        ParamSize: (std::mem::offset_of!(CF_OPERATION_PARAMETERS, Anonymous)
            + size_of::<CF_OPERATION_PARAMETERS_0_0>()) as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            TransferData: CF_OPERATION_PARAMETERS_0_0 {
                CompletionStatus: STATUS_SUCCESS,
                Buffer: bytes.as_ptr().cast(),
                Offset: offset,
                Length: length,
                ..Default::default()
            },
        },
    };
    // SAFETY: both records and the bytes outlive the call.
    if let Err(e) = unsafe { CfExecute(&raw const answer, &raw mut sent) } {
        eprintln!("a pretend download failed: {e}");
    }
}

/// Sends a folder's list: empty.
unsafe extern "system" fn send_list(
    info: *const CF_CALLBACK_INFO,
    _parameters: *const CF_CALLBACK_PARAMETERS,
) {
    // SAFETY: Windows passes a valid record.
    let info = unsafe { &*info };
    // SAFETY: the record is the one Windows passed.
    unsafe { note(info, true) };
    let answer = answer_to(info, CF_OPERATION_TYPE_TRANSFER_PLACEHOLDERS);
    let mut sent = CF_OPERATION_PARAMETERS {
        ParamSize: (std::mem::offset_of!(CF_OPERATION_PARAMETERS, Anonymous)
            + size_of::<CF_OPERATION_PARAMETERS_0_4>()) as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            TransferPlaceholders: CF_OPERATION_PARAMETERS_0_4 {
                Flags: CF_OPERATION_TRANSFER_PLACEHOLDERS_FLAG_DISABLE_ON_DEMAND_POPULATION,
                CompletionStatus: STATUS_SUCCESS,
                ..Default::default()
            },
        },
    };
    // SAFETY: both records outlive the call; there are no items to point to.
    if let Err(e) = unsafe { CfExecute(&raw const answer, &raw mut sent) } {
        eprintln!("a pretend folder list failed: {e}");
    }
}
