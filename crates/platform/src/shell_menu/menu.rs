//! Windows' right-click menu for some items (or a folder's empty space), made, shown and run
//! inside the menu helper, with Shile's own entries at the top.
//!
//! The menu is the shell's own (`IContextMenu`), as Explorer's "Show more options" menu: Windows'
//! entries and every installed add-on's. Its entries get ids from [`FIRST_ID`]; Shile's own get
//! [`OWN_BASE`] plus their id, so the two never mix. Entries whose verb Shile hides are taken out
//! after the menu is made, and the lines around them tidied.

use std::os::windows::ffi::OsStrExt as _;

use shile_core::shell_menu::{Mark, MenuRequest, OwnItem, verb_listed};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, BHID_SFViewObject, CMF_CANRENAME, CMF_EXTENDEDVERBS, CMF_ITEMMENU, CMF_NORMAL,
    CMIC_MASK_CONTROL_DOWN, CMIC_MASK_PTINVOKE, CMIC_MASK_SHIFT_DOWN, CMINVOKECOMMANDINFO,
    CMINVOKECOMMANDINFOEX, FOLDERID_RecycleBinFolder, GCS_VERBW, IContextMenu, IShellItem,
    KF_FLAG_DEFAULT, SEE_MASK_ASYNCOK, SEE_MASK_UNICODE, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromIDLists, SHGetDesktopFolder, SHGetKnownFolderItem,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DeleteMenu, DestroyMenu, GetMenuItemCount, GetMenuItemID, GetMenuItemInfoW,
    GetMenuStringW, HMENU, InsertMenuItemW, MENUITEMINFOW, MF_BYPOSITION, MFS_CHECKED, MFS_ENABLED,
    MFT_RADIOCHECK, MFT_SEPARATOR, MFT_STRING, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING,
    MIIM_SUBMENU, PostMessageW, SW_SHOWNORMAL, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenuEx, WM_NULL,
};
use windows::core::{PCSTR, PCWSTR, PSTR, PWSTR};

use crate::drag_source::ItemIds;
use crate::file_ops::recycle_bin;

/// The first id Windows' entries get.
const FIRST_ID: u32 = 1;
/// The last id Windows' entries may get.
const LAST_ID: u32 = 0x7FFF;
/// Shile's own entries get this plus their id.
const OWN_BASE: u32 = 0x8000;

/// What was picked from the menu.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Picked {
    Nothing,
    Own(u32),
    /// One of Windows' entries, by its place among them, and its verb ("" if it has none).
    Windows {
        offset: u32,
        verb: String,
    },
}

/// A menu made and ready to show. Its Windows menu is taken apart when it's dropped.
pub(super) struct Menu {
    shell: IContextMenu,
    menu: HMENU,
}

impl Menu {
    /// Makes the menu `request` asks for: Shile's entries, then Windows' and its add-ons'.
    pub(super) fn make(request: &MenuRequest) -> Result<Self, String> {
        let shell = shell_menu_for(request)?;
        // SAFETY: plain call; the menu is destroyed when `Menu` drops.
        let menu = unsafe { CreatePopupMenu() }.map_err(|e| e.message())?;
        let made = Self { shell, menu };
        made.add_own(&request.own)?;
        let mut flags = CMF_NORMAL;
        if !request.items.is_empty() {
            flags |= CMF_ITEMMENU;
            if !request.bin {
                flags |= CMF_CANRENAME;
            }
        }
        if request.extended {
            flags |= CMF_EXTENDEDVERBS;
        }
        // SAFETY: `menu` is live; Windows and its add-ons add their entries to it, with ids in
        // the range given.
        let added = unsafe {
            made.shell
                .QueryContextMenu(made.menu, made.count(), FIRST_ID, LAST_ID, flags)
        };
        added.ok().map_err(|e| e.message())?;
        made.hide(&request.hidden);
        made.drop_repeats();
        made.tidy_lines();
        Ok(made)
    }

    /// The shell's menu, for passing on the messages that fill its submenus ("Send to").
    pub(super) fn shell(&self) -> &IContextMenu {
        &self.shell
    }

