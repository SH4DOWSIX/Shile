//! The current user's registry, for the settings that change how Windows opens folders (Phase 7
//! task 2, S6). **The only place that writes to the registry.** Which values, and putting them
//! back, is decided in [`shile_core::replace_explorer`]; nothing here reaches beyond
//! `HKEY_CURRENT_USER`.
//!
//! Reading and writing take moments, but touch the disk: call off the UI thread.

use shile_core::replace_explorer::{Registry, Value};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
    REG_SAM_FLAGS, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteValueW,
    RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::core::{HSTRING, PWSTR};

/// `HKEY_CURRENT_USER`.
pub struct CurrentUser {
    root: HKEY,
}

impl Default for CurrentUser {
    fn default() -> Self {
        Self {
            root: HKEY_CURRENT_USER,
        }
    }
}

/// Tells Windows that what opens what changed, so it looks again.
pub fn tell_windows() {
    // SAFETY: this event takes no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// A key opened for a moment.
struct Open(HKEY);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the key was opened by this module and is closed once.
        let closed = unsafe { RegCloseKey(self.0) };
        if closed.is_err() {
            log::debug!("couldn't close a registry key: {closed:?}");
        }
    }
}

fn is_missing(e: WIN32_ERROR) -> bool {
    e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND
}

/// `None`: what was asked for isn't there.
fn unless_missing(e: WIN32_ERROR) -> Result<Option<()>, String> {
    if is_missing(e) {
        return Ok(None);
    }
    to_result(e).map(Some)
}

fn to_result(e: WIN32_ERROR) -> Result<(), String> {
    e.ok()
        .map_err(|e| e.message().trim().trim_end_matches('.').to_owned())
}

impl CurrentUser {
    fn open(&self, key: &str, access: REG_SAM_FLAGS) -> Result<Option<Open>, String> {
        let mut opened = HKEY::default();
        // SAFETY: the name lives through the call, which writes the key into a local.
        let result = unsafe {
            RegOpenKeyExW(
                self.root,
                &HSTRING::from(key),
                None,
                access,
                &raw mut opened,
            )
        };
        Ok(unless_missing(result)?.map(|()| Open(opened)))
    }
}

impl Registry for CurrentUser {
    fn read(&self, key: &str, name: &str) -> Result<Option<Value>, String> {
        let Some(open) = self.open(key, KEY_QUERY_VALUE)? else {
            return Ok(None);
        };
        let name = HSTRING::from(name);
        let mut data = vec![0u8; 256];
        loop {
            let mut kind = REG_VALUE_TYPE::default();
            let mut size = u32::try_from(data.len()).map_err(|e| e.to_string())?;
            // SAFETY: `size` is `data`'s length; the call writes at most that many bytes, and the
            // number it has, into locals.
            let result = unsafe {
                RegQueryValueExW(
                    open.0,
                    &name,
                    None,
                    Some(&raw mut kind),
                    Some(data.as_mut_ptr()),
                    Some(&raw mut size),
                )
            };
            if result == ERROR_MORE_DATA {
                data.resize((size as usize).max(data.len() * 2), 0);
                continue;
            }
            return Ok(unless_missing(result)?.map(|()| {
                data.truncate(size as usize);
                Value { kind: kind.0, data }
            }));
        }
    }

    fn write(&self, key: &str, name: &str, value: &Value) -> Result<(), String> {
        let mut opened = HKEY::default();
        // SAFETY: the name lives through the call, which writes the key into a local.
        to_result(unsafe {
            RegCreateKeyExW(
                self.root,
                &HSTRING::from(key),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &raw mut opened,
                None,
            )
        })?;
        let open = Open(opened);
        // SAFETY: the name and the bytes live through the call, which copies them.
        to_result(unsafe {
            RegSetValueExW(
                open.0,
                &HSTRING::from(name),
                None,
                REG_VALUE_TYPE(value.kind),
                Some(&value.data),
            )
        })
    }

    fn remove(&self, key: &str, name: &str) -> Result<(), String> {
        let Some(open) = self.open(key, KEY_SET_VALUE)? else {
            return Ok(());
        };
        // SAFETY: the name lives through the call.
        unless_missing(unsafe { RegDeleteValueW(open.0, &HSTRING::from(name)) }).map(|_| ())
    }

