# What's new in Shile

One part for each version, newest first, written for the people who use Shile. Shile shows the newest
part in Settings ▸ About, and `installer/package.ps1` makes it the text of the version's GitHub page.
Only `### headings`, `- points` (each on one line) and plain lines are shown.

## 0.1.2

### Whole-PC search
- Up to date moments after Shile starts: it catches up on what changed while it was closed, instead of reading your drives again
- Much less reading and writing: only what changed is saved, and each drive is read in full about once a week, or when Shile can't tell what changed
- The first start after this update reads each drive once more

### Running in the background
- Keep Shile running when you close its last window, with an icon in the system tray: search stays up to date, Shile opens faster, and copies go on (Settings ▸ Start-up, off unless you turn it on)
- Start Shile with Windows, with only its icon in the system tray (off unless you turn it on; not in the portable version)
- If a copy has a question or something goes wrong while no window is open, Shile's window comes back to tell you

## 0.1.1

### Tabs
- Choose how tabs look in Settings ▸ Appearance: ten styles, from classic to floating, slanted or filled with your accent colour
- Tabs you aren't looking at are easier to see, and a slider sets how much their background shows

### Search
- Back and Forward return to your search results, just as you left them, or to a folder you had filtered
- Search the whole PC straight from the Home page

### Sidebar, preview pane and views
- Drag the edge of the sidebar or the preview pane to make it wider or narrower; double-click for the usual width
- The folder tree stays readable however deep you go: the folders in between fold into one row
- Choose in Settings how folders show unless you changed them: details or icons, picture size and grouping

## 0.1.0

The first version of Shile, a fast, careful file manager for Windows 10 and 11. Here's what it can do.

### Getting around
- Tabs you can pin, reorder, reopen and drag out into their own window
- Split view, side by side or top and bottom, with tabs on each side
- Workspaces: named sets of tabs to switch between
- A Home page, and a sidebar with your favorites, tags, drives, network and a folder tree
- A command palette (Ctrl+Shift+P) that finds any command, favorite or recent folder

### Views
- Details, icons of any size with pictures of your files, and columns side by side
- Grouping by type, date or size, sorting by several columns, and folders that open inside the list
- Folder sizes in the Size column
- Each folder remembers its own view

### Seeing what's inside
- A preview pane for pictures, text, code, Markdown, PDFs, archives and whatever else Windows can preview
- Quick Look: press Space for a big preview, and the arrow keys for the next file
- Properties with where a folder's space goes, a file's SHA-256 fingerprint, and unblocking of downloaded files

### Working with files
- Undo and redo for copying, moving, renaming, making and recycling
- Nothing is replaced without asking: replace, skip, keep both, or merge folders
- Progress for every job, with pause and cancel
- Rename many files at once, with every new name shown first
- Compare two folders, and copy across only what's missing or newer
- A tray to gather files from different folders, then copy or move them together
- Checking that copies match the originals, if you turn it on
- The Recycle Bin inside Shile, to restore things or empty it
- Copy, paste and drag to and from other programs

### Archives
- Open zip, 7z and tar files like folders, and preview, open or copy what's in them
- Extract all or part of one, and make new ones, with a password for zip and 7z

### Finding things
- Search this folder, its subfolders or the whole PC as you type, with near misses shown too
- Filters for type, date and size, and searching inside text, Office and PDF files
- Six colour tags, each with its own list of everything tagged

### Windows
- Windows' own right-click menu, with the entries your other programs add
- Network folders, USB sticks with an eject button, and signs for what's online only in cloud folders
- Can open folders instead of File Explorer, if you turn that on
- Favorites and recent folders in the taskbar button's menu

### Making it yours
- Light and dark, any accent colour, interface size and row spacing
- Your own keyboard shortcuts

### Private
- No telemetry and no account. Shile looks for updates only when you click the button in Settings, under About
