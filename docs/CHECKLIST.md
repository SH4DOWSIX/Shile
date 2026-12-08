# Owner test checklists

One checklist per phase. Work through it in the app and note anything that looks wrong, feels
slow, or surprises you (a screenshot helps). Tick items as you go.

---

## Phase 1: read-only browser

Shile can't change any file in this phase, so it's safe to try anywhere on your PC. The only step
that changes files is "live updates", and those changes are made in Explorer, inside a sandbox
folder.

**Start it:** double-click `target\release\shile.exe` (or ask Claude to build it first).

### Opening and looking around
- [ ] It opens quickly, in your user folder, with no white flash.
- [ ] The theme button (title bar) switches Light / Dark / System; the accent dots change the
      colour. Close and reopen: your choice is remembered.
- [ ] Drag the title bar to move the window; double-click it to maximise and restore.
- [ ] Hover the maximise button: Windows' snap-layout boxes appear.
- [ ] The window corners are rounded.

### Moving between folders
- [ ] Double-click a folder to open it; Backspace or Alt+← goes back; Alt+→ goes forward; Alt+↑
      goes up and the folder you left is selected.
- [ ] Mouse back/forward side buttons (if your mouse has them) go back and forward.
- [ ] Click a part of the path at the top to jump there.
- [ ] Press Ctrl+L, type a path such as `C:\Windows`, and press Enter. Also try `%TEMP%`.
- [ ] Type a path that doesn't exist: you get a clear message, nothing breaks.
- [ ] Sidebar: Desktop, Documents, Downloads and the others open; drives show a usage bar and free
      space; the folder you're in is highlighted.
- [ ] Folder tree: the small arrow left of a drive opens the folders inside it, indented below;
      each of those has its own arrow. Clicking an arrow only opens or closes; clicking a name
      goes there. Folders with nothing inside lose their arrow once opened.
- [ ] The folders above the one you're in open by themselves and the sidebar scrolls to show it.
      Move to another drive: the ones that opened by themselves close again, the ones you opened
      stay open.
- [ ] Ctrl+H (show hidden items) also shows hidden folders in the tree.

### The file list
- [ ] Click column headings to sort; click again to reverse.
- [ ] Drag the edge between two headings to resize a column; double-click the edge to reset it.
- [ ] Drag a heading sideways to move a column. Close and reopen: widths and order are kept.
- [ ] Files show their usual Windows icons (they may appear a moment after the names).
- [ ] Arrow keys, Home/End, PageUp/PageDown move the selection; Shift and Ctrl clicks select
      several; Ctrl+A selects all.
- [ ] Open `C:\Windows\System32` (5,000+ items): it appears at once and scrolls smoothly.

### Opening files
- [ ] Double-click (or Enter) on a few different files: a photo, a PDF, a text file. Each opens in
      its usual program.
- [ ] A file type with no program shows Windows' "How do you want to open this?".
- [ ] A shortcut to a folder opens inside Shile.

### Finding things
- [ ] Ctrl+F and type part of a name: the list narrows as you type. Esc clears it.
- [ ] Click in the list and type the first letters of a name: the selection jumps to it.

### Hidden items and extensions
- [ ] The eye button in the toolbar (or Ctrl+H) shows and hides hidden items.
- [ ] Turning off "File name extensions" hides `.txt`, `.pdf` and so on.

### Preview pane
- [ ] The right-hand pane shows details of the selected item, or totals for several.
- [ ] Alt+P hides and shows it. Make the window narrow: the pane steps aside.

### Live updates (sandbox folder)
- [ ] Make a folder such as `Desktop\Shile sandbox`, open it in Shile, and in Explorer create,
      rename and delete a few files in it. Shile updates within a second, without F5.

### Network (if you have a NAS or shared folder)
- [ ] Open a share that is switched off or asleep: Shile says "Connecting… N s", stays usable, and
      later says it can't be reached (F5 tries again).
- [ ] Unplug the network while a share is open: Shile doesn't freeze.
- [ ] The sidebar's NETWORK section (bottom of the sidebar) lists your NAS or other PCs a few
      seconds after Shile starts. Clicking one shows its shared folders. (With nothing on the
      network it says "No computers found"; the round-arrow button looks again.)
