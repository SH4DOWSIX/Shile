//! Every icon Shile draws, by name, and the asset source GPUI loads them from.
//!
//! Most icons are Lucide (ISC licence, `assets/icons/LICENSE-LUCIDE.txt`), embedded through
//! gpui-kit-assets: its small default set (which gpui-component's own controls also use) plus the
//! few extra ones listed in [`ExtraIcons`]. The window-button glyphs are Shile's own thin,
//! Windows-style drawings in `assets/icons`. Only these are compiled in, not the whole catalogue.

use std::borrow::Cow;

use gpui::{AssetSource, Hsla, Rems, SharedString, Styled as _, Svg, svg};
use gpui_kit_assets::{IconName, icon_assets};

// Lucide icons outside gpui-kit-assets' default set.
icon_assets!(
    ExtraIcons,
    [
        X,
        Monitor,
        ArrowUp,
        ChevronUp,
        ChevronDown,
        Link,
        House,
        CircleUser,
        FolderOpen,
        FileText,
        Download,
        Image,
        Music,
        Film,
        HardDrive,
        Usb,
        Server,
        Disc3,
        MemoryStick,
        Computer,
        Network,
        RefreshCw,
        Plus,
        Settings,
        Pin,
        Square,
        Columns2,
        Columns3,
        Rows2,
        ArrowDownWideNarrow,
        LayoutList,
        LayoutGrid,
        Layers,
        Pencil,
        Trash,
        Copy,
        Pause,
        Play,
        CircleStop,
        Scissors,
        ClipboardPaste,
        FolderPlus,
        FolderTree,
        FolderInput,
        Ellipsis,
        ShieldAlert,
        Archive,
        Tag,
        Inbox,
        Power,
        Keyboard,
        Cloud,
        CircleCheck
    ]
);

/// Shile's own SVGs: (path GPUI asks for, file contents).
const OWN: [(&str, &[u8]); 10] = [
    (
        "icons/shile/window-minimize.svg",
        include_bytes!("../assets/icons/window-minimize.svg"),
    ),
    (
        "icons/shile/window-maximize.svg",
        include_bytes!("../assets/icons/window-maximize.svg"),
    ),
    (
        "icons/shile/window-restore.svg",
        include_bytes!("../assets/icons/window-restore.svg"),
    ),
    (
        "icons/shile/window-close.svg",
        include_bytes!("../assets/icons/window-close.svg"),
    ),
    (
        "icons/shile/folder-fill.svg",
        include_bytes!("../assets/icons/folder-fill.svg"),
    ),
    (
        "icons/shile/bin-full.svg",
        include_bytes!("../assets/icons/bin-full.svg"),
    ),
    (
        "icons/shile/restore.svg",
        include_bytes!("../assets/icons/restore.svg"),
    ),
    (
        "icons/shile/eject.svg",
        include_bytes!("../assets/icons/eject.svg"),
    ),
    (
        "icons/shile/compare.svg",
        include_bytes!("../assets/icons/compare.svg"),
    ),
    (
        "icons/shile/cloud-kept.svg",
        include_bytes!("../assets/icons/cloud-kept.svg"),
    ),
];