    /// Shows the menu at `x`, `y` (screen pixels) until it closes; returns what was picked.
    /// `window` is the helper's hidden window, which must be allowed to come to the front.
    pub(super) fn track(&self, window: HWND, x: i32, y: i32) -> Picked {
        // SAFETY: the menu and window are live; Windows runs the menu (and its own message loop)
        // until it closes. Bringing the owner to the front first and nudging it after is how a
        // menu from a window in the background closes properly when clicking elsewhere.
        let id = unsafe {
            let _front = SetForegroundWindow(window);
            let id = TrackPopupMenuEx(
                self.menu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                x,
                y,
                window,
                None,
            );
            if let Err(e) = PostMessageW(
                Some(window),
                WM_NULL,
                Default::default(),
                Default::default(),
            ) {
                log::debug!("couldn't nudge the menu's window: {e}");
            }
            id.0
        };
        let id = u32::try_from(id).unwrap_or(0);
        match id {
            0 => Picked::Nothing,
            id if id >= OWN_BASE => Picked::Own(id - OWN_BASE),
            id => {
                let offset = id - FIRST_ID;
                Picked::Windows {
                    offset,
                    verb: self.verb(offset),
                }
            }
        }
    }

    /// Runs Windows' entry at `offset` for the items, as Explorer would.
    pub(super) fn run(
        &self,
        offset: u32,
        request: &MenuRequest,
        window: HWND,
    ) -> Result<(), String> {
        // The Bin has no folder of its own to run things in.
        let folder: Option<Vec<u16>> = (!request.bin).then(|| {
            request
                .folder
                .to_path_buf()
                .as_os_str()
                .encode_wide()
                .chain([0])
                .collect()
        });
        let mut mask = SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE | SEE_MASK_ASYNCOK;
        // SAFETY: plain calls reading this thread's keyboard state.
        unsafe {
            if GetKeyState(i32::from(VK_SHIFT.0)) < 0 {
                mask |= CMIC_MASK_SHIFT_DOWN;
            }
            if GetKeyState(i32::from(VK_CONTROL.0)) < 0 {
                mask |= CMIC_MASK_CONTROL_DOWN;
            }
        }
        // An entry is named by its place, in the pointer, as Windows expects.
        let by_place = offset as usize;
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: u32::try_from(std::mem::size_of::<CMINVOKECOMMANDINFOEX>()).unwrap_or(0),
            fMask: mask,
            hwnd: window,
            lpVerb: PCSTR(by_place as *const u8),
            lpVerbW: PCWSTR(by_place as *const u16),
            lpDirectoryW: folder
                .as_ref()
                .map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: POINT {
                x: request.x,
                y: request.y,
            },
            ..Default::default()
        };
        // SAFETY: `info` and `folder` outlive the call; the extended form is passed where the
        // plain one is asked for, as its size field says.
        unsafe {
            self.shell
                .InvokeCommand(std::ptr::from_ref(&info).cast::<CMINVOKECOMMANDINFO>())
        }
        .map_err(|e| e.message())
    }

    /// Puts Shile's own entries at the top, then a line.
    fn add_own(&self, own: &[OwnItem]) -> Result<(), String> {
        fill(self.menu, own)?;
        if !own.is_empty() {
            insert(self.menu, &line())?;
        }
        Ok(())
    }

    /// Takes out Windows' entries whose verb is in `hidden`.
    fn hide(&self, hidden: &[String]) {
        for place in (0..self.count()).rev() {
            let Some(offset) = self.windows_offset_at(place) else {
                continue;
            };
            if verb_listed(hidden, &self.verb(offset)) {
                self.delete_at(place);
            }
        }
    }

    /// Takes out an entry with the same text as one above it (an add-on registered twice, as
    /// PowerRename is: once the old way, once packaged), keeping the first.
    fn drop_repeats(&self) {
        let mut seen: Vec<String> = Vec::new();
        let mut place = 0;
        while place < self.count() {
            let text = self.text_at(place);
            if text.is_empty() {
                place += 1;
            } else if seen.contains(&text) {
                self.delete_at(place);
            } else {
                seen.push(text);
                place += 1;
            }
        }
    }

    /// The entry's text at `place`, as it reads ("&" marks and the shortcut left out, letter case
    /// ignored); "" for a line or an entry an add-on draws itself.
    fn text_at(&self, place: u32) -> String {
        let mut text = [0u16; 256];
        // SAFETY: the buffer and its length match; Windows writes at most that much.
        let length = unsafe { GetMenuStringW(self.menu, place, Some(&mut text), MF_BYPOSITION) };
        let length = usize::try_from(length).unwrap_or(0).min(text.len());
        menu_text_key(&String::from_utf16_lossy(
            text.get(..length).unwrap_or_default(),
        ))
    }

    /// Takes out lines at the top or bottom and lines straight after another.
    fn tidy_lines(&self) {
        let mut place = 0;
        let mut after_line = true;
        while place < self.count() {
            let line = self.is_line(place);
            if line && after_line {
                self.delete_at(place);
                continue;
            }
            after_line = line;
            place += 1;
        }
        let last = self.count().checked_sub(1);
        if let Some(last) = last.filter(|&last| self.is_line(last)) {
            self.delete_at(last);
        }
    }

    /// The offset of Windows' top-level entry whose verb is `verb` (letter case aside).
    pub(super) fn find(&self, verb: &str) -> Option<u32> {
        (0..self.count())
            .filter_map(|place| self.windows_offset_at(place))
            .find(|&offset| self.verb(offset).eq_ignore_ascii_case(verb))
    }

    /// The offset of Windows' entry at `place` in the top level, if it's one of Windows' with an
    /// id (not a submenu, a line, or one of Shile's).
    fn windows_offset_at(&self, place: u32) -> Option<u32> {
        // SAFETY: `menu` is live; a place past the end answers "no id".
        let id = unsafe { GetMenuItemID(self.menu, i32::try_from(place).ok()?) };
        (FIRST_ID..=LAST_ID).contains(&id).then(|| id - FIRST_ID)
    }

    /// Windows' verb for its entry at `offset` ("" if it has none).
    fn verb(&self, offset: u32) -> String {
        let mut text = [0u16; 128];
        // SAFETY: the buffer and its length (in characters) match; the wide form is asked for,
        // so Windows writes UTF-16 there.
        let found = unsafe {
            self.shell.GetCommandString(
                offset as usize,
                GCS_VERBW,
                None,
                PSTR(text.as_mut_ptr().cast()),
                u32::try_from(text.len()).unwrap_or(0),
            )
        };
        if found.is_err() {
            return String::new();
        }
        let end = text.iter().position(|&u| u == 0).unwrap_or(text.len());
        String::from_utf16_lossy(text.get(..end).unwrap_or_default())
    }

    fn is_line(&self, place: u32) -> bool {
        let mut info = MENUITEMINFOW {
            cbSize: u32::try_from(std::mem::size_of::<MENUITEMINFOW>()).unwrap_or(0),
            fMask: MIIM_FTYPE,
            dwTypeData: PWSTR::null(),
            ..Default::default()
        };
        // SAFETY: `info` is a local sized for the call, asking only for the entry's type.
        let read = unsafe { GetMenuItemInfoW(self.menu, place, true, &raw mut info) };
        read.is_ok() && info.fType.0 & MFT_SEPARATOR.0 != 0
    }

    fn delete_at(&self, place: u32) {
        // SAFETY: `menu` is live; a submenu there is destroyed with it.
        if let Err(e) = unsafe { DeleteMenu(self.menu, place, MF_BYPOSITION) } {
            log::debug!("couldn't take a menu entry out: {e}");
        }
    }

    fn count(&self) -> u32 {
        // SAFETY: `menu` is live.
        u32::try_from(unsafe { GetMenuItemCount(Some(self.menu)) }).unwrap_or(0)
    }
}