    fn has_key(&self, key: &str) -> Result<bool, String> {
        Ok(self.open(key, KEY_QUERY_VALUE)?.is_some())
    }

    fn remove_empty_key(&self, key: &str) -> Result<(), String> {
        let Some(open) = self.open(key, KEY_READ)? else {
            return Ok(());
        };
        let (mut keys, mut values) = (0u32, 0u32);
        // SAFETY: only the two numbers are asked for, written into locals.
        to_result(unsafe {
            RegQueryInfoKeyW(
                open.0,
                Some(PWSTR::null()),
                None,
                None,
                Some(&raw mut keys),
                None,
                None,
                Some(&raw mut values),
                None,
                None,
                None,
                None,
            )
        })?;
        drop(open);
        if keys > 0 || values > 0 {
            return Ok(());
        }
        // SAFETY: the name lives through the call. Windows refuses if the key has others in it.
        unless_missing(unsafe { RegDeleteKeyExW(self.root, &HSTRING::from(key), 0, None) })
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shile_core::replace_explorer::{turn_off, turn_on};
    use windows::Win32::System::Registry::{KEY_ALL_ACCESS, RegLoadAppKeyW};

    /// A registry of its own, in a file in `dir`: never the user's.
    fn private(dir: &std::path::Path) -> (CurrentUser, Open) {
        let file = HSTRING::from(dir.join("test.hiv").as_os_str());
        let mut root = HKEY::default();
        // SAFETY: the path lives through the call, which writes the key into a local.
        let loaded = unsafe { RegLoadAppKeyW(&file, &raw mut root, KEY_ALL_ACCESS.0, 0, None) };
        to_result(loaded).expect("a private registry");
        (CurrentUser { root }, Open(root))
    }

    #[test]
    fn values_come_back_exactly_as_they_were() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let (registry, _open) = private(dir.path());
        let key = r"Software\Classes\A\b";
        assert_eq!(registry.read(key, ""), Ok(None));
        assert_eq!(registry.has_key(key), Ok(false));
        for value in [
            Value::text(""),
            Value::text(&"long ".repeat(500)),
            Value {
                kind: 2,
                data: vec![37, 0, 0, 0],
            },
            Value {
                kind: 3,
                data: vec![],
            },
        ] {
            registry.write(key, "x", &value).expect("written");
            assert_eq!(registry.read(key, "x"), Ok(Some(value)));
        }
        // Only what's empty goes.
        registry.remove_empty_key(key).expect("left alone");
        registry
            .remove_empty_key(r"Software\Classes\A")
            .expect("left alone");
        assert_eq!(registry.has_key(key), Ok(true));
        registry.remove(key, "x").expect("removed");
        registry.remove(key, "x").expect("gone already");
        registry.remove_empty_key(key).expect("removed");
        registry.remove_empty_key(key).expect("gone already");
        assert_eq!(registry.has_key(key), Ok(false));
        assert_eq!(registry.has_key(r"Software\Classes\A"), Ok(true));
    }

    #[test]
    fn turning_it_on_and_off_leaves_nothing_behind() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let (registry, _open) = private(dir.path());
        let shell = r"Software\Classes\Directory\shell";
        let command = r"Software\Classes\Directory\shell\open\command";
        registry
            .write(shell, "", &Value::text("none"))
            .expect("written");

        turn_on(&registry, r"D:\Shile\shile.exe", "me").expect("on");
        assert_eq!(registry.read(shell, ""), Ok(Some(Value::text("open"))));
        let opens = Value::text("\"D:\\Shile\\shile.exe\" --from-windows \"%1\"");
        assert_eq!(registry.read(command, ""), Ok(Some(opens)));

        turn_off(&registry, "me").expect("off");
        assert_eq!(registry.read(shell, ""), Ok(Some(Value::text("none"))));
        for key in [
            r"Software\Classes\Directory\shell\open",
            r"Software\Classes\Drive",
            r"Software\Classes\CLSID",
            r"Software\Shile",
        ] {
            assert_eq!(registry.has_key(key), Ok(false), "{key}");
        }
    }
}