/// The icons Shile uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    /// An archive opened like a folder.
    Archive,
    /// A folder (tabs, the app mark, file list).
    Folder,
    /// The solid shape of [`Icon::Folder`], drawn underneath it as a tinted fill.
    FolderFill,
    /// A link (shortcut, junction) marker.
    Link,
    /// Back.
    ArrowLeft,
    /// Forward.
    ArrowRight,
    /// Up to the parent folder.
    ArrowUp,
    /// Sorted ascending.
    SortUp,
    /// Sorted descending.
    SortDown,
    /// The toolbar's sort button.
    Sort,
    /// Back to the item before (Quick Look's left arrow).
    ChevronLeft,
    /// A separator between path segments; a closed folder in the sidebar's tree.
    ChevronRight,
    /// An open folder in the sidebar's tree.
    ChevronDown,
    /// A menu that opens upwards (the workspace picker at the bottom of the sidebar).
    ChevronUp,
    /// The Home page (favorites, drives and recent files).
    Home,
    /// The user's own folder (`C:\Users\name`).
    UserFolder,
    /// Desktop.
    Desktop,
    /// Documents.
    Documents,
    /// Downloads.
    Downloads,
    /// Pictures.
    Pictures,
    /// Music.
    Music,
    /// Videos.
    Videos,
    /// An internal drive.
    Drive,
    /// A USB stick or memory card.
    UsbDrive,
    /// A network drive.
    NetworkDrive,
    /// A CD/DVD drive.
    OpticalDrive,
    /// A RAM disk.
    RamDrive,
    /// A network location saved in Windows.
    NetworkFolder,
    /// A computer on the network.
    Computer,
    /// Look again (refresh a list).
    Refresh,
    /// In a cloud folder: contents only online.
    Cloud,
    /// In a cloud folder: on this PC.
    CloudHere,
    /// In a cloud folder: always kept on this PC.
    CloudKept,
    /// Light theme.
    Sun,
    /// Dark theme.
    Moon,
    /// Follow Windows' theme.
    Monitor,
    /// Accent colour picker.
    Palette,
    /// A tick beside the chosen option.
    Check,
    /// Close (a tab, a notice).
    Close,
    /// Add (a new tab).
    Plus,
    /// The filter / search field.
    Search,
    /// The toolbar's View button (row density, what the list shows); the details layout.
    View,
    /// The View button while the folder shows as icons; the icons layout.
    ViewIcons,
    /// The View button while the folder shows as columns; the columns layout.
    ViewColumns,
    /// A file, drawn large in the preview pane.
    File,
    /// Show or hide the preview pane.
    PanelRight,
    /// The sidebar (its settings).
    PanelLeft,
    /// Starting up (its settings).
    Power,
    /// Keyboard shortcuts (their list).
    Keyboard,
    /// About Shile (its settings).
    About,
    /// The settings page.
    Settings,
    /// A pinned tab's mark.
    Pin,
    /// Split view off: one side.
    SplitNone,
    /// Split view: left | right.
    SplitLeftRight,
    /// Split view: top / bottom.
    SplitTopBottom,
    /// A workspace (a named set of tabs).
    Workspace,
    /// Rename something.
    Rename,
    /// Delete something (never a file without the Recycle Bin: see PLAN.md §3); also the
    /// Recycle Bin itself while it's empty.
    Delete,
    /// The Recycle Bin with something in it (Shile's own drawing, in Lucide's style).
    BinFull,
    /// Bring items back from the Recycle Bin (Lucide's undo-2, bundled: gpui-component has none).
    Restore,
    /// Eject a drive (Shile's own: a triangle over a bar).
    Eject,
    /// Comparing two folders (Shile's own: an arrow each way).
    Compare,
    /// Show a file in its folder (the Home page's recent files).
    FolderOpen,
    /// A warning: something that can't be undone (the "delete for good?" question), or an
    /// operation that didn't do everything.
    Warning,
    /// A copy (the operations panel).
    Copy,
    /// Pause an operation.
    Pause,
    /// Resume a paused operation.
    Play,
    /// An operation the user stopped.
    Stop,
    /// Cut: put items on the clipboard to be moved (the toolbar).
    Cut,
    /// Paste what's on the clipboard here (the toolbar).
    Paste,
    /// A folder and the folders below it (the search panel's Subfolders reach).
    FolderTree,
    /// Make a new folder (the toolbar).
    NewFolder,
    /// Move items into another folder (the toolbar's Move to).
    MoveTo,
    /// More choices in a menu (the toolbar's file buttons, folded away in a side-by-side split).
    More,
    /// Open the item shown with its program (Quick Look).
    OpenExternal,
    /// A file downloaded from the internet and still blocked (the Properties card's Unblock).
    Downloaded,
    /// Colour tags (the toolbar, and a tag's items as a place).
    Tag,
    /// The collection tray (the toolbar, its shelf, and gathered items' names).
    Tray,
    /// Window button: minimise.
    WindowMinimize,
    /// Window button: maximise.
    WindowMaximize,
    /// Window button: restore from maximised.
    WindowRestore,
    /// Window button: close.
    WindowClose,
}