/// Gets the helper's first menu off to a quick start: Windows loads each add-on's menu code the
/// first time a process asks for a menu, which makes a fresh helper's first menu several times
/// slower than the next. A spare helper makes (and throws away, unshown) the menus of Shile's own
/// exe, its folder, and that folder's empty space while it waits, so the real one is quick.
/// Nothing is written and nothing is run.
pub(super) fn warm_up() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(folder) = exe.parent() else {
        return;
    };
    let ask = |parent: &std::path::Path, item: Option<&std::path::Path>| MenuRequest {
        folder: shile_core::shell_menu::ExactPath::new(parent),
        items: item
            .map(|item| vec![shile_core::shell_menu::ExactPath::new(item)])
            .unwrap_or_default(),
        ..MenuRequest::default()
    };
    let mut requests = vec![ask(folder, Some(&exe)), ask(folder, None)];
    if let Some(above) = folder.parent() {
        requests.push(ask(above, Some(folder)));
    }
    for request in &requests {
        if let Err(e) = Menu::make(request) {
            log::debug!("couldn't warm up with a menu: {e}");
        }
    }
}

/// What makes two entries' texts the same: "&" marks and the shortcut after a tab left out,
/// letter case and spaces at the ends ignored.
fn menu_text_key(text: &str) -> String {
    let shown = text.split('\t').next().unwrap_or_default();
    let mut key = String::new();
    let mut chars = shown.chars();
    while let Some(c) = chars.next() {
        if c == '&' {
            // "&&" is a written "&"; a single one marks the next letter.
            if let Some(next) = chars.next() {
                key.push(next);
            }
        } else {
            key.push(c);
        }
    }
    key.trim().to_lowercase()
}