- [ ] Type `\\` and a computer's name in the address bar (for example `\\NAS`): its shared folders
      show. Inside a share, the address bar starts with the computer, and Up goes back to it.
- [ ] If you saved a network location in Explorer ("Add a network location"), it shows at the top
      of NETWORK.

### Overall
- [ ] Use it for everyday browsing for a while. Anything slower than Explorer, or that freezes even
      briefly, is worth reporting.
- [ ] Windows 10 (if you have a Windows 10 PC): it opens and looks right.

---

## Phase 2: tabs, panes and comfort

Still read-only: Shile can't change any of your files, so it's safe to try anywhere. It does keep
its own settings, tabs and workspaces in `%APPDATA%\Shile`; nothing else is written.

**Start it:** double-click `target\release\shile.exe` (or ask Claude to build it first).
**Forgot a key?** F1 lists every shortcut; Ctrl+Shift+P finds any command by typing.

### Tabs
- [ ] Ctrl+T or `+` opens a new tab on the Home page. Ctrl+W, the ✕, or a middle-click on the tab
      closes it. Closing the last tab closes the window.
- [ ] Middle-click (or Ctrl+click) a folder: it opens in a tab behind the current one.
- [ ] Ctrl+Tab / Ctrl+Shift+Tab and Ctrl+1 to Ctrl+9 switch tabs. Each tab keeps its own folder,
      Back history, selection and scroll position.
- [ ] Drag a tab sideways to reorder it.
- [ ] Right-click a tab: Pin (it shrinks to an icon on the left and Ctrl+W leaves it open),
      Duplicate, Close other tabs, Close tabs to the right.
- [ ] Close a few tabs, then Ctrl+Shift+T brings them back, newest first.
- [ ] Open lots of tabs (20+): they shrink, then the row scrolls.

### Remembering things
- [ ] Close Shile with several tabs open (one pinned), then reopen it: the same tabs, the same
      window size and place. A maximised window comes back maximised.