impl Icon {
    /// The asset path GPUI loads this icon from.
    pub fn path(self) -> SharedString {
        match self {
            Self::Folder => IconName::Folder.path(),
            Self::FolderFill => OWN[4].0.into(),
            Self::Link => IconName::Link.path(),
            Self::ArrowLeft => IconName::ArrowLeft.path(),
            Self::ArrowRight => IconName::ArrowRight.path(),
            Self::ArrowUp => IconName::ArrowUp.path(),
            Self::SortUp => IconName::ChevronUp.path(),
            Self::SortDown => IconName::ChevronDown.path(),
            Self::Sort => IconName::ArrowDownWideNarrow.path(),
            Self::ChevronLeft => IconName::ChevronLeft.path(),
            Self::ChevronRight => IconName::ChevronRight.path(),
            Self::ChevronDown => IconName::ChevronDown.path(),
            Self::ChevronUp => IconName::ChevronUp.path(),
            Self::Home => IconName::House.path(),
            Self::UserFolder => IconName::CircleUser.path(),
            Self::FolderOpen => IconName::FolderOpen.path(),
            Self::Desktop => IconName::Monitor.path(),
            Self::Documents => IconName::FileText.path(),
            Self::Downloads => IconName::Download.path(),
            Self::Pictures => IconName::Image.path(),
            Self::Music => IconName::Music.path(),
            Self::Videos => IconName::Film.path(),
            Self::Drive => IconName::HardDrive.path(),
            Self::UsbDrive => IconName::Usb.path(),
            Self::NetworkDrive => IconName::Server.path(),
            Self::OpticalDrive => IconName::Disc3.path(),
            Self::RamDrive => IconName::MemoryStick.path(),
            Self::NetworkFolder => IconName::Network.path(),
            Self::Computer => IconName::Computer.path(),
            Self::Refresh => IconName::RefreshCw.path(),
            Self::Cloud => IconName::Cloud.path(),
            Self::CloudHere => IconName::CircleCheck.path(),
            Self::CloudKept => OWN[9].0.into(),
            Self::Sun => IconName::Sun.path(),
            Self::Moon => IconName::Moon.path(),
            Self::Monitor => IconName::Monitor.path(),
            Self::Palette => IconName::Palette.path(),
            Self::Check => IconName::Check.path(),
            Self::Close => IconName::X.path(),
            Self::Plus => IconName::Plus.path(),
            Self::Search => IconName::Search.path(),
            Self::View => IconName::LayoutList.path(),
            Self::ViewIcons => IconName::LayoutGrid.path(),
            Self::ViewColumns => IconName::Columns3.path(),
            Self::File => IconName::File.path(),
            Self::PanelRight => IconName::PanelRight.path(),
            Self::PanelLeft => IconName::PanelLeft.path(),
            Self::Power => IconName::Power.path(),
            Self::Keyboard => IconName::Keyboard.path(),
            Self::About => IconName::Info.path(),
            Self::Settings => IconName::Settings.path(),
            Self::Pin => IconName::Pin.path(),
            Self::SplitNone => IconName::Square.path(),
            Self::SplitLeftRight => IconName::Columns2.path(),
            Self::SplitTopBottom => IconName::Rows2.path(),
            Self::Workspace => IconName::Layers.path(),
            Self::Archive => IconName::Archive.path(),
            Self::Rename => IconName::Pencil.path(),
            Self::Delete => IconName::Trash.path(),
            Self::BinFull => OWN[5].0.into(),
            Self::Restore => OWN[6].0.into(),
            Self::Eject => OWN[7].0.into(),
            Self::Compare => OWN[8].0.into(),
            Self::Warning => IconName::TriangleAlert.path(),
            Self::Copy => IconName::Copy.path(),
            Self::Pause => IconName::Pause.path(),
            Self::Play => IconName::Play.path(),
            Self::Stop => IconName::CircleStop.path(),
            Self::Cut => IconName::Scissors.path(),
            Self::Paste => IconName::ClipboardPaste.path(),
            Self::NewFolder => IconName::FolderPlus.path(),
            Self::FolderTree => IconName::FolderTree.path(),
            Self::MoveTo => IconName::FolderInput.path(),
            Self::More => IconName::Ellipsis.path(),
            Self::OpenExternal => IconName::ExternalLink.path(),
            Self::Downloaded => IconName::ShieldAlert.path(),
            Self::Tag => IconName::Tag.path(),
            Self::Tray => IconName::Inbox.path(),
            Self::WindowMinimize => OWN[0].0.into(),
            Self::WindowMaximize => OWN[1].0.into(),
            Self::WindowRestore => OWN[2].0.into(),
            Self::WindowClose => OWN[3].0.into(),
        }
    }