/// Adds Shile's `items` to the end of `menu` (its submenus too).
fn fill(menu: HMENU, items: &[OwnItem]) -> Result<(), String> {
    for item in items {
        match item {
            OwnItem::Entry(entry) => {
                let mut label = entry.label.replace('&', "&&");
                if let Some(keys) = &entry.keys {
                    label.push('\t');
                    label.push_str(keys);
                }
                let mut text: Vec<u16> = label.encode_utf16().chain([0]).collect();
                let (kind, state) = match entry.mark {
                    Mark::None => (MFT_STRING, MFS_ENABLED),
                    Mark::Tick => (MFT_STRING, MFS_CHECKED),
                    Mark::Dot => (MFT_STRING | MFT_RADIOCHECK, MFS_CHECKED),
                };
                let info = MENUITEMINFOW {
                    fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_STRING,
                    fType: kind,
                    fState: state,
                    wID: OWN_BASE + entry.id,
                    dwTypeData: PWSTR(text.as_mut_ptr()),
                    ..item_info()
                };
                insert(menu, &info)?;
            }
            OwnItem::Submenu { label, items } => {
                // SAFETY: plain call; the submenu belongs to `menu` once inserted and is
                // destroyed with it.
                let sub = unsafe { CreatePopupMenu() }.map_err(|e| e.message())?;
                let mut text: Vec<u16> =
                    label.replace('&', "&&").encode_utf16().chain([0]).collect();
                let info = MENUITEMINFOW {
                    fMask: MIIM_FTYPE | MIIM_SUBMENU | MIIM_STRING,
                    fType: MFT_STRING,
                    hSubMenu: sub,
                    dwTypeData: PWSTR(text.as_mut_ptr()),
                    ..item_info()
                };
                if let Err(e) = insert(menu, &info) {
                    // SAFETY: the submenu wasn't taken by `menu`, so it's destroyed here, once.
                    if let Err(e) = unsafe { DestroyMenu(sub) } {
                        log::debug!("couldn't take a submenu apart: {e}");
                    }
                    return Err(e);
                }
                fill(sub, items)?;
            }
            OwnItem::Line => insert(menu, &line())?,
        }
    }
    Ok(())
}

/// A menu line's description.
fn line() -> MENUITEMINFOW {
    MENUITEMINFOW {
        fMask: MIIM_FTYPE,
        fType: MFT_SEPARATOR,
        ..item_info()
    }
}

/// An empty entry description, sized for Windows.
fn item_info() -> MENUITEMINFOW {
    MENUITEMINFOW {
        cbSize: u32::try_from(std::mem::size_of::<MENUITEMINFOW>()).unwrap_or(0),
        ..Default::default()
    }
}

/// Adds `info`'s entry at the end of `menu`.
fn insert(menu: HMENU, info: &MENUITEMINFOW) -> Result<(), String> {
    // SAFETY: `menu` is live; `info` and the text it points to outlive the call (Windows copies
    // the text).
    unsafe {
        let end = u32::try_from(GetMenuItemCount(Some(menu))).unwrap_or(0);
        InsertMenuItemW(menu, end, true, info)
    }
    .map_err(|e| e.message())
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the menu was made by `CreatePopupMenu` and is destroyed once.
        if let Err(e) = unsafe { DestroyMenu(self.menu) } {
            log::debug!("couldn't take the menu apart: {e}");
        }
    }
}

