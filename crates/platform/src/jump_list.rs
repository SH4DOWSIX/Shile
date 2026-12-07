//! The menu of Shile's taskbar button (its "jump list"), handed to Windows, which keeps and shows it
//! even while Shile is closed. Its items are shortcuts that start this program.
//!
//! Only the shortcuts' text is written: the folders they name are never looked at, so one on a
//! sleeping server costs nothing. What's listed is decided in [`shile_core::jump_list`].
//!
//! When the user has turned recent items off in Windows' settings, Windows takes no folders under
//! headings. The favorites, which aren't a record of what was opened, then go above "New window",
//! where Windows always takes them; recent folders are left out, as that setting asks.

use shile_core::jump_list::{Folders, Item, Picture};
use shile_core::places::KnownFolder;
use windows::Win32::Foundation::{E_ACCESSDENIED, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface as _, PCWSTR, Result};

/// A shortcut's shown name (`System.Title`).
const TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

/// Makes a shortcut a dividing line (`System.AppUserModel.IsDestListSeparator`).
const DIVIDER: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 6,
};

/// Room for a shortcut's command line when reading it back (longer ones are never listed).
const ARGUMENT_ROOM: usize = 2048;

/// Where Windows keeps its folder and drive pictures.
const PICTURES: &str = r"%SystemRoot%\System32\imageres.dll";

/// The menu's headings, and its entry that isn't a folder.
pub struct Wording {
    pub favorites: &'static str,
    pub recent: &'static str,
    pub new_window: &'static str,
    /// The hint while pointing at the new window entry.
    pub new_window_about: &'static str,
    /// What Shile is started with for a new window.
    pub new_window_argument: &'static str,
}

/// Makes the menu list `folders` and the new window entry. Returns the command lines of the items
/// the user has taken out of it since the last time; those are left out already.
pub fn set(folders: &Folders, wording: &Wording) -> std::result::Result<Vec<String>, String> {
    crate::shell_open::com();
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let program = HSTRING::from(program.as_os_str());
    write(folders, wording, &program).map_err(|e| e.message())
}

/// Removes the menu: this program is about to be uninstalled.
pub fn remove() -> std::result::Result<(), String> {
    crate::shell_open::com();
    // SAFETY: standard COM creation on a COM-initialised thread; no name means this program's menu.
    unsafe {
        let list: Result<ICustomDestinationList> =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER);
        list.and_then(|list| list.DeleteList(PCWSTR::null()))
            .map_err(|e| e.message())
    }
}

fn write(folders: &Folders, wording: &Wording, program: &HSTRING) -> Result<Vec<String>> {
    let mut slots = 0;
    // SAFETY: standard COM creation on a COM-initialised thread; `slots` outlives the call.
    let (list, removed) = unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let removed: IObjectArray = list.BeginList(&raw mut slots)?;
        (list, removed)
    };
    let removed = arguments(&removed)?;
    let slots = usize::try_from(slots).unwrap_or(0);
    let fitted = folders.fitted(&removed, slots);
    log::debug!(
        "taskbar menu: room for {slots}, {} favorites, {} recent folders, {} taken out",
        fitted.favorites.len(),
        fitted.recent.len(),
        removed.len()
    );
    let mut below = Vec::new();
    if add_folders(&list, wording.favorites, &fitted.favorites, program)? {
        add_folders(&list, wording.recent, &fitted.recent, program)?;
    } else {
        // No recent folders to keep room for.
        let alone = Folders {
            favorites: folders.favorites.clone(),
            recent: Vec::new(),
        };
        below = shortcuts(&alone.fitted(&removed, slots).favorites, program)?;
        below.push(divider()?);
    }
    below.push(shortcut(
        program,
        wording.new_window,
        wording.new_window_about,
        wording.new_window_argument,
        None,
    )?);
    // SAFETY: plain calls on live objects of this thread.
    unsafe {
        list.AddUserTasks(&collection(&below)?)?;
        list.CommitList()?;
    }
    Ok(removed)
}

/// Adds `items` under `heading`. `false`: Windows takes none, because the user has turned recent
/// items off in its settings.
fn add_folders(
    list: &ICustomDestinationList,
    heading: &str,
    items: &[Item],
    program: &HSTRING,
) -> Result<bool> {
    if items.is_empty() {
        return Ok(true);
    }
    let links = collection(&shortcuts(items, program)?)?;
    // SAFETY: a plain call on live objects of this thread; the heading outlives it.
    match unsafe { list.AppendCategory(&HSTRING::from(heading), &links) } {
        Err(e) if e.code() == E_ACCESSDENIED => {
            log::debug!("Windows is set not to show recent items in taskbar menus");
            Ok(false)
        }
        result => result.map(|()| true),
    }
}