    /// The icon as an element of the given size and colour.
    pub fn render(self, size: Rems, color: Hsla) -> Svg {
        svg()
            .path(self.path())
            .flex_none()
            .size(size)
            .text_color(color)
    }
}

/// Where GPUI finds every icon (and anything else bundled). Hand it to the application at start-up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = OWN.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        gpui_kit_assets::Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 75] = [
        Icon::About,
        Icon::Cloud,
        Icon::CloudHere,
        Icon::CloudKept,
        Icon::PanelLeft,
        Icon::Power,
        Icon::Keyboard,
        Icon::Tray,
        Icon::Tag,
        Icon::Archive,
        Icon::FolderTree,
        Icon::Downloaded,
        Icon::ChevronLeft,
        Icon::OpenExternal,
        Icon::More,
        Icon::Cut,
        Icon::Paste,
        Icon::NewFolder,
        Icon::MoveTo,
        Icon::Delete,
        Icon::BinFull,
        Icon::Restore,
        Icon::Eject,
        Icon::Compare,
        Icon::Home,
        Icon::FolderOpen,
        Icon::UserFolder,
        Icon::Desktop,
        Icon::Documents,
        Icon::Downloads,
        Icon::Pictures,
        Icon::Music,
        Icon::Videos,
        Icon::Drive,
        Icon::UsbDrive,
        Icon::NetworkDrive,
        Icon::OpticalDrive,
        Icon::RamDrive,
        Icon::NetworkFolder,
        Icon::Computer,
        Icon::Refresh,
        Icon::Folder,
        Icon::FolderFill,
        Icon::Link,
        Icon::ArrowLeft,
        Icon::ArrowRight,
        Icon::ArrowUp,
        Icon::SortUp,
        Icon::SortDown,
        Icon::Sort,
        Icon::ChevronRight,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::Sun,
        Icon::Moon,
        Icon::Monitor,
        Icon::Palette,
        Icon::Check,
        Icon::Close,
        Icon::Search,
        Icon::View,
        Icon::File,
        Icon::PanelRight,
        Icon::Settings,
        Icon::Pin,
        Icon::Plus,
        Icon::Settings,
        Icon::SplitNone,
        Icon::SplitLeftRight,
        Icon::SplitTopBottom,
        Icon::WindowMinimize,
        Icon::WindowMaximize,
        Icon::WindowRestore,
        Icon::WindowClose,
        Icon::Warning,
    ];

    #[test]
    fn every_icon_is_bundled() {
        for icon in ALL {
            let loaded = Assets.load(&icon.path());
            assert!(
                matches!(loaded, Ok(Some(ref bytes)) if bytes.starts_with(b"<svg")),
                "{icon:?} at {} is missing",
                icon.path()
            );
        }
    }
}