- [ ] Settings → Start-up → "Start in": try the Home page, your user folder and a chosen folder.
- [ ] Sort `C:\Windows` by Date modified, then go to `C:\`: it is still sorted by name. Go back
      to `C:\Windows`: newest first again. Right-click a column heading for "Reset this folder's
      view" and "Use this view for every folder".

### Split view
- [ ] Ctrl+\ (or the split button in the bottom-right corner) splits the window. Each side has its
      own tabs; the side you're not using is dimmed.
- [ ] Click a side, or press F6, to switch sides. The sidebar follows the side in use.
- [ ] Drag the divider; double-click it to make the sides even again.
- [ ] The corner button goes round: left | right, top / bottom, one side.
- [ ] Closing Shile remembers the split.

### Favorites and sidebar
- [ ] The star in the toolbar (or Ctrl+D) adds the folder you're in to FAVORITES.
- [ ] Drag a folder from the list onto FAVORITES; drag favorites to reorder them.
- [ ] Right-click a favorite: Rename (the folder itself isn't renamed) and Remove. Removing a
      Windows folder (e.g. Music) can be undone with the heading's "Restore Windows folders".
- [ ] Right-click a section heading: move it up or down, or hide it. Right-click a drive: "Hide
      from sidebar". Settings → Sidebar brings everything back.

### Home page
- [ ] The Home row at the top of the sidebar shows favorites, drives (with free space) and your
      recent files. Clicking a tile opens it; a recent file's folder button opens its folder
      with the file selected.
- [ ] (If the recent list is empty, the page says why: Windows' own "Show recently opened items"
      is off.)
- [ ] Right-click a Home heading to reorder or hide its sections.

### Getting around faster
- [ ] Click a `›` in the address bar: a list of the folders at that level; pick one to go there.
- [ ] Right-click Back or Forward: the history list; pick one to jump several steps.
- [ ] The sort button (beside the View button) sorts without the headings. Shift+click a second
      heading to sort by it within the first.
- [ ] Right-click a heading to add the Date created, Extension and Attributes columns.
- [ ] Ctrl+Shift+P opens the command palette. Type "split", "dark", a favorite's name or a recent
      folder; Enter does it.

### Look and feel
- [ ] Settings (Ctrl+, or the gear in the bottom-right corner): the search box finds settings by
      any word; changes apply at once.
- [ ] Theme (Light / Dark / System) and accent colour, on the settings page.
- [ ] The View button: row spacing Compact / Standard / Comfortable, shading every other row.
- [ ] Settings → Appearance → "Mica title bar" (Windows 11): the title bar picks up a tint from
      your desktop picture.
- [ ] Ctrl+= and Ctrl+- make everything bigger or smaller; Ctrl+0 goes back to 100 %. Drag a
      column edge and the divider at 125 %: they still follow the mouse.

### Workspaces and windows
- [ ] Click the workspace name at the top left ("Main ▾"): New workspace opens a fresh set of
      tabs; rename it by typing; switch back and forth from the same menu (or Ctrl+K, W).
- [ ] Delete a workspace (click Delete twice). Close and reopen Shile: your named workspaces are
      still there.
- [ ] Ctrl+N opens a second window with its own workspace. The menu marks workspaces shown in
      the other window; choosing one brings that window forward.
- [ ] Drag a tab out of the window onto the desktop: it becomes its own window. Drag it back onto
      the first window's tabs: it joins them where you let go, and the empty window closes.
- [ ] (If you have two screens) drag a tab to the other screen. Especially worth trying if the
      screens use different scaling.

### Overall
- [ ] Use it for everyday browsing for a while. Anything slower than in Phase 1, a freeze, or a
      layout that looks off is worth reporting (a screenshot helps).
- [ ] Windows 10 (if you have a Windows 10 PC): it opens and looks right (no Mica there: the
      title bar stays solid).

---

## Phase 3: file operations

**From here Shile can change files.** Do every step in a **sandbox folder**: make a new folder,
for example `C:\Users\<you>\Shile sandbox`, and copy a few throwaway files and folders into it
(some photos, a couple of text files, a folder with things inside). Only use Shile on real files
once this list has gone well.

**Start it:** double-click `target\release\shile.exe` (or ask Claude to build it first).
**If something goes wrong:** Shile now keeps a log of warnings, errors and crashes in
`%APPDATA%\Shile\shile.log` (type that into the address bar). Send it to Claude with a
screenshot.

### Making and renaming
- [ ] Ctrl+Shift+N (or the toolbar's New folder) makes a folder and lets you type its name.
      Ctrl+K then F makes an empty file the same way. Escape while typing cancels.
- [ ] F2 renames the selected item. Try a name that's already used: Shile says so and changes
      nothing. Try a name with `?` or `*`: refused with the reason.
- [ ] Ctrl+Z undoes the rename, Ctrl+Y redoes it.

### Copy, cut and paste
- [ ] Ctrl+C a file, open another folder, Ctrl+V: it's copied. Ctrl+V again in the same folder:
      "name already exists" is asked (Replace / Skip / Keep both). Try each.
- [ ] Copy a folder onto a folder of the same name: the question offers **Merge**.
- [ ] Ctrl+X then Ctrl+V moves. Ctrl+Z puts it back where it was.
- [ ] Copy in Shile, paste in Explorer, and the other way round.
- [ ] Ctrl+Shift+C copies the selected items' paths; paste them into Notepad to check.

### Deleting
- [ ] Del sends the selection to the Recycle Bin without asking; Ctrl+Z brings it back.
- [ ] Shift+Del asks first and lists what will go. Cancel changes nothing; "Recycle instead"
      sends it to the Bin; only "Delete permanently" deletes for good.

### The Recycle Bin view
- [ ] The bin button at the right of the sidebar's bottom strip opens it. It shows what you
      deleted, with where it came from and when.
- [ ] Restore one item; Ctrl+Z sends it back to the Bin. Restore one whose name has been
      used again since: you're asked.
- [ ] Delete a folder's files, then the folder; restore just a file: its folder is made again.
- [ ] Del in the Bin asks before deleting for good (try Cancel). Open "Empty Recycle Bin"
      and look at the question; Cancel unless you really want it emptied.
- [ ] Right-click a Bin item and the empty space: the menus look like Explorer's.

### Big jobs and the operations panel
- [ ] Copy something large (a few GB, or a folder of many files) to another folder or drive:
      the panel shows progress, speed and time left. Try Pause, Resume and Stop.
- [ ] After Stop, Shile says what was done and what wasn't; no half-copied file is left
      under the real name.

### Dragging
- [ ] Drag files from Shile to another folder in Shile, to Explorer, and to the desktop. Drag
      from Explorer into Shile. On the same drive a drag moves; to another drive it copies (hold
      Ctrl to copy, Shift to move, Alt for a shortcut).
- [ ] Drag with the right mouse button: a menu asks Copy / Move / Shortcut.
- [ ] Drag a folder onto the sidebar: it becomes a favorite (the folder itself isn't touched).
- [ ] (If you have it) drag a file out of FileZilla or a zip window into Shile.

### Selecting
- [ ] Press on empty space (or a row's blank part, right of the name) and drag: a box selects
      what it touches. Ctrl adds, Shift extends. Drag past the bottom of a long folder: it
      scrolls.

### Right-click menus
- [ ] Right-click a file, a folder, the empty space and a sidebar entry: Windows' full menu, in
      Shile's colours, with Shile's own entries on top. Shift+F10 and the menu key open it too.
- [ ] Add to favorites / Remove from favorites work from a folder's menu.
- [ ] Open in Terminal opens a terminal in that folder.
- [ ] A menu entry from another program (7-Zip, an editor) works as it does in Explorer.

### Toolbar buttons
- [ ] With nothing selected: Paste and New folder. With one item: Move to, Cut, Copy, Rename,
      Delete. With two: Rename is greyed out.
- [ ] Move to ▸ New folder… moves the selection into a new folder; Move to ▸ a favorite moves
      it there; Ctrl+Z brings it back.
- [ ] Split side by side (Ctrl+K then S): the buttons fold into a "⋯" menu and the filter into a
      search button.

### Drives
- [ ] Plug in a USB stick: it shows in the sidebar within a second. The eject button ejects it
      ("Safe to remove"), and it leaves the sidebar by itself.
- [ ] Eject it from the taskbar or Explorer while Shile shows it: that works too, and the tab goes
      Home.

### Overall
- [ ] Use Shile for real file work for a while (after the sandbox went well). Anything that does
      something you didn't expect is worth reporting straight away, with the log.

---

## Phase 4: views and preview

Almost everything here only shows things, so it's safe anywhere on your PC. The exceptions are
**Unblock** and the **Read-only / Hidden** ticks in the Properties card: try those in your
sandbox folder.

**Start it:** double-click `target\release\shile.exe` (or ask Claude to build it first).
**If something goes wrong:** send `%APPDATA%\Shile\shile.log` with a screenshot.

### Icons view
- [ ] The toolbar's View menu switches to Icons (Ctrl+Shift+1 to 4 also do, at four sizes;
      Ctrl+Shift+6 goes back to details). Photos and videos show their pictures; other files
      their big icons.
- [ ] Ctrl+mouse wheel makes the cards bigger and smaller. The folder remembers its layout and
      size after a restart; other folders keep their own.
- [ ] Arrow keys, Home / End, Page Up / Down, clicking, Ctrl / Shift clicks and a dragged box
      all select as in the details list. Scroll a folder of many photos quickly: no stutter.

### Column view
- [ ] View menu ▸ Columns (or Ctrl+Shift+7): the folders above at the left, the folder you're in
      in the middle, and whatever the selected folder holds at the right.
- [ ] → goes into the selected folder, ← back out (the folder you left stays selected). Clicking
      in a left column goes there.
- [ ] Choose Details or Icons in one folder: the column view is left everywhere, not only there.

### Group by and folders opening in the list
- [ ] View menu ▸ Group by Type, Date modified, Date created and Size (Ctrl+K then G cycles
      them). Headings show each group's name and count; clicking a heading folds it away and
      the arrow keys skip it. Works in the icons view too.
- [ ] View menu ▸ "Expand folders in the list" (Ctrl+K then T): folders get a small arrow.
      → opens one in place, → again steps in, ← steps out and closes it. Sort by size with this
      on: folders inside an opened folder are in size order once their sizes show.
- [ ] Folder sizes show in the Size column after a moment (Settings can turn this off).

### Preview pane and Quick Look
- [ ] The preview pane (Alt+P, or the toolbar button at the right) shows photos, code (in
      colour), text, Markdown (formatted), SVG drawings, a folder's counts, PDFs and fonts.
      With Office installed, Word / Excel files too.
- [ ] A PDF you downloaded with a browser isn't previewed; the pane says why. Unblock it (below)
      and it previews.
- [ ] Space opens Quick Look: a big preview over the window. ← / → move to the next file, Enter
      opens a folder, Space or Escape closes it.

### Properties card (sandbox for the ticks)
- [ ] Alt+Enter shows the selected item's facts: sizes, dates, what's inside a folder and where
      its space goes. On a file, "Work it out" gives its SHA-256 fingerprint. "Windows' Properties…"
      opens Windows' own window.
- [ ] On a downloaded file in your sandbox: Unblock removes the "downloaded" note; Ctrl+Z puts it
      back.
- [ ] Tick Hidden and Read-only on a sandbox file: it changes; Ctrl+Z undoes each.

### Overall
- [ ] Use the new views for normal browsing for a while: anything slow, odd-looking or
      surprising is worth a screenshot.

---

## Phase 5: search

*Skipped by the owner 2026-12-06 (Phase 5 finished); kept for trying things later.*

Searching only looks, so it's safe anywhere. But results are your **real files**: Delete, rename and
cut work on them as in any folder (Ctrl+Z undoes). Try those on sandbox files.

**Start it:** double-click `target\debug\shile.exe`.
**If something goes wrong:** send `%APPDATA%\Shile\shile.log` with a screenshot.

### Subfolders
- [ ] In a folder, press Ctrl+Shift+F and type part of a name: matches from every folder below show,
      with a Folder column and the typed letters underlined.
- [ ] Try a name starting with numbers (like `2026-`) and one with an accent, if you have any.
- [ ] Misspell a name: near-misses show under "Similar results".
- [ ] Right-click a result ▸ Open file location: goes to its folder with it selected. Escape in the
      results goes back to the folder.

### The panel and its buttons
- [ ] Click in the search box: a panel shows where to search, filter buttons and examples. Click
      Pictures, then Over 1 MB: the words appear in the box and the results narrow. Click one again:
      it's taken out.

### Whole PC
- [ ] Press F3: a card offers to turn it on. Turn it on in Settings ▸ Search; each drive shows what
      it's doing (a minute or so the first time). Untick a drive you don't want searched.
- [ ] Press F3 and type a name: answers come at once, from every ticked drive.
- [ ] Make a new file in your sandbox: a whole-PC search finds it a few seconds later. Delete it from
      the results: it leaves the list. Ctrl+Z: it comes back. (Sandbox in a hidden folder? Show
      hidden items first, Ctrl+H.)
- [ ] Close Shile and open it again: F3 answers straight away.
- [ ] Close Shile, make a file in your sandbox with File Explorer, and open Shile: a whole-PC search finds it
      within a few seconds.

### Inside files
- [ ] Ctrl+Shift+F, then `content:` and a word you know is in a document (`content:"due date"` for
      several words): text, Word, Excel, PowerPoint and PDF files holding it show, with the line found
      under the name.

### What you open most
- [ ] Open the same file a few times from Shile, then search for a word in its name: it comes first.
      Settings ▸ Search ▸ What you open turns this off or clears it.

### Overall
- [ ] Use search for real for a while. A file you know exists but search doesn't find is the most
      useful thing to report (its name, and what you typed).
---

## Phase 6: power features

*Phase 6 finished 2026-12-07. Nothing here has to be ticked before going on: use it, and report what's odd.*

Nearly all of this changes files, so start in a **sandbox folder** with copies of real files. Ctrl+Z
undoes every step unless it says otherwise.

**Start it:** double-click `target\release\shile.exe`.
**If something goes wrong:** send `%APPDATA%\Shile\shile.log` with a screenshot.

### Renaming many at once
- [ ] Select several files and press F2: the new names show as you type. Try find and replace,
      numbering and dates. Rename, then Ctrl+Z once: every name is back.

### Archives (zip, 7z, tar)
- [ ] Double-click a zip: it opens like a folder. The Extract button unpacks all of it, or only what's
      selected.
- [ ] Open a file inside it, copy one out with Ctrl+C, and drag one onto another tab.
- [ ] Select some files and press Ctrl+K, then Z: make a zip, and one with a password. Open it again.
- [ ] Select a zip with the preview pane open: the pane lists what's in it.

### Colour tags and the collection tray
- [ ] Tag a few files from different folders (Tag button or right-click), then click that tag in the
      sidebar: they're all there. Rename one: it keeps its tag.
- [ ] Right-click items in different folders and add them to the tray, then go to another folder and
      copy or move them all there.

### Deleting something too big for the Recycle Bin
- [ ] Windows asks first. Say no: Shile says nothing was touched.

### Settings, sidebar and your own keys
- [ ] Look through the new settings page: the picture at the right follows what you change, and a
      small arrow puts a setting back. Pick your own colour with "Custom".
- [ ] Click a sidebar heading (Favorites, Tags, Drives, Network): it collapses, and stays so after a
      restart.
- [ ] Settings ▸ Shortcuts: click a key, press another one, and use it.

### Comparing two folders
- [ ] Split the window, open two similar folders and press Ctrl+K, then B: matching files line up and
      gaps show what's missing. Open a folder both sides have: the other side follows.
- [ ] Copy what's missing or newer to the other side, then Ctrl+Z.

### Checking copies
- [ ] Turn on Settings ▸ Files and folders ▸ Check copies, then copy something to a USB stick: after
      copying it's checked, and a message says it all matches.

### Overall
- [ ] Use it for your everyday file work for a while. Anything slow, confusing or missing is worth
      reporting.

---

## Phase 7: working with Windows

Nothing here has to be ticked before going on: use it, and report what's odd.

**If something goes wrong:** send `%APPDATA%\Shile\shile.log` with a screenshot.

### One Shile, and folders from other programs
- [ ] With Shile open, start it again: the open window comes forward.
- [ ] Settings ▸ Start-up ▸ "Open folders with Shile": turn it on, then press Win+E and open a folder from
      the desktop. Both open in Shile. In your browser, try "Show in folder" on a download.
- [ ] Turn it off again: folders open in File Explorer as before.

### The taskbar button
- [ ] Right-click Shile's taskbar button: your favorites, recent folders and "New window" are there
      (recent folders only if Windows is set to show recent items). Click one: it opens.

### Cloud and network folders
- [ ] Open a OneDrive (or similar) folder: small signs show what's online only and what's on this PC.
      Looking around downloads nothing.
- [ ] Open a shared folder that needs a password: the Sign in button opens Windows' own window.

### Installing and updating
- [ ] Run the installer, then open Shile from the Start menu.
- [ ] Unzip the portable version somewhere else and start it: it has its own settings.
- [ ] Settings ▸ About ▸ "Check for updates": until a version is published, it says there is none.

### Running in the background
- [ ] Settings ▸ Start-up ▸ "Keep running in the background": turn it on. Shile's icon appears in the system tray
      (perhaps behind the small arrow). Close the window: the icon stays. Click it: your tabs come back.
- [ ] Right-click the icon ▸ Quit Shile: the icon goes, and Shile has ended.
- [ ] Start copying a big folder in your sandbox and close the window: the copy goes on.
- [ ] Turn on "Start with Windows", then sign out and in again: only the icon is there. Turn it off again if you
      don't want it.

### Closing while something runs (sandbox folder)
- [ ] Move a big folder to another drive, press Ctrl+Z, and close Shile while it's moving back. Open it
      again: every file is whole, in one place or the other.

### Overall
- [ ] Use it as your everyday file manager for a while. Anything slow, confusing or missing is worth
      reporting.