fn shortcuts(items: &[Item], program: &HSTRING) -> Result<Vec<IShellLinkW>> {
    items
        .iter()
        .map(|item| {
            let picture = Some(resource(item.picture));
            shortcut(program, &item.title, &item.path, &item.argument(), picture)
        })
        .collect()
}

/// A line between two groups of entries.
fn divider() -> Result<IShellLinkW> {
    // SAFETY: standard COM creation on a COM-initialised thread; the key and value outlive the call.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let properties: IPropertyStore = link.cast()?;
        properties.SetValue(&DIVIDER, &PROPVARIANT::from(true))?;
        properties.Commit()?;
        Ok(link)
    }
}

fn collection(links: &[IShellLinkW]) -> Result<IObjectCollection> {
    // SAFETY: standard COM creation on a COM-initialised thread; the collection keeps its own hold
    // of each shortcut.
    unsafe {
        let all: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for link in links {
            all.AddObject(link)?;
        }
        Ok(all)
    }
}

/// A shortcut (in memory) that starts `program` with `argument`. `picture`: a number in
/// [`PICTURES`], otherwise the program's own icon.
fn shortcut(
    program: &HSTRING,
    title: &str,
    hint: &str,
    argument: &str,
    picture: Option<i32>,
) -> Result<IShellLinkW> {
    // SAFETY: standard COM creation on a COM-initialised thread; every string outlives its call.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(program)?;
        link.SetArguments(&HSTRING::from(argument))?;
        link.SetDescription(&HSTRING::from(hint))?;
        match picture {
            // A minus: the picture's own number, not its position in the file.
            Some(number) => link.SetIconLocation(&HSTRING::from(PICTURES), -number)?,
            None => link.SetIconLocation(program, 0)?,
        }
        let properties: IPropertyStore = link.cast()?;
        properties.SetValue(&TITLE, &PROPVARIANT::from(title))?;
        properties.Commit()?;
        Ok(link)
    }
}

/// The command lines of the shortcuts in `links`.
fn arguments(links: &IObjectArray) -> Result<Vec<String>> {
    // SAFETY: a plain call on a live object.
    let count = unsafe { links.GetCount() }?;
    let mut all = Vec::new();
    for index in 0..count {
        // SAFETY: `index` is within the count just read.
        let Ok(link) = (unsafe { links.GetAt::<IShellLinkW>(index) }) else {
            continue;
        };
        all.push(argument(&link)?);
    }
    Ok(all)
}

fn argument(link: &IShellLinkW) -> Result<String> {
    let mut text = [0u16; ARGUMENT_ROOM];
    // SAFETY: `text` is a writable buffer whose length the binding passes.
    unsafe { link.GetArguments(&mut text) }?;
    let len = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    Ok(String::from_utf16_lossy(&text[..len]))
}

/// The number of `picture` in [`PICTURES`], as Windows itself uses it for these folders.
fn resource(picture: Picture) -> i32 {
    match picture {
        Picture::Folder => 3,
        Picture::Drive => 32,
        Picture::Network => 28,
        Picture::Known(folder) => match folder {
            KnownFolder::Home => 123,
            KnownFolder::Desktop => 183,
            KnownFolder::Documents => 112,
            KnownFolder::Downloads => 184,
            KnownFolder::Pictures => 113,
            KnownFolder::Music => 108,
            KnownFolder::Videos => 189,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only in memory: the taskbar's real menu isn't touched by tests.
    #[test]
    fn a_shortcuts_command_line_is_read_back_as_written() {
        crate::shell_open::com();
        let program = HSTRING::from(r"C:\Apps\shile.exe");
        let written = [r#""C:\\""#, r#""D:\Фото 🦊""#, r#""\\nas\media""#];
        let links = written.map(|text| {
            shortcut(&program, "A title", "A hint", text, Some(3)).expect("a shortcut")
        });
        let all = collection(&links).expect("a collection");
        let all: IObjectArray = all.cast().expect("a list");
        assert_eq!(arguments(&all).expect("read back"), written);
    }

    #[test]
    fn the_longest_command_line_listed_is_read_back_whole() {
        crate::shell_open::com();
        let text = format!("\"D:\\{}\"", "x".repeat(995));
        let program = HSTRING::from(r"C:\Apps\shile.exe");
        let link = shortcut(&program, "A title", &text, &text, None).expect("a shortcut");
        assert_eq!(argument(&link).expect("read back"), text);
    }
}