/// The shell's menu for the request's items, or for its folder's empty space.
fn shell_menu_for(request: &MenuRequest) -> Result<IContextMenu, String> {
    if request.bin {
        return bin_menu_for(request);
    }
    if request.items.is_empty() {
        let folder: Vec<u16> = request
            .folder
            .to_path_buf()
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        // SAFETY: a nul-terminated path that outlives the calls.
        return unsafe {
            let item: IShellItem =
                SHCreateItemFromParsingName(PCWSTR(folder.as_ptr()), None::<&IBindCtx>)
                    .map_err(|e| e.message())?;
            // The folder's own menu, as its view would show it.
            item.BindToHandler(None::<&IBindCtx>, &BHID_SFViewObject)
                .map_err(|e| e.message())
        };
    }
    let paths: Vec<_> = request.items.iter().map(|p| p.to_path_buf()).collect();
    let ids = ItemIds::parse(&paths)?;
    let pointers = ids.pointers();
    // SAFETY: the ids are live until `ids` drops, after the calls (the array copies them).
    unsafe {
        let array = SHCreateShellItemArrayFromIDLists(&pointers).map_err(|e| e.message())?;
        match array.BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject) {
            Ok(menu) => Ok(menu),
            // Items in different folders (from folders opened in the list): one folder's menu
            // can't hold them, the desktop's (Windows' root) can, by their full ids, as for
            // search results.
            Err(e) => SHGetDesktopFolder()
                .and_then(|desktop| desktop.GetUIObjectOf(HWND::default(), &pointers, None))
                .map_err(|also| format!("{}; {}", e.message(), also.message())),
        }
    }
}

