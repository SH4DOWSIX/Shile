//! Shile's platform layer: every call into Windows lives here, behind neutral types, so the rest
//! of the app never names the `windows` crate (docs/PLAN.md §5.1).
//!
//! - [`background`]: low CPU and disk priority for helper threads, and for Shile with no window.
//! - [`change_journal`]: what changed on a drive, also while Shile was closed (read only).
//! - [`clipboard`]: files and text on the Windows clipboard (copy, cut and paste).
//! - [`connections`]: network drives Windows hasn't connected yet, and its sign-in window for
//!   shared folders.
//! - [`drag_source`]: dragging files out of a Shile window, with Windows' own drag.
//! - [`drop_target`]: files dragged onto a Shile window (from anywhere), with Explorer's
//!   pointer and caption.
//! - [`drives`]: the drive letters, kinds, names and free space.
//! - [`eject`]: ejecting a USB drive, memory card or disc, as Explorer's Eject does.
//! - [`file_ops`]: copying, moving, renaming, creating and deleting, with Windows' own engine.
//! - [`file_facts`]: an item's size on disk and when it was last opened (Properties card).
//! - [`file_start`]: the start of a file for a preview, never downloading online-only files.
//! - [`file_icons`]: Windows' small file icons as pixels, fetched on a background thread.
//! - [`file_ids`]: the number an item keeps when it's renamed or moved, and finding it by that.
//! - [`jump_list`]: the menu of Shile's taskbar button.
//! - [`known_folders`]: where Desktop, Documents, Downloads and the like really are.
//! - [`listing`]: fast folder listing ([`WindowsFs`], the real-disk `Fs`).
//! - [`menu_colours`]: Windows' own menus drawn dark or light.
//! - [`network`]: network locations saved in Windows, and computers found on the network.
//! - [`notification_icon`]: Shile's icon in the system tray, and its menu.
//! - [`pdf_helper`]: words looked for in PDFs, by a separate helper process.
//! - [`pointer`]: which window the mouse pointer is over (a tab dragged between windows).
//! - [`preview_handlers`]: Windows' own previewers (PDF, Office…), shown live by a separate
//!   helper process.
//! - [`recent`]: the files opened recently, from Windows' own Recent list (read only).
//! - [`recycle_bin`]: what's in the Recycle Bin, read from the drives' `$Recycle.Bin` folders.
//! - [`registry`]: the current user's registry, for opening folders with Shile (S6).
//! - [`shares`]: a network computer's shared folders (what `\server` lists).
//! - [`shell_menu`]: Windows' full right-click menu, shown by a separate helper process.
//! - [`shell_open`]: opening files with their program; where shortcuts point.
//! - [`show_in_folder`]: which item another app's "show in folder" wants selected.
//! - [`single_instance`]: one running Shile; a later one hands its folders over and ends.
//! - [`start_with_windows`]: Shile's shortcut in the user's Startup folder.
//! - [`terminal`]: opening a terminal (Windows Terminal, else PowerShell) in a folder.
//! - [`thumbnails`]: Windows' thumbnails as pixels, made by a separate helper process.
//! - [`time`]: file times in local time, with Windows' own daylight-saving rules.
//! - [`update_file`]: a newer Shile's installer: downloaded, checked and started.
//! - [`watcher`]: live folder watching (what was added, removed, renamed or changed).
//! - [`web`]: fetching an address from the web: the only network code (checking for updates).
//! - [`window_frame`]: rounded corners and outline colour for the main window.
//! - [`windows_version`]: Windows' build number.
//! - `windows_drop`: awkward drops (virtual files, items a program only hands over for the drop)
//!   passed to the folder's own Windows drop handler, as Explorer takes them.
//! - `device_notice`: Windows' warnings that a drive is about to be ejected or locked, so the
//!   folder watcher can let go of it (and Windows can eject it).
//! - `hdrop`: Windows' list-of-files format, shared by the clipboard and drag and drop.
//! - `helper_process`: what the helper processes share (no console window, the start cursor).
//! - `cloud`: what Windows says about items a cloud service keeps (online-only, waiting…).
//! - `bitmap`: a Windows bitmap's pixels, for icons and thumbnails.
//! - `long_path`, `errors`: path conversion (long paths) and error translation, used by the above.

pub mod background;
mod bitmap;
pub mod change_journal;
pub mod clipboard;
mod cloud;
pub mod connections;
mod device_notice;
pub mod drag_source;
pub mod drives;
pub mod drop_target;
pub mod eject;
mod errors;
pub mod file_facts;
pub mod file_icons;
pub mod file_ids;
pub mod file_ops;
pub mod file_start;
mod hdrop;
mod helper_process;
pub mod jump_list;
pub mod known_folders;
pub mod listing;
mod long_path;
pub mod menu_colours;
pub mod network;
pub mod notification_icon;
pub mod pdf_helper;
pub mod pointer;
pub mod preview_handlers;
pub mod recent;
pub mod recycle_bin;
pub mod registry;
pub mod shares;
pub mod shell_menu;
pub mod shell_open;
pub mod show_in_folder;
pub mod single_instance;
pub mod start_with_windows;
pub mod terminal;
pub mod thumbnails;
pub mod time;
pub mod update_file;
pub mod watcher;
pub mod web;
pub mod window_frame;
mod windows_drop;
pub mod windows_version;

pub use listing::WindowsFs;
pub use watcher::{WatchHandle, Watcher};