/// The Recycle Bin's own menu for the request's items (found by where the Bin stores them), or
/// for its empty space.
fn bin_menu_for(request: &MenuRequest) -> Result<IContextMenu, String> {
    if request.items.is_empty() {
        // SAFETY: plain shell calls; the items returned are live COM objects owned here.
        return unsafe {
            let bin: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)
                    .map_err(|e| e.message())?;
            bin.BindToHandler(None::<&IBindCtx>, &BHID_SFViewObject)
                .map_err(|e| e.message())
        };
    }
    let stored: Vec<String> = request
        .items
        .iter()
        .map(|p| p.to_path_buf().to_string_lossy().into_owned())
        .collect();
    let ids: Vec<&str> = stored.iter().map(String::as_str).collect();
    let found = recycle_bin::find_all(&ids).map_err(|e| e.message())?;
    let items = ids
        .iter()
        .map(|id| recycle_bin::item(&found, id))
        .collect::<windows::core::Result<Vec<_>>>()
        .map_err(|e| format!("an item has left the Recycle Bin: {}", e.message()))?;
    let ids = ItemIds::of_items(&items)?;
    // SAFETY: the ids are live until `ids` drops, after the calls (the array copies them).
    unsafe {
        let array = SHCreateShellItemArrayFromIDLists(&ids.pointers()).map_err(|e| e.message())?;
        array
            .BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject)
            .map_err(|e| e.message())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_read_the_same_whatever_their_marks() {
        assert_eq!(
            menu_text_key("Rename with &PowerRename"),
            "rename with powerrename"
        );
        assert_eq!(
            menu_text_key("Rename with PowerRename"),
            "rename with powerrename"
        );
        assert_eq!(menu_text_key("Copy &path\tCtrl+Shift+C"), "copy path");
        assert_eq!(menu_text_key("Tom && Jerry"), "tom & jerry");
        assert_eq!(menu_text_key(""), "");
    }

    /// The real menu of a folder's empty space on this PC (`--ignored --nocapture` to see it;
    /// `SHILE_MENU_DIR` picks the folder): no entry may show twice.
    #[test]
    #[ignore = "uses this PC's shell and add-ons"]
    fn empty_space_menu_shows_each_entry_once() {
        // SAFETY: plain call on this test's own thread.
        unsafe { windows::Win32::System::Ole::OleInitialize(None) }.expect("COM");
        let dir = tempfile::tempdir().expect("a folder");
        let request = MenuRequest {
            folder: shile_core::shell_menu::ExactPath::new(
                &std::env::var_os("SHILE_MENU_DIR")
                    .map_or_else(|| dir.path().to_owned(), Into::into),
            ),
            ..MenuRequest::default()
        };
        let menu = Menu::make(&request).expect("the menu");
        let texts: Vec<String> = (0..menu.count()).map(|place| menu.text_at(place)).collect();
        println!("{texts:#?}");
        let named: Vec<&String> = texts.iter().filter(|t| !t.is_empty()).collect();
        for (i, text) in named.iter().enumerate() {
            assert!(!named[..i].contains(text), "{text:?} shows twice");
        }
    }

    /// Prints the Recycle Bin's real menus on this PC (its empty space, and its first item if
    /// it has one), each entry with its verb (`--ignored --nocapture`).
    #[test]
    #[ignore = "uses this PC's shell and Recycle Bin"]
    fn print_bin_menus() {
        // SAFETY: plain call on this test's own thread.
        unsafe { windows::Win32::System::Ole::OleInitialize(None) }.expect("COM");
        let contents = crate::recycle_bin::read();
        let mut requests = vec![MenuRequest {
            bin: true,
            ..MenuRequest::default()
        }];
        if let Some(first) = contents.items.first() {
            requests.push(MenuRequest {
                bin: true,
                items: vec![shile_core::shell_menu::ExactPath::new(&first.stored)],
                ..MenuRequest::default()
            });
        }
        for request in requests {
            for extended in [false, true] {
                let request = MenuRequest {
                    extended,
                    ..request.clone()
                };
                let menu = Menu::make(&request).expect("the menu");
                println!("== {} items, Shift {extended}", request.items.len());
                for place in 0..menu.count() {
                    let verb = menu
                        .windows_offset_at(place)
                        .map(|offset| menu.verb(offset))
                        .unwrap_or_default();
                    let line = if menu.is_line(place) { "----" } else { "" };
                    println!("{line}{:<40} {verb}", menu.text_at(place));
                }
            }
        }
    }

    /// Prints the real menus of a file, a folder and a drive on this PC as Shile shows them
    /// (without Shile's own entries), with and without Shift, each entry with its verb
    /// (`--ignored --nocapture`), for
    /// checking by eye that no entry repeats another's job.
    #[test]
    #[ignore = "uses this PC's shell and add-ons"]
    fn print_item_menus() {
        // SAFETY: plain call on this test's own thread.
        unsafe { windows::Win32::System::Ole::OleInitialize(None) }.expect("COM");
        let dir = tempfile::tempdir().expect("a folder");
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "a").expect("a file");
        let folder = dir.path().join("inner");
        std::fs::create_dir(&folder).expect("a folder");
        let drive = std::path::PathBuf::from(r"C:\");
        // `SHILE_MENU_ITEM` adds an item of your choosing (a folder pinned to Quick access, say).
        let chosen = std::env::var_os("SHILE_MENU_ITEM").map(std::path::PathBuf::from);
        let chosen_parent = chosen
            .as_ref()
            .and_then(|item| item.parent().map(std::path::Path::to_path_buf));
        let mut items = vec![
            (dir.path(), &file),
            (dir.path(), &folder),
            (&*drive, &drive),
        ];
        if let (Some(item), Some(parent)) = (&chosen, &chosen_parent) {
            items.push((parent.as_path(), item));
        }
        for ((parent, item), extended) in items.iter().flat_map(|&i| [(i, false), (i, true)]) {
            let request = MenuRequest {
                extended,
                folder: shile_core::shell_menu::ExactPath::new(parent),
                items: vec![shile_core::shell_menu::ExactPath::new(item)],
                hidden: shile_core::shell_menu::HIDDEN_VERBS
                    .iter()
                    .map(|v| (*v).to_owned())
                    .collect(),
                ..MenuRequest::default()
            };
            let menu = Menu::make(&request).expect("the menu");
            println!(
                "== {}{}",
                item.display(),
                if extended { " (Shift)" } else { "" }
            );
            for place in 0..menu.count() {
                let verb = menu
                    .windows_offset_at(place)
                    .map(|offset| menu.verb(offset))
                    .unwrap_or_default();
                let line = if menu.is_line(place) { "----" } else { "" };
                println!("{line}{:<40} {verb}", menu.text_at(place));
            }
        }
    }
}
