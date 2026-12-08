# Shile — Master Plan

> App name: **Shile**.
> This is the single source of truth for what is being built, in what order, and why.
> Every working session starts by reading this file and the **Status** section at the bottom,
> and ends by updating that section.

---

## 1. What this is

A personal, fully featured file manager for Windows, as fast and responsive as
[Arke](https://github.com/Koimsurai/Arke), with the features people love most in today's popular
file managers. It should not grow into a "geek" tool like Total Commander or Directory Opus.

**Who builds it:** Claude writes all of the code. The owner doesn't write or read code. The owner
decides on features and look, tests the app by using it, and reports what they see, with
screenshots where that helps.

**Why build it rather than use Arke or another tool:** the owner doesn't trust file managers they
didn't have built. Being trustworthy is therefore a feature in itself (see §3).

**Relationship to Arke:** we learn from Arke's ideas and architecture. We **do not copy its code**:
Arke is AGPL-3.0, and copying code would bind this project to that license. Reading its source to
understand an approach is fine. Re-implement in our own code.

---

## 2. Guiding principles

1. **The window never freezes.** The UI thread only draws. Listing, sorting, icons, thumbnails,
   sizes, search and file operations all run in the background. Results are tagged with a
   generation number, and results from a folder the user has already left are dropped.
2. **Safe before fast.** Every write goes through the Windows file engine (`IFileOperation`) until a
   faster path has been proven safe. Speed tricks come last and can each be switched off.
3. **Feels like Windows, only better.** Familiar shortcuts (Ctrl+C/V, F2, Del, Alt+Enter, Alt+Up),
   copy/paste and drag-drop that work with Explorer and other apps, and the real Windows
   right-click menu one click away.
4. **Polished, not crowded.** Every feature has to earn its place. Advanced features sit in the
   command palette and settings, not in toolbars full of buttons.
5. **No surprises on the system.** No telemetry, no network calls unless the user asks for one, no
   registry writes except for features the user turns on (and those are undone when turned off).
6. **Readable by the next session.** Code and docs are organised so that a new conversation, with
   no memory of earlier ones, can continue from this plan.

---

## 3. Safety rules (non-negotiable)

These are written in plain language so the owner can hold the project to them. Each one must be
covered by automated tests (§7) before the feature it concerns ships.

| # | Rule |
|---|------|
| S1 | **Nothing is ever permanently deleted** unless the user explicitly chooses "Delete permanently" (Shift+Del) and confirms. Normal delete always goes to the Recycle Bin. |
| S2 | **Nothing is overwritten silently.** Copy, move, rename and extract ask when a name already exists (replace / skip / keep both). |
| S3 | **Every file operation can be undone** where Windows allows it (copy, move, rename, new folder, delete-to-bin). |
| S4 | **A failed or cancelled operation leaves files as they were**, or reports exactly what was done and what wasn't. It never leaves a half-written file under the original name. |
| S5 | **The app never touches system or program folders on its own**, never runs files the user didn't open, and never changes file contents except through an explicit user action. |
| S6 | **Registry writes happen only for opt-in features** (e.g. "make this the default file manager"), only under `HKEY_CURRENT_USER`, and are fully reverted when the feature is turned off. |
| S7 | **No network traffic** unless the user browses a network location or explicitly checks for updates. No telemetry, ever. |
| S8 | **Third-party shell extensions never run inside the main app process** (see §5.5), so a bad extension can't crash it or corrupt its state. Exception agreed with the owner (2026-12-04): Windows' own copy engine and drag and drop may load add-ons for the files they handle, as in every program that uses them. |
| S9 | **Speed shortcuts are opt-in**, each with its own setting, and fall back to the Windows engine whenever any safety condition isn't met. |
| S10 | **Settings and app data live in one documented place** (`%APPDATA%\Shile`; a portable Shile's are in "Shile data" beside it), and uninstalling removes everything except what the user chooses to keep. |

---

## 4. Technology choices (decided)

| Area | Choice | Why |
|------|--------|-----|
| Language | **Rust** (stable toolchain, version pinned in `rust-toolchain.toml`) | Speed, a tiny single exe, and a strict compiler that catches mistakes before the owner ever runs the app. |
| UI framework | **GPUI** (Zed's framework), pinned to one exact snapshot (`gpui-pre` crate family, as Arke does) | GPU-rendered, proven on Windows (Zed has been stable on Windows since Oct 2025, DirectX 11), and the reason Arke feels instant. |
| UI components | **gpui-component** (Longbridge), *if* a release matches our GPUI version, otherwise our own components | Gives a virtualized data table, list, inputs, menus and dialogs. Compatibility is checked in Phase 0. |
| Windows APIs | Microsoft's **`windows` crate** | Official bindings, reaching every Win32/COM API. |
| Fuzzy matching | `nucleo` | Fast fuzzy matcher (from Helix), used by Arke. |
| Threads/channels | `flume` channels, `rayon` where parallel work helps, `parking_lot` locks | Simple, proven, the same family Arke uses. |
| Images | `image`, plus Windows' own thumbnail providers for video/PDF/Office | |
| Archives | `zip`, `sevenz-rust2`, `tar`/`flate2` (pure Rust) | View, extract and create without external tools. |
| Settings | JSON via `serde` | Human-readable, easy to back up. |
| Optional search index | `ntfs-reader` or `usn-journal-rs` (decided in Phase 8) | Reads the NTFS MFT and change journal, like Everything. |
| Target | Windows 11 **and** Windows 10 (x64), both fully supported | Owner decision. ARM64 maybe later. Test on both; Windows 10 lacks some APIs (e.g. extended change records before 1709, Mica), so detect them and fall back. |

**Pinning policy:** GPUI changes its API often. Pin one version and upgrade only on purpose, in its
own session, with the full test suite passing before and after.

---

## 5. Architecture

### 5.1 Workspace layout (Rust crates, dependencies only point downward)

| Crate | Holds | Depends on |
|-------|-------|-----------|
| `core` | Directory model, entries, sorting (natural order, folders first), filtering, search query parsing, the `Fs` trait with a real and a **fake** file system, file-operation planning, undo history, settings model. **No UI, no Windows calls**, so it is fully testable. | nothing of ours |
| `formats` | Previews and readers: text/code highlighting, Markdown, images, archives, Office text, PDF first page. | nothing of ours |
| `platform` | Everything that calls Windows: listing (`FindFirstFileExW`, large fetch), watching (`ReadDirectoryChangesExW`), icons, thumbnails, `IFileOperation`, Recycle Bin, clipboard, OLE drag-drop, drives, network, shell menu host. Behind neutral types. | core |
| `ui` | Theme (light/dark/accent), shared components (buttons, menus, dialogs, text input), icons. | core, GPUI |
| `app` | Windows, tabs, panes, views, settings UI, glue between the UI and the platform. Builds `shile.exe`. | everything |

*Current state:* all five exist. `formats` was created in Phase 4 task 3 (previews).

Custom accent colour (Phase 4 touch-up, 2026-12-05): `core::colour` (`Rgb`, an exact `0xRRGGBB`
stored as `"#rrggbb"`; `Hsv`, only for placing the picker's markers; every colour round-trips
exactly, tested over all of them); `core::appearance::Accent::Custom(Rgb)`; the setting
`custom_accent` (the last custom colour, kept while a preset is used); `ui::palette::accent` gives
a custom colour back unchanged in light and dark, `on_accent` picks near-black or white text for
it; `ui::components::ColourPicker` (the square, the hue bar, the hex field; an entity);
`ui::components::AccentSwatches::custom` (the labelled Custom button after the presets); `app::settings_page::accent_picker`
(the card: picker, Current / New preview, Cancel / Use colour).

`ui` so far (Phase 1 task 1): `palette` (the only place colour values are written, with contrast
tests), `metrics` (every size from DESIGN.md), `fonts` (bundled Inter 400/500/600 + JetBrains Mono
400 in `crates/ui/assets/fonts`, with their OFL licences), `theme` (the live theme; screens read
`cx.colors()`; `follow_system` keeps it in step with Windows), `component_theme` (maps our tokens
onto gpui-component). UI scale (Phase 2 task 13c): `metrics` sizes are written in design pixels
with `dp()` and are rems (1 rem = 13 design px); `theme::set_scale` sets gpui-component's base
text size to 13 px × scale, which gpui-component makes every window's rem size, so everything
follows. Code that needs real pixels (sums with mouse positions, gpui-component sizes that take
pixels) converts with `metrics::to_px` / `metrics::Scaled`. The scale itself is
`core::ui_scale::UiScale` (80–150 % in 10 % steps; setting `ui_scale`); `app::ui_scale` has the
bigger / smaller / reset commands (Ctrl+= or Ctrl++, Ctrl+-, Ctrl+0, in the window's context).
Windows' file icons follow too: `platform::file_icons` takes a size and picks the icon set,
`core::shrink` shrinks to it, and `app::icons::IconCache::follow_window` (called by the shell as it
draws) keeps the size in step. The Light/Dark/System and accent *choices* are plain enums in
`core::appearance`, so the settings file can store them.

Settings (Phase 1 task 2): `core::settings` (the `Settings` model; forgiving per-value reading;
unknown values from newer versions kept) and `core::settings::store` (safe load/save of
`%APPDATA%\Shile\settings.json`: one-step replace, corrupt files backed up, read retries,
newest-revision-wins). `app::settings` is the GPUI glue (helper-thread load, background saves,
final save at quit, user notices). `app::strings` holds all user-facing text.
`clippy.toml` lets tests (only) unwrap/expect/panic.

Window shell (Phase 1 task 3): `app::shell` (the window frame: `title_bar`, `window_buttons`;
the theme and accent pickers left the title bar in Phase 2 task 5), `ui::icons` (named icons + the asset source: Lucide via gpui-kit-assets,
only the ones used, plus our own window-button glyphs in `crates/ui/assets/icons`),
`ui::components::IconButton`, and `platform::window_frame` (DWM rounded corners + outline colour;
the platform crate's first code, using the `windows` crate).

Listing (Phase 1 task 4): `platform::listing` (`WindowsFs`, the real-disk `Fs`, with real-disk
tests in `listing_tests.rs`), `platform::long_path` (the `\\?\` long-path form),
`platform::errors` (Windows error → `FsError`). `Fs::read_dir_batched` in `core::fs` streams a
listing in batches and can stop early; `FakeFs` gets it for free.

Loader (Phase 1 task 5): `core::loader` (`Loader` runs listing/sorting jobs on worker threads,
each with a generation number; workers report through a `Sink` the app provides) and
`core::loader::contents` (`FolderContents`: what a view holds; applies events, ignores stale ones,
has a `revision` counter for cheap redraw checks). `core::sort::SortOrder` bundles key + direction.

Navigation (Phase 1 task 6): `core::navigation::location` (`Location`: a clean absolute folder
path parsed from typed/pasted text, with breadcrumb `segments`, tests in `location_tests.rs`) and
`core::navigation::history` (`History`: back / forward / up / multi-step jumps, capped at 100).

Explorer view (Phase 1 task 7): `app::explorer` (`ExplorerView`: history, contents, selection,
loader, keyboard actions) with `toolbar`, `address_bar` (breadcrumb ⇄ typed path), `file_list`
(header + virtual list of rows), `columns` (column definitions and cell text), `status_bar`,
`loading` (loader → UI-thread channel), `navigation` (going to a place, back / forward / up,
refresh, taking in listings; moved out of `explorer/mod.rs` in the Phase 4 sweep to keep it under
800 lines). `app::keymap` holds every action and default shortcut.
`core::selection` (Windows click/keyboard selection rules), `core::format::modified` (friendly
dates), `platform::time` (local time with Windows' DST rules), `ui::components::FileIcon`.
The Phase 0 spike (`app/src/spike.rs`) was removed; the explorer view replaces it.

Sidebar (Phase 1 task 8): `core::places` (known folders, drives, labels, usage), `platform::drives`
(drive letters/kinds instantly; name and space per drive, may be slow), `platform::known_folders`
(`SHGetKnownFolderPath`), `app::places` (app-wide `Places`, refreshed every 30 s, one helper thread
per drive), `app::sidebar` (draws it; since Phase 2 task 5 the shell places it, one per window).

Drives: eject, and coming and going (Phase 3 task 13): `app::places` also checks the drive letters
every second (`platform::drives::letters`, instant) and reads the drives at once on a change (then
again 3 s later), or when `Places::refresh` asks. `Drive::ejectable` (core) is filled in by
`platform::eject::can_eject` with the details. `platform::eject` (`eject`: USB device → Windows'
`CM_Request_Device_EjectW` on the nearest removable device above the disk; disc → tray; card in a
built-in reader → lock, dismount, release; never the Windows drive; `EjectError` InUse / NotEjectable /
Failed). `platform::device_notice` (Windows' warnings for an open handle: about to be removed,
locked or dismounted → `Release`; called off → `Reopen`; gone → `Gone`; registrations stopped on a
thread of their own). `platform::watcher` uses it per watch: closes the folder quietly on
`Release`, opens it again (then `Overflow`) on `Reopen`, `Stopped(NotFound)` on `Gone`; so ejects
from Shile, Windows' menu, the taskbar or Explorer aren't blocked by Shile's watches.
`core::file_ops::queue::Queues::uses_drive` / `operations::Board::uses_drive` (no eject while
Shile works on the drive). `app::eject` (the button's action: thread, busy state, notices),
`app::sidebar::eject_button`, `strings::drives`, `ui::icons::Icon::Eject` (own SVG).
`app::places::DrivesLeft` (event: letters gone since the last reading, or a disc tray Shile
opened) → `explorer::drive_left` (a tab on such a drive goes Home).

File icons (Phase 1 task 9): `core::icon_key` (one icon per extension, or per file for
programs/shortcuts/`.ico`), `platform::file_icons` (shell icon → pixels; `IconWorker`: one COM
thread, newest request first, one retry), `app::icons` (`IconCache`: app-wide, batches arrivals into
one redraw). `ui::components::FileIcon` draws the image, or the badge until it arrives.

Opening (Phase 1 task 10): `platform::shell_open` (`ShellExecuteExW` with "Open with" fallback;
`.lnk` targets via `IShellLinkW`), `app::opener` (runs it on a helper thread; a shortcut to a
folder opens in Shile). `shell::native_window` gives the window's handle for Windows prompts.

Live updates (Phase 1 task 11): `core::changes` (`RawChange`, `WatchEvent`, `ChangeSet` coalescing,
`merge`), `Loader::apply_changes` (merges on a worker thread), `FolderContents::is_settled` /
`updating`. `platform::watcher` (`Watcher`: one thread + completion port serving many folders;
`WatchHandle` stops on drop; record parsing and real-disk tests in `watcher_tests.rs`).
`app::watching` (two app-wide watchers: local and network). `app::explorer::live` (watches the
shown folder, gathers changes for 100 ms, one merge at a time into a settled list, relist on
overflow or when watching stops).

Filter and type-ahead (Phase 1 task 12): `core::filter` (`NameFilter`: fuzzy, case- and
accent-insensitive, words ANDed, `'exact ^start end$ !not` markers, via `nucleo-matcher`; keeps the
folder's order), `core::type_ahead` (`TypeAhead`: Explorer's jump-to-name rules, time passed in).
`app::explorer::filter_box` (the toolbar's 240 px field), `app::explorer::filtering` (the view's
`rows`: the contents, or the matching part; all row numbers refer to `rows`, so hidden items can't be
selected). `ui::icons::Icon::Search`.

Hidden items and extensions (Phase 1 task 13): `core::visibility` (`Visibility`: which items show,
and names with or without extensions), three settings (`show_hidden`, `show_protected_files`,
`hide_extensions`). `app::explorer::view_options` (the toolbar's View button and menu, Ctrl+H,
following settings changes; since Phase 2 task 13 also row density and shading).
Row density and shading (Phase 2 task 13): `core::row_density` (`RowDensity`: Compact / Standard /
Comfortable), settings `row_density` and `shade_alternate_rows`; `ui::metrics::row_height` turns a
density into a row height and the `stripe` colour shades every other row (`app::explorer::file_list`).
Keys Ctrl+K, L (next density) and Ctrl+K, A (shading); `keymap::SetRowDensity` for the palette.
Mica (Phase 2 task 13b): setting `mica`; `ui::theme` keeps whether it's wanted and supported
(`want_backdrop`, `backdrop_supported`) and gives `Colors::title_bar` / `window_base`;
`platform::window_frame::style` (now a `FrameStyle`: outline, dark, mica) reports whether Windows
accepted Mica; `app::shell::style_native_frame` ties them together. `ui::components::menu` (`menu_heading`, `MenuItem`: shared pop-up menu
rows, also used by the theme picker). `app::settings::current` / `observe` let views read and follow
the settings.

Network resilience (Phase 1 task 14): `app::explorer::patience` (the view's clock for its running
job: "Connecting to \\server\share… N s" after 1 s of silence, gives up after 30 s of silence via
`FolderContents::time_out` + `Loader::cancel`). `FsError::Unreachable` (Windows' network errors,
mapped in `platform::errors`) and `FsError::is_worth_retrying` (adds "Press F5 to try again").
`Places::is_network` (shares, mapped and not-yet-known drives) is shared by watching, icons and the
view. `app::icons` has two icon threads: per-file icons from network folders get their own.
Tests in `core::loader::timeout_tests`.

Preview pane (Phase 1 task 15): `core::details` (`subject`: the one selected item, several with
`Totals`, or the folder itself), `Entry::created` (from the listing, no extra call),
`format::size_exact` / `full_date`. `app::explorer::preview_pane` (draws it; `shows` hides it when
the user turned it off or the window is too narrow, using `columns::min_list_width`). Setting
`hide_preview_pane`; toolbar button `Icon::PanelRight`; Alt+P.

Network section (Phase 1 task 18): `core::navigation::Root::Server` (a bare `\\server`: its
items are its shares; `child` of a computer is a share, `parent` of a share's root is its computer,
`name_in_parent` for Up, breadcrumb `\\server › share › …`). `core::network` (`NetworkPlace`:
saved location or computer, `arrange`). `platform::shares` (`NetShareEnum`; `WindowsFs` lists a
bare computer through it, ordinary folder shares only), `platform::network` (`saved_locations`
from the user's Network Shortcuts folder; `find_computers` from Windows' Network folder, slow and
uses the network), `known_folders::network_shortcuts`. `app::network_places` (`NetworkPlaces`:
app-wide; saved locations every 30 s, computer search on its own thread at start and on refresh,
given up after 60 s). The sidebar is now a folder: `app::sidebar` (FAVORITES, DRIVES) and
`app::sidebar::network` (NETWORK heading with a refresh button, places, a faint status line).
Computers aren't watched (`app::watching`).

Folder tree (Phase 1 task 19): `core::folder_tree` (`FolderTree`: open/closed folders, their
subfolders, reveal of the current folder (and closing what a reveal opened), `listing_seen` to
refresh from the view's own listings, `rows` to draw; tests in `folder_tree_tests.rs`).
`app::sidebar::tree` (`SidebarTree`: one per folder view, lists folders on helper threads, owns the
sidebar's scroll position to bring the current folder into view; draws the arrows and rows). The
sidebar builds its items as one list so the current row's position is known for scrolling.

Tabs (Phase 2 task 1): `core::tabs` (`Tabs<T>`: order, active tab, where new tabs go, what's
chosen after a close, Ctrl+1–9; tested). `app::pane` (`Pane`: one side of the window, a folder
view per tab, the tab shortcuts in the `Pane` key context; `home_folder` is where new tabs open)
and `app::pane::tab_strip` (draws the tabs and `+` in the title bar; the row scrolls to keep the
active tab in view). `ExplorerView` sends `ExplorerEvent::OpenInNewTab` (middle-click on a folder
or sidebar place, Ctrl+Enter); the sidebar's `OnNavigate` carries `OpenIn::Here / NewTab`.
`shell::Shell` holds the `Pane` and keeps the window title (taskbar) as "folder - Shile".

Tab extras (Phase 2 task 3): `core::tabs` is now a folder: `tabs/mod.rs` (`Tabs<T>` also keeps a
pinned group at the left, moves tabs within their group, inserts, closes others / to the right),
`tabs/closed.rs` (`ClosedTabs`: the last 20 closed tabs with position and pinned state) and
`tabs/tests.rs`. In `app::pane`, tabs are named by `TabId` (the view's entity id) from outside;
`pane/tab_actions.rs` (pin, duplicate, move, close several, reopen; `TabMenuFacts` for the menu)
and `pane/tab_menu.rs` (the right-click menu, gpui-component's `PopupMenu`). A closed folder tab
keeps its `History`; `ExplorerView::with_history` starts a view from one.

Tab styles (0.1.1): `core::tab_style` (`TabStyle`, `InactiveFill`: how much inactive tabs' background
shows; `Settings::tab_style`, `inactive_tab_fill`). `ui::tab_look` (values only: `RowLook` for the row,
`TabLook` for a tab that's open, open on the other side or inactive; tests for contrast) and
`ui::components::tab_shape` (draws them; Browser's and Slanted's shapes are paths; a `zoom` for small
pictures). Used by `pane::tab_strip` and, in `app::settings_page`, `tab_picture` (a small title bar, for
`picture` and `tab_style_tiles`). `tab_fill_slider` is the slider's row. `settings::update` redraws every
window when either changes. A new style: `TabStyle`, then `tab_look`.

Tabs between windows (Phase 2 task 15b): `core::tabs::drop_index` (where a tab let go at x lands
among tab middles; tested). `platform::pointer::window_under_pointer` (Windows' topmost window
under the mouse and the mouse's place in it, physical pixels). `pane/tab_moves.rs` (`MovedTab`:
a tab's `Reopen` state and pinned flag; `Pane::holding` (a side with just that tab),
`moving_out` (copy first), `moved_away` (removed, not remembered as closed), `take_in`,
`drop_place` (from the row's bounds, kept in `Pane::strip_row` by `tab_strip`, and the tab
bounds in the row's `ScrollHandle`: a scroll-tracked div doesn't report its children to
`on_children_prepainted`)). `app::tab_moving` (the `DraggedTab` global set when a tab drag
starts; every tab row hears every mouse release (`capture_any_mouse_up` + `on_mouse_up_out`)
and calls `released`, which acts only outside the window: the Shile window under the mouse
(`windows::at_native`, by each window's HWND) gets `Shell::take_in_tab`, otherwise
`windows::open_with_tab` opens `Opening::WithTab`).

File operations (Phase 3 task 2): `core::file_ops` (`Request` → `plan` → `Plan` of `Step`s with
`Blocked` and clashes to answer (`Choice`); `run` through a `Writer` → `Report` (an `Outcome` per
step) + `Record`; `replace` (temporary name, old item to the Bin, rename; rolls back);
`run::after_failure` (looks at what a failed or stopped action left: a part-made copy goes to the
Bin, a part-moved folder is reported with `leftover`); `undo` (`Change`, `Record::undo_plan`,
`History`); `names` (valid names, "keep both" and temporary names); `paths` (Windows-style path
comparison, `key` for sets)). The `Writer` contract and `Done`/`Binned` live in `file_ops/mod.rs`.
Tests: `plan_tests`, `run_tests`, `partial_tests`, `undo_tests`. `core::fake` became a folder:
`fake/mod.rs` (reading) and `fake/write.rs` (the fake `Writer`, with a fake Recycle Bin and
switches for failures, picking free names and places without a Bin). `platform::file_ops`:
`shell` (`ShellWriter`: `IFileOperation`; refuses taken targets before Windows sees them, retries
only what the disk shows was never started), `sink` (`ItemSink` per action: matches Windows'
reports to the item, notices failures inside a folder (Windows calls a folder done as soon as it's
made); `OverallSink`: progress and stopping), `removal` (what became of an item being recycled or
deleted: gone, part gone or still there, asked of the disk), `engine` (`Engine`: the worker thread),
`recycle_bin` (finding an item in the Bin to restore it), real-disk `tests` (Recycle Bin ones
`#[ignore]`d; run with `--include-ignored`).

Rename and undo (Phase 3 task 3): `app::file_ops` (app-wide: the `Engine`, the one undo
`History` for every window, `perform` (plan, run, record; answers through a one-shot channel,
bookkeeping done even if nobody waits), `undo` / `redo` (Ctrl+Z / Ctrl+Y, `Shell` context),
`ChangedFolders` + `observe_changes` (after every change the folders it touched; folder views
that aren't watched read themselves again), `tell`) with `notices` (the words after an
operation, undo or redo, tested). `app::explorer::renaming` (F2: `Renaming` with a ticket, the
`NameField` in the row with the name before the extension selected (`NameField::select`), the new
name shown while it's done, then selected once listed). `core::visibility` (`rename_text`,
`typed_name`: the extension put back when hidden). `core::file_ops::undo` (`History::record`
ignores records with no changes; `keep_undo`; `Record::not_undone` for partial undos).
`strings::file_ops` (operation names written once, `step_label` for the palette). `keymap`:
`RenameSelected` (F2, Explorer), `Undo` / `Redo` (Shell); a name field keeps Enter,
Ctrl+Enter, Backspace and the arrow keys from the list behind it (`StayInField`).

New items (Phase 3 task 4): `app::explorer::creating` (Ctrl+Shift+N / Ctrl+K, F: `Creating` with
a ticket shared with renames (`naming_tickets`), a `NewRow` drawn by `file_list::new_item_row`
above the list (the Name cell is `file_list::name_cell`, shared with ordinary rows), the item made
by `file_ops::perform`, then selected once listed (`creation_landed`, also called from
`apply_load_event`)). `core::file_ops::plan::free_name_among` (the first free "New folder (2)"
among names already known, no disk reads) and `names::stem_len` (the part a name field selects).
`app::explorer::cursor_keys` (arrow keys, Page Up / Down, Home / End: moved out of
`explorer/mod.rs` to keep it under 800 lines). `keymap`: `NewFolder`, `NewFile`.

Delete (Phase 3 task 5): `app::explorer::deleting` (Del: `Request::Recycle` of the selected rows
through `file_ops::perform`; Shift+Del: asks first; the selection moves on to `core::selection::
Selection::after_removing`). `app::explorer::delete_question` (the "delete for good?" dialog, on
gpui-component's dialog; `request` maps the answer to a `Request`). `core::measure` (adds up what's
inside folders, links never followed, with a stop flag; for the question now, folder sizes in
Phase 4). Theme: `danger`, `danger_hover`, `on_danger`, `danger_icon`; `metrics::DIALOG_*`;
`Icon::Warning`. `keymap`: `DeleteSelected`, `DeleteForGood`; Del and Shift+Del are
`StayInField` in every text field inside the folder view (address bar, filter box, name fields).

Copy, cut and paste (Phase 3 task 6): `platform::clipboard` (`put_files`, `put_text`, `files`,
`sequence`, `clear_if_unchanged`; the `CF_HDROP` list built by hand and read back by Windows'
`DragQueryFileW`; memory freed by a guard unless the clipboard takes it; the real-clipboard
test is `#[ignore]`d). `app::clipboard` (app-wide: writes and reads on helper threads,
`CutItems` (the faded items, checked against the clipboard's counter), `after_paste`).
`app::explorer::copy_paste` (the keys, the paste through `file_ops::perform_asking` (its card
comes from the operations panel, task 8), `Pasted` → `paste_landed` selects the new items, also called from `apply_load_event`).
`core::selection::Selection::select_real_names`. `strings::clipboard`. `ui::metrics::
HIDDEN_OPACITY`, `CUT_OPACITY`. `keymap`: `CopySelected`, `CutSelected`, `PasteHere`, `CopyPath`;
`FIELD_KEYS` (what every text field in the view keeps).

"Name already exists" (Phase 3 task 7): `core::file_ops::merge` (`merge`: steps answered
`Choice::Merge`, a folder meeting a folder (`Step::can_merge`), are replaced by one step per item
inside, planned by `plan::transfer` into the folder already there; a merging move adds its source
to `Plan::tidy`; tests in `merge_tests`). `Plan::new`, `Plan::tidy` (run last by `run::tidy`:
each folder still empty goes to the Bin, innermost first; `Change::EmptyFolderGone` where it
couldn't be binned findably, undone by making the folder again). `platform::file_ops::Engine::
merge` (the worker opens merges up); `shell::group_len` (a new Windows run starts where an item
goes into a folder an earlier one in the run makes: Windows looks folders up before it starts).
`app::file_ops::perform_asking` + `Asker` / `asking_in` (plan → ask → merge → ask again → run;
`Performed::Cancelled`; Ctrl+Z works while the question is open). `app::explorer::clash_question`
(the dialog, design C2) with `choices` (what each row offers and starts as, newer / same notes,
counts; tested). `ui::components::Segmented` (the choice switch). `strings::clashes`.

Operations panel (Phase 3 task 8, design O2): `core::file_ops::queue` (`queue_of`: only copies
and moves have a drive queue (the drive items go to); `drive_of` (the drive shown);
`touched` (items read or changed, and where items arrive by their own names); `Queues`: one at a
time per drive queue, and nothing alongside earlier work on the same or nested items; `Waits`
says why). `core::file_ops::pace` (`size_of` a plan's steps that will run; `Tally` (bytes and
files done, from item starts and Windows' overall progress); `Speed` (5 s window);
`time_left`). `Progress::hold` (pausing: the runner and the sinks wait in it).
`Plan` → `Step::will_run`; `Request::kind`. `core::format::short_path`. `platform::file_ops::
Engine::run` gives each run a thread of its own ("shile-file-run"); planning and merging stay on
the worker. `app::operations` (the `Board` global: `reserve` (in line from the request) → its
turn → `file_ops` plans and asks → `run` or `release`; `State` Waiting / Preparing / Running /
Finished; cards appear after 1 s; ticks every 250 ms), with `cards` (`CornerCards` per window,
hidden until the board's `generation` rises; `summary_button` in the status bar's corner),
`ending` (what a finished card says, and its retry `Request`; tested), `tracker` (`Tracker`:
counts, pause, stop, measuring stop, `wait_ended`; tested) and `controls` (the buttons;
`stop_all` when Shile quits). `app::file_ops`: `plan_and_run` → `prepare`; `refusal`;
`Performed::Ran::on_panel` (no notice repeats what a card says). `strings::operations`.
`ui::metrics::OPS_*`, `ui::icons` Copy / Pause / Play / Stop. `keymap::ToggleOperations`
(Ctrl+K, Q).

Drag and drop, part 9a (drops into Shile): `core::drop_effect` (`choose`: Explorer's move / copy /
shortcut rules from the keys, the drives and what the source allows; refusals; tested).
`platform::hdrop` (the `CF_HDROP` list, shared with `clipboard`). `platform::drop_target`
(`install` replaces GPUI's `IDropTarget` on a window; reads the file list once, keys, the right
button, Windows' drag-picture helper and Explorer's captions; `DropHandler` trait; `Registration`
revokes on drop). `app::drag_drop` (`install`, called by `windows::open`, kept in `OpenWindow`)
with `zones` (`Zone` / `Target` / `Depth`; `zone()` gives an element an invisible hitbox child and
claims GPUI's file-drag moves only where GPUI's hit test says the mouse really is; `Claim` global:
deepest claim wins, the highlighted id; `outline`, `area_outline`, `insert_line`), `incoming`
(`Incoming`: the `DropHandler`; passes each point to GPUI as `FileDropEvent`s so zones claim it;
`answer_for`, tested; only `update_window`, which fails quietly) and `landing` (`land`: Into →
`ExplorerView::bring_in` (shared with paste, in `copy_paste`) or a plain transfer; Favorite →
`favorites::add_all_at` after a helper thread finds the folders). Zones: `explorer::file_list`
(folder rows; the list body = the folder shown), `sidebar` (`drop_into`, `drop_id` scoped by the
window's tree: drives, tree folders; `favorites::drop_zones`: middle = into, top/bottom quarter =
add before/after; heading, empty hint, end), `pane::tab_strip` (`TabFace::folder`).
`strings::drag_drop`.
Drag and drop, part 9b (drags out of Shile): `core::drop_effect::offered` (what a drag out offers:
everything, a drive or share only a shortcut; tested). `core::selection::Selection::press` /
`release` / `Release` (pressing a selected item keeps the selection until the button comes up;
tested). `platform::drag_source` (`find_items`: the shell's item ids, on a helper thread, refuses
paths of 260+ characters; `drag_files`: the shell's own data object and `SHDoDragDrop` with
Windows' default drop source; `left_button_down`; `DragError`). `app::drag_drop::outgoing`
(`draggable`: GPUI's `on_drag` notices the drag, a task stops it, reads the items, looks them up,
then runs Windows' drag outside any app borrow). Used by `explorer::file_list` rows
(`ExplorerView::items_to_drag`, `held_click`) and `sidebar::tree` folders. `FolderDrag` and
`favorites::add_at` are gone: favorites take Shile's own drags through 9a's zones.
Move to new folder (Phase 3 task 10d): `core::file_ops` `Request::MoveToNewFolder` (planned by
`plan::into_new_folder`: the `NewFolder` step first, then a `Move` per item; `Kind::Move`;
`Plan::is_item` / `items_with` leave the folder out of item counts); `run` does a plan's batch in
rounds (`round_len`: an action going into something an earlier one makes waits for the next
round) and skips (`Blocked::NoFolder`) anything going into a folder the plan didn't make;
`Change::Holder` (`run::mark_holders`): undo moves the items out, then tidies the folder away only
if empty (`Record::undo_plan`'s `tidy`). Tests in `new_folder_tests`, real disk in
`platform::file_ops::tests::move_to_new_folder`. App: `explorer::creating` (`start_moving_into_new`:
the new folder's naming row carries the items), the menu entry `Own::MoveToNewFolder`.

Recycle Bin view (Phase 3 task 11a, reads only): `core::recycle_bin` (`parse_record` for `$I`
records v1/v2, `stored_name`, `Recycled` (identity = `stored`, the `$R…` path), `BinColumn`,
`BinOrder`, `filtered`, `total_size`; tests in `recycle_bin_tests.rs`). `core::navigation::place`
`Place::RecycleBin` (session: `Shows::RecycleBin` stored as `"recycle_bin"`, `StartTab::RecycleBin`).
`core::selection::Selection::remap_by` (carry a selection over by any identity). `platform::recycle_bin`
(`read`: the user's SID, `X:\$Recycle.Bin\<SID>` on local / removable / RAM drives → `BinContents`
with items, the folders read and failures; `peek` → `BinPeek`: whether any record has its item
beside it, and the folders, for the button's icon; records left without their item don't count).
`app::recycle_bin` (`RecycleBinPage` entity: rows, order, filter, selection, status text;
`watch` (`BinWatch`, app-wide global made in main.rs after `file_ops`: watches each drive's Bin
folder with `watching::watch_local`, and after Shile's own changes, `peek`s 250 ms after things
settle, keeps `is_full` (the sidebar button's icon; the shell observes it) and emits `BinChanged`);
`reading` (helper-thread reads numbered, again on `BinChanged` or F5; a full read also corrects
`BinWatch::read_found`); `list` (its `Render`: fixed columns, sortable header, uniform_list rows,
reusing `explorer::columns` labels and `file_list::quiet_text` / `mono_text`,
`column_header::heading_text`)). `app::explorer::bin_place` (`BinShown`: the page made by
`show_recycle_bin`, dropped when another place shows; forwards cursor keys, Ctrl+A, Ctrl+F,
Escape and the filter box; draws toolbar + page + status bar). `ExplorerView::shows_folder` is the
guard on every folder-only action (rename, delete, paste, new, drag, menus, sorting);
`stop_listing` is shared by Home and the Bin. `app::explorer::opening` (opening rows and files,
moved out of `explorer/mod.rs` to keep it under 800 lines). `sidebar::bin_button` at the right of
the bottom strip. `strings::recycle_bin`, `strings::place_name`, `pane::place_icon`.
Restoring (Phase 3 task 11b): `core::file_ops::restore` (`Request::Restore { items: Vec<Recycled> }`
→ `Kind::Restore`: one `Action::Restore` per item (bin id = the stored `$R…` path, the item's
`entry` as `incoming`, so the "name already exists" question shows it), a taken name a clash,
two items going back to one name keep both, missing folder levels made first as `NewFolder`
steps (not items: `Plan::is_item`); `run::mark_holders` now marks such folders, nested ones
too; tests in `restore_tests`). `Record::after_undo` (redo after undo uses the item's new Bin id;
called by `app::file_ops::step`). `app::recycle_bin::restoring` (`RecycleBinPage::restore`: the
selection, or every row shown; through `file_ops::perform_asking`) and `strip` (the strip above
the list, the list's right-click menu). Real disk: `platform::file_ops::tests::
restore_from_the_bin_into_a_folder_made_again`. Icon `Icon::Restore` (Lucide undo-2, bundled).
Deleting from the Bin for good (Phase 3 task 11c): `core::file_ops::purge` (`Request::Purge { items:
Vec<Recycled> }` → `Kind::Delete`, one `Action::Purge { bin_id }` per item; no undo
(`Change::Deleted`); tests in `purge_tests`; fake disk: removes `writes.bin[bin_id]`).
`core::recycle_bin::record_of` (`$R…` → its `$I…` record, only directly in a `$Recycle.Bin` user
folder). `platform::file_ops::recycle_bin`: `find_all` (one pass through the Bin for every id a
run needs, `BinItems`; replaced the one-at-a-time `find`), `item`, `forget_record` (Windows'
engine leaves the `$I` record behind on a restore or delete; `ShellWriter::perform` takes it away
once the `$R` item is gone). `shell::Mode::Delete` for purges (the Bin's own shell item, deleted).
Real disk: `purging_from_the_bin_removes_the_item_and_its_record`. App:
`app::recycle_bin::purging` (`ask_delete_selected`, `ask_empty`; `busy` shared with restoring),
`explorer::delete_question::ask_in_bin` (the same question; `Asked::Bin`, `Counting::Known`; the
module is `pub(crate)` now), Del / Shift+Del forwarded by `bin_place::delete_key`, the strip's
Empty button and the menu's two entries in `strip`.
The Bin's right-click menu (task 11d): `core::shell_menu::MenuRequest::bin` (items are the stored
`$R…` paths; none: the Bin's empty space) and `BinVerb` (`undelete` / `delete` / `empty`, taken by
Shile; Cut and Properties stay Windows'). `platform::shell_menu::menu::bin_menu_for` (the Bin's
own items found with `file_ops::recycle_bin::find_all`, now `pub(crate)`, ids by
`drag_source::ItemIds::of_items`; the Bin folder's `BHID_SFViewObject` for the empty space; no
working folder when run); `host::keep_clipboard` (`OleFlushClipboard` after a Windows entry ran,
so a Cut survives the helper quitting). `app::windows_menu` (shared by every right-click menu:
`request`, `show`, `couldnt_show`, moved out of `explorer::context_menu`).
`explorer::keyboard_point` (the keyboard menu's place, shared with the Bin). `app::recycle_bin::menu`
(`BinOwn`: Sort by ▸ columns + direction, Refresh, Undo / Redo on the empty space only; `layout`
tested; `row_menu` / `space_menu` on right button up, `keyboard_menu`; taken entries checked
against the selection). Pasting Bin items: `core::recycle_bin::is_stored_item`, `Recycled::going_to`,
`BinOrder::chosen` / `with_descending`; `platform::recycle_bin::stored_items` (reads the records,
tested); `app::recycle_bin::out_of_bin::request_bringing_in` (used by `ExplorerView::bring_in`:
Bin items become `Request::Restore` into the destination; copies refused with a notice).
Box selection (Phase 3 task 12): `core::box_select` (`BoxMode` from Ctrl / Shift, `RowsLayout::
touched` (rows a box covers, in the list's own coordinates), `edge_scroll`; tested) and
`Selection::with_box` (combines with the selection from before the press; tested).
`app::box_select` (shared by both lists: `BoxList` trait, `BoxSelect` state, `press`, `overlay`:
an invisible canvas, last child of the list body, that registers window-wide mouse move / up
listeners while the button is down and paints the box clipped to the list; a 16 ms task scrolls
past the edges and ends the box if the button is up). `app::explorer::box_selecting` (`impl
BoxList for ExplorerView`, `space_pressed`, `row_blank_pressed`); `file_list::name_grip` (the
icon and name: the only part of a row that drags files out). The Bin: `impl BoxList for
RecycleBinPage`, `row_pressed` / `space_pressed`, `list::name_grip`.
Drag and drop, part 9c (right-drag menu and shortcuts): `core::file_ops` `Request::Shortcuts` /
`Kind::Shortcut` / `Action::NewShortcut { at, leads_to }` (planned by `plan::shortcuts`: each gets
the first free `names::shortcut_name` ("report.pdf - Shortcut.lnk"; drives "Drive (D)", shares
"media (nas)"), answered "keep both" in advance; undone as `Change::Created`, to the Recycle Bin;
tests in `shortcut_tests`; fake disk: `SHORTCUT_SIZE`). `platform::file_ops::shortcut` (`make`:
Windows' shortcut object saved to memory, then written with `create_new`, so nothing is ever
overwritten; `ShellWriter` runs these itself, `Mode::Shortcut`). `core::drop_effect`: shortcuts
allowed (`choose`: a whole drive or share only gets a shortcut; a folder can get one inside
itself), `offer` / `Offer` (what the right-drag menu offers and its bold one), `request` (a
drop's `Request`). `app::drag_drop::drop_menu` (`open`, `layer` drawn by the shell; one per
window). `outgoing::draggable` also starts right-button drags (`RIGHT_PRESS`);
`drag_source::button_down(Button)` replaces `left_button_down`. `ExplorerView::bring_in` takes an
`Effect`. `ui::metrics::MENU_EDGE_MARGIN`. Resting a drag on a tab switches to it:
`app::drag_drop::resting` (`Resting`, `REST_DELAY` 600 ms; tested), `zones::Zone::on_rest`
(`OnRest`; set by `pane::tab_strip`), timed in `incoming::ask_where`.
Drag and drop, part 9d (awkward drops go to Windows): `core::drop_effect::handed_over` (every
item in a temporary folder, not described as shell items; tested) and `for_windows` (the likely
effect, for the pointer; tested). `platform::windows_drop` (`carried`: sorts a drag into
`drop_target::Carried::Files` or `ForWindows`, from the file list, the formats offered (`Shell
IDList Array`, `FileGroupDescriptor(W)`) and the temporary folders (`GetTempPathW` and
`%SystemRoot%\Temp`, long and 8.3 spellings); `pass_on`: the folder's own `IDropTarget`
(`BHID_SFUIObject`), entered with the keys last held, then dropped). `drop_target`:
`DropHandler::enter` takes `Option<Carried>`, `dropped` answers `Dropped::Done(Effect)` or
`Dropped::PassOn(folder)`; `Session::held`. `app::drag_drop::incoming`: `for_windows`,
`answer_for_windows` (folders only).
Right-click menu, part 10a (Windows' full menu, in a helper process): `core::shell_menu` (the
messages, one JSON line each: `MenuRequest` (folder, items as `ExactPath` UTF-16, screen point,
Shift, dark, Shile's `OwnEntry`s, verbs taken and hidden, the window to give the keyboard back to),
`HostMessage` (`Ready`, `Shown`, `Alive` every second while open, `Chose(Choice)`, `Failed`);
`TakenVerb` (open/explore, cut, copy, paste, delete, rename, newfolder), `HIDDEN_VERBS` (entries that repeat Shile's own);
tested). `platform::shell_menu`: `client` (Shile's side: `warm_up` keeps one spare helper,
`show` blocks on a helper thread: takes the spare, starts the next, `AllowSetForegroundWindow`,
sends the request, stops a helper silent for 10 s (`NotAnswering`); `MenuError`; `HOST_ARGUMENT`
`--shell-host`), `host` (the helper's life: per-monitor DPI, `OleInitialize`, a hidden tool window
whose procedure passes submenu messages to `IContextMenu3`/`2` and sends the heartbeat; one
request, then `say`s the choice before running a Windows entry; gives the keyboard back only if
its window still has it), `menu` (`Menu::make`: Shile's entries (ids from `0x8000`), a line, then
`QueryContextMenu` from the items' `BHID_SFUIObject` or the folder's `BHID_SFViewObject`; hidden
verbs removed, entries repeated by text removed (`drop_repeats`, `menu_text_key` tested; an
ignored real-PC test lists a folder's empty-space menu), lines tidied; Shile's entries from
`OwnItem`s (entries ticked / dotted, submenus, lines); `track` (`TrackPopupMenuEx`), `run` (`InvokeCommand`, by position)),
`keep_alive` (`Lifetime`: the process reference add-ons may hold (`SHSetInstanceExplorer`);
`Linger`: a used helper quits 2 s after nothing of its own shows and nobody holds the reference,
or after 60 s with nothing showing; tested), dark or light by `platform::menu_colours` (uxtheme's unnamed 135/133/136, build 18362+).
Part 10c (Shile's look): `core::shell_menu::MenuLook` (solid `0xRRGGBB` colours, font family,
interface size %, sizes in design px; `MenuRequest::look`, `None` = Windows' look; tested),
`ui::windows_menu::look` (from the palette: `panel`, hover wash laid over it, `text`, `muted`,
`faint`, `border`; Inter; sizes; tested), `ui::fonts::FILES` passed to `host::run(fonts)`.
`platform::shell_menu::paint`: `mod` (`start` / `stop` around `track`; `prepare` on each
`WM_INITMENUPOPUP` after the shell menu filled it: every entry not already owner-drawn becomes
`MFT_OWNERDRAW` with data `TAG + index`, text kept, icon from `hbmpItem` or `hbmpUnchecked`;
menu background `MIM_BACKGROUND` + `MNS_NOCHECK`; `message` answers `WM_MEASUREITEM` /
`WM_DRAWITEM` / `WM_MENUCHAR` for its own entries, others go on to the shell menu; letters,
shortcut split, sizes, icon kinds tested), `draw` (GDI: rounded hover wash, Segoe Fluent Icons /
MDL2 tick, dot, chevron; 32-bit icons by `AlphaBlend`; add-on-drawn icons by forwarding
`WM_DRAWITEM` with the icon's square; `ExcludeClipRect` stops Windows' own arrow), `frame` (a
`WH_CBT` hook on the helper's thread subclasses each `#32768` window: DWM round corners + border
colour on `WM_CREATE` / `WM_SHOWWINDOW` (Windows 11), the old frame painted over on `WM_NCPAINT`
and `WM_PRINT`; a 1 px line instead on Windows 10), `gdi` (`AddFontMemResourceEx`, fonts with
"Inter SemiBold" for bold, brushes, memory DCs, all freed on drop).
`platform::windows_version` (`build`, from the registry; tested). `platform::pointer::screen_position`,
`screen_point` (a window point on screen, for the keyboard's menu). `platform::terminal::open_in`
(`wt.exe -d .` started in the folder, else `powershell.exe -NoExit` in a new console; called off
the UI thread).
`drag_source::ItemIds` is shared with `menu`. `app::main` runs `host::run` for `--shell-host`
before anything else, and `warm_up` 0.5 s after start-up (a spare, `--spare`, loads Windows' add-ons with a few unshown menus before saying it's ready; one started because no spare was ready doesn't). `app::explorer::context_menu` (right
button **up** on a row (selects it unless selected) or the empty space (clears the selection);
none on Home or while a name is typed; `context_menu::own` (Shile's entries: `Own`, ids, `layout`
from a `Snapshot` of how things stand (tested), `to_items` words them with the keymap's hints);
`context_menu::keyboard` (`keymap::ShowContextMenu`, menu key / Shift+F10: the cursor's selected
row, else the empty space; `menu_place` tested); `Asked` (with the `Snapshot`) checked
against the folder and selection when the choice comes back; `do_taken` uses the view's own
commands (`put_selection`, `paste_into` (`paste_destination`, tested), `recycle_selected`,
`start_rename`, `copy_path`, `start_creating`, `open_entry` / several: folders in new tabs);
errors as notices). `ExplorerEvent::OpenOnOtherSide` → `PaneEvent::OpenOnOtherSide` →
`Shell::open_on_other_side` (splits if needed). `strings::context_menu`.
The sidebar's menu (task 10d): `sidebar::MenuFor` (`Folder` / `Place` / `Favorite(index)`),
`sidebar::OnMenu` (`None` while the side in use shows settings: no menu then), `opens_menu`
(right button up) on drive, network place, favorite and tree rows; headings keep Shile's own
`arrangement` menus. `explorer::sidebar_menus(view, on_rename)` (from the shell) →
`context_menu::sidebar` (its own `layout` from a `Shape`, tested; no shortcut hints;
`NOT_FOR_PLACES` hides Rename / Delete except on tree folders; carried out with `copy_paths`,
`read_and_paste`, `remove`, `set_favorite`, `favorites::is_at` before Rename favorite).
`context_menu::{menu_request, show_menu}` are shared by both menus. `explorer::after_load`
(`navigate_then` + `Then::Rename(path)` / `NewFolder`: a oneshot sent by `listing_arrived`,
dropped when another folder shows; Rename goes ahead only if that exact item is the selection).
`metrics::DIALOG_WIDE_WIDTH`, `CLASH_*`, `SEGMENT_*`, `TAG_*`. Chosen skips aren't reported.

Sessions (Phase 2 task 4): `core::json_store` (`JsonStore<T: Document>`: the safe file handling
that used to be the settings store, now shared; `settings::store::SettingsStore` is
`JsonStore<Settings>`), `core::lenient` (forgiving per-value and per-list-item reading, used by
settings and session). `core::session` (`Session`: window placement and each side's tabs, kept in
`%APPDATA%\Shile\session.json`), `session/start.rs` (`StartIn` setting and `plan_start`: what the
first window opens with), `session/placement.rs` (`WindowPlacement::fits_on`: is a remembered
position still on a screen); tests in `session/tests.rs`. `app::session` (loads on a helper thread
at launch, `remember_window` / `remember_side`, saves 2 s after a change and at quit,
`window_bounds` and `start_plan` for `main`). `Pane::new` takes a `StartPlan`; `Pane::saved_side`
describes its tabs; `Shell` reports tab and window changes. Settings `start_in`, `start_folder`;
the settings page's Start-up category.

Settings page (Phase 2 task 2; redrawn in Phase 6 task 5 as N2, no longer on gpui-component's settings
screen): `app::settings_page` (`SettingsPage`: the tab's view: search box, the chosen category, how
wide it is). In it: `item` (`Group` = a heading and card, `Item` = a row, `Reset` = how to tell it's
changed and put it back), `controls` (ready-made switch, side-by-side choices, drop-down),
`categories` (`ALL`: every category's name, icon, picture and cards; Appearance, Files and folders,
Start-up), `cards` (draws groups), `nav` (the category list and its dots), `finding` (the search),
`picture` (the live picture, made-up files only), `theme_tiles`, `start_folder`, and a file per other
category. **A new setting is one more `Item`**: search, reset arrow, dot and "Reset this page" come with it.
Its text is in `strings::settings_page` (used as `strings::SETTING…`). `ui::components::Segmented::tinted`.
A pane's tab holds `Content::Folder` or `Content::Settings` (at most one settings tab per side);
`Pane::faces` gives the tab strip each tab's title, tooltip and icon. Gear button + Ctrl+,
(`keymap::OpenSettings`, `Pane` context).

Split view (Phase 2 task 5): `core::split` (`SplitLayout`: on/off, left | right or top / bottom,
the first side's share, the side in use; the corner button's cycle, Ctrl+\ toggle, divider limits;
stored in the session as `split`). `app::shell` now owns the window's sides (one or two `Pane`s),
gives each its `pane::role::SideRole` (split mode, in use, holds the corner; shared with its tabs
through an `Rc<Cell>` so new tabs read it), follows which side has the keyboard (`on_focus_in`),
opens/closes the second side, closes a side whose last tab closed (`PaneEvent::Emptied`), F6.
`shell::split` (the sides, divider and drag), `shell::corner` (split button + gear, drawn in the
corner side's status bar: `explorer::status_bar` or the settings page's new status bar),
`shell::title_bar` (`TitleTabs`: one side's tabs, or both cut at the divider). The **sidebar is
drawn by the shell**, for the side in use (each folder view still owns its tree:
`ExplorerView::tree`, `explorer::sidebar_navigation`); a split side showing settings gets a spare
tree. `app::session` gains `start_split`, `start_plan(index)`, `second_side_plan`,
`remember_split`, `forget_sides_from`. The file list scrolls sideways when narrower than its
columns (`ExplorerView::columns_scroll`, gpui-component's horizontal scrollbar).

Favorites (Phase 2 task 6): `core::favorites` (`Favorites`: known folders and other folders,
own labels, add without duplicates, toggle, move, rename, restore the known folders; forgiving
reading; tests in `favorites_tests.rs`; setting `favorites`). `core::places::KnownPlace` (was
`Favorite`: where Windows keeps a known folder). `app::favorites` (resolves the list through
`Places` and changes it through `settings::update`). `app::sidebar::favorites` (the FAVORITES
section: rows, drag to reorder, folders dragged from anywhere through `drag_drop` (9a/9b),
right-click menus, empty hint); renaming uses the shared `app::name_field`
(`NameField`: a name typed in place, since task 14 also used for workspaces; owned by the shell
while open: `Shell::rename_favorite`, `sidebar::Editing`). `keymap::ToggleFavorite` (Ctrl+D);
the toolbar star was removed in Phase 3 task 10d (owner). Shared:
`ui::components::DragChip` (the picture under the mouse while dragging; tabs use it too) and
`ui::components::text_tooltip` / `note_menu_opened` (tooltips that don't cover a right-click
menu).

Section arrangement (shared by the sidebar and the Home page): `core::section_order`
(`SectionOrder<S>`: order, hidden sections, moving one place or past the next *shown* section,
forgiving reading that puts missing sections back; `SectionKind` lists a kind's sections).
`app::arrangement` (`Arranged`: where a kind's order lives in the settings, its names and its
settings action; the heading and "all hidden" right-click menus; `change`).
`app::settings_page::section_list` (the settings page's card of sections with arrows and switches).

Sidebar layout (Phase 2 task 7): `core::sidebar_layout` (`SidebarLayout`: a `SectionOrder` plus
hidden places by path; stored as `order` / `hidden_sections` / `hidden_places`; tests in
`sidebar_layout_tests.rs`; setting `sidebar`, plus `keep_tree_closed` for the tree).
`app::sidebar::sections` (`Arranged` for its sections, drive/network-place menus;
`change_layout`). The sidebar draws its sections in the user's
order (`sidebar::drives` builds DRIVES). `app::settings_page::sidebar` (the Sidebar category).
`SidebarTree::reveal` follows `keep_tree_closed`; `settings_changed` applies it at once.
`NetworkPlaces` waits to look for computers while NETWORK is hidden or collapsed.
`app::sidebar::headings` (Phase 6 task 5b: the headings, whose click collapses or opens the section;
`SidebarLayout::is_collapsed` / `is_open`, stored as `collapsed_sections`). `keymap::OpenSidebarSettings`
(no shortcut; `Pane::open_settings_on`, `SettingsPage::show_category`); the shell also catches
`OpenSettings` from outside the sides.

Home page (Phase 2 task 8): `core::navigation::place` (`Place`: Home or a folder; history holds
places), `core::recent` (picking recent files) with `platform::recent` (reading Windows' Recent
shortcuts and its "recently opened items" switch, read-only) and `app::recent_files` (the shared
list, read on a helper thread). `core::home_layout` (`HomeSection`, `HomeLayout` = a
`SectionOrder`; setting `home`). `app::explorer::home_page` (draws the sections in the user's order,
`Arranged` for them). `app::settings_page::home` (the Home page category);
`keymap::OpenHomeSettings`. Settings `start_in` (Home page by default) and `new_tab`.

Per-folder memory (Phase 2 task 9): `core::folder_views` (`FolderViews`: each folder's own sort
and/or columns, matched without regard to letter case, most recently changed first, at most 1,000;
choosing the default again forgets that part; forgiving reading; tests in `folder_views_tests.rs`;
kept in `%APPDATA%\Shile\folder_views.json`). `SortOrder` / `SortKey` can be saved; setting `sort`
is the default order (`columns` stays the default layout). `app::kept_file` (shared by the session
and the folder views: load on a helper thread, save 2 s after a change and at quit; `session.rs`
now uses it). `app::folder_views` (`sort_for`, `columns_for`, `remember_*`, `forget`,
`forget_all`, `use_everywhere`, `observe`). `app::explorer::sorting` (`sort_by` remembers the
order; `follow_remembered_sort` re-sorts when it changes elsewhere). `explorer::column_header`
reads and remembers the folder's columns and has the headings' right-click menu.
`app::settings_page::folder_view` (Files and folders › Folders: expanding in the list, "Sort folders
by", Columns reset, "Folders with their own view" with Forget all).

Path and history catch-ups (Phase 2 task 10): `core::sort` (`SortOrder::then`: an optional
second column, `ThenBy`; `SortOrder::clicked` holds the heading-click rules; `compare` takes the
whole order). `app::explorer::crumb_menu` (the breadcrumb's `›` separators as drop-down menus;
`FolderLists` reads each level's folders on helper threads, starting on hover;
`core::folder_tree::folders_of` is shared with the tree). `app::explorer::history_menu` (Back /
Forward right-click menus; `ExplorerView::step`). `ui::components::no_tooltip` (keeps a parent's
tooltip off a part where it doesn't apply); `IconButton` tooltips are menu-aware.

Sort button and more columns (Phase 2 task 10b): `core::sort` (`SortKey::ALL` in menu order,
`starts_descending`, `SortOrder::chosen` / `with_descending` for the menu; Created, Extension,
Attributes keys). `core::columns` (shown and hidden columns: `is_shown`, `with_shown`; a shown one
joins at the end, a hidden one keeps its width; stored with `"hidden":true`; old layouts read as
before). `core::entry` (`Attributes::letters` / `letter_bytes`; archive, compressed, encrypted).
`app::explorer::sort_menu` (the toolbar's sort button and menu; `ExplorerView::set_sort`).
`explorer::column_header`'s right-click menu ticks the columns shown.

Toolbar file buttons (Phase 3 task 14): `app::explorer::action_buttons` (the group between the
path field and the filter box; `Shown::of` picks Paste + New folder, or Move to / Cut / Copy /
Rename / Delete; every button calls the method its key calls; Move to's menu: a new folder or a
favorite, through `ExplorerView::bring_in`). `ui::components::LabelButton` (icon + words; also
the Recycle Bin strip's buttons). `app::strings::action_buttons`. Icons `Cut`, `Paste`,
`NewFolder`, `MoveTo`, `More` (Lucide scissors, clipboard-paste, folder-plus, folder-input,
ellipsis). Each button is one `Button` value, drawn on the toolbar or as a "⋯" menu row
(`toolbar::folds`: left | right split). `app::explorer::compact_filter` (the filter box folded
into a button side by side; opens over the toolbar while it has the keyboard; `FilterBoxEvent::FocusChanged`
redraws the toolbar).

Command palette (Phase 2 task 11): `core::ranking` (`rank`: the filter box's fuzzy rules, best
first; a match in the shown name beats one only in the other words, then the shorter name; which
letters matched). `core::recent_folders` (`RecentFolders`: newest first, no repeats, at most 20;
`%APPDATA%\Shile\recent_folders.json`) with `app::recent_folders` (kept file; every folder view
reports what it shows from `show_current`). `app::command_palette` (`CommandPalette`: field, rows,
highlight; ↑/↓/Page keys caught before the field takes them) with `commands` (the catalogue and
`Facts` for wording switches), `entries` (gathered on opening: commands that can run where the
keyboard was, with that place's shortcut; favorites; recent folders) and `rows` (sections and
ranking). `shell` opens it (`keymap::ToggleCommandPalette`, Ctrl+Shift+P), puts the keyboard back
and dispatches the chosen action there, or opens the folder in the side in use. `app::strings` is
now a folder; `strings::palette` holds the palette's text.

Shortcut sweep (Phase 2 task 12): `app::keymap` (`defaults()` lists every binding, so tests can
build a keymap without a window; new actions for the tab menu's items, the eye menu's switches,
`SortBy(SortKey)`, `ReverseSort`, `ResetFolderView`, `UseViewEverywhere` (no key on purpose),
`ShowShortcuts` (F1); rare commands sit behind **Ctrl+K, then a key**). `app::shortcut_list`
(the groups and rows the user sees, keys read from the keymap; `written` writes a binding as
"Ctrl+K, P" for the palette and menus too; tests: every listed command has a key, no key is
bound twice in one place). `app::settings_page::shortcuts` (the Shortcuts category).
`app::explorer::view_actions` (the folder view's show / sort / view-reset commands).
`ui::components::key_chip`. `strings::shortcuts` holds the list's text. The eye and sort menus
show each item's shortcut, read from the keymap.

Workspaces (Phase 2 task 14) and windows (task 15a): `core::session::workspaces` (`Workspace`:
id, name, `named`, sides, split, its window's placement, `open`; the session (file version 2) is
just the list of workspaces in menu order plus `front`, the one last in front;
`core::session::stored` reads version 1 files, where the workspace in use was kept apart, and
puts it back in the list; `tidy` makes numbers unique and keeps at least one open. Switch a
window from one workspace to another (never to one another window shows), add ("Workspace N",
unnamed), open in a new window, rename (trimmed, unique ignoring case, at most 60 characters;
makes it named), delete (never the last; a window showing it gets the next one no window
shows, or closes), move, `window_closed` (unnamed ones are forgotten unless it was the last
window), `next_workspace` (skips those in windows); `Session::start_in`: with more than one
workspace the tabs always come back; tests in `workspaces_tests.rs`). `app::windows` (every open
window and the workspace it shows: opening them at start-up, Ctrl+N `new_window` (cascaded
32 px), `bring_forward`, `workspace_of`, `workspace_deleted`, and following windows closing).
`app::workspaces` (changes them through the kept session, by workspace number; the two-click
Delete (`delete_or_confirm`); `side_plan`; `observe` for views showing the list), with `menu`
(`picker`, in the sidebar's bottom strip since 2026-12-04: workspace (layers) icon since 2026-12-05, this window's workspace,
▴; gpui-component `Popover` opening upwards with Shile's `MenuItem`s, which gained `disabled`)
and `naming` (one app-wide `NameField`, drawn in the sidebar's strip or in a settings row, only in the window it was opened in). `shell::Shell` holds
its `workspace` and opens with `Opening::Start` (the "Start in" rules) or `Later`;
`sidebar::render` takes what goes in its `bottom_strip` (the shell passes the picker).
The title bar's app mark is Shile's logo (`ui::logo`, the PNGs in `crates/ui/assets/logo`) and
name; `crates/app/build.rs` builds `crates/app/assets/shile.ico` into `shile.exe` as icon 1,
which GPUI gives every window (taskbar, Alt+Tab). The logo's source files are in
`docs/shile-logo`.
`shell::workspaces` (`show_workspace` replaces the sides; `switch_workspace` /
`switch_to_position` / `next_workspace`, `new_workspace`, `rename_workspace`,
`open_workspace_settings`). `app::session` functions all take the workspace number. `TitleBar::new` takes the
mark from the shell. `app::settings_page::workspaces` (the Workspaces category). Palette: a
WORKSPACES section (`keymap::SwitchWorkspace(n)`; "other window" on those shown elsewhere) and
six commands (with `NewWindow` and `QuitShile`); keys Ctrl+K, W (next), Ctrl+K, N (new), Ctrl+K,
F2 (rename), Ctrl+N (new window) in the Shell context. `strings::workspaces`;
`ui::icons::Icon::Workspace` (Lucide layers), `Rename` (pencil), `Delete` (trash).

Column resize/reorder (Phase 1 task 7b): `core::columns` (`ColumnId`, `ColumnLayout`: order and
widths, which column a dragged edge resizes, moving, reset, forgiving reading; setting `columns`).
`app::explorer::column_header` (the header row: click sorts, drag a heading to move it, drag an
edge to resize, double-click an edge to reset; saved on release). `app::explorer::columns` turns the
layout into drawable `Column`s and sizes cells (`sized`, `aligned`) for header and rows alike.

Safety sweep (Phase 3 task 15): `crates/app/tests/safety_fences.rs` reads every crate's source
(test code and comments left out) and fences the calls that could break a §3 rule into the files
reviewed for it: permanent deletes only from Shift+Del's and the Bin's questions (S1), file writes
only in the engine, shortcuts, the Bin's records and Shile's own files (S5), programs started only
by opening, Open in Terminal and the two helpers (S5), no registry writes (S6), no network code
(S7), `IContextMenu` only in the menu helper and Windows' thumbnail calls only in the thumbnail
helper (S8), `APPDATA` read only by `json_store` (S10). A new
place that needs one of those calls fails the test until it's reviewed and added to the list.
`platform::file_ops::shell` tests the engine's flags (changes never replace, recycling warns
before anything would be deleted for good). The log (§7.8): `core::log_file` (`LogFile`: adds
lines to `%APPDATA%\Shile\shile.log`, sets a full log aside as `shile.old.log` at 1 MB, keeps
writing up to 4 MB if that fails; the menu helper only adds) and `app::logging` (console as before
plus a file thread for Shile's warnings and everyone's errors; crashes go through the same thread
and wait up to 2 s; `logging::finish` as the process ends). Release builds keep line tables in
`shile.pdb` so a crash says where.

Thumbnails (Phase 4 task 1, groundwork; nothing shown yet): `core::thumbnails` (`ThumbKey` =
`FileStamp` (path, date, size: a changed file gets a new key) + one of `SIZES` (32 … 768,
`size_for` rounds up); `Thumbnail` (straight BGRA); `protocol` (`ThumbRequest` JSON lines in;
binary `Reply` frames out: `SHTH` marker, id, kind, width, height, pixels; garbled frames refused);
`cache` (`ThumbCache`: memory only, 192 MB budget, least recently used dropped first, "none"
remembered, `nearest` for another size meanwhile); `queue` (`ThumbQueue`: newest first, 3 out at
once, asked once; after a lost helper each file gets a strike and is tried alone, 2 strikes = no
thumbnail); `pixels::straighten` (premultiplied → straight; all-zero alpha → solid); all tested).
`core::exact_path` (`ExactPath`, shared by both helpers' messages). `platform::thumbnails`:
`client` (`ThumbnailWorker`: `cached`, `nearest`, `request`, `forget_waiting`; a talking thread
starts `shile.exe --thumb-host` when needed, below normal priority, stops one silent on a request
for 15 s, lets it go after a quiet minute, retries a failed start after 30 s; a reader thread per
helper fills the cache and calls the `ThumbSink`), `host` (the helper: 3 threads with COM, frames
written whole), `extract` (`IShellItemImageFactory`, thumbnails only, fitted; used only by
`host`). `platform::helper_process` (no console window, `settle_start_cursor`: shared by both
helpers), `platform::bitmap` (`bitmap_bgra`, shared with icons). Tested for real in
`app/tests/thumbnail_helper.rs` (a made-up picture's thumbnail, none for text or a missing file;
a "helper" that keeps dying ends in "no thumbnail", not a loop).

Icons view (Phase 4 task 2): `core::view_layout` (`Layout` Details / Icons; `IconSize` 48–256 in
steps of 8, default 112, named sizes Small 64 / Medium 112 / Large 176 / Extra large 256);
`core::card_grid` (`CardGrid`: card sizes and spacing, cards per line from the width);
`core::card_lines` (task 8b: `CardLines`, the grid as lines, a heading line per group then its
lines of cards: each line's top, the line an item is on, where the arrow keys and Page Up / Down
go (across groups), which cards a box touches); `core::box_select::Hit` and
`Selection::with_box` (shared by both lists); `core::folder_views` keeps `layout` and `icon_size`
per folder (settings hold the defaults); `core::shrink::visible_reach` (how much of a big icon is
really drawn). `platform::file_icons` fetches Windows' 256 px "jumbo" icons, falling back to the
48 px set when a file type's jumbo icon is only a small one in a big square. `ui::components::
BigIcon` (folder / file with extension / picture; shared with the preview pane). `app::thumbnails`
(`Thumbnails`: app-wide cache over two `ThumbnailWorker`s, local and network; images kept within
96 MB, the least recently drawn let go and freed between frames; `observe` redraws views when
new ones arrive). `app::explorer::layout` (`GridState`: measured width, the status bar's slider;
switching layout and size, Ctrl+wheel zoom, `reveal_row` / `list_row_of` since a list row is a
line of cards; `grid_watcher` measures the width and catches Ctrl+wheel before the list scrolls).
`app::explorer::icon_grid` (draws the cards: `CardSizes`, picture = thumbnail, else Windows' big
icon, else the plain file picture; click, drag, rename and new-item cards like the rows; group
headings through `file_list::group_heading`). The grid is drawn with `ui::components::varied_list`
(task 8b: a lazy list whose lines differ in height, taking a `UniformListScrollHandle` and its
"scroll to item" requests, with lines above to keep in view, so box selection and paging work
unchanged).
`view_options` has the LAYOUT switch and PICTURE SIZE rows; `status_bar::size_slider`. Keys:
Ctrl+Shift+1–4 (sizes), Ctrl+Shift+6 (details), Left / Right in the grid.

Preview pane contents (Phase 4 task 3): `formats` (pure, no UI or Windows calls): `kind`
(`Kind::of(name)`: Markdown / Svg / Text / Unknown, from the name only), `text` (`decode`: BOM →
UTF-8 / UTF-16, else UTF-8, else Windows-1252; NULs or many control characters = binary; plain
line endings, tabs to 4 columns, at most 2,000 lines × 400 characters, `cut` when that isn't all),
`highlight` (syntect + bat's grammars via `two-face`, pure-Rust regexes; TextMate scopes boiled
down to 11 `Token`s coloured from the theme; `Language::for_file` / `for_fence`; time and size
`Budget`s, the rest plain; `warm_up_code_blocks` gets a Markdown file's grammars ready on the
helper thread), `svg` (resvg, the version GPUI builds; only `data:` pictures inside the SVG are
drawn, never other files or web addresses; system fonts found once). `platform::file_start`
(`read_start`: up to a limit, every sharing mode, long paths; online-only / offline files are
`NotHere`, never read, since reading downloads them). `app::previews` (`Previews`: app-wide cache
of the last 24, two helper threads (`worker`, local and network, newest request first, at most 4
waiting) running `reading::load`: text 256 KB, unknown kinds sniffed from 64 KB, Markdown 512 KB,
SVG up to 8 MB drawn at 640 px, a selected folder counted (what the list would show, up to 100,000);
`code_highlighter` for Markdown code blocks, kept per theme; `observe`). `app::explorer::
preview_content` (`find`: thumbnail for unknown kinds, else the preview; `render_picture` /
`render_text` (a `uniform_list` of coloured lines) / `render_markdown` (gpui-base's `TextView`,
named directly through the pinned `gpui-base`: pictures never loaded, links do nothing)).
`ui::palette::syntax` / `Colors::syntax` (code colours, contrast-tested on `panel`);
`strings::preview`. Fence: every place showing Markdown sets its picture source and link clicks.

Quick Look (Phase 4 task 5): `app::explorer::quick_look` (`QuickLook`: a gpui-component dialog
sized by `card_size`, holding the keyboard (context `QuickLook`: ← ↑ / → ↓ step via
`ExplorerView::move_cursor`, Enter opens via `open_row`, Space / Escape close); what it shows comes
from `preview_content::find_item` with its own `Spot` (its entity id as the preview slot, a picture
size from the card); `ExplorerView::quick_look` (weak) makes the pane draw the icon instead of a
live box meanwhile, cleared by `observe_release`). `preview_content::Spot` / `find_item` (`find` is
the pane's caller); `Shown::Picture { exact }` from `Thumbnails::picture_sized` (a stand-in at
another size is stretched, a final one never blown up). `core::thumbnails::SIZES` gained 1024 and
1600. `core::type_ahead::TypeAhead::under_way` (a Space mid-search stays a letter: the `QuickLook`
action propagates to type-ahead). `strings::quick_look`, `metrics::QUICK_LOOK_*`,
`Icon::ChevronLeft` / `OpenExternal`.

Properties card, part 6a (Phase 4 task 6): `app::explorer::properties` (`PropertiesCard`: a
gpui-component dialog, 740 × 570 px or smaller, holding the keyboard (context `Properties`: ↑ / ↓
step via `move_cursor`, Escape / Alt+Enter close); its subject is the list's cursor item, or the
folder shown when nothing is focused (`subject`), followed by observing the view;
`ExplorerView::properties` (weak) stops a second card). `properties::gather` (`Gathered`: one
item's background work on helper threads, news as tagged `Update`s over a channel, old news
ignored, dropping it stops the work; the folder shown's entry via `WindowsFs::metadata`),
`properties::sections` (drawing: header, fact rows, "where the space goes", fingerprint).
`core::properties::space` (`measure`: each folder inside measured with `measure::item`, a `Tally`
reported as it grows; `rows`: the biggest six, the rest grouped, the loose files) and
`core::properties::fingerprint` (`sha256` from any reader, stoppable, with progress; the `sha2`
crate, already in the build). `platform::file_facts` (`read`: last opened, and size on disk: the
space set aside, from `FILE_STANDARD_INFO`, or the compressed size in whole clusters if less; a
sub-cluster allocation is a file kept in the MFT, 0 as Explorer shows; opened with
`FILE_READ_ATTRIBUTES` only, on the S5 fence's list). `platform::file_start::open_whole` (whole
file to read, online-only files refused). "Windows' Properties…": `MenuRequest::run` (a verb the
menu helper runs at once without showing the menu; `Menu::find` by verb) via
`windows_menu::run_at_once`. `strings::properties`, `metrics::PROPERTIES_*`, keys `ShowProperties`
(Alt+Enter, in the shortcut list and palette), `PropertiesPrevious` / `PropertiesNext` /
`CloseProperties`. `measure::Measured::add` is now public.

Properties card, part 6b (what changes a file): `core::file_ops::marks` (`Mark` ReadOnly / Hidden;
planning `Request::SetMark` / `Request::Unblock` into `Action::SetMark` / `Unblock { note }` /
`Block { note }`, `Kind::Mark` / `Unblock`, `Blocked::AlreadySo`; `still_needed`, checked by the
runner just before each in-place step: a mark already so, a note gone or changed, a note there
again (never replaced) are skipped), tests in `marks_tests`. `Action::in_place` (the item changed
where it is: neither source nor target). Undo: `Change::Marked` / `Unblocked { note }` /
`Reblocked { note }`. `core::download_note` (`zone_of`, `blocks`, `MAX_LEN`; the preview lookup
uses it too). `Fs::download_note` (the note's exact bytes; `fs::read_note_stream` shared by the
real ones; `FakeFs::add_download_note`). `platform::file_ops::in_place` (`perform`: one attribute
bit with `SetFileAttributesW`, the others passed back as they were; the `Zone.Identifier` stream
deleted alone; a note put back only as a new stream (`create_new`), its dates then restored; a
read-only mark lifted for that moment around note changes; `read_note`), run by `ShellWriter` as
`Mode::InPlace`, real-disk tests beside it; on the S5 fence's list. `file_facts::Facts::downloaded`.
App: `explorer::properties::changes` (`unblock`, `set_mark`, `change` via `file_ops::perform`;
`pinned` keeps the card on its item after a change, even if it left the list, until ↑ ↓;
`after_changes` reads it again after any change to its folder; Ctrl+Z / Ctrl+Y bound in the card's
context), `sections::download_note` / `attribute_row` (gpui-component `Checkbox`), `Gathered::refresh`.
`file_ops::announce` counts in-place items; `Previews` forgets what a change touched (`stale` for
those still being made), so an unblocked file's preview appears and a re-blocked one's goes.
`Icon::Downloaded` (Lucide shield-alert), `metrics::PROPERTIES_NOTE_*` / `TICK_*`.

Live previews by Windows' previewers (Phase 4 task 4): `core::preview_host` (`protocol`: `Command`
Show / Place / Close / Ping and `Reply` Ready / Shown / Failed / Pong as JSON lines, `PixelRect`,
`Placement` (rect, visible part, shown), `Colours`; `slots::SlotTracker`: what each preview place
(slot = an `ExplorerView`, grouped by window) shows, turning each frame into the commands that
change something, strikes (2) for files open when the helper was lost, refused files remembered;
`cover_samples`). `platform::preview_handlers`: `lookup` (`previewer_for`: the type's previewer
from Windows' settings, none for pictures / videos / sound, `Downloaded` for files with an
Internet-zone note; runs in Shile, loads nothing), `client` (`PreviewHost`: starts
`shile.exe --preview-host` with the first Show, pings every 3 s while a preview is open, stops a
helper silent 6 s (15 s while opening a file), reports `HostEvent::Lost`, lets it go after an
idle minute), `host` (the helper: PMv2, OLE, a hidden parking window, commands carried out on its
main thread, woken by the input thread), `hosted` (`Hosted`: one previewer in a **layered** box
window, opened while parked, then moved into Shile's window; clip region for the part scrolled
out of view; the file given as path, else shell item, else stream, read-only).
`platform::file_start::is_here`. `app::live_preview` (`LivePreviews`: the host, the tracker and
each window's drawn boxes; `frame_started` from the shell's render and `drawn` from the box's
canvas schedule one check per frame (`on_next_frame`), which hit-tests a 6 × 8 grid over each box
(`Hitbox::is_hovered_at`) and hides the previewer while anything of Shile's covers it).
`previews::Preview::Handler` / `Downloaded`; `preview_content::Shown::Live` / `render_live`.
Fences: previewer interfaces only in `hosted.rs`, used only by `host.rs`.

Folder sizes in the Size column (Phase 4 task 7): `core::folder_sizes` (`SizeCache`: sizes by
folder then lowercase name, each with when it was measured and a `changed` mark; `FRESH_FOR`
10 minutes; `mark_changed` / `mark_folder_changed` / `mark_changed_around`; the 200 least recently
shown folders kept; `to_measure`, `is_measured` (real folders, never links); `SharedSizes`).
`sort::FolderBytes` and `SortOrder::sort_measured` / `uses_size` (folders by measured size when
sorting by size); `changes::merge_measured`; `loader::FolderSizes` (`Loader::with_folder_sizes`:
every listing, re-sort and merge sorts with them; `resort` now takes the folder).
`app::folder_sizes` (the one shared memory, `for_loader`, `wanted`: setting on and not network).
`app::explorer::folder_sizing` (`Sizing`: per view, one helper thread measuring with
`measure::item`, sizes shown and "…" for those waiting, `label` for the Size cell; re-sorts once
all are measured when sorted by size; hooks: after each settled load, F5, the watcher's refreshed
names, `file_ops::ChangedFolders::folders`, leaving the folder, the setting). Setting
`hide_folder_sizes`; `file_list::Cells` carries a row's name, icon and size text.

Group by, part 8a (Phase 4 task 8): `core::grouping` (`GroupBy` None / Type / Modified / Created /
Size, `ALL`, `next`, `reversed_by`; `arrange` turns sorted rows into grouped rows, folded groups'
items left out, plus an `Arrangement`: `groups`, `line_count`, `line` (`Line::Heading` / `Item` /
`Past`), `line_of_item`, `rows_on_lines`, `rows_of_hit`, `group_of_row`; `Namer` carries the type
label and local-time conversion in, so no Windows calls); `grouping::buckets` (`DateGroup`,
`SizeGroup`, with headings). `FolderView::group` / `set_group` / `group_for`; setting `group_by`;
`app::folder_views::group_for` / `remember_group` (also in "Use this view for every folder").
`app::explorer::grouping` (`Grouping`: what the list is grouped by, the folded headings, the
arrangement; `arrange_rows` is the last step of `recompute_rows`; `follow_grouping` on folder-view
and settings changes; `set_group_by`, `cycle_group_by`, `toggle_group`, `set_all_groups`). The
details list draws lines (`file_list::group_heading`); `reveal_row` / `list_row_of` go through
`line_of_item`; box selection counts lines (`box_select::lines_hit`) then rows. Keys: `SetGroupBy`,
`CycleGroupBy` (Ctrl+K, G), `CollapseAllGroups`, `ExpandAllGroups` (palette). Part 8b: the icons
view is grouped too (`ExplorerView::card_lines` from the arrangement's groups); `reveal_row` asks
the list to keep a heading in view with the first line under it (both layouts).

Folders expanding inline (Phase 4 task 9): `Entry::within` (the folder an item sits in, relative to
the one listed; `None` for the folder's own items) with `path_in` / `location_in` following it,
`relative_path` (a row's identity: `Selection::remap` keys by it), `same_item`, `is_top_level`,
`depth`. `core::inline_tree` (`InlineTree`: open folders by relative path, `open` / `close` (and
what's inside) / `loaded` (sorts, tags `within`; a failure closes) / `resort` / `forget_missing`
(gone from the listing) / `listing` / `arrow` (`Arrow` Closed / Loading / Open / Empty) / `rows`
(woven in after their folder, show switches and filter at every level, a folder kept when
something inside matches); tests beside it). `grouping::arrange` keeps nested items under their
folder (heading counts only the folder's own). `NameFilter::matcher`. `app::explorer::inline_folders`
(`InlineFolders`: the tree, whether arrows show (setting on, details layout, a folder shown), a
watch per open folder (a change re-lists it after 150 ms), listing on a thread per folder, the
window for the "Couldn't open" notice; hooks: `recompute_rows` (`inline_rows`), each settled load
(`inline_after_load`), `sort_in` (`inline_resort`), F5 (`inline_reread`), Shile's own changes
(`inline_files_changed`), `show_current` / `stop_listing` (`inline_reset`), settings and folder
views (`inline_follow_setting`); `inline_toggle` (arrow click), `inline_key` (→ / ←, from
`cursor_keys`)). `file_list` draws the arrow column and indent (`indented`, `arrow_slot`; metrics
`LIST_ARROW_COLUMN`, `LIST_ARROW_SIZE`, `LIST_TREE_INDENT`). `folder_sizing` measures nested
folders too, keyed by `size_key` (relative path), and starts once the drives are known
(`sizes_places_changed`). Setting `expand_folders_in_list`; key `ToggleExpandFolders` (Ctrl+K, T);
View menu, palette, Settings ▸ Appearance ▸ File list, shortcut list. Platform: Windows' menu
and drag data for items from several folders come from the desktop folder when one folder's
can't hold them (`shell_menu::menu::shell_menu_for`, `drag_source::drag_files`).

Column view (Phase 4 task 10): `Layout::Columns`; `core::column_view` (`trail`: the folders above,
never a computer; `marked_name` / `find`: the item each left column marks; `Listings`: the side
columns' listings by folder, `keep_only` (what to read, with tickets), `arrived` (sorted in that
folder's order), `seed` (the folder just left), `mark_stale` / `mark_all_stale`, `shown` (the show
switches applied, worked out once)); `FolderViews::forget_layout`. `app::explorer::column_view`
(`ColumnView`: whether the tab is held in columns (`columns_held`, read by `layout`), listings,
each side column's scroll; `sync_columns` runs as the view is drawn (starts helper-thread
listings, scrolls left columns to their marked folder once and the strip to its last column);
hooks: `show_current` (`columns_leaving`), F5 (`columns_reread`), Shile's own changes
(`columns_files_changed`), `set_layout` (`columns_chosen`: leaving columns forgets them in every
folder); `columns_key` (← / → from `cursor_keys`), `column_item_pressed`); `column_view::draw`
(the strip; the folder shown's column reuses `file_list::name_cell`, `row_icon`, `row_zone`,
`list_zone`, `empty_message`, box selection). Grouping is off and folders don't open in place in
columns. Key `UseColumns` (Ctrl+Shift+7), palette "Show as columns", the View menu's third layout,
metrics `COLUMN_*`, icon `ViewColumns`.

Search words (Phase 5 task 2): `core::search` (pure). `words` (`split`: words, quotes kept
together; `FilterGroup` Type / Modified / Size / Kind, `chosen` / `choose` / `toggle`: the filter
buttons edit the text itself), `query` (`Query::parse`: name words (`'exact`), `folder
ame`,
`ext:` / `*.pdf`, `size:`, `dm:`, `type:`, `file:` / `folder:`, `content:`; unknown prefixes are
names; half-typed filters do nothing; ones not understood do nothing and are listed in `problems`
(`ProblemKind`) for the panel; `lists_newest_first`, `can_be_similar`), `size` (`SizeRange`;
size words = the Size group's limits, `grouping::SizeGroup`), `date` (`DateSpec` → `Window` in
minutes from a given local "now"), `kinds` (`TypeGroup` and its extension lists), `matcher`
(`ItemMatcher::check(Facts, similar_too)` → `Found::AsTyped` / `Similar`, nucleo substring and
fuzzy atoms ignoring case and accents; `passes_filters`; `typed_positions` for highlighting).
`content:` is only recorded here (folders left out); task 6 reads inside files.

Subfolder search (Phase 5 task 3a): `core::search::walk` (`run(Job, fs, stop, send)`: breadth
first, listings only, links never followed, hidden items and their contents follow
`Visibility`; `Snapshot`s (as typed and similar, sorted by `walk::sort` = the list's order then
`within`, folders read, unreadable, done, `capped` at `MAX_FOUND`) a first one after 60 ms then
every 200 ms; results are `Entry`s with `within` set). `core::search::reach` (`Reach`: This
folder, Subfolders, Whole PC). `core::grouping::Arrangement::with_tail_group` (rows, then one
heading: "Similar results"). `core::columns`: `ColumnId::Folder` (not in `ALL`, never stored;
`ColumnLayout::with_folder` / `without_folder`). `core::Entry::folder_in` (the folder holding an
item). `platform::background::lower_this_thread` (Windows' background mode for the walk's thread).
`app::explorer::searching` (`Search`: reach, text, the walk's thread and generation, the shown
snapshot, quiet re-runs (F5, Shile's own changes) kept off screen until done, the search's own
sort order, "Similar results" open or closed, the Folder column's width; `choose_reach` from
Ctrl+F / Ctrl+Shift+F, `search_typed` (150 ms settle), `search_rows` (used first by
`recompute_rows`), `search_status`, `search_message`, `result_folder`, `list_order` (used by the
header, sort menu and keys)). `filter_box`: the reach tag and hint. Keys `SearchSubfolders`
(Ctrl+Shift+F), palette "Search this folder and its subfolders"; Shile's menu entry
`Own::OpenLocation` ("Open file location", one result); strings in `strings::search`; metrics
`SIMILAR_OPACITY`, `REACH_TAG_*`.

Search panel (Phase 5 task 3b): `app::explorer::search_panel` (`layer`: while the box has the
keyboard in a folder (not the Recycle Bin), a zero-size point at the box slot's bottom-right
holding a `deferred` `anchored` panel, so it floats over the list and never takes the keyboard;
`occlude` plus stopped presses keep clicks off the list; SEARCH IN rows call `choose_reach`
(Whole PC faded and inert until task 5); TRY examples call `try_search_example`, which switches
to Subfolders first, then `FilterBox::write` (`replace_all`: reports the change, Ctrl+Z undoes)).
Drawn by both `toolbar` (full box) and `compact_filter` (folded box). Highlights:
`core::search::Highlighter` (owns its atoms, so it's kept between redraws; replaced
`ItemMatcher::typed_positions`), kept in `Search::highlighter` beside the query
(`set_query`); `ExplorerView::typed_letters`; `file_list::RowText::Found` drawn by
`typed_highlights` (semibold, 1 px accent underline). Icon `FolderTree`; metrics
`SEARCH_PANEL_*`; strings `strings::search::PANEL_*`, `REACH_*`, `EXAMPLES`.

Coming back to a search, and searching from Home (2026-12-08): `core::navigation::left_search` (`LeftSearch`: the words, reach,
order, cursor, and the results with their scroll position), kept by `History` with each place left (`Stop`; only the 5
nearest each way keep their results, a closed tab none). `app::explorer::search_return` (`step_history`: every move in the
history goes through it; `return_to_search`). `app::explorer::search_reach` (choosing where the box reaches, its keys; on Home
always the whole PC). Results from Home are a list without a folder, like a tag's items: ask `shows_list` for what can be done
to items, `shows_folder` for what needs a folder (pasting, new items), `shows_home_page` for the page itself.

Pane widths, the folded tree, default views (2026-12-08): `core::pane_widths` (`PaneWidths`: the limits, and what a window has
room for; setting `pane_widths`), `app::pane_widths` (`edge`: the strip that drags a pane's edge; `sidebar` / `preview`: the
width to draw, always asked for there). `core::folder_tree::fold` (which levels are folded, when it starts afresh, what closes), drawn by
`app::sidebar::tree::fold_row`. The default layout, picture size and grouping are in `settings_page::folder_view`.

Filter buttons (Phase 5 task 4): in `app::explorer::search_panel` (`filter_row`: a row per
`strings::search::FILTER_ROWS` entry (`FilterRow`: name, `FilterGroup`, buttons as (name, word));
a button is lit when `core::search::chosen` finds its word in the box; a click calls
`click_search_filter` → `core::search::toggle` → `write_search` (shared with the TRY examples:
switches to Subfolders first, then `FilterBox::write`, Ctrl+Z undoes)). The Kind group
(`file:` / `folder:`) has no row: the mockup puts Folders under Type (`type:folder`). Metrics
`SEARCH_PILL_*`, `SEARCH_FILTER_LABEL_WIDTH`; a test checks every button's word parses as a
filter of its own row.

Whole-PC name index (Phase 5 task 5a): `core::search::index` (pure). `NameIndex` (one drive:
root, volume serial, built at, unreadable count; side-by-side lists per item: folder
(`IN_ROOT` for the root's own), name number, `ItemFlags` (dir, link, link to a folder, hidden,
system, under a hidden / protected folder; `shows(Visibility)` = the walk's rule), size, date
(u32 seconds, `stored_time`); 21 bytes an item; folders always numbered before their contents;
`path_of`, `folder_of`, `entry`, `memory_bytes`). `names` (`NameTable`: every distinct name once
in one string plus starts; `NameTableBuilder::intern`). `build` (`build(BuildJob, fs, stop,
progress)`: reading threads (`threads`, each `prepare_thread`ed) list folders from a shared
queue, the calling thread numbers items in arrival order; links never followed; `NOT_READ`
(System Volume Information, `$Recycle.Bin`, `Windows\WinSxS`) kept by name only; non-Unicode
names left out with their contents; a panicking listing counts as unreadable). `store`
(`save` = temp file swapped in place; `load` / `decode` check every count, name, folder and flag;
`file_for(folder, letter)` = `C.index`; layout in the module comment; `FORMAT_VERSION`).
`choice` (`IndexChoice { on, left_out }` = `Settings::search_index`, off by default; `drives`).
`platform::drives::internal` (fixed and not ejectable) and `serial`. `app::search_index`
(`SearchIndex` global entity: per drive `DriveState` Loading / Building(Progress) /
Ready(Arc<NameIndex>) / Failed; when on, a background thread per covered drive loads
`%APPDATA%\Shile\index\<letter>.index`, or builds (up to 8 reading threads) and saves when it's
missing, damaged or another disk's (serial differs)). Not yet read by anything (`#[expect(dead_code)]`
until task 5c). Measuring program: `cargo run --release -p shile-platform --example index_drives
-- <folder> [threads] [letters…]` (also times the folder table and a fold, task 5b).

Keeping it current (Phase 5 task 5b): `Facts` (flags, size, date; `Facts::of(entry, inherited)`,
`entry(name)`) and `NameIndex::{facts, starting, push, finish}` shared by building and folding.
`lookup` (`Children`: each folder's runs of items, sorted by folder, ~1 run per non-empty folder,
12 bytes each; `find(index, children, below, skip)`; `same_name` ignores case). `batch`
(`ChangeBatch`: a burst of `RawChange`s by path below the root → one `Job` per lowercase path:
`Update` (only "modified") or `Recheck`; `in_order` = fewer levels first; over `MAX_PATHS`
(100,000) it gives up = `overflowed`). `live` (`LiveIndex { list: Arc<NameIndex>, children,
changes }`: `gone` items (with their contents: `is_gone` walks up), `updated` facts, `added`
items (`Added`, by lowercase path below the root); `apply(batch, fs, stop)` looks at each path
(`Fs::metadata`; a folder `Recheck`ed is listed with everything inside, as `build` would; not
found = removed; another error = kept as it was; an unknown folder is rechecked instead; nothing
inside links or `NOT_READ`); `fold(current_as_of)` = a fresh compact list (listed items in order,
then added ones by depth); a snapshot is a clone (the list shared)). `keeper` (`run(KeepJob,
fs, events, rewatch, stop, report)`: one drive's life on its thread, `Timing` (gather 1 s, save the
changes every 10 min, fold at 20,000 changes, a loaded list read again 30 s after start if it has to be,
reads ≥ 10 min apart, re-watch after 1 min, retry a failed read after 10 min); tells the app
`Report`s: Loading / Reading(Progress) / Ready(Arc<LiveIndex>) / Current / Stale /
Unwatched / Failed). `platform::watcher::Watcher::watch_tree` (subfolders too, 512 KB buffer;
changes named by path below the folder). `app::search_index` now: one `watch-index` watcher;
per drive `keep_drive` starts the drive's tree watch first, then runs the keeper with
`WindowsFs`; `DriveState { index: Option<Arc<LiveIndex>>, status: DriveStatus }`.

Saving only the changes (Quiet index task 1): `core::search::index::saved_file` (what both saved files
share, and the only place here that writes: `write` = temp file swapped in place, `Flush::{Wait,
Later}`; `Fingerprint` = SHA-256 of a file's bytes; `LoadError`; `Reader`). `changes_file` (`C.changes`
beside `C.index`: what `LiveIndex` keeps beside its list; names its list by fingerprint, ends with its
own; 16 bytes kept free for task 3's journal number and position; anything that doesn't fit is
ignored; layout in the module comment). `keeper`: the changes every 10 min while there are new ones and
when stopped (`save_last_changes`: not flushed, never the whole list, never part-way through a batch);
the whole list only after a read or a fold, then the old changes file goes; a list that couldn't be
saved leaves the old pair and is tried again after 10 min. Every save is logged (info) with its bytes
and the drive's total since the start. `app::search_index::Stop` (the flag, and an empty report that
wakes each keeper at once); Shile quitting stops the helpers and waits for them (GPUI: at most 200 ms).

Catching up from the change journal (Quiet index task 3): `core::search::index::journal` (the `Journal`
trait: `newest`, `since(from, most, stop)` → `Touched { folders, made, records }`, paths below the root;
`JournalMark` = number and position; `JournalError` = every reason to read the drive instead).
`platform::change_journal` (`ChangeJournal::of(root)`, NTFS only; opens the drive per question, never holds
it; turns folder numbers into paths; only asks and reads). `catch_up` (`catch_up(live, touched, fs, stop)`:
lists each folder again and compares it with `LiveIndex::contents_of`, folders made or renamed afresh with
their contents; the differences applied as a `ChangeBatch`; `MOST_RECORDS` = 100,000). `saver` (`Saver`: a
drive's saved pair, list first, then the changes file). `changes_file` is format 2: `Complete` (the journal
mark up to which list and changes are complete, and the last full read), so there's a file straight after
each whole list too. `keeper`: catches up at start and after lost changes, else reads (the log says why);
the mark moves on only after `Timing::settle` (5 s) with everything reported applied; a second look 5 s after
each start of the watch; a full read every 7 days. The example `change_journal -- --catch-up <minutes>` runs
this same code on real drives and compares the result with a fresh read.

Running in the background (Quiet index task 4): `app::background` (the setting `keep_running`, GPUI's
`QuitMode::Explicit` while it's on; `last_window_closed` = pictures, previews, the spare menu helper and
typed archive passwords let go, the process quiet once no file work runs; `window_opening` puts it back;
`until_window` = timers that only serve a window wait there: `places`, `network_places`, `clipboard`,
`recycle_bin::watch`). `platform::notification_icon` (the icon, its menu and its one notification, on a
thread of its own; heard again when Explorer restarts; `WM_CLOSE` from another program = quit).
`platform::background::set_quiet` (below normal priority and power saving; not Windows' process background
mode, which would push the lists out to the disk). `platform::menu_colours` (shared with the right-click
menu's helper). `windows::come_back` (the window used last, or the windows opened as a start would, from
`session::start_again`). `file_ops`: a question whose window has closed is asked in the window used last;
`tell_of_trouble` / `tell_anywhere` bring the windows back when something went wrong.

Starting with Windows (Quiet index task 5): `platform::start_with_windows` (`Shile.lnk` in the user's Startup
folder, the only thing written: `state`, `turn_on`, `turn_off`; Shile's own is known by the program it starts and
`--in-background`; what Windows' own Startup settings say is only read, from the registry).
`app::start_with_windows` (the switch: no value in the settings file, the shortcut itself is looked at; one step
at a time, the last wish counts; off and on together with `keep_running`; not offered by a portable Shile,
`data_folder::is_portable`). `core::launch`: `How::InBackground` (handed to a running Shile it does nothing).
`background::start_without_window` (ends Shile if `keep_running` is off). `Timing::after_sign_in` (no drive read for
3 minutes). `windows::warn` (a warning in the window used last; shared with `replace_explorer`, whose
look at start-up now waits for a window). `uninstall` takes the shortcut away.

Phase 5 sweep (task 8): `core::search::contains` (`Word`: whether a name holds a typed word and
where, ignoring case and accents; used by `matcher` for everything but the "similar" names, which
stay nucleo's fuzzy match). `app::explorer::search_highlights` (the typed letters drawn highlighted,
out of `file_list`). `platform/examples/index_drives.rs` also times whole-PC searches.

Whole-PC reach (Phase 5 task 5c): `core::search::index::answer` (`AnswerJob`; `whole(job, lists,
stop)`: a scoped thread per drive; `below(job, live, folder, stop)`: `None` when the list can't
answer (the folder isn't listed, is a link, is under `NOT_READ`, or is inside a folder the show
switches hide), so the walk does it; per item: left out (gone, or outside the folder: one pass
in order), `ItemFlags::shows`, the name tested once per distinct name (cached), then the filters
and, only for `folder\name`, the folder's path; the answer is a `walk::Snapshot`; a whole-PC
result's `within` is its folder's full path, which `Entry::path_in` and `Entry::folder_in` take
as it is). `ItemMatcher` split into `passes_filters`, `folder_matches`, `name_found`
(`needs_folder`, `needs_dates`). `LiveIndex::{added_by_key, any_gone, removed_itself,
find_listed}` (for `answer`). `KeepJob::read_now` ("Rebuild now": read straight away, the saved
list answering meanwhile). `app::search_index`: `SearchIndex` follows `Settings::search_index`
(`restart`: stops the helpers and starts new ones once the old have ended; reports tagged by a
generation), `rebuild`, `summary` (`strings::search::IndexSummary`), `coverage`, `lists`,
`current_list_for(folder)` (only while its drive's list is `Current`), `internal` (found once at
start). `app::explorer::searching`: `Source` (every list, or the folder's list with the walk as
fallback), `whole_pc_off`, `index_changed` (observes the index: the card comes or goes, another
drive's list ready, after Shile's own changes `follow_index_until`: again whenever a list it used changes, for 5 s and
until no drive is being read). `app::explorer::whole_pc` (the
card, in the list, icons and columns). `app::settings_page::search` (Settings ▸ Search).
`app::explorer::preview_pane`: an item inside another folder gives that folder as its location.
Keys `SearchWholePc` (F3), `OpenSearchSettings`; palette "Search the whole PC", "Open search
settings"; strings `strings::search::{index_line, status_whole_pc, nothing_found_whole_pc,
WHOLE_PC_*, settings::*}`.

Searching inside files (Phase 5 task 6): `core::search::inside` (pure): `find` (`Finder::feed(text,
Join)` until every `content:` word has turned up, case and accents as in names, phrases across
spaces and line breaks; `Snippet { text, hits }` = the line holding the most words, cut around the
first), `kinds` (`read_as(name)` → Text / Office / Pdf, `None` for kinds known to hold no text,
never opened), `run` (`run(ReadJob, Files, stop, send)`: a feeding thread (`Files::Walk`, or
`Files::Listed` from the index), reading threads, snapshots as the walk's with `Snapshot::inside` =
`Inside { looked, total, skipped, newest_only }`; the reader is passed in as `Look`), `seen` (`Seen`:
what each file gave for these words, used again while its size and date are the same; also where
the list gets its snippets), `message` (`PdfRequest` / `PdfReply`). `core::search::walk::visit` +
`Visitor` (the walk itself, shared by name and content searches).
`core::search::index::answer::{whole_to_read, below_to_read}` (readable files newest first, at most
`MAX_TO_READ`; below a folder `None` past that, so the walk reads them all). `formats::content`:
`text` (streamed, UTF-8 / UTF-16 / Windows-1252, binary files left at once), `office` (zip + XML:
Word, Excel, PowerPoint, OpenDocument), `pdf` (`lopdf` takes it apart; `fonts` = codes and widths,
`layout` = scraps into words and lines), all handing pieces to a `Taker`; try one file with
`cargo run -p shile-formats --example read_inside -- <file>`. `platform::pdf_helper` (`look`,
`PdfHelpers`: a pool of `shile.exe --pdf-host` processes; `host::run`, 1 GB memory limit).
`app::inside_files` (`look` picks the reader, size and time limits, never opens online-only files;
`look_in_pdf` for the helper). `app::explorer::searching_inside` (`run`, `list_row_height`,
`snippet`, `inside_status`, `with_snippet`). `Cargo.toml`: `core` and `formats` are optimised in dev
builds too.

Often-opened first (Phase 5 task 7): `core::search::opened` (`Opened`: path, weight, time; `open`,
`weights`, `clear`; kept in `%APPDATA%\Shile\opened.json`), `core::search::order` (`ResultOrder` =
sort order + `OpenedMost`, what the search jobs' `order` closures return; `sort` moved here from
`walk`). `index::answer` goes on past its cap for items `OpenedMost` knows. `app::opened` (kept file;
`visited` from `show_current`, `opened_file` from `open_file`, `most`, `count`, `clear`);
`ExplorerView::result_order` decides whether it applies. Setting `forget_opened`.

Batch rename (Phase 6 task 1): `core::batch_rename` (pure: `Rules::new_names`, `Batch::problems`
against the `Taken` names of the items' folders). `core::file_ops::rename_many` (plans
`Request::RenameMany`: names the items take from each other put in a workable order, anything else
taken refused; `Blocked::FolderRenamed`), `core::file_ops::swap` (names going round in a circle,
through a temporary name, whole or put back; found in any plan `run` gets, so undo and redo too).
`platform::file_ops::shell`: lines of three or more renames. `app::explorer::batch_rename` (the
card: `rename_several` opens it, `read_names` on a helper thread, `Standing` = what the bottom line
says and whether Rename works; `draw`). `ExplorerView::start_rename` picks the card or the field;
`select_once_listed` (from paste) selects the renamed items. `strings::batch_rename`,
`BATCH_RENAME_*` sizes, and `CARD_*` ones shared with the compress card, as are the parts in
`explorer::card_parts` (strips, fields, drop-downs, list rows). The `regex` crate (already in the build) is now used by `core`.

Archives as folders (Phase 6 task 2a): a place inside one is an ordinary `Location` going on past the
archive's name (`C:\d.zip\Photos`). `core::archive` (pure: `Kind::of` by ending, `split` = archive +
place inside, passing over known real folders; `tree::Tree::build` gives every item one safe,
Windows-valid place, `placed()` in the archive's own order, **for extracting to use too**).
`formats::archive` (`list(path, Packing, go_on)`: `zipped`, `sevenz`, `tarball`; reads only).
`app::archives` (`inside` a folder, `is_packed` an item, `outside`, `opens_at`, `facts`, all without
the disk; `browse::BrowseFs` = `WindowsFs` + archives, used by the loader, inline folders, columns,
breadcrumb menus and searches; the last 4 archives remembered). `app::explorer::archive_place` (the
strip; `refuse_change`, `refuse_item_change`, `refuse_item_use`). `platform::time::from_local`.
Crates: `zip`, `tar`, `flate2`, `sevenz-rust2`.

Extracting (Phase 6 task 2b-1): `core::archive::picking` (`pick`: which items, and each one's place).
`formats::archive::unpack` (hands files over piece by piece to a `Receiver`; writes nothing itself;
test archives in `samples/`, password "secret"). `platform::file_ops::staging::Staging` (the
temporary folder in the destination; takes away only what it made; `clear_all` on quit).
`app::archives::extract` (`Job` → `get_ready` → `unpack`) and `app::archives::password` (in memory
only). `file_ops::perform_after` + `operations::Before`: work done at an operation's turn, on its
card, before it's planned. Then `Request::Extract` moves the items in (`core::file_ops::unpacked`:
recorded as new items, so undo recycles them and redo restores them). `app::explorer::extracting`
(button, menu, showing what arrived) and `app::explorer::password_question`.

Taking items straight out (Phase 6 task 2b-2): `platform::file_ops::shelf::Shelf` (this run's folder in
`%APPDATA%\Shile\unpacked`, one numbered folder per taking out, a held-open file saying it's in use;
`clear_leftovers` at start). `Staging::settle` takes Windows' "written to" mark (the archive attribute)
off each finished file, so one that has it again is someone's work and is never cleared.
`app::archives::take_out` (`find` → already out, or `Unpacking::unpack`; kept until `close`, which
`operations::controls::stop_all` calls; `is_passing` = a path in there). `operations::run_alone` (a card,
no engine, no drive queue). `app::explorer::taking_out` (open, Ctrl+C, drag, password).
`drag_drop::outgoing::Dragged` (files, or items still being unpacked; `Effects::COPY_ONLY`).
`core::archive::is_program`.

Making an archive (Phase 6 task 2c): `core::archive::packing` (pure: the name and whether it's free,
where it goes, `gather`: everything that goes in, links left out and counted).
`formats::archive::pack` writes zip, 7z and tar.gz from contents it's given (`Giver`); it opens no
file. `app::archives::compress` (`Job` → `make`, on a helper thread, in a `Staging` folder beside
where the archive goes), run by the same `Before` as extracting (its `total` may come later). Then
`Request::Compress` moves the finished file in as a new item. `app::explorer::compressing` (the card,
its names and sizes read on a helper thread) and its `draw`; `strings::compress`, `COMPRESS_*` sizes.

Looking into archives (Phase 6 task 2d): `core::archive::outline` (an archive as one indented list).
`app::archives::look`, each giving up after 4 s: `contents` (the outline; not remembered, so moving past
archives doesn't push out the ones you're in), `read_start` (a packed file's start, in memory only) and
`take` (a read-only copy on the shelf that goes with its `Look`). `app::previews::packed` picks between
them, on a preview thread of its own (`Subject::Archive`, `Subject::Packed`; `Preview::TakenOut` = go on
with the copy as with any file). `preview_handlers::shows` (can Windows show this type at all).
`app::explorer::archive_contents` draws the list. `Tracker::until` stops work at a set time.

Colour tags (Phase 6 task 3): `core::tags` (pure: `Tag`, the six colours and their names; `TagSet`;
`Tags`, the items by path, kept in `%APPDATA%\Shile\tags.json`) and `core::tags::following`
(`Tags::follow` takes the engine's `Change` records after every change, undo and redo, called in
`app::file_ops` just before the views are told; `Tags::checked` takes in what a look on the disk
found). `platform::file_ids` (a file's number on its NTFS / ReFS drive, and finding a file by it;
opens for attributes only, on the S5 fence's list). `app::tags` (kept file; putting tags on and off;
looks for items off the window's thread: 5 s after start, when names change in a folder on screen
(`explorer::live`), when a tag is shown; network items only in the last case, S7).
`Place::Tagged(Tag)` is a place like Home: `explorer::tagged` (its rows are ordinary entries with
their folder's full path in `Entry::within`, as whole-PC results have). What acts on the list's items
asks `ExplorerView::shows_list`; what needs the folder itself asks `shows_folder`; a Folder column
shows while `spans_folders`. `explorer::tagging` (toolbar button, its rows, Alt+1 to 6 and Alt+0),
`context_menu::own` (Tag ▸), `sidebar::tags` (the TAGS section, `sidebar_layout::Section::Tags`),
`ui::components::{tag_dot, tag_dots}`, `MenuItem::dot`, `palette::tag`, `strings::tags`.

Collection tray (Phase 6 task 4): `core::tray` (pure: the gathered items by path, kept in
`%APPDATA%\Shile\tray.json`; what copying, moving and recycling take along; `Tray::follow` takes the
engine's `Change` records, beside `tags::follow`; `Tray::after_move` takes out what the tray's own move
moved). `app::tray` (kept file, shared by every window; runs the copy, move or recycle through
`file_ops` and sees it through even if the tab closes; nothing else may start with the items while they're
leaving). `explorer::tray` (toolbar button, keys, the "⋯" row) and `explorer::tray::shelf` (the shelf
under the list, in every folder view, so "here" is always that side's folder). `explorer::name_marks`
(what follows a name in every layout: tags' dots, the tray mark). `drag_drop::zones::Target::Tray` (a drop on
the shelf gathers). `context_menu::own` (Add to tray / Take out of tray), `strings::tray`.
`operations::cards` sit above the shelf. `file_ops::paths::rebased` is shared with the tags.

Comparing two folders (Phase 6 task 6): `core::compare` (reads only, through `Fs`): `pair` lines up two lists by
name, `sort` orders the rows, `look_inside` compares two folders at any depth (helper thread, stop flag), `copy_of`
and `Inside::copies` say what's missing or older and where a copy would go, `can_compare` refuses a folder with itself
or one inside it, `opposite` says where the other side goes along to. `core::compare::lines`: what both lists show
(`line_up` applies the order, show switches, both filters and "hide matching" to the pairs and counts them; `side` gives
one side's rows and gaps). A gap is a *line without a row* (`grouping::Arrangement::with_gaps`, `Line::Gap`), so the
selection, keys and file actions can't reach it. `app::compare`: `Comparison`, one per window, observes its two views and
hands each what the other holds; `looking` (inside folders, helper thread), `scrolling` (both lists at the same place),
`strip`. `explorer::comparing`: a view's side of it (works its own rows out from `Shared`; labels, gaps). Views never call
the comparison: it reads `side_facts` when they change. `shell::comparing` starts and ends it and places the strip.
`strings::compare`, `palette::compare_labels`. Copying across (6c): `core::compare::across` says what goes
(`missing_and_newer`, or `chosen` for the selection; `None` while a folder concerned isn't looked into), from the lines
shown; `app::compare::copying` runs it as `Request::CopyEach` (`core::file_ops::copy_each`: a destination folder per item,
one operation, one undo). `paths::common` finds the folder holding several.

Checking copies (Phase 6 task 7): `core::file_ops::verify` (after a run: each copied file compared byte for byte
with its original, folders at any depth; only reads; `Checked`, `Problem`, `Mismatch`; the `Contents` trait opens
files; tests in `verify_tests.rs`). `platform::file_ops::contents` (`DiskContents`: the copy is read past Windows'
memory, `FILE_FLAG_NO_BUFFERING`). `Engine::run` does it on the run's own thread when asked, before it answers;
`Progress::checking` / `check_file` / `check_in_file` start the card's counts again (`Tracker`).
`app::operations::checking` adds the result to a finished card, with "Copy it again"; `Retry::wrong` tells the "name
already exists" question which copies are known to be wrong (`file_ops::asking_about`). `strings::checking`;
`Settings::check_copies`.

Custom shortcuts (Phase 6 task 8): `core::shortcuts` (`CustomKeys`, the changed commands only, kept as
`Settings::shortcuts`; `resolve` says which keys every `Command` has: fixed ones first, then the user's, then Shile's
own, so a key runs one command whatever the file says; `give`, `take_away`, `reset`) and `shortcuts::key` (one written
form per key, `forms` for Shift+digit's other names, `check` / `Refusal`, `hear` for a key being chosen). `app::custom_keys`
binds everything at start-up and after a change (gpui-component's own bindings kept), names commands for the settings
file (`id`: **never rename an action that has a key**), and keeps text fields safe from a moved key (`bound`).
`settings_page::key_capture` hears every press while a key is chosen; `settings_page::shortcuts` draws the rows
(`ui::components::key_button`). Text that names a changeable key never has it written in: `shortcut_list::hint` / `tip`.

Phase 6 sweep (task 9): `core::same_time` (`is_later`: when two dates really differ; used by `compare`,
`file_ops::verify` and the "name already exists" question). `file_ops::paths::inside_any` (is a path inside one of many
folders, quickly; was batch rename's). `archives::browse` keeps `Facts` of every archive read, contents of the last four.

One running Shile (Phase 7 task 1): `core::launch` (`Request`: the command line's paths, and the text a second Shile
hands over; `OpenOutside`, the setting; `instance_name`, one per data folder and for administrator),
`platform::single_instance` (`claim`: a named mutex and a hidden message window; `stop_listening` once the last window
closed), `app::launch` (`start` before anything is read; `Launch::begin` opens what's asked, looked up on a helper
thread). `app::windows` gained `front`, `activate`, `open_showing`; `Shell` gained `open_from_outside` and
`Opening::Showing`.

Replace Explorer (Phase 7 task 2): `core::replace_explorer` (which registry values, the record of what was there,
`turn_on`, `turn_off`, `settle` at start-up; on the `Registry` trait, tests on a pretend one), `platform::registry`
(`CurrentUser`: **the only registry writer**, fenced; its tests use a private registry file, never the user's),
`app::replace_explorer` (the setting: Windows first, then the settings file). `platform::show_in_folder` (which item
another app wants selected; `stand_in` answers as a folder window for up to 2 s), used by `app::launch` when the command
line has `--from-windows`; `core::launch::Request::select` passes the item on. `explorer::elsewhere` (a folder in a
terminal or in File Explorer), `shell::from_outside` (folders asked for from outside).

Taskbar button's menu (Phase 7 task 3): `core::jump_list` (`Folders::fitted`: which favorites and recent folders fit,
without those taken out; each one's command line), `platform::jump_list` (`set`: hands the list to Windows; never looks
at the folders), `app::jump_list` (makes it again 1 s after favorites, recent folders or known folders change).
`core::launch::How` says what a request wants (open, new window, select); `--new-window` on the command line.
`Favorite::off_taskbar` marks one taken out of the menu. `explorer::visited` notes a folder the user opened (recent
folders, searches); whoever opens a new tab or window for the user calls it. `assets/shile.rc` also holds the program's
name and version.

Cloud folders (Phase 7 task 4): `core::cloud` (`CloudStatus`; `shown`: what a folder may claim), `Attributes::cloud` and
`Attributes::online_only` (every listing fills them in; **check `online_only` before reading anything unasked**),
`platform::cloud` (`Seen`: Windows tells the thread about cloud items while it lists; `status`), `explorer::cloud_sign`
(the sign). `file_start::picture_is_here` guards icons and thumbnails, `IconKey::for_entry` and `FileStamp::online_only`
make a file get its own ones once it's downloaded. `platform/tests/support/pretend_cloud.rs` makes a **real cloud drive
in a scratch folder that writes down every download**: `platform::cloud`'s tests use it, and by hand
`cargo run -p shile-platform --example cloud_folder -- <empty folder>` (a file called `stop` beside it ends it).

Network folders (Phase 7 task 5): `platform::connections` (`remembered` network drives, `connect_if_needed`: called by
every listing, acts only on a letter not in use that Windows remembers; `sign_in`: Windows' own window),
`FsError::NeedsSignIn`, `Drive::share` and `Drive::connected`, `explorer::signing_in` (the button),
`explorer::list_message` (what an empty list says, moved out of `file_list`), `strings::network`. A source fence keeps
connecting and sign-in to these places.

Installer and portable version (Phase 7 task 6): `installer/` holds `package.ps1` (builds and makes both, in `target\dist`;
`-Trial` makes a separate "Shile Trial" from a debug build, for trying the installer), `shile.iss` (the Inno Setup
script), `side.png` and the portable folder's text. `core::data_folder` (`app_data_dir`, moved out of `json_store`: the
one place that decides where Shile's files are), `app::uninstall` (`shile.exe --before-uninstall`: folders back to
Explorer, the taskbar button's menu removed; exit code 0 = may be removed), `core::launch::running_name` and
`platform::single_instance::show_running` (how the installer sees that Shile is open; **`shile.iss` makes the same name**).
**A new file Shile keeps in its data folder must be added to `RemoveData` in `shile.iss`** unless it's a `.json`.
Licences and privacy of the packages (task 8): `installer/licences.ps1` writes `Licences.txt` (Shile's own `LICENSE` and the
texts of every library, font, icon and grammar inside; it stops if one is missing), which goes beside `shile.exe`.
`package.ps1` shortens the folder names Rust writes into programs, and refuses a `shile.exe` that still names the
user's folder or the project's. **Only hand out what `package.ps1` makes**: an ordinary build has the user's name in it.

Updates (Phase 7 task 7): `core::update` (`Version`, `Release::read` of GitHub's answer, `Source`: every address is made
there), `core::whats_new` (`CHANGELOG.md`, built into the program, and a newer version's text, as plain lines),
`platform::web` (`fetch`: the only network code), `platform::update_file` (the installer in `update` in the data folder:
checked, held, started), `app::updates` (the steps and their state), `settings_page::about`, `strings::updates`. Source
fences keep the network and each step to these places. `shile.iss` with `/SHILEUPDATE=yes` waits for Shile to close and
opens the new one. **Publishing a version**: raise the version in `Cargo.toml`, add its part to `CHANGELOG.md` (a test and
`package.ps1` insist), send `main`'s files to `public` (Phase 7 task 8), then run "Make a version" on GitHub
(`.github/workflows/version.yml`): the tests, `installer\package.ps1` on a clean computer, and a **draft** release tagged
`v1.2.3` with the installer (GitHub names it `Shile.1.2.3.Setup.exe`, which Shile looks for), the portable version and
"What's new in 1.2.3.md" as its text. Try that installer; publish the draft only when the owner says so at that moment.
`package.ps1` also works on this PC, to try things. To try
updates: a debug build with `SHILE_PRETEND_UPDATES=http://127.0.0.1:<port>` asks that address for `/newest`.

Phase 7 sweep: `file_ops::{is_busy, observe_busy, stepping}` (an undo or redo has a `Tracker`, which `stop_all` stops
and waits for), `shell::opening` (which tabs a window opens with), `shell::palette_opening`, `jump_list::opened_since`.

### 5.2 Threading model

- **UI thread**: draws and handles input only, and never waits on disk or network.
- **Listing workers**: one job per folder view. Each job streams entries in batches, tagged with a
  generation number, and the view drops batches whose generation is out of date.
- **Watcher thread**: one I/O completion port for all watched local folders, plus a separate one
  for network folders so a slow server can't hold up local folders. Changes are applied
  incrementally. If the change buffer overflows, the folder is re-listed.
- **Icon/thumbnail workers**: a priority queue where visible rows come first (newest asked first),
  with a memory LRU cache. Thumbnails come from the thumbnail helper process (§5.5); no disk cache
  of Shile's own, since Windows' thumbnail cache already keeps them between runs (§10).
- **File-operation queue**: one queue per destination drive for copies and moves; anything
  touching the same items waits for the earlier one. Each run gets its own thread (planning and
  merging stay on the one worker); can be paused, cancelled and undone, with progress shown in the
  operations panel. Measuring a copy's size runs on a helper thread beside it.
- **Shell host process** (§5.5).

### 5.3 Rendering rules

- Lists are virtualized: only the visible rows exist.
- `render` never touches the system and never copies big lists. Shared lists use `Arc<[T]>`.
- To decide whether to redraw, compare revision counters, not copies of the state.

### 5.4 The `Fs` trait and the fake file system

All file logic in `core` goes through an `Fs` trait. Tests use an in-memory fake that can simulate:
- slow folders
- access denied
- files that are in use
- names that already exist
- full disks
- network drops

This is how the safety rules are tested thousands of times without touching real files.

### 5.5 Shell extension isolation

The full Windows right-click menu (third-party entries like 7-Zip and VS Code) is read, shown and
invoked in a separate helper process (`shile.exe --shell-host`), with Shile's own entries at its
top (owner, 2026-12-03: the full menu straight away, no "More options"). A crash or hang there
only kills the helper (a helper silent for 10 s is stopped), and a warm spare is kept ready. Each
helper shows one menu, then stays only while windows its entry opened (Properties) need it.
Entries Shile can do itself (open, cut, copy, paste, delete, rename, new folder) are
handed back and done by Shile, with undo; entries that repeat one of Shile's own (Copy as path)
are left out. Built in Phase 3 task 10a.

**Thumbnails** work the same way (Phase 4 task 1): Windows' thumbnail makers are add-ons too, so
they're asked from a second helper, `shile.exe --thumb-host`, which sends back plain pixels. One
that crashes, hangs (15 s) or garbles its answers is dropped; its files are tried again one at a
time, and a file that takes two helpers down gets no thumbnail.

**Previewers** (preview handlers, Phase 4 task 4: PDF, Office, fonts…) run in a third helper,
`shile.exe --preview-host`, whose box windows sit **inside** Shile's window over the preview pane,
live (scrollable), as Explorer's own preview pane does with Windows' preview process. A file is
opened while its box is still parked in the helper's hidden window, so a slow previewer never
holds Shile's window up; once placed, the helper is pinged every 3 s and stopped if silent for
6 s (Windows links the input of a window and its child windows). A file open when the helper is
lost twice, or one the previewer refuses, falls back to the thumbnail or icon.

**PDFs searched with `content:`** (Phase 5 task 6) are taken apart in a fourth kind of helper,
`shile.exe --pdf-host` (one per reading thread, kept 30 s for the next file): no add-ons there, but
a big library reading files from anywhere. It may use 1 GB of memory at most and is stopped after
15 s on one file; that file is counted as "couldn't be read" and the search goes on.

### 5.6 Performance targets (measured in Phase 0, checked at each phase)

| Scenario | Target |
|----------|--------|
| Cold start to a usable window | < 300 ms |
| Open a local folder, first rows visible | < 50 ms |
| Folder with 100,000 files: first rows visible / fully sorted | < 100 ms / < 1 s, with scrolling smooth throughout |
| Typing in the filter box (10k items) | updates every keystroke, no visible lag |
| Unreachable network share | UI stays fully usable; the pane shows "connecting…" |
| Idle CPU | ~0 % |
| Idle memory | < 150 MB with a few tabs |

---

## 6. Feature catalogue

Based on the research in [RESEARCH.md](RESEARCH.md). **P** is the phase it lands in (§8).

### Navigation & layout
| Feature | P |
|---------|---|
| Address bar with breadcrumbs (click a segment, dropdown of sibling folders, type or paste a path) | 1 |
| Back / forward / up, history dropdown, mouse back/forward buttons, touchpad swipe | 1 |
| Sidebar: Home, Favorites, This PC (drives with free-space bars), Network, folder tree | 1 |
| Home page: favorites, recent files, drives | 2 |
| **Tabs** (reorder, pin, duplicate, reopen closed tab, drag out into a new window) | 2 |
| **Split view / dual pane** (vertical or horizontal) | 2 |
| Sessions: reopen last tabs on start; **named workspaces** (saved tab sets) | 2 |
| **Start folder** (owner request): choose where Shile opens at start (home folder, a chosen folder, or last tabs) in settings | 2 |
| **Tree follows the current folder** (owner request): setting to turn on/off the sidebar tree opening by itself as you browse (task 19's reveal) | 2 |
| Favorites: drag to add, reorder, rename without renaming the folder | 2 |
| **Sidebar layout** (owner request): reorder the sections (e.g. Drives first), hide single items or whole sections, bring them back from settings | 2 |
| Per-folder memory of view, sort and column widths | 2 |
| Single-window mode (new folders open as tabs in the existing window) | 7 |

### Views
| Feature | P |
|---------|---|
| **Details view**: resizable/reorderable columns, sort by multiple columns, relative dates ("2 h ago") | 1 |
| Hidden files / file extensions toggles | 1 |
| Sort button with a menu of every sort key and direction; optional Date created, Extension and Attributes columns | 2 |
| Group by (type, date, size), collapsible groups | 4 |
| **Icons/grid view** with thumbnails, any size (Ctrl+wheel) | 4 |
| **Column (Miller) view** | 4 |
| Expand folders inline in details view (tree list) | 4 |
| Folder sizes shown in the size column (background, cached, can be turned off) | 4 |
| Colour-coded / dimmed rows (alternating rows, dimmed inactive pane) | 2 |

### Preview
| Feature | P |
|---------|---|
| **Preview pane** (resizable): images incl. SVG, text and code with highlighting, Markdown, PDF, Office, audio/video still frame, archives (contents list), folder summary | 4 |
| **Quick Look** with Space (full-window preview, arrow keys move to the next file) | 4 |
| Properties panel (Alt+Enter): size, where a folder's space goes, dates, attributes, SHA-256, "unblock" downloaded file; button to open Windows' own dialog | 4 |

### File operations
| Feature | P |
|---------|---|
| Copy, cut, paste, rename (F2, inline), new folder, new file, delete to Recycle Bin, Shift+Del permanent delete with confirmation | 3 |
| Clipboard and drag-drop that work both ways with Explorer and other apps | 3 |
| Conflict dialog: replace / skip / keep both / compare (size, date, thumbnail) | 3 |
| **Operation queue** with progress, speed, pause, cancel; queued per drive | 3 |
| **Undo / redo** (Ctrl+Z / Ctrl+Y) of copy, move, rename, create, delete | 3 |
| Right-drag / Alt-drop menu: copy / move / create shortcut | 3 |
| "Move to new folder", "Copy path", "Open in terminal", "Open with…" | 3 |
| **Batch rename** with live preview: find/replace, regex, numbering, case, dates, extension | 6 |
| Archives: browse zip/7z/tar like folders, extract, compress | 6 |
| Recycle Bin view: restore, empty | 3 |
| Compare two folders (in split view) | 6 |
| Collection tray: gather files from several folders, then act on all of them | 6 |
| Verify after copy (optional checksum) | 6 |

### Search
| Feature | P |
|---------|---|
| **Filter as you type** in the current folder (fuzzy) | 1 |
| Type-ahead: start typing to jump to a matching name | 1 |
| Recursive search in subfolders, streaming results, filters (type, size, date) | 5 |
| Content search (text, PDF, Office) | 5 |
| Whole-PC instant search through a name index built in the background without admin (opt-in) | 5 |
| Building that index in seconds from the NTFS MFT (opt-in admin service) | 8 |
| Frequently opened items rank higher | 5 |

### Organisation
| Feature | P |
|---------|---|
| **Colour tags** (stored by the app, not inside the files; survive renames where possible) | 6 |
| Pinned / starred folders (favorites) | 2 |

### Productivity
| Feature | P |
|---------|---|
| **Command palette** (Ctrl+Shift+P): every command, searchable | 2 |
| Keyboard-first design: every action has a shortcut; **custom keybindings** | 2 / 6 |
| Custom right-click menu, with "More options" showing the full Windows menu (isolated) | 3 |
| Open terminal here (Windows Terminal / PowerShell / cmd) | 3 |

### Look & feel
| Feature | P |
|---------|---|
| **Shile's own distinct visual style** (owner decision): its own look rather than imitating Windows 11, but still keeping Windows conventions for shortcuts and behaviour. The direction is chosen in Phase 0 from visual mockups and recorded in §10 | 0 → 1+ |
| Light / dark / follow system, accent colour; Mica/Acrylic backdrop on Windows 11, solid fallback on Windows 10 | 2 |
| UI scale (80–150 %) on top of Windows scaling | 2 |
| Row density: Compact / Standard / Comfortable, in the toolbar's View menu | 2 |
| Smooth, subtle animations that can be turned off (respect Windows' "reduce animations" setting) | 1+ |

### System integration
| Feature | P |
|---------|---|
| Drives: eject, free-space bars, removable drive detection | 3 |
| Network shares and mapped drives (never freeze the UI) | 1 / 7 |
| OneDrive / cloud placeholders: show status, don't trigger downloads by browsing | 7 |
| **Replace Explorer as the default** (owner wants this): Win+E, "Open folder" from other apps and folder shortcuts open Shile. It's a setting, current-user only, fully reverted when turned off (S6), with Explorer always one click away | 7 |
| Taskbar jump list (recent/pinned folders) | 7 |
| Keep running in the background (icon by the clock) and start with Windows: two switches, both off by default | Quiet index |
| Installer + portable mode, update check on request only | 7 |

### Speed extras (opt-in, last)
| Feature | P |
|---------|---|
| Fast Recycle Bin (rename into `$Recycle.Bin` when provably safe) | 8 |
| Parallel copy of many small files between SSDs | 8 |
| Catching up from Windows' change journal instead of reading the drives again at every start | Quiet index |
| NTFS MFT index service for whole-PC search (only if the journal can't be read without administrator rights) | 8 |

### Deliberately **not** included
These keep the app from becoming a "geek" file manager. Any of them can be revisited if the owner
asks.

- FTP / SFTP / WebDAV / cloud-API clients
- Scripting language, macros, plugin system
- Button bars, custom toolbar editors, Total Commander-style function-key rows
- Built-in text editor, image editor or media player (preview only)
- Disk partitioning / formatting tools beyond Windows' own dialog
- AI features, online accounts, telemetry

---

## 7. How quality is assured (the owner can't read the code)

1. **Strict compiler and lints.** Warnings are treated as errors in CI-style local checks. No
   `unwrap` in app code, every `unsafe` block carries a written justification, and errors may not
   be silently ignored.
2. **Automated tests on the fake file system** for all file logic, including every safety rule in
   §3. They are run before every commit.
3. **UI tests** using GPUI's test harness for key flows (navigate, select, rename, undo).
4. **Real-disk tests** in a temporary folder for platform code (copy, recycle, watch).
5. **Owner testing in a sandbox folder.** Each phase ships with a short plain-English checklist of
   things to try. New file-operation features are only used on real files after they have passed in
   the sandbox.
6. **Independent review** of risky changes (anything that writes, moves or deletes files) with
   `/code-review` before they're declared done.
7. **Version control.** Git, with one commit per finished task and a tag per phase, so any bad
   change can be rolled back.
8. **Crash log.** Panics, errors and warnings are written to `%APPDATA%\Shile\shile.log` (S10;
   §10, 2026-12-05), so the owner can send it when something goes wrong.

---

## 8. Roadmap

Each phase ends with something the owner can run and test. Phases 1–2 are **read-only**: the app
cannot change any file, so it is safe to use daily from the start.

### Phase 0 — Foundations
- Set up the owner's PC: Rust toolchain, Visual Studio Build Tools (C++ workload), Git. Claude
  walks the owner through this step by step.
- `git init`, workspace skeleton, lints, pinned toolchain, a test command, logging.
- **Spike:** a GPUI window showing a virtualized list of 100,000 fake rows. Measure startup and
  scrolling against the targets in §5.6.
- **Decide** which GPUI version to pin, and whether a matching `gpui-component` release exists.
  Record the decision in §10.
- The `Fs` trait and fake file system skeleton.
- **Exit:** the owner runs the spike exe and it opens instantly and scrolls smoothly.

### Phase 1 — Read-only browser
- Background listing, details view, sorting, breadcrumbs, back/forward/up, sidebar with drives and
  a folder tree, file icons, live updates via folder watching, open files with their default app,
  filter-as-you-type, type-ahead, hidden-files toggle, network folders that never freeze the app.
- **Exit:** the owner can browse their whole PC faster than Explorer, with no freezes.

### Phase 2 — Tabs, panes and comfort
- Tabs, split view, sessions and workspaces, favorites, home page, per-folder view memory,
  command palette, default shortcuts, themes, accent colour, UI scale, settings page.
- **Exit:** comfortable to use as a daily browser (still read-only).

### Phase 3 — File operations (safety-critical)
- Copy/move/rename/new/delete through `IFileOperation`, clipboard and drag-drop with Explorer,
  conflict dialog, operation queue with progress, undo/redo, Recycle Bin view, the full Windows
  right-click menu (run in the isolated helper, §5.5) with Shile's own items added to it,
  open-in-terminal, drive eject.
- The app's own context menu gets **"Add to favorites" / "Remove from favorites"** (on a folder,
  and on empty space for the folder shown). Owner (2026-12-03): that is how favoriting should be
  done; the toolbar star, Ctrl+D and dragging stay until then, and get reviewed with the owner
  once the menu exists.
- Decide with the owner whether cut, copy, rename and delete (and move-to) get **toolbar
  buttons** or stay in the right-click menu and shortcuts (owner, 2026-12-03); mockups first.
- All of §3 is tested automatically; independent review; sandbox checklist.
- **Exit:** the owner can do all everyday file work in it.

### Phase 4 — Views and preview
- Icon/grid view with a thumbnail cache, column view, inline tree in details view, grouping,
  folder sizes, preview pane, Quick Look, Properties panel. Layout (Details / Icons / Columns),
  grouping and "expand folders in the list" are switched from the toolbar's View menu (Phase 2
  task 13).

### Phase 5 — Search
- One search box reaching this folder, its subfolders or the whole PC; streaming results with
  filters (typed and as buttons), content search (Shile's own readers), frequency ranking, and
  the **whole-PC name index built without admin rights** (opt-in; moved here from Phase 8 on
  2026-12-06 after studying Arke, §10). Task list in §12.

### Phase 6 — Power features
- Batch rename, archives (browse/extract/create), colour tags, folder compare, collection tray,
  verify-after-copy, custom keybindings.

### Phase 7 — Integration and release
- Optional default-file-manager mode, single-window mode, jump list, cloud placeholder handling,
  network polish, installer + portable build, update check on request.

### Phase 8 — Speed extras (opt-in)
- Fast Recycle Bin, parallel small-file copy, MFT index service (an admin-installed helper
  that builds the Phase 5 index in seconds and catches changes made while Shile was closed;
  installing a service writes under HKLM, so S6 needs the owner's decision first). Each one goes
  behind its own setting with strict eligibility checks and its own tests.

---

## 9. How sessions work

1. Read `CLAUDE.md`, this plan, and the **Status** section below.
2. Pick the next unchecked task in the current phase. If anything is unclear, ask the owner one
   focused question.
3. Do the work, keeping tests passing. Commit when the task is done (if the owner has agreed to
   commits for the session).
4. Update **Status**: tick the task, add a dated log line, and note any new decisions in §10.
5. Tell the owner, in plain language, what changed and what to test.

---

## 10. Decisions log

| Date | Decision |
|------|----------|
| 2026-12-02 | Build from scratch in Rust + GPUI + `windows` crate, inspired by Arke but not forked (AGPL). |
| 2026-12-02 | Claude writes all code; the owner tests and decides. Safety rules in §3 are binding. |
| 2026-12-02 | Scope: "everything people love" from Files, File Pilot, OneCommander, Arke, Dolphin and Explorer; geek-tool features excluded (§6). |
| 2026-12-02 | Name: **Shile** (exe `shile.exe`, data in `%APPDATA%\Shile`). |
| 2026-12-02 | Supports **Windows 10 and 11** equally; features missing on 10 fall back gracefully. |
| 2026-12-02 | **Distinct visual style**, not a Windows 11 imitation; direction picked from mockups in Phase 0. |
| 2026-12-02 | Shile should be able to **replace Explorer as the default** (opt-in setting, Phase 7). |
| 2026-12-02 | Code backed up to a **private GitHub repo** (set up in Phase 0, with the owner's go-ahead at that moment). |
| 2026-12-02 | Pinned **GPUI `gpui-pre` =0.3.15** (snapshot of zed@a36d485) + **gpui-component =0.12.0**, which is built against exactly that snapshot. Rust **1.100.1** pinned in `rust-toolchain.toml`. Build tools: VS Build Tools 2019 (C++), which works. |
| 2026-12-02 | **Look chosen: "Graphite Crisp"** (mockup A2 with rounded window corners): browser-style top tabs, flat and compact, Light/Dark/System theme, six accent presets with light/dark shades, Inter + JetBrains Mono. Full spec in [DESIGN.md](DESIGN.md). |
| 2026-12-02 | Light-mode `faint` darkened `#6b707a` → `#656a74`: the original was 4.17:1 on the title bar and 4.28:1 on fields, below the 4.5:1 DESIGN.md promises. A test now checks every text/background pair. |
| 2026-12-02 | Settings are read on a helper thread started at launch, overlapping GPUI's start-up; the UI thread only waits for it before the first window exists. A file the app can't read (or back up) is never overwritten that session. |
| 2026-12-02 | Window frame: keep Windows' native frame and hide only its caption (GPUI's `appears_transparent`), so resizing, Aero Snap, the shadow and the snap-layout flyout stay native. Windows 11 gets DWM rounded corners and a `frame`-coloured outline; **Windows 10 gets square corners** (self-drawn corners would need a frameless window and lose those native behaviours). |
| 2026-12-02 | In the title bar, mouse-blocking (`.occlude()`) goes on the container around buttons, never the button itself: a gpui-component popover wraps its trigger and must still receive the click. |
| 2026-12-02 | File names are stored as `String`; the very rare names that aren't valid Unicode show with a replacement character (and won't open). Revisit before Phase 3 (file operations) by keeping the original name alongside. |
| 2026-12-02 | The file list is Shile's own virtual list (GPUI `uniform_list`), not gpui-component's DataTable, which allows only one selected row. Selection rules live in `core::selection` and are tested. |
| 2026-12-02 | Dates: "Just now / N min ago / N h ago / Today, 14:32 / Yesterday, 09:10 / 12 Mar, 14:32 / 12 Mar 2023", 24-hour clock for now (a format setting can come with the settings page). Backspace goes Back (Explorer's behaviour); Alt+Up goes up. |
| 2026-12-02 | Enter / double-click opens only the focused item, even with several selected (opening many files at once can come later behind a confirmation). |
| 2026-12-02 | Live updates use `ReadDirectoryChangesW` (the plain one, non-recursive, 64 KB buffer); the "Ex" variant's extra details aren't needed because changed items are re-read anyway. Changes are gathered for 100 ms, then merged in the background. Drives not yet known to the sidebar count as network drives for watching, so an asleep mapped drive can't hold up local folders. Sorting while a merge runs re-reads the folder instead, so no change is lost. |
| 2026-12-02 | Filter box = the toolbar's search field (Ctrl+F / Ctrl+E). Filtering keeps the sort order (the list thins out rather than reordering by match quality). Enter goes to the list (selects the first match), Esc clears the text, Esc again (or Esc in the list) returns / clears. Opening another folder clears the filter; F5 keeps it. Items hidden by the filter drop out of the selection. Typing letters in the list is Explorer's type-ahead (1 s pause starts a new search; same letter repeated steps through). Backspace in an empty path or filter box no longer also goes Back. Filtering runs on the UI thread (pure CPU, ~1 ms per 10k names); move it to a worker if 100k-item folders ever feel slow. |
| 2026-12-02 | Hidden items: Explorer's two levels kept as two independent switches, "Hidden items" (hidden attribute; Ctrl+H) and "Protected system files" (hidden + system), both off by default; shown hidden items are drawn faded. **File extensions show by default** (hiding them lets `invoice.pdf.exe` pass for a PDF); when hidden, all file extensions are dropped (not only "known" ones), folders keep their full names. The status bar counts shown items and adds "· N hidden". The switches live in an eye-button menu at the right of the toolbar that stays open while flipping. |
| 2026-12-02 | Slow folders: only *silence* counts, not total time (a big healthy share keeps sending progress). After 1 s without news the list and status bar say "Connecting to \\nas\media… N s" (local drives: "Waiting for D:\ to answer…"); after 30 s of silence Shile gives up, keeps anything that had arrived (marked incomplete), and says "didn't answer in time. Press F5 to try again". A re-read that times out shows the failure rather than the old, possibly untrue list. The stuck Windows call is abandoned on its thread and ends when Windows lets go (`CancelSynchronousIo` could end it sooner; not needed yet). Windows' own network errors read "the network location can't be reached". Per-file icons (programs, shortcuts) in network folders use a separate icon thread. |
| 2026-12-02 | Preview pane (basic): shown by default at the right (toolbar button / Alt+P, remembered); steps aside on its own when the window is narrower than sidebar + pane + all list columns (~1,150 px). Default window size raised from 1100×720 to 1280×760 so it fits. It shows the item's **full name with its extension** even when extensions are hidden, so a file's real type can always be checked. Nothing selected → the folder (counts of what's shown, size of its files); several → count and total size of the files (folder sizes need reading inside them: Phase 4). Windows' icons are only fetched at 16 px, so the big picture is a Lucide file outline with the extension label (folders: the accent folder). |
| 2026-12-02 | Columns: Name keeps filling the room left (never under 200 px); the others are 60–800 px. Dragging an edge resizes the column on its far side from Name, so the edge follows the mouse, and no column can grow so far that Name would drop below its minimum. Double-click an edge for the default width. Drag a heading onto another to move it (it lands beside that one; Name can move too). Changes show live and are saved once, on release. Unknown or repeated columns in the settings file are dropped, missing ones come back at the end. **No letter-spacing on uppercase headings**: GPUI has none, and drawing letters one by one isn't worth it. |
| 2026-12-02 | gpui-component is part of "GPUI Kit" (gpui-base = unstyled behaviour, gpui-component = styled). For Shile's distinct style, plan to build our own `ui` components on **gpui-base** where the styled ones don't fit, and theme the rest. |
| 2026-12-02 | Network section: the owner chose to **look for computers every time Shile starts** (in the background; also on the heading's refresh button; given up after 60 s). Saved network locations (Explorer's "Add a network location") show first, then computers. Mapped network drives stay under DRIVES (not repeated). Web/FTP locations are skipped. A bare `\\server` is now a place: it lists the computer's ordinary shared folders (no `C$`/`ADMIN$`/`IPC$`, no names ending in `$`, no printers), Up from a share goes to its computer, and computers aren't live-watched (F5 re-reads). "No computers found" explains Network discovery on hover. Search on this PC: ~2.1 s, 0 found. |
| 2026-12-02 | Phase 2 plan: **split view splits the whole window** (left/right or top/bottom), each side with its own tabs (owner's choice over per-tab splits). The **settings page opens as a tab** and is built early (task 2). Tabs belong to a side of the window from the start. |
| 2026-12-02 | Settings page: owner asked for **categories and search**, then for an **All** category first: it shows every setting (one section per category), the page opens on it, and a search that finds nothing in the chosen category moves there, so results aren't lost (All has no reset-everything button). Built on gpui-component's ready-made settings screen (categories on the left, search box above them; search matches a setting's name, description and extra keywords and hides categories with no match; a ↶ button resets a category while anything in it differs from the default). Only categories that have settings are shown: Appearance and Files and folders now; Start-up (task 4), Sidebar (task 7) and Shortcuts (task 12) join with their settings. Opened by Ctrl+, or a gear button in the title bar, as a tab at the end of the row; pressing again goes to the open one. The search box takes the keyboard when the tab is chosen. Its placeholder ("Search...") is gpui-component's own wording. |
| 2026-12-03 | Tab extras: **pinned tabs** show their icon and a small pin (52 px; pin added at the owner's request), sit at the left with a 4 px gap after them, have no ✕, and are not closed by Ctrl+W or middle-click (only by their menu's "Close tab"); "close others / to the right" leave them. Dragging moves a tab only within its group (pinned or not); dropping on the `+` sends it to the end. **Duplicate** gives an unpinned copy right after, with the same Back/Forward history (folder tabs only). **Reopen closed tab** (Ctrl+Shift+T) remembers the last 20, each with its history, position and pinned state; tabs closed together come back one by one, left to right. Menus show an action's most recently bound key, so Ctrl+W is bound after Ctrl+F4. |
| 2026-12-03 | Sessions: kept in their own file, `session.json`, beside `settings.json` (same safe saving; saved 2 s after a change and at quit, so a crash loses at most a moment). It holds the window's place, size and maximised state, and each side's tabs (folder, pinned, chosen); Back/Forward history isn't kept. **"Start in" defaults to "Tabs from last time"**; the others are "Home folder" and "A chosen folder" (picked with Windows' folder picker; picking one also switches "Start in" to it; none picked yet means home). **Pinned tabs always come back**, whatever "Start in" says; the start folder opens after them. The window always opens where it was if its title bar would still be on a screen (else centred at its remembered size). A damaged session file is kept as a backup and only logged (losing tabs isn't worth a notice). Remembered paths are read literally (`%` signs aren't expanded). |
| 2026-12-03 | **Split view** (owner picked mockup S3, their own idea): tabs **stay in the title bar**, cut at the divider in a left \| right split; a top / bottom split gives the bottom side its own tab row. To make room, the **theme and accent buttons left the title bar** (they're on the settings page) and the **gear and a split-view button moved to the window's bottom-right corner**, after the free space. **One sidebar for the window**, from the title bar down, following the side in use (the toolbar now spans only the list). The side in use is the one with the keyboard; the other is drawn at 62 % opacity and its tab bar goes grey. The corner button cycles One side → Left \| Right → Top / Bottom; **Ctrl+\\** splits/unsplits (keeping the direction); **F6** moves to the other side. Turning the split on brings back the second side's tabs from last time, or the first side's folder; with "Start in: Home folder" each side opens home (plus its pinned tabs). Closing a side's last tab closes that side (the window only when it's the only side). Divider: drag (each side ≥ 400 px wide / 180 px tall), double-click to even up; remembered. While split the preview pane doesn't show and the search field is 140 px; the breadcrumb keeps at least 150 px (search gives way first) and shrinks the folders above the current one; a list narrower than its columns scrolls sideways with a scrollbar (the wheel only scrolls rows). The address bar's accent ring from the mockup was left out (it would shift the toolbar; fading is clear enough). |
| 2026-12-03 | **Favorites you can edit**: kept in `settings.json` as `favorites` (Windows' main folders by name, so they follow the folder if Windows moves it; other folders by path; an optional own name). Out of the box the list is the seven known folders, which are ordinary favorites (move, rename, remove; "Restore Windows folders" puts removed ones back near their usual place). Add: the **star** beside the path field, **Ctrl+D**, or dragging a folder from the list or tree onto FAVORITES (on a row = before it, heading = first, the space under = last); a folder already there isn't added twice, and a known folder added by path is stored as that known folder. Ctrl+D and the star *toggle*. **Ctrl+D is Explorer's "delete"**; Shile uses it as browsers do (bookmark) because a slip then only adds/removes a sidebar link, never a file, and delete stays on the Delete key (Phase 3). Rename happens in place (Enter or clicking away keeps it, Escape cancels, blank = folder's own name). Right-click a favorite: Open in new tab, Rename, Remove from favorites, Restore Windows folders; the heading (and the empty hint) has Restore too. Tooltips (favorites and tabs) now stay quiet for 1.5 s after a right-click menu opens: GPUI doesn't cancel a tooltip that's waiting to show when a menu opens (`ui::components::text_tooltip`). |
| 2026-12-03 | **Sidebar layout**: kept in `settings.json` as `sidebar` (`order`, `hidden_sections`, `hidden_places`) and `keep_tree_closed`. Changed two ways: right-click a section **heading** (Move section up / down, past the next *shown* section; Hide section; Sidebar settings…) or a **drive / network place** (Open in new tab, Hide from sidebar, Sidebar settings…), and the settings page's new **Sidebar** category (each section with up/down arrows and a show switch; the hidden drives and network places, each with Show; "Restore usual layout"; the tree's "Open to the current folder" switch, on by default; turning it off closes what it had opened). Favorites aren't hidden singly (they're removed, task 6). With every section hidden one faint line stays, "Right-click to show sections". Places are hidden by path, so a USB stick that comes back under another letter shows again. While NETWORK is hidden Shile doesn't look for computers (S7); the search starts when it's shown. Dragging headings to reorder was left out (the menu and settings cover it; can be added if the owner wants). |
| 2026-12-03 | Owner, after trying favorites: favoriting should happen through the **right-click menu**. Since Shile's own menu comes in Phase 3, everything stays as built for now (star, Ctrl+D, dragging); Phase 3 adds "Add to favorites" to the menu, then the star and Ctrl+D are reviewed with the owner. |
| 2026-12-03 | **Per-folder memory**: sorting a folder (clicking a heading) is remembered for that folder only; **resizing or moving a column is too** (owner's choice over one shared layout). Sort and columns are kept apart (a folder sorted by date still follows the default columns), and choosing exactly the default again forgets that part. Every other folder uses the defaults: a new "Sort folders by" setting (Name, A to Z unless changed) and the existing Columns layout. The column headings' right-click menu has **"Use this view for every folder"** (that folder's sort and columns become the defaults and every folder's own view is forgotten, like Explorer's "Apply to folders") and **"Reset this folder's view"**. Kept in its own file, `folder_views.json` (most recently changed 1,000 folders; folders matched ignoring letter case); the settings page counts them and has "Forget all". Two tabs on the same folder follow each other. The Home page has no list, so nothing is remembered there. |
| 2026-12-03 | Owner, after showing another file manager's toolbar: add (1) a **View menu** replacing the eye button (show switches and density now; layout, grouping and expand-in-list in Phase 4), (2) a **sort button** with a menu and **Date created / Extension / Attributes** columns (new Phase 2 task 10b), (3) **row density** (task 13), (4) in Phase 3, decide with the owner on **toolbar buttons** for cut / copy / rename / delete. A small toolbar with two menus keeps to principle 4 ("not toolbars full of buttons"). |
| 2026-12-03 | Owner: the address bar must reach the window's left edge, as in the mockup (split view had let the sidebar run up to the title bar). One rule for every layout (owner's choice): the **first side's** (left or top) toolbar runs to the left edge and the sidebar sits beneath it, down to the bottom. Left \| right: the right side's toolbar sits over its own list. Top / bottom: the bottom side (tabs, toolbar, list) sits to the sidebar's right. While the first side shows the settings page (no toolbar) the sidebar reaches up to the title bar. Built by having the first side leave the sidebar's room (`SideRole::sidebar_room`) and the shell laying the sidebar over it, so the sidebar isn't faded with that side. |
| 2026-12-03 | **Path and history catch-ups** (task 10): each `›` in the breadcrumb opens the folders inside the folder to its left (the one the path goes through ticked and scrolled to; hidden folders follow the show switches; "Loading…" / "No folders inside" / "Can't open: …"). A list is read on a helper thread when the mouse rests on its `›`, so it's usually ready by the click (the menu can only scroll to the ticked folder if its items are there when it opens); lists are forgotten when the folder changes. No `›` after the current folder (Explorer has one; can be added). **Back / Forward: right-click** lists up to 16 places, nearest first (folder names; "Home"). **Hold-to-open and touchpad swipe are left out: GPUI on Windows reports neither** (its long-press is touch-screen only and it has no swipe gestures); the mouse's side buttons and Alt+←/→ already go back/forward. **Shift+click a heading** sorts by it second, where the first column ties (Explorer's rule: a plain click on another column drops the second; clicking the first column reverses it and keeps the second; Shift+click on the second reverses it); its arrow is drawn in `faint`; remembered per folder like the rest of the sort (stored as `then`). The path field's "Click to type a path" tooltip no longer shows over its folder names and `›` (they don't start typing). |
| 2026-12-03 | **Command palette** (task 11): our own, not gpui-component's `Command` (that one runs the chosen action from the palette itself, so folder-view actions wouldn't reach the folder view, and it has its own matcher). Commands that can't run where the keyboard was are left out; switches are worded as what they'd do now ("Stop showing hidden items"). Shows each command's familiar key: the keymap now lists the familiar key of each action last (Alt+Left, Ctrl+L, F5, Ctrl+F, Ctrl+Tab). Recent folders (last 20) are remembered in `recent_folders.json`, a new file in Shile's folder. |
| 2026-12-03 | **Shortcut sweep** (task 12): everything a button or menu does now has a key, except opening the settings page on one category (Ctrl+, opens it) and **"Use this folder's view for every folder"** (it forgets every folder's own view, so it's never one slip of the keys away: palette and headings' menu only). Commands used now and then sit behind **Ctrl+K, then one key** (as in VS Code), which keeps the single combinations free for Phase 3's file operations (Ctrl+C / V / X / Z / Y, Ctrl+Shift+N, Ctrl+Shift+C…): Ctrl+K, D duplicate tab · P pin / unpin · O close other tabs · → close tabs to the right · S change the split layout · E file extensions · 1–7 sort by Name / Date modified / Date created / Type / Extension / Size / Attributes (the sort menu's order) · R reverse the order · Backspace reset this folder's view. Single keys: **Ctrl+Shift+H** protected system files (beside Ctrl+H), **F1** the list of shortcuts. Ctrl+Alt combinations avoided (AltGr types characters on many keyboards). The list is the settings page's new **Shortcuts** category (read-only until Phase 6; searchable; chips read from the keymap) and the palette gained every new command. The tab menu shows only single-key hints (gpui-component's menu would show just "Ctrl+K" for two-step keys); the eye and sort menus (Shile's own) show them all. |
| 2026-12-03 | **View button** (task 13a): replaces the eye button; one menu for how the list looks (ROWS: density and shading) and what it shows (SHOW). Row density changes only the file list's rows (26 / 32 / 40 px), not the header, sidebar or Home page. Alternate-row shading is a solid `stripe` colour, off by default. Density has one key that goes round (Ctrl+K, L) rather than three; the palette offers each density by name. |
| 2026-12-03 | **Mica** (task 13b): **only the title bar**, off by default (the chosen look stays as it was unless switched on). Letting it through the sidebar too would mean the views no longer paint the room they leave for it, and the faded side of a split window would show the desktop through it; left for the owner to ask for after trying it. Support is learned by asking Windows (it refuses before 22H2), never by guessing from version numbers. gpui-component's base `background` is cleared while Mica shows: its dialogs and tab bars use that colour, so check them when Phase 3 brings dialogs. |
| 2026-12-03 | **Workspaces** (task 14; owner chose "live sets" and the title bar's app mark): Shile is always in a workspace ("Main" at first), which keeps its tabs, pinned tabs, chosen tab and split as they're used; switching puts it away exactly as it is (only Back/Forward history and the closed-tabs list stay behind, as at a restart). The **app mark became the switcher**: folder icon, the workspace's name and ▾; its menu lists every workspace (tick, tab count) then New workspace (opens with a new tab as "New tabs show" says, its name selected in the title bar to type over), Rename, Delete and Workspace settings…. **Delete takes two clicks** ("Click again to delete …") instead of a dialog; the last workspace can't be deleted; deleting the one in use brings in the next. Start-up: **with one workspace "Start in" works as before; with more, the workspace in use always comes back as left** (a workspace keeps its tabs), said in the Start in description. Kept in `session.json` (no new file). Keys: Ctrl+K, W next · Ctrl+K, N new · Ctrl+K, F2 rename. Settings page: a Workspaces category (rows with arrows, Switch to, Rename in place, Delete; New workspace). |
| 2026-12-03 | **UI scale** (task 13c): "Interface size" on the settings page (Appearance → Size), 80–150 % in 10 % steps, default 100 %; Ctrl+= (or Ctrl++) / Ctrl+- / Ctrl+0 as in browsers; palette "Make everything bigger / smaller / its normal size". Built on rems: gpui-component already sets each window's rem size from its theme's base text size every frame, so Shile sets that to 13 px × scale and writes every size as rems of 13 design px (`dp()`); gpui-component's own controls (settings page, menus, inputs) scale with it. Hairlines stay 1 px. Column widths stay saved in design pixels, so they look the same at every scale. Windows' file icons were 16 px bitmaps stretched at large scales; owner asked for them sharp (same day): each icon is now fetched at the size it's really drawn (16 × UI scale × the screen's scaling), from the smallest of Windows' icon sets (small / large / extra large) at least that big, and shrunk to exactly that size on the icon thread (`core::shrink`, area averaging weighted by opacity); the cache keeps each size apart and shows the old size while a new one arrives. |
| 2026-12-03 | **Windows** (task 15a; owner chose "window = workspace"): every window shows one workspace and a workspace is in at most one window; each window's switcher changes only that window, and choosing a workspace another window shows brings that window forward. **Ctrl+N** (and the menu's "New window") opens a new window with a new workspace, 32 px below and right of the current one, same size. Closing a window while others stay open **keeps its workspace if the user gave it a name** (renaming, even to the offered name; "Main" and workspaces from before count as named) **and forgets it if not**; the last window to close is quitting, so it comes back. Every window open at quit comes back at start-up, the one last in front on top. Since closing windows one by one brings back only the last, the palette has **"Quit Shile, keeping every window for next time"** (no key). Deleting a workspace shown in a window gives that window the next workspace no window shows, or closes the window when there's none. Ctrl+K, W skips workspaces other windows show. Session file is version 2 (a list of workspaces, each with its window); version 1 files are read and converted. Known: file icons are fetched at the size of the window that drew last, so two windows on screens with different scaling may refetch icons. |
| 2026-12-03 | **Tabs between windows** (task 15b): a tab dragged and let go **outside its window** leaves it. Over **another Shile window**: on a tab row it lands between the tabs under the mouse (by their middles; kept in its pinned / unpinned group), anywhere else in that window at the end of the side in use; that window comes forward and the receiving side becomes the side in use. Over **anything else**: a new window with a new unnamed workspace, the size of the one it left, placed so the tab is under the mouse. The tab carries its Back/Forward history and pinned state (selection, scroll and filter start afresh, as with Duplicate); the copy opens first and the original goes only then, so nothing is lost if Windows refuses a window; a moved tab isn't in the old window's Ctrl+Shift+T list. The settings page moves too (onto a side with its own, that side just shows its own). A window whose last tab leaves closes (named workspaces kept, unnamed forgotten, as in 15a). **The only tab of an unsplit window let go over no Shile window stays put** (a new window would be the same window; drag the title bar to move it). GPUI can't carry a drag into another window, so the window being dropped on shows no drop line; Windows says which window is under the mouse (`WindowFromPoint`, topmost first). Dragging a tab from one side of a split window to the other side isn't supported (as before). |
| 2026-12-03 | **Exact names** (Phase 3 task 1; settles the 2026-12-02 note on names): an entry keeps Windows' real name beside the shown one when the name isn't valid Unicode. Opening, icons and (later) every file operation use the real name. **Places stay text**, so Shile won't open such a folder (a notice says why) and the folder tree and `›` menus leave it out; files in it open normally. A watched folder where such a name changes is re-read (as when too much changes at once), the selection and live updates match items by real name, and going up never selects one by its shown name. The fake file system keeps such names apart from their lookalikes, so Phase 3's safety tests can check that case. |
| 2026-12-03 | **File-operation engine** (Phase 3 task 2, after review). Every change is planned in `core`, run through a `Writer` (Windows' `IFileOperation`, or the fake file system in tests), reported item by item and recorded for undo. **Replace never overwrites**: new item in under a temporary name, old one to the Recycle Bin, rename; any failure rolls back. **An item stopped or failing part-way** (a folder half copied) is never called "not started": the runner looks at the disk afterwards. A part-made copy or new item goes to the Recycle Bin, so things are as they were (if even that fails, it's reported and undo can bin it). **A part-moved folder is left as it is and reported** (part in the new place, the rest in the old), not put back automatically: Windows has no safe "merge back" to lean on yet; the operations panel (task 8) can offer it. A folder copy where one file inside fails (in use, no access) counts as failed and is tidied away like a stopped one; letting the user keep the rest is a choice for task 8. Found by testing: **Windows calls a copied folder done as soon as the folder is made**, before its files, so failures inside it are what tell. Shile refuses a taken target before Windows sees it (so "where did it go" is never guessed from a name someone else's file has); an action aimed at a name an earlier action of the same batch frees (undoing a replace) waits for the next Windows run and is checked again, and an item still in the way is never taken for new work. An action Windows said nothing about is judged from the disk before it's ever retried (never done twice). A recycled item Windows didn't say where it put is recorded as "in the Bin, not found by Shile" (never "deleted for good"; undo leaves it to the user); one Windows said nothing about at all is reported as a failure, never promised to be in the Bin. "Keep both" numbers skip names later items of the same operation will use. Reserved names follow Microsoft's list (COM0/LPT0 and the superscript ports added); Windows 11 on the owner's PC accepts even "con", but Windows 10 and many programs don't, so the block stays. Two review passes. |
| 2026-12-03 | **Phase 3 planned** (task list in §12). Owner: right-click shows **the full Windows menu from the start** (add-ons such as 7-Zip included), with Shile's own handy items added to it, rather than a Shile menu with "More options". Windows only lets other apps show its full menu (Windows 11's "Show more options" one), not the short new one; Shile's items go at the top. The menu is still built and shown by the separate helper process (§5.5, S8). **Delete to the Recycle Bin doesn't ask first** (as in Explorer; Ctrl+Z or the Bin brings it back); Shift+Del always asks. |
| 2026-12-03 | **Rename and undo** (Phase 3 task 3, two review passes): F2 renames the focused item in place, with the name before the extension selected (all of it for folders, names without one, and when extensions are hidden; then the extension is put back afterwards, as in Explorer). Enter or clicking away keeps it, Escape cancels; leading/trailing spaces are dropped; an untouched name renames nothing. A taken or invalid name is refused with a notice saying why (never replaced). The row shows the new name while it's done, then the item is selected. **One undo history for the whole app** (every window), as in Explorer: Ctrl+Z / Ctrl+Y (not Ctrl+Shift+Z: text fields don't take it, so it would redo a file change from inside one). Text fields keep Ctrl+Z / Ctrl+Y for their own text. Undo and redo always say what they did ("Undid the rename of “a.txt”."), since the item may not be on screen. While a change runs, Ctrl+Z says to wait; while an undo runs, new changes are refused. **An undo that changes nothing drops off the history** (its item deleted since, say) so it never blocks older changes; a partial one goes to redo and what it couldn't reverse stays to undo. A change that failed completely doesn't end redo. Folders Windows doesn't report changes for re-read after Shile changes them. Batch rename of several selected items is Phase 6. Owner found the first rename box ugly: it's now slim (`NAME_FIELD_HEIGHT`, 22 design px at every row density) with Shile's own text size and padding replacing gpui-component's fixed-pixel ones (so it follows the interface size), and pulled left so the text stays exactly where the name was; checked at all three densities and 80 % / 130 %. Favorites and workspaces use the same field. |
| 2026-12-03 | **New folder and new file** (Phase 3 task 4): **Ctrl+Shift+N** (as in Explorer) and **Ctrl+K, F** (Explorer has no key for a new file; Ctrl+Alt is avoided, §10 task 12). Also in the palette ("New folder", "New file") and the shortcuts list. A new row appears **at the top of the list** with a name field holding the first free name ("New folder", "New folder (2)"…; a file gets "New text document.txt" with the part before ".txt" selected, and its extension shows even when extensions are hidden, since the name chooses its type). **Nothing is made until the name is kept** (unlike Explorer, which makes "New folder" first and then renames it): Enter or clicking away makes it under the typed name, as one change, so **one Ctrl+Z takes it away**; **Escape makes nothing**; a blank name gets the offered one. A taken name is refused with a notice, never replaced. Once listed, the item is selected in its sorted place. The old selection is cleared while naming. Not offered in a computer's list of shares (a notice says to open a share) or a folder that couldn't be read. Explorer's "New ▸" menu of file types belongs with the right-click menu (task 10). Review pass: 5 findings fixed (two quick new folders got the same name; a row could stay if the item vanished; a failure message was hidden; shares; old selection). |
| 2026-12-03 | **Copy, cut and paste** (Phase 3 task 6): Ctrl+C / Ctrl+X put the selected items on the Windows clipboard **exactly as Explorer does** (`CF_HDROP` + "Preferred DropEffect": copy = 5, cut = 2), so it works both ways with Explorer and other programs; anything not marked "move" alone is pasted as a copy, never a move. **Ctrl+V** copies or moves into the folder shown (the one where Ctrl+V was pressed), as one change one Ctrl+Z takes back; into the folder the items came from, a copy is "name - Copy" (Explorer). **A taken name is left alone with a notice** until task 7's question. The pasted items are selected once listed. **Cut items are drawn faded** (45 %, fainter than hidden items' 60 %) until pasted or until anything else goes on the clipboard (its change counter is checked twice a second while any are marked). After cut items have **all** been moved the clipboard is emptied (only if nothing else changed it), as Explorer does; if some couldn't move it's kept, so the rest can be tried again. A paste still going after 1 s shows "Copying 3 items into “X”…" (Windows' own progress window stays off; task 8 brings Shile's panel). **Ctrl+Shift+C** (Copy path) puts the selected items' paths, each in quotes on its own line (Explorer's "Copy as path"), or with nothing selected the folder's own path, and says so. Not offered in a computer's list of shares (notice). Clipboard reads and writes run on helper threads, retrying while another program holds the clipboard. **Text fields in the folder view** (path box, filter box, name fields) now keep Backspace, Del, Shift+Del, Enter, Ctrl+Enter, Ctrl+C / X / V and Ctrl+Shift+C from the list behind them (`keymap::FIELD_KEYS`): a field passes on keys it has no use for (Ctrl+C with no text selected), and Enter in the path box was also opening the selected item. |
| 2026-12-03 | **"Name already exists"** (Phase 3 task 7): owner picked mockup **C2** (every clash in one list). Each row shows the item already there and the one coming in (size or "Folder", date, a "Newer" tag) and a note where useful ("The one already there is newer", "Same size and date: most likely the same file"), with a switch **Replace / Keep both / Skip**; a folder meeting a folder gets **Merge** instead of Replace (as Explorer: its insides go into the folder there, and any name clashing inside is asked about in a second round). **For all** sets every row (its first choice is Replace for files, Merge for folders). **Replace sends the old item to the Recycle Bin** (S3; Windows overwrites). Rows **start safe**: Merge for folders, Skip for files that look the same, Keep both otherwise, never Replace; the go-ahead button ("Copy 5 items", "Continue" while a merge is chosen) has the focus, so Enter loses nothing; Enter on a choice does nothing (Space or a click picks). Cancel, Escape, a click outside or the window closing change nothing. A merging **move** sends the emptied folder to the Recycle Bin afterwards (only if it's really empty), and undo brings it back first. Items the user skipped aren't reported as problems. The "still going" notice waits until the question is answered. Found on the real disk: undo moved items into a folder the same Windows run was bringing back, and Windows said "not found"; runs are now split there. One review pass: 9 findings, all fixed. |
| 2026-12-03 | **Delete** (Phase 3 task 5): **Del** sends the selection to the Recycle Bin, no question, one Ctrl+Z brings it all back; the selection moves to the item sliding into place, as in Explorer. Where something can't go to the Bin, Windows' own warning stops it (never silently deleted). **Shift+Del** asks first: owner picked mockup **D2** (item list, "Recycle Bin instead", Cancel, red "Delete permanently"). **Cancel holds the focus, so Enter cancels** (Explorer focuses "Yes"; Shile chooses safety). Folder contents are counted on a helper thread (links never followed; "at least" where a folder can't be read); answering doesn't wait for it. Permanent deletes can't be undone (the question says so). A shared folder on a computer's list can't be deleted (notice). One review pass, 8 minor findings fixed (e.g. the selection only moves on if the folder didn't change while the question was open). |
| 2026-12-02 | Owner feedback after task 16: drive rows made compact (free space beside the name, number only, total in a tooltip; ~38 px instead of ~62); text beside icons moved down 1 px (measured ~1–1.5 px high); the Size column aligns right only when it sits after Name, otherwise left. |
| 2026-12-04 | **Operations panel** (Phase 3 task 8; owner picked mockup **O2**, cards in the window's bottom-right corner, 2026-12-03). **Queues**: copies and moves to the same drive go one at a time (in the order asked); renames, new items, Recycle and Delete have no drive queue, so a rename never waits behind a long copy; any operation waits while an earlier one touches the same or nested items (a copy touches its sources and where they arrive, by their own names). Others run alongside, each on its own engine thread. **Planned at its turn**: an operation takes its place in line from the request and is planned (and asks “name already exists”) only when its turn comes; a plan made while waiting would describe the folder before the work ahead had changed it. Until its plan is ready the card says “Getting ready…” with no buttons (the question has its own Cancel). **Cards** appear after 1 s (quick operations never show; their notices work as before) and are app-wide: every window shows them. Progress is told in bytes and files for copies and for moves between drives (a helper thread adds up the size; “Counting…” until then), otherwise in % from Windows; speed over the last 5 s, time left rounded (“about 3 min”). **Pause** holds Windows' engine where it is (between items or inside a big file) until resumed or cancelled. **Cancel** on a waiting one takes it out (nothing changed); on a running one stops it as soon as it safely can (a part-made copy is taken away, as before). **Endings**: everything done → the card goes; otherwise it stays (until dismissed) saying how many were done, naming up to 3 that weren't and why, and for stopped ones “5 not copied” with what happened to them; a button tries them again (“Try the 2 again”, or “Copy the other 5” when some were done), asking about taken names; refused with a notice while an undo runs. A card that stays brings hidden cards back. No notice repeats what a card says. **Hide** (under the cards), the status bar button (“2 running · 1 waiting” with a small bar) or **Ctrl+K, Q** hide or show them in that window, until a new card appears. **Quitting** mid-copy: waiting ones never start; running ones are cancelled and Shile waits (up to 15 s, blocking: GPUI gives quit hooks 200 ms) for Windows to stop, so nothing is left half-written. The old “still going” paste notice is gone. One review pass (9 findings fixed). |
| 2026-12-04 | **Drag and drop, part 9a: drops into Shile.** Task 9 split in three (9a drops in, 9b drags out, 9c right-drag menu and shortcuts). **One path for every drop**: Shile replaces GPUI's drop receiver on each window (GPUI's always says "copy", ignores keys and the right button), so files from Explorer, other apps, other Shile windows and (from 9b) Shile itself arrive the same way. **Explorer's rules**: same drive (or share) moves, another copies; Ctrl copies, Shift moves, Alt or Ctrl+Shift makes shortcuts (refused until 9c); a plain drag falls back to what the source allows, a forced one doesn't. **Refused**: moving items into the folder they're in (Ctrl copies there, "name - Copy"), a folder into itself, anything inside `$Recycle.Bin` (restore goes through the Recycle Bin view), a drag carrying no files. **Explorer's look**: the source's drag picture and Windows' caption under it ("→ Move to inner", "+ Copy to dest", "↗ Add to favorites"); the folder under the mouse gets a 1 px accent outline and the selection wash; the list's empty space (or a file) means the folder shown, and the whole list is outlined (2 px). **Where**: folder rows, the list, tree folders, drives, tabs (their folder), favorites: the middle of a favorite drops *into* it, its top/bottom quarter (and the heading, the space under) adds the folders as favorites there, as Explorer's Quick access does (files are left out with a notice; nothing happens to the items). **What a drop does** is a paste: one change, one Ctrl+Z, "name already exists" asked, a card if it takes a while, what landed selected in the view it was dropped on. **Moves are reported to the source as "nothing happened"**: Shile moves the items itself, later (after any question), and a source told "moved" might delete its copies (S1/S4). A right-button drag acts like a left one until 9c. Zones are hit-tested by GPUI (an invisible hitbox per zone), so rows scrolled away or under a card never take a drop; ids are unique per window. Reading the file list asks the source program across processes on the UI thread (as GPUI did); Explorer answers at once. One review pass (9 findings fixed: hidden rows taking drops, a possible crash if the app was busy at drop, favorites order, highlights in another window, lines nudging rows). |
| 2026-12-04 | **Drag and drop, part 9b: drags out of Shile.** File list rows (the selection) and tree folders start **Windows' own drag, as Explorer does** (the shell's own description of the items), so they reach Explorer, the desktop, other programs, other Shile windows and Shile itself (through 9a's receiver, same rules, undo and questions). Windows draws Explorer's picture (the icon with a count badge) and captions ("Move to dest"). **Pressing an item that's already selected keeps the selection** until the button comes up, so several items can be dragged (Explorer's rule; also Ctrl+press on a selected item takes it out only on release). A drive or a computer's share offers only a shortcut (Explorer's rule), so it can't be copied wholesale by mistake. **Shile never deletes anything after a drag** (S1): the place it's dropped on does any move itself. Items are looked up on a helper thread; if the button comes up meanwhile, nothing happens. Paths of 260+ characters can't be dragged (Windows' limit; a notice says to copy and paste). The old in-app folder drag to FAVORITES is replaced by this. The drag picture is briefly a blank square over Shile while Windows makes it. Right-button drags out come with 9c. **Owner chose (2026-12-04)** to keep Windows' own description of the items even though, like Windows' copy engine (task 2), it can load other programs' add-ons for those file types inside Shile; S8 now names this exception, and the right-click menu still runs in its separate helper. The other choice was a plain file list without Explorer's picture and captions. One review pass (8 findings; 7 fixed, the eighth decided by the owner). |
| 2026-12-04 | **Drag and drop, part 9d: awkward drops go to Windows (owner's idea).** Rather than code for each program, a drop Shile can't serve itself is **passed to the dropped-on folder's own Windows drop handler**, the one Explorer uses, so whatever works with Explorer works with Shile. Awkward means: **no plain file list** but shell items or virtual files (zip folders, Outlook, browsers, phones), or **handed-over items**: every file in Windows' temporary folder (the user's, or Windows'; long or 8.3 spelling) and not described as shell items, as Explorer and Shile always do (FileZilla's `fz3-…` placeholder its add-on watches being copied during the drop; 7-Zip's unpacked files, deleted once the drag ends). Ordinary drops keep Shile's own handling (question, cards, Ctrl+Z). For awkward drops, **Windows shows its own progress, "Replace or Skip" box and right-button menu, and Shile's Ctrl+Z doesn't cover them** (the price, accepted by the owner). They're offered to folders only (rows, the list, tree, drives, tabs), never to FAVORITES; the pointer shows the likely effect (keys, else a move from the same drive, else a copy; Windows decides on the drop). Windows' handler runs on the UI thread inside the drop, as in Explorer: a menu or question waits there (Shile keeps drawing), and a long copy from a source that can't wait (7-Zip) may hold Shile until it's done. Folders Shile doesn't watch aren't re-read after such a drop (F5). Found on the way: FileZilla 3.67's add-on wants a 64 KB shared block, version ≥ 2 (the old published source differs). |
| 2026-12-04 | Owner, after 10a: **the right-click menus are styled like Shile, not Windows' default look** by **painting Windows' real menu in Shile's colours, font and spacing** (option (b), chosen over Shile drawing its own copy: every entry keeps working as in Explorer; the outer border and shadow stay Windows', and add-ons that draw their own entries keep their look). And **yes to Shile's own View / Sort by / Refresh / Undo entries on the empty-space menu**, as Explorer has. Both in task 10b. |
| 2026-12-04 | **Right-click menu, part 10b: keyboard, Explorer's empty-space entries, Open in Terminal.** **The menu key and Shift+F10** open the menu: for the selection at the cursor's row (scrolled into view; the first selected row if the cursor isn't on one), with nothing selected the folder's own menu at the list's top left. **The empty space's menu starts as Explorer's**: View ▸ (Compact / Standard / Comfortable, Shade alternate rows, then Hidden items, Protected system files, File name extensions, ticked as set), Sort by ▸ (the seven keys, then Ascending / Descending, dotted as sorted; choosing a key does what the toolbar's sort menu does), Refresh, Undo … / Redo … (worded as the palette, "Undo rename", only when there's something), then a line, Open in Terminal, Add to / Remove from favorites, Copy path. Shortcuts are shown beside entries, read from the keymap. A switch chosen is turned the other way from how the menu *showed* it, a sort applies only to the folder the menu was for, and Undo / Redo only if they'd still do what they said (else a notice). **"Open in Terminal" is Shile's own entry** (on folders and the empty space; not for a network computer's list of shares): Windows Terminal if installed, else PowerShell, started *in* the folder (never written into a command line, so names with `;` or spaces are safe). **Why not Windows Terminal's own entry**: last session's note said a "site" on the empty-space menu would bring it back; built and tried, it doesn't on this PC: Terminal's packaged entry doesn't appear in the helper's menu even on a folder row, where no site is needed, and the site changed nothing else, so it was taken out again. Entries with the same text are now shown once (in case an add-on is registered twice). Tried in Shile by script: Shift+F10 on the empty space (submenus, ticks, hints, place) and on a folder row; Open in Terminal (Windows Terminal opened in "inner folder"); Sort by ▸ Size; a mouse right-click unchanged. Self-review: one fix (switches changed meanwhile). |
| 2026-12-04 | **Right-click menu, part 10c: Shile's look.** Only **Shile's** menu changes: the painting happens in Shile's own menu helper while its menu is open; Windows, Explorer and the desktop keep their menus (owner checked, 2026-12-04). Every entry Windows or an add-on gives is drawn by the helper (owner-drawn) in Shile's style: `panel` background, Inter 13 px (`text`; shortcuts and arrows `muted`; unavailable entries `faint`; Windows' default entry, "Open", in Inter SemiBold), 28 px rows, the hover wash (solid, laid over `panel`) inset 4 px with a 6 px radius, 1 px `border` lines, a 16 px icon column (ticks, dots and arrows from Windows' icon font; add-ons' icons kept as they are, in their own colours), all scaled by the interface size and the screen's scaling. **Entries an add-on already draws itself stay its own.** The entries' text stays in the menu for screen readers. Because owner-drawn entries lose Windows' own letter keys, the helper answers them (the only match runs, several step through). **The frame**: owner-drawn entries make Windows 11 fall back to an old square frame with a light edge, so each menu window is given back **rounded corners and a `border`-coloured edge** by Windows (DWM; asked once the window is made: asking at creation is refused) and its old frame painted in `panel`; on Windows 10, a 1 px `border` line. The shadow stays Windows'. Shile sends the look with each request (`MenuLook`); without one the helper keeps Windows' look. Seen by script: icons from some add-ons are sometimes missing for a moment, in Windows' own unpainted menu too (they load late). |
| 2026-12-04 | **The sidebar's right-click menus** (Phase 3 task 10d, second part). **Owner: Windows' full menu on every sidebar row** (tree folders, drives, network places, favorites), with Shile's entries on top, as the file list has. Shile's entries: Open in new tab, Open on the other side, Open in Terminal (not on a network computer), Add to / Remove from favorites; **a favorite** has **Rename favorite** (named so it isn't taken for Windows' Rename of the real folder), Remove from favorites, and Restore Windows folders while one is missing; **drives and network places** add Hide from sidebar and Sidebar settings…; Copy path last. No shortcuts are written beside them (Shile's keys act on the list). Windows' entries Shile does itself act on the row's folder: Open (in this tab), Cut, Copy, Paste (into it), Delete (Recycle Bin, Ctrl+Z), Copy as path; **Rename** opens the folder above in this tab with the folder's name field open (only if that exact folder is then selected; else a notice), **New ▸ Folder** opens the folder with a new folder's naming row. **Rename and Delete are left out on drives, network places and favorites** (a drive's Rename would change its label; a favorite's Delete would bin the real folder when Remove from favorites is meant). Section headings keep Shile's small menus. **Not covered**: while the side in use shows the settings page, sidebar rows have no menu (no folder view to carry it out). Self-review: no findings. |
| 2026-12-04 | **Move to new folder** (Phase 3 task 10d, first part). Shile's own menu entry on items (not on the empty space, not in a network computer's list of shares), just above Copy path. It opens the **new folder's naming row** ("New folder", or the next free name), as Ctrl+Shift+N does; once the name is kept, the folder is made and the items moved into it **as one change: one Ctrl+Z** moves them back and sends the folder to the Recycle Bin **only if it's empty by then** (anything that couldn't go back, or was put there since, stays in it, so nothing of the user's is binned by surprise). Escape does nothing. **Nothing moves unless Shile made the folder**: a name in use or not allowed refuses the whole thing with a notice ("Couldn't create the folder"), and if another program makes a folder of that name after the name was typed, nothing goes into theirs. To make that so, the runner now does a plan in **rounds** wherever an action goes into something an earlier one makes (Windows' engine already did; the fake disk now matches). An undo making an emptied folder again still moves the items back into one found there (where they came from). Counts and wording leave the folder out ("1 of 2 items done", "Undid the move of “a.txt”"). Not covered: redo after an undo that left the folder (not empty) says the folder couldn't be made. Same-name items from different folders keep both. One review pass (6 findings: 5 fixed, the redo one noted). |
| 2026-12-04 | **Right-click menu, part 10a** (Phase 3 task 10; the owner's plan of 2026-12-03). Right-click a row (or several selected) or the list's empty space: **Windows' full menu**, as Explorer's "Show more options" one, every add-on included, **drawn dark or light to match Shile** (Windows 10 1903 and later), at the pointer, opening as the button comes up (as Explorer). **Shile's entries on top, then a line**: on one folder Open in new tab, Open on the other side (a new tab there, the keyboard with it; splits the window, as last split, if it isn't), Add to / Remove from favorites; on the empty space Add to / Remove from favorites for the folder shown; always Copy path (Ctrl+Shift+C shown). **Windows' entries Shile does itself** (so Ctrl+Z, the "name already exists" question and the cards work, and folders open in Shile, not Explorer): Open (one item as a double-click; several: folders in new tabs, files with their programs), Cut, Copy, Paste (on a folder: into it), Delete (Recycle Bin, as Del), Rename (in place), Copy as path, New ▸ Folder (named in place). They act on what the menu was for: if the folder or selection changed while it was open, nothing happens (a notice). Windows 11's "Open in new tab" is left out (Shile's does it); Explorer's Undo / Redo / Refresh too, should a menu offer them. **Every other entry is run by Windows in the helper** (Properties, Open with, Send to, New ▸ text document, add-ons); those can't be undone with Ctrl+Z, as in any program. Nothing opens on the Home page or while a name is typed (a right-click elsewhere then keeps the typed name, as before). **Safety (S8, §5.5)**: the helper is a separate `shile.exe`; one is kept ready (started 3 s after Shile), each shows one menu; one that crashes, or stops answering for 10 s (it reports every second while its menu is open), is dropped with a notice, "Shile is fine; try again". Not yet: the menu key / Shift+F10, the sidebar tree, Open in terminal, Move to new folder (part 10b). One review pass (9 findings, all fixed). |
| 2026-12-04 | **Drag and drop, part 9c: right-drag menu and shortcuts.** **Shortcuts**: Alt or Ctrl+Shift while dragging (or the menu) makes a `.lnk` in the folder, named as Explorer does but with the item's **whole name** kept ("report.pdf - Shortcut.lnk", so shortcuts to report.pdf and report.docx never share a name); a drive is "Drive (D) - Shortcut", a share "media (nas) - Shortcut". Shortcuts **never clash**: the first free name is used ("… - Shortcut (2).lnk"), also if the name is taken at the last moment. The item itself is only read; a shortcut to an item gone by then isn't made. The file is put together in memory and written only if the name is free, so nothing is ever overwritten (S2); undo sends shortcuts to the Recycle Bin (S3). A **whole drive or share** dropped in a folder gets a shortcut (it can't be copied or moved wholesale), and a folder can get a shortcut inside itself (only when asked for: Alt, Ctrl+Shift or the menu). **Right-button drags** (from Shile's list and tree too, now) ask on drop with Explorer's menu, in Shile's look: Copy here / Move here / Create shortcuts here (only what that drop could do; the one a left drag would do in bold, which is also what the pointer shows while dragging) / Cancel. The source program is told "nothing happened" for a right-button drop (Shile does the work after the menu's answer). A right-drag let go over Explorer should get Explorer's own menu (not tried yet). **Owner (2026-12-04): resting a drag on a tab switches to it** (after 0.6 s held over the same tab, once; whether or not the tab would take the drop), so files can go anywhere in that tab's folder. |
| 2026-12-04 | **Favorites star and menu repeats** (Phase 3 task 10d, last part). Owner: **the toolbar's favorites star is removed**; **Ctrl+D and dragging a folder onto the sidebar stay**; the right-click menu's Add to / Remove from favorites is the main way. Owner asked for the menus to be checked for entries that repeat each other (found by printing every menu on this PC and by screenshots of Shile's own menus: list file, list folder, empty space, a favorite, a drive). Two found and **hidden** (`HIDDEN_VERBS`): Windows' **"Copy as path"** (Shile's "Copy path" is on every menu and does the same; no longer a taken verb) and Windows 11's **"Add to favourites"** on files (verb `pintohomefile`: adds to Explorer's Home, not Shile's favorites, under the same name). Kept as different jobs: Pin to Quick access (Explorer's sidebar and Windows' file dialogs), Pin to Start, Open in new process, PowerShell / Linux shell here, the several editors' entries. Entries with exactly the same text were already dropped (`drop_repeats`). `menu::tests::print_item_menus` (ignored) prints a file's, folder's and drive's menus with and without Shift for future checks. |
| 2026-12-04 | Owner, after trying the menus: **"Pin to Quick access" goes** too (hidden with its "Unpin from Quick access" partner, verbs `pintohome` / `unpinfromhome`; the unpin verb's name couldn't be seen on this PC, where nothing is pinned: if it still shows, check it). **The busy cursor on every right-click** (seconds of arrow + hourglass) was Windows' "program starting" cursor for the next spare menu helper, started as each menu opens: Windows keeps it until the new program first waits for a window message, and a spare waits on its input line instead. The helper now sends itself a message and waits for it first thing (`host::settle_start_cursor`): measured by script, the busy cursor went from the whole 4 s watched to 10–30 ms. **Empty space in the file list** (owner): a 64 px strip right of the last column, belonging to no row, and three empty rows after the last item, seen only once scrolled to the end (owner: not always showing), so the folder's own menu can always be reached (`metrics::LIST_SPARE_RIGHT`, `LIST_SPARE_ROWS`; the list's places past the last item draw nothing). |
| 2026-12-04 | **Logo, workspace picker and the Recycle Bin's place** (owner, before Phase 3 task 11). **Shile's logo** (owner's, in `docs/shile-logo`) and name are back at the title bar's left, as before workspaces; the logo is also `shile.exe`'s icon (Explorer, taskbar, Alt+Tab). **The workspace picker moves to a strip fixed at the bottom of the sidebar** (owner picked "one strip" over two rows): as high as the status bar beside it so their lines meet, the picker at its left (menu opens upwards), and **the Recycle Bin button at its right** (task 11). While one side alone shows the settings page there's no sidebar, so no picker: the settings page's Workspaces category and Ctrl+K, W still work. **Recycle Bin view** (task 11, owner): reached from that bottom strip; inside it, **a slim strip above the list** with "Restore" (the selected items, or all when none are) and "Empty Recycle Bin" at the right; right-click and keys work too; emptying always asks first. |
| 2026-12-04 | **Recycle Bin view, part 11a: looking only.** The Bin is **a place a tab shows, like Home** (Back / Forward stop there, Up has nowhere to go, a tab left on it comes back next time). It lists **every drive's Bin together** (local, USB and RAM drives; network drives have no Bin) with Explorer's columns: Name, Original location, Date deleted, Size (folders too: Windows records how much was inside), Type, Date modified, **newest deleted first**. **The columns are fixed** (can't be resized, moved or hidden; one set for the Bin, not remembered per folder like a folder's). The filter box matches names **and original locations**. It **updates by itself** shortly after anything is deleted or restored, by any program. A drive whose Bin can't be read is named in the status bar; the rest still list. Nothing here changes a file: no rename, delete, paste, drag, or right-click menu in the Bin yet (11b, 11c). |
| 2026-12-04 | **Recycle Bin view, part 11b: Restore.** The strip above the list has **Restore** at its left; it says what it will bring back: "Restore 1 item" / "Restore 3 items" (the selection), "Restore all" (nothing selected), "Restore the 4 shown" (nothing selected, filter on: only what the filter shows, never items out of sight). The right-click menu on a row (selected first, as in Explorer) or the empty space offers the same. No key of its own (Explorer has none; Ctrl+Z, Del and Shift+Del work as usual or come in 11c). **Restoring is an ordinary operation**: no question first (it can be undone), a card if it takes a while, **one Ctrl+Z sends everything back to the Bin**, Ctrl+Y restores again. **A name taken where it goes back** gets the "name already exists" question (column "RESTORING", button "Restore 3 items"; Replace sends the item there to the Bin; folders get no Merge); **two Bin items going back to the same name** (deleted twice): the later keeps both ("a (2).txt") without asking. **A folder gone since is made again** (every missing level), as Explorer does; undo takes it away only once it's empty, to the Recycle Bin (so an empty folder shows up in the Bin, as with Move to new folder). An item that left the Bin meanwhile fails with "not found"; the rest go ahead. Not covered: an item stored under a name that isn't valid Unicode can't be found (reported). Self-review: two tidy-ups, no findings. |
| 2026-12-04 | **Recycle Bin view, part 11c: deleting for good.** **Del and Shift+Del in the Bin both ask** (Explorer asks too), then delete the selected items for good; with nothing selected they do nothing (never "everything"). **Empty Recycle Bin** (the strip's right, and the right-click menu) asks too, and empties **everything in the Bin, also what the filter hides** (it's the Bin's button, not the list's). The question is Shift+Del's (Cancel has the focus, so Enter deletes nothing) without "Recycle Bin instead"; sizes come from Windows' records. **Only the items listed when asked are deleted**: Shile never uses Windows' "empty everything" call, so something another program sends to the Bin while the question is open is never deleted unseen (tested); a drive whose Bin couldn't be read isn't emptied. No undo (nothing left to bring back). Found on the way: **Windows' engine leaves each item's `$I` record behind** when an item leaves the Bin (by restore too, so 11b left them; they're harmless, never listed, but they piled up): Shile now takes the record away itself once its item is gone, only ever a `$I` file in a `$Recycle.Bin` folder (tested on the real Bin). Self-review: no findings; checked by script with screenshots on the real Bin (scratch files only; the Empty question opened and cancelled). |
| 2026-12-04 | **Box selection** (Phase 3 task 12; owner chose Explorer's way). Pressing the left button on the list's **empty space or a row's blank part** (any column but the icon and name, or the gap after a short name) and dragging draws a box (after 3 px); every row it touches is selected, live. **The icon and name drag the items** out, as before; a plain click on a row's blank part still selects that row. **Plain** box: its rows become the selection. **Ctrl**: its rows are toggled. **Shift**: its rows are added (simpler than Explorer's Shift, which extends from the focused item). The focused row follows the box's moving corner, so Shift+arrows carry on from there. A box wholly in the empty strip at the right or below the last row selects nothing. Past the list's top or bottom edge it scrolls (faster further out). Ctrl+ or Shift+click on empty space no longer clears the selection (a box from there adds to it). Same in the Recycle Bin. Known: if the folder changes on disk while a box is being drawn, the rows it worked from may shift until the mouse moves again. |
| 2026-12-04 | Owner, after seeing the Bin: **the Bin button has two icons, empty and full** (as Windows' desktop Recycle Bin does). Empty is Lucide's trash; full is Shile's own drawing in Lucide's style (paper sticking out of the top). It follows the Bin by itself, whoever changes it. "Full" means at least one item Windows could restore: leftover records without their item (common on old drives) don't count, matching what the list shows. Long original locations keep the drive and the last folders ("C:\…\scratchpad\sandbox"). |
| 2026-12-04 | **Drives (task 13).** Eject button always shown on ejectable drives (owner's choice over hover-only or menu-only). Ejectable = USB / removable drive, disc drive, or a disk whose hardware Windows marks removable (USB disks, hot-swap bays), never the Windows drive; internal disks get none. Eject does what "Safely Remove Hardware" does (the nearest removable device), opens a disc tray, or lets go of a card in a built-in reader. Refused while Shile copies or moves on the drive. **Shile lets go of a drive when Windows asks** (any eject, from anywhere): watched folders close and reopen if it's called off; without this Windows refused every eject while Shile showed or watched the drive (the Bin's folder on every drive counts). Drive letters checked every second (instant, reads no drive) instead of only every 30 s. **A tab showing a drive that leaves goes to Home** (owner, after trying it: "not just a blank empty H directory"; Explorer closes its windows), whether ejected from Shile, Windows or pulled out, and for a disc drive whose tray Shile opened; Back still leads to the folder. |
| 2026-12-04 | **Recycle Bin, part 11d: its right-click menu** (owner picked Windows' menu in Shile's style over a short menu of Shile's own). **Windows' real Bin menu**, painted like every other menu. On items (a right-click selects the row first, unless it's selected): **Restore** (Shile's: the "name already exists" question, one Ctrl+Z sends them back), **Cut** (Windows'), **Delete** (Shile's: asks, then deletes for good), **Properties** (Windows', in bold as Windows marks it). On the empty space: Shile's **Sort by ▸** (the Bin's columns, then Ascending / Descending), **Refresh**, **Undo / Redo** (when there's something), then Windows' **Empty Recycle Bin** (Shile's: asks first) and **Properties**. Shift+F10 and the menu key open it too. A taken entry does nothing if the selection changed while the menu was open (notice). **Cut, then paste in Shile**: the clipboard holds where the Bin stores the items (`$R…` names), so Shile **restores them into the folder pasted into, under their own names** (asked about taken names, never overwritten; one Ctrl+Z sends them back to the Bin; the Bin's record goes too). This also covers a cut in Explorer's Bin. Pasting them as a copy is refused with a notice; so is a mix of Bin items and others. Pasting a Bin cut in Explorer is Explorer's own. **The menu helper now leaves the clipboard's contents behind when it quits** (before, anything a Windows entry or add-on put on the clipboard could vanish with it). Unchanged: **dragging out of a Recycle Bin is still refused** (rule from task 9a); Properties' own "Restore" button is Windows' (no Ctrl+Z). |
| 2026-12-04 | **Toolbar buttons (task 14): T1, changing with the selection** (owner, after looking at Arke's toolbar; ideas only). The buttons sit between the address bar and the sort button. Nothing selected: Paste and New folder, each with icon and label. Something selected: icon-only Move to, Cut, Copy, Rename, Delete (tooltips give name and shortcut). Rename only for one item. What shows in the Recycle Bin is still open: decide when building and check with the owner. |
| 2026-12-05 | **Toolbar buttons built (task 14).** Placed **after the path field, before the filter box** (the §10 row above says "between the address bar and the sort button"; the filter box sits there too, so they go first). **Move to** opens a small menu: **New folder…** (the same as the right-click menu's Move to new folder) and **the favorites** other than the folder shown; picking one moves the selection there as a paste of a cut would ("name already exists" asked, one Ctrl+Z, a folder never into itself). No folder picker yet (could come later if wanted). **Rename** is greyed with several items selected (tooltip "Rename (select one item)") rather than hidden, so the buttons don't jump. **Delete** sends to the Recycle Bin, like Del. **Not shown** on Home, in the Recycle Bin (its own strip already has Restore and Empty) or in a computer's list of shared folders. Clicking a button gives the keyboard back to the list. The Bin strip's buttons and the toolbar's labelled ones are one shared control now (`LabelButton`). |
| 2026-12-05 | **Side by side, the file buttons fold into a "⋯" button** (owner: "to free up space for" the path field). Only in the left \| right split (top / bottom keeps full-width toolbars, so the buttons stay). The menu (240 px) lists the same choices as rows with their icons and keys: Paste and New folder with nothing selected; Cut, Copy, Rename (greyed for several), Delete, then the Move to choices (New folder…, the favorites) with something selected. A row does what its button does; the menu closes when one is chosen. |
| 2026-12-05 | **Side by side, the filter box folds into a search button too** (owner: the path field was still cramped; "when you click it, it brings out a popup in the area you can type in"). A 30 px button (the box's own search icon on `panel`); a click, Ctrl+F or Ctrl+E opens the whole 240 px box over the toolbar to its left (over the path field and ⋯, with a shadow), to type in. It folds again when the keyboard leaves it (Enter, Escape on an empty box, a click elsewhere); while it still filters, a 6 px accent dot sits at the button's top-right and the tooltip names the text ("Filtering by “co” (Ctrl+F to change)"); the status bar still says "1 of 4 items match the filter". Top / bottom keeps the 140 px box. The box is always drawn (only clipped while folded) so Ctrl+F always reaches it. |
| 2026-12-05 | **Safety sweep (task 15).** Every §3 rule checked against the code: S1–S4 by the fake-disk tests in `core::file_ops` (and the `--ignored` real-Bin tests), the engine's flags by new tests, and the rules behaviour can't show (S1's one way to delete for good, S5, S6, S7, S8, S10) by **source fences** (`app/tests/safety_fences.rs`, §5.1): a new place using a risky call fails until it's reviewed. Findings: no registry writes anywhere (only reads); no network code (GPUI's web-image helper is never given a client); every file write outside Windows' engine is Shile's own data, a new shortcut (made "new only") or the Bin's leftover `$I` record of an item already gone. S9 has nothing yet (Phase 8). **Crash log added** (§7.8 promised it; nothing kept errors in the console-less release build): `%APPDATA%\Shile\shile.log`, not `%LOCALAPPDATA%` as §7 first said, so S10's one folder holds everything (it roams with the profile; at most ~2 MB). Shile's warnings and everyone's errors; GPUI's harmless "Invalid window handle" left out. Written on its own thread; a crash goes the same way (so it follows the warnings before it) and waits up to 2 s, and only if that thread is gone or stuck is it written on the crashing thread, the one I/O the UI thread may do (the process is ending). Shile's own data files (settings, session, log) are tested in a temp folder, not on the fake disk: the fake-disk rule is for the user's files. Release builds now keep line tables (`shile.pdb`) so crashes say where. |
| 2026-12-05 | **Properties: P1, a card over the window** (owner's pick over a tab in the preview pane and a sheet at the right). **Built in two parts**: 6a shows everything and changes nothing; 6b adds what changes a file (Unblock, and the Read-only / Hidden ticks, which Claude decided to make changeable, owner didn't say: same safety path as Unblock, with Ctrl+Z). Alt+Enter on the list opens it for the **focused item**, or for **the folder shown** when nothing is focused; ↑ ↓ step through the list (the card follows), Escape / Alt+Enter / × / Close close it. Left: name and type, location (shortened in the middle to one line), size (exact bytes), size on disk (as Explorer works it out, so a tiny file shows 0), for a folder what it contains, created / modified / opened, attributes. Right: a folder's **where the space goes** (the six biggest folders inside, then the rest grouped, then the files directly in it, with bars; counted on a helper thread and filled in as it goes; a click opens that folder); a file's **SHA-256** "Work it out" on request (online-only files refused rather than downloaded), with a copy button. **"Windows' Properties…"** opens Windows' own window from the menu helper (S8), as the right-click menu's entry does. The right-click menu's own Properties entry still opens Windows' window (unchanged). |
| 2026-12-05 | **Folder sizes** (Phase 4 task 7). Measured **from folder listings only** (no file opened, so no antivirus scans or OneDrive downloads), on one helper thread per folder view, in the list's order; a folder shows "…" until measured, "≥" when a folder inside couldn't be read (Windows keeps a few private). **Links (junctions) get no size**, as they're never followed. **Kept in memory for 10 minutes** (shared by every tab and window, the 200 folders shown last), so going back is instant; after that, or once something inside changed, it's measured again while the old size still shows. **Sorting by size puts folders in size order** (still before files, as in Explorer); the list re-sorts once every folder is measured, not as each arrives, so rows don't jump about meanwhile. **Changes by other programs deep inside a folder show after F5** (or after the 10 minutes): Windows doesn't tell a folder's watcher about changes inside its subfolders (checked), and watching whole drives would mean measuring C:\Windows again and again. Shile's own copies, moves, deletes and undos update the sizes at once. **Not on network drives** (would keep the server busy for minutes). **On by default**; the "Folder sizes" switch in Settings › Folder view turns it off. |
| 2026-12-05 | **Properties 6b: Unblock and the Read-only / Hidden ticks** go through the file engine like any change (planned, run on the worker, one Ctrl+Z each; Ctrl+Z / Ctrl+Y also work while the card is open). **Unblock takes away the whole note** (as Windows' own Unblock does), only for notes that block (Internet or Restricted zone); undo puts back **the very same bytes**, never over a note that's there by then, and keeps the file's modified date (writing a stream would change it). **Read-only is a tick for files only** (on a folder Windows treats it as "customised folder", and Explorer's means "every file inside"); **Hidden** for files and folders; a drive's marks are only named. Windows won't change a read-only file's streams, so around Unblock and its undo the read-only mark is lifted for that moment and put back, whatever happens. After a change **the card stays on its item** even when it leaves the list (hidden while hidden items aren't shown), until ↑ ↓. The preview cache **forgets a folder's previews after any change Shile makes there** (an unblock changes neither size nor date, and a re-blocked file must never keep a live preview). |
| 2026-12-05 | **Quick Look: Q1, a card over the window** (owner's pick over "fills the list" and "its own window"). A dialog (dimmed window, centred, 80 % × 84 % of the window) holding the keyboard: ← ↑ / → ↓ step through the list in its order (its cursor and selection follow, so closing leaves you there; arrows in the icons view also go one item at a time, not by grid line), Enter opens (a folder opens in place), Space / Escape / × / a click outside close. **Space** opens it only when the list itself has the keyboard and no type-ahead search is under way (a Space typed mid-name stays a letter). It shows the focused item (with several selected, the one the cursor is on). Same contents as the pane, bigger; Windows' previewers get their own preview place, and the pane shows the icon meanwhile so a file never has two previewers. **Thumbnails gained 1024 and 1600 px sizes** for the card (Windows' cache keeps up to 2560); a final thumbnail smaller than the space keeps its size, a smaller one standing in while the big one is made is stretched so the picture doesn't jump. **Archive contents in the preview pane wait for Phase 6** (owner: "do what you feel is best"): Phase 6 brings Shile's own archive reader, and the pane will use that one rather than a second reader now. |
| 2026-12-05 | **Phase 4 task list agreed** (owner: "order is fine"): thumbnails, grid view, preview pane in two parts, Quick Look, Properties panel, folder sizes, group by, inline folders, column view, sweep (§12). **PDF / Office / video / archive previews use Windows' own preview handlers, run in a helper process** like the right-click menu (owner: "yes use the helpers"), so a faulty add-on can only take the helper down (S8), rather than Shile reading those formats itself. |
| 2026-12-05 | **Thumbnails come from a helper process** (Phase 4 task 1). Windows' thumbnail makers (`IShellItemImageFactory`) load other programs' add-ons (Office's, codec packs', image viewers') into the asking process, so asking from Shile itself would break S8; the task list hadn't said where they run. Same answer as the right-click menu: a second helper, `shile.exe --thumb-host`, started when first needed and let go after a quiet minute, running below normal priority so it never slows the window. It makes 3 at once; Shile keeps the order (what's on screen first). A crash, a 15 s hang or garbled output only drops the helper; its files are retried one at a time, and a file that takes two helpers down gets no thumbnail (it falls back to its icon). **No disk cache of Shile's own** (the task allowed one "only if needed"): Windows' own thumbnail cache, which the helper reads first, already keeps them between runs; Shile keeps up to 192 MB in memory. Only real thumbnails are asked for, never icons (Shile draws those). Thumbnails are made at fixed sizes (32 … 768 px) so a little zoom reuses them. A source fence keeps Windows' thumbnail calls in the helper. |
| 2026-12-05 | **Preview pane, part 2: Windows' previewers, live in the pane** (Phase 4 task 4). The helper's window is placed *inside* Shile's (as Explorer does), so PDFs and documents can be scrolled; Shile hides it whenever one of its own menus or dialogs is drawn over the box (checked after each frame at 48 points), since a window can't be drawn over. The box is a **layered** child window: GPUI draws Shile's window with the graphics card and keeps no surface that classic-drawing previewers (Windows' font previewer, Office's) could draw into; without it they were invisible (the Edge PDF previewer worked either way). Previewers get the file's **path** first (the font previewer takes a stream but draws nothing from one), always read-only. **Pictures, videos and sound don't use previewers** (thumbnails show pictures and a video's still frame; a preview never plays sound). **Files downloaded from the internet aren't previewed** until unblocked (Windows' own preview pane has refused them since its late-2024 security fixes: a previewer could be made to contact a server and give away the sign-in); the box says so, and task 6's "unblock" will lift it. **Archive contents** weren't done: Windows has no previewer for .zip (see §11). Clicking into a previewer gives it the keyboard until the list is clicked again, as in Explorer. |
| 2026-12-05 | **Preview pane, part 1** (Phase 4 task 3). Photos and other pictures in the pane are **Windows' thumbnails** (task 1's helper, so any format Windows can picture, at the pane's size), not decoded by Shile; `formats` draws only what Windows has no thumbnails for: **SVG** (resvg) and **text**. Code colouring uses **syntect with bat's grammars** (about 200 languages, pure Rust, a few MB) rather than tree-sitter (tens of MB, C compiler); colours are Shile's own (11 kinds, contrast-tested), not a syntect theme. Markdown uses gpui-component's own viewer (its base crate, pinned). **Nothing in a preview goes online or reads other files** (S7): Markdown's web pictures aren't loaded and its links do nothing when clicked; an SVG's pictures are drawn only if written inside it. **Online-only files (OneDrive and the like) aren't read**, since reading downloads them; the box says so. Text shows at most the first 2,000 lines (256 KB), marked "Showing the start of the file". Text and Markdown boxes fill the pane's free height (at least 220 px); pictures fit the width (150–340 px tall). |
| 2026-12-05 | **Icons view: G3 cards** (owner's pick over tiles and a gallery). Each item a card: picture on a dark panel (4:3), name and "size · date" below. **Size slider in the status bar** (as drawn) and named sizes (Small, Medium, Large, Extra large) in the View menu's PICTURE SIZE section, not a second slider. Any size 48–256 px by Ctrl+wheel (in the details list Ctrl+wheel up switches to icons; at the smallest icons, down goes back), Ctrl+Shift+1–4 and Ctrl+Shift+6 as in Explorer. Layout and size remembered per folder. Non-pictures show Windows' 256 px icons, or the 48 px ones when a type's big icon is just a small picture in a big empty square. Keys: GPUI names Ctrl+Shift+digit by the typed character on Windows ("ctrl-!"), so both forms are bound and the extra ones hidden from the shortcut list. Each line of cards is one row of the scrolling list, so huge folders stay fast. |
| 2026-12-05 | **Group by, part 8a: the details list** (Phase 4 task 8; Claude's design, no mockup: the headings follow the list's own style). **Type** (the Type column's words), **Date modified**, **Date created** or **Size**, from the View menu's new "Group by" section (details layout), Ctrl+K, G (goes round) or the palette; **remembered per folder** like the sort, with a default (`group_by`) that "Use this view for every folder" sets. **Date groups** (local time, weeks from Monday): Later than today, Today, Yesterday, Earlier this week, Last week, Earlier this month, Last month, Earlier this year, then each older year by its number (more useful than Explorer's "A long time ago"), No date. **Size groups** use Explorer's limits (Empty, Tiny under 16 KB, Small to 1 MB, Medium to 128 MB, Large to 1 GB, Huge to 4 GB, Gigantic); **folders are a group of their own** ("Folders"), first, as they are when grouping by type, because their measured sizes arrive later and would make rows jump between groups. Groups run in a natural order (types A–Z, newest first, smallest first), **turned round when the list is sorted by the same thing the other way** (sorted by size, largest first: the biggest group first; folders stay first). Inside a group items keep the sort order, **folders first** as everywhere (owner, 2026-12-05: keep it that way, as Explorer does, rather than mixing them in or adding a switch). **A heading's click folds the group** (its items leave the rows, so arrow keys, Ctrl+A, type-ahead and Del only reach what shows; "Collapse / Expand all groups" in the palette); folded groups are **forgotten** on another folder or grouping, not remembered. The status bar still counts every item. **The icons view isn't grouped yet** (task 8b): choosing a grouping there switches to details; the grid's list needs lines of different heights. Also fixed: the first switch to icons in a new window scrolled past every card when an item lower down was selected (task 2's grid hadn't measured its width yet). |
| 2026-12-05 | **Group by, part 8b: the icons view** (Claude's design, no mockup, following 8a and Explorer). Grouped, **each group starts on a fresh line of cards** under the **same heading as the details list** (arrow, name, count, a line across), in a line of its own 44 px high (12 px gap, as above a line of cards, then the 32 px heading); a heading's click folds the group. The View menu's **Group by now shows in both layouts**, under Layout (choosing one no longer switches to details); the grouping is remembered per folder for both. **↑ ↓ keep the column and cross into the next or previous group** (a shorter line: its last card), ← → run on from card to card, Page Up / Down count lines of cards; a box drawn across headings takes the cards it touches. Built on a new list whose lines can differ in height (`ui::components::varied_list`), used for the grid whether grouped or not, so there's one way of drawing it. Also: moving to an item on a group's first line (Home, arrows) keeps the **group's heading in view** too, in both layouts. |
| 2026-12-05 | **Folders expanding inline in the details list** (Phase 4 task 9; Claude's design, no mockup: the sidebar tree's arrows and indent). **A switch, off by default**: "Expand folders in the list" in the View menu (details layout), Ctrl+K, T, the palette and Settings ▸ Appearance ▸ File list; off, the list is flat and looks as before (the arrow column moves every name 16 px right, so it isn't forced on anyone). On, **every row gets a 16 px arrow column** (empty for files, so icons line up) and each level inside an opened folder is **indented 16 px**. **A click on the arrow** opens or closes the folder (it doesn't select the row); a double-click on the name still goes into the folder. **Keys**: → opens the focused folder, → again steps to its first item; ← closes it, or from an item steps out to its folder (as in Explorer's tree). **Closing a folder closes what was opened inside it**; a cursor inside moves to the folder. An open folder whose items all hide shows no arrow once listed. **Only in the details list of a folder**: the icons view, the Recycle Bin and Home stay flat; switching to icons, turning the switch off or going to another folder closes everything (open folders aren't remembered). **Nested items are ordinary rows**: selection, Ctrl+A, box selection, type-ahead, copy / cut, delete (one Ctrl+Z), rename (F2, still selected after), drag, Properties, Quick Look, the preview, Windows' menu; each knows its own path, so it's never taken for an item with the same name elsewhere in the list. Paste and New folder still go into the folder shown. **Sorting** applies inside too; **show switches** at every level (a hidden folder hides what's inside); **the filter** at every level, a folder kept above anything inside it that matches; **grouping** keeps a folder's items under it, in its group (the heading counts the folder's own items only). The status bar counts the folder's own items. **Kept current**: each open folder is watched (a change re-lists it after a moment), re-listed on F5 and after Shile's own changes; one that disappears (renamed, deleted) closes; one that can't be read closes with a "Couldn't open" notice. **Folder sizes** for nested folders too. **Windows' menu and drags for items from several folders**: Windows refuses one folder's menu for them ("Unspecified error"), so Shile then asks the desktop folder, as Windows does for search results. Also fixed: folder sizes didn't show in the folder Shile started in, as its drive wasn't known to be local yet (unknown drives count as network, where sizes are off); measuring now starts when the drives are known. |
| 2026-12-05 | **Column (Miller) view** (Phase 4 task 10; Claude's design, no mockup: the list's rows in 260 px columns). **The folder shown is the live column** (everything the details list does: selection, keys, type-ahead, rename, new items, drag and drop, box selection, menus, preview); **the folders above** sit at its left, each marking the folder on the way down, and **what's inside the folder under the cursor** at its right (only when one folder alone is selected; a file shows in the preview pane instead). Side columns only look: **a click there moves** (on the left, to that folder with the item selected; on the right, into the folder with the item selected; a double-click opens a file or goes into a folder). **→ goes into the folder under the cursor, its first item selected; ← goes up**, the folder just left selected. Every move is a stop in Back / Forward. **A tab mode, not a per-folder memory**: per-folder layouts would have flipped back to details on every step into a subfolder, so once chosen the tab stays in columns wherever it goes, until Details or Icons is chosen; the folder it was chosen in remembers it (so the tab comes back in columns after a restart there), and **leaving the column view forgets it in every folder**, so none goes back into columns by itself. (Saving the mode with each tab instead was left: every way a tab is made, moved, restored or reopened would carry it.) The trail runs up to the drive's or share's root, **never a computer** (its list of shares is read differently). **Side columns are listed on helper threads, each in its own folder's sort order**, with the show switches; the folder just left keeps its listing, so moving doesn't flash. They're **read again on F5 and after Shile's own changes**, but **not watched**: another program's change in a side column shows after F5 or the next visit (the live column is watched as ever). **Columns are never grouped** and folders don't open in place there; the View menu has only LAYOUT and ROWS in columns. **Ctrl+Shift+7** (Explorer has no column view and Shile no tiles), palette "Show as columns". |
| 2026-12-05 | **Custom accent colour** (owner's request, Phase 4 touch-up). A seventh swatch after the six presets (a palette icon in a ring until a colour is picked, then that colour) opens a card: a saturation / brightness square, a hue bar, a hex field, a Current / New preview, Cancel / Use colour. **The colour picked is the colour drawn** (owner: no "pastel" adjusting): stored as exact `#rrggbb`, used as-is in light *and* dark (unlike the presets, which have a shade for each), checked pixel by pixel in screenshots. Only the text *on* a solid accent (the primary button) is chosen, near-black or white, whichever reads better; the selection tint stays the accent see-through (18 % / 14 %), as for every accent. No contrast warning for a colour that's hard to see (the owner's choice wins). Built Claude's own picker rather than gpui-component's (its sliders mix hue / saturation / lightness oddly and it doesn't follow DESIGN.md). Not live-previewed across the app while dragging: the card's preview shows it; the app changes on Use colour. |
| 2026-12-05 | **Phase 4 sweep (task 11).** `/code-review` of all of Phase 4 found 7, all fixed: **a download note that can't be read** (access denied, in use, longer than 64 KB) now counts as blocked, so the file never reaches a Windows previewer and Properties offers Unblock (`core::download_note::blocked_by`; a drive that keeps no notes, such as a FAT USB stick, still counts as not blocked); **"Use this view for every folder" from the column view** made Columns every folder's default (stuck in columns everywhere): the column view is now never a default, and a saved Columns default reads as Details; **undoing Unblock** reported failure (and lost its undo record) when only the file's dates couldn't be put back: now logged, the note counts as back; **sorting by size inside folders opened in the list** ignored measured folder sizes; **thumbnails still waiting** were made after a view left the folder: dropped when a view changes folder, and every view redraws so what's on screen asks again (the preview pane now also redraws when a thumbnail arrives, which it didn't in the details layout); `explorer/mod.rs` split (`navigation.rs`); two test files lacked their `//!`. Measurements in §12: grouping or opening inline a 100,000-item folder stays under 70 ms on the window's thread, so they stay there (no background job needed). |

| 2026-12-06 | **Phase 4 finished** (owner skipped the checklist, as for Phase 3); tagged `phase-4`. **The owner's logo** (`docs/shile-logo.zip`: SVG, ICO, PNGs 16–1024 px) becomes Shile's app icon (owner: yes). |
| 2026-12-06 | **Search look and keys** (Phase 5 task 1): owner picked mockup **R1** (design canvas, page "Search (Phase 5 task 1)") and key scheme **A**. The toolbar's search box gets a **panel under it** while it has the keyboard: SEARCH IN (This folder / the folder and its subfolders / Whole PC, each with its key and a line under it; Whole PC shows the index's state), FILTERS (buttons by Type, Date, Size that write the same words into the box as typing them), a TRY line of examples, then a one-line reminder that typing and clicking agree. A small tag inside the box names the reach in use. A click on the list closes the panel. **Keys: Ctrl+F (and Ctrl+E) = this folder** (today's filter, unchanged), **Ctrl+Shift+F = subfolders**, **F3 = whole PC**. Results replace the list: a Folder column (not for this folder), near-misses behind one closed "Similar results" row (open by itself when nothing matches as typed), a snippet line under the name for words found inside files. Before the index is on, Whole PC shows a card explaining it with a button to Settings ▸ Search. |
| 2026-12-06 | **Phase 5 planned after studying Arke's search** (owner asked; RESEARCH.md §5). Arke is instant because it keeps a list of every file name, not because it scans fast. Owner's choices: **(1) the whole-PC name index moves into Phase 5**, built without admin rights (background threads at low priority, saved under `%APPDATA%\Shile` (S10) so it's ready at start, kept current by watching), **off until turned on** in Settings; the admin MFT / change-journal service stays Phase 8 (it writes under HKLM: S6). **(2) It covers every internal drive, with a tick per drive** in Settings (SSDs and hard drives; a system drive can hold over a million names). No network or removable drives (S7). **(3) Searching inside files uses Shile's own readers** (text, Word / Excel / PowerPoint, PDF), not Windows' IFilters. Dropped from the earlier draft: using Windows Search's index (ours replaces it; owner confirmed: not even as a fallback while ours is off, as it covers only the user's own folders and would silently miss the other drives; Arke doesn't use it either). Idea for after task 6, only if Shile's own reading proves slow: Windows' already-read file text could speed up `content:` in its indexed folders. Expected cost: roughly 60–120 MB more memory while the index is on (measured in task 5). |
| 2026-12-06 | **Whole-PC index: how it's built and kept** (Phase 5 task 5a; Claude's choices, nothing visible). One list per internal drive (fixed and not ejectable, so USB disks are left out like sticks). Each item 21 bytes (folder, name number, flags, size, date to the second); each distinct name stored once. Kept by name only, not read inside: `System Volume Information`, `$Recycle.Bin` (unreadable or meaningless names) and `Windows\WinSxS` (over 100,000 copies of system files that would bury real results; Explorer's own index leaves the Windows folder out entirely). Hidden items kept with flags, so the show switches apply as in the subfolder walk. Names that aren't valid Unicode (very rare) left out with their contents. Saved as `%APPDATA%\Shile\index\<letter>.index` (S10), a temp file swapped in place, every number checked on load (a damaged file is rebuilt, never a crash); the drive's serial number is kept so a different disk on the same letter is rebuilt. Each drive read on its own background thread with up to 8 reading threads. **Measured on the owner's PC** (release build, 8 threads): C: 1.32 M items in 17 s cold (Windows' `dir /s`: 112 s), 2.9 s warm; hard drives with 100–250 k items in 20–50 s; **122 MB of memory for all drives (3.3 M items)** (the top of the 60–120 MB estimate); files the same size, saved in 0.06 s, loaded in 0.05 s (warm). |
| 2026-12-06 | **Subfolder search, task 3a** (Claude's choices within mockup R1). **Task 3 split** into 3a (the walk and results) and 3b (the panel under the box and the highlighted letters). **A search starts 150 ms after typing stops**; folders are read breadth first (nearby items show first) on a helper thread in Windows' background mode (low CPU and disk priority). **Capped at 50,000 results** (and 5,000 similar ones): the status line then says to add words. **The reach tag** shows while the box is in use or reaches beyond this folder (not always, so the idle 140 px box of a split window keeps its room). **The Folder column** writes the folder searched first ("sandbox\Work\Old"), so items directly in it aren't blank; its heading doesn't sort; its width is kept while Shile runs, never in a folder's saved columns. **Sorting results** (a heading, the sort menu) sorts the search only, not the folder's remembered order; with only filters typed (no name) results list newest first. **Escape** (in the list, or on an empty box) ends the search and goes back to This folder; so does showing another folder or making a new folder (it's made in the folder shown, among its own items). **After Shile changes files there** (delete, rename, paste, undo) or F5, the search runs again quietly: the results on screen stay until the new one is done; turning hidden items on or off re-runs it from scratch. **"Open file location"** at the top of the right-click menu for one result goes to its folder with it selected. `content:` says it isn't ready yet (task 6). The preview pane follows its existing room rule: the extra Folder column can push it off in a narrow window. |
| 2026-12-06 | **Whole-PC index: kept current while Shile runs** (Phase 5 task 5b; Claude's choices, nothing visible). **Each covered drive is watched whole** (Windows' folder watch with subfolders, one watcher thread for all drives, a 512 KB buffer); without administrator rights there's no way to read the drive's own change journal (that's Phase 8's service). Watching starts **before** the list is loaded or read, so nothing is missed meanwhile. **Reports are gathered for 1 s**, then each path is looked at on the disk (its details only, never opening a file): a file written to gets its new size and date in place; anything added, removed or renamed is dropped with everything inside it and looked at afresh (a new or renamed folder is listed through, as when building). Since each change is checked against the disk, applying one late or twice does no harm. **Changes are kept beside the compact list** (items gone, new details, items added) and **folded into a fresh list** once 20,000 have piled up or the oldest is 30 minutes old (0.2 s for C:'s 1.3 M items); the folded list is saved. **A saved list older than 10 minutes** (Shile was closed, so its changes are unknown) answers at start but **the drive is read again 30 s after start**, at background priority (C: about 3 s warm, the hard drives 20–50 s); a younger one is trusted as it is. **The drive is read again** when Windows says changes were lost (too many at once), after watching stopped and started again (a minute later), or when one burst names over 100,000 paths, **never more than once every 10 minutes**; the old list keeps answering meanwhile and the reports that came in while reading are applied on top. Cost: a table of each folder's items for finding a reported path (1.4 MB for C:, 2.2 MB for D:); idle CPU not measurably different. |
| 2026-12-06 | **Whole-PC search and Settings ▸ Search** (Phase 5 task 5c; Claude's choices within mockup R1). **F3** (or the panel's Whole PC row, now always choosable, its line saying what the index is doing: "Index ready · 1.5 million names · up to date") searches every ticked drive's list at once; the Folder column shows each result's full folder path with middle folders left out ("C:\…\System32\CatRoot"). **While the index is off**, Whole PC shows a card explaining it, with "Turn on in Settings ▸ Search". **Settings ▸ Search**: the switch (off by default), a tick per internal drive (greyed while off) with what its list is doing, a status line and **Rebuild now** (each ticked drive read afresh while its list keeps answering). Turning the index off frees the lists at once; changing ticks restarts the helpers, and new helpers wait for the old ones to end, so a saved list is never written by two at once. An unticked drive's saved list stays on disk and is used again if ticked back. **Subfolder searches answer from the list** when the folder is on a ticked drive whose list is up to date (not while it's catching up or being read again), and isn't a link, inside Windows' bookkeeping folders, or inside a folder the show switches hide (the walk shows a hidden folder's own items, so it does those); otherwise the walk, as before. Tests check both give the same results. **Hidden folders hide their contents in whole-PC results too**, as in the subfolder walk: with hidden items off, nothing inside `AppData` shows. A search answered from the list runs again once the list has taken in Shile's own changes, and a whole-PC search once another drive's list is ready. Not offered on Home (it has no search box). Noticed: "Similar results" over a whole drive picks up long system names whose letters happen to appear in order; worth tightening later. |
| 2026-12-06 | **Searching inside files (`content:`)** (Phase 5 task 6; Claude's choices within mockup R1). Works with Subfolders and Whole PC, with any name and filters, which choose the files opened. **Every `content:` word must be somewhere in the file**; a phrase goes in quotes (`content:"due date"`) and may run over a line break. **Read**: any file that turns out to be text, Word / Excel / PowerPoint (2007 and later), OpenDocument, PDF. **Not read**: pictures, films, archives, programs (told from the name, never opened), old `.doc` / `.xls` / `.ppt`, scanned PDFs (they hold no text), files needing a password, online-only files (reading would download them), text over 512 MB, documents over 256 MB, anything taking over 10 s. Files that should have been readable but weren't are counted in the status bar. **Eight files at once, at lowered processor but normal disk priority** (Windows' background mode, which the name walk uses, read only 140–370 files a second on D:; this way about 1,300 on files not read before). With the index, newest files first; **Whole PC reads the newest 100,000 files at most** and says so (a name or filter reaches further back); a subfolder search has no such limit. No "Similar results" here. What a file gave is kept in memory while the words stay the same, so a re-run (after a delete, a new filter, F5) only reads what changed. **PDFs in a helper process** (§5.5), read with `lopdf` (MIT). New crates: `zip`, `quick-xml`, `lopdf`, `memchr`. `core` and `formats` are now optimised in debug builds, as the owner uses those. |
| 2026-12-06 | **Often-opened first** (Phase 5 task 7; Claude's choices). Files opened with their program and folders visited **in Shile** count (not what Windows or other programs open). Each opening adds 1; **half fades every 30 days**, and an item is forgotten below 0.1 (one opening: 100 days); openings within 5 minutes are one visit; at most 500 items. In Subfolders and Whole PC searches the remembered items matching come **before all others, heaviest first**, files and folders alike, with no mark of their own; near-misses stay behind "Similar results". **Not when the user sorts the results** (a heading, the sort menu) **nor when only filters are typed** (newest first). The whole-PC answer looks for them past its 50,000 cap too, so one typed letter already finds them. Kept apart from the settings (`opened.json`). **On by default**; Settings ▸ Search ▸ What you open turns it off (nothing recorded or put first; what's there stays until cleared) and clears it. A renamed or moved item starts afresh. |
| 2026-12-06 | **Phase 5 sweep (task 8).** `/code-review` of all of Phase 5 found 9, all fixed, and checking one of them turned up a tenth, the most serious: **names holding the typed word weren't always found as typed** (only under "Similar results", or not at all with `'exact`), because of two faults in the matching library's substring search (nucleo 0.3.1): words starting with two or more characters that aren't letters (`2026-report`, `10.pdf`) and words at the very end of a name with an accented letter (`menü` in "das menü"). Shile now does that part itself (`core::search::contains`); the library still finds the similar names. Known, left: the This folder filter still uses the library, so a word typed there with a leading `'` can miss in the same way (plain words are fine). **A saved index list is never trusted by itself** (replaces "a younger one is trusted as it is", task 5b): changes are saved only now and then, so even a list minutes old could lack files while saying "up to date"; each drive is now always read again 30 s after the index starts (as most starts already did), also after a drive tick changes. Also: a list stopped part-way through a big change is never saved; no busy loop while a drive's watch waits to start again; after Shile changes files, a search follows the index until the right drive has caught up (a deleted result could stay listed); ← / → in results with "Expand folders in the list" on no longer jump to another result; `content:` reads Excel and other Office files whose programs use other XML prefixes; closing a tab stops its walk; highlights are right in names with joined emoji or separate accents; `file_list.rs` back under 800 lines. |
| 2026-12-06 | **Phase 5 finished** (owner skipped the checklist, as for Phases 2–4); tagged `phase-5`. |
| 2026-12-06 | **Phase 6 task list agreed** (owner: "that order is fine"): batch rename, archives, colour tags, collection tray, folder compare, verify after copy, custom shortcuts, sweep (§12). |
| 2026-12-06 | **Batch rename** (Phase 6 task 1): owner picked mockup **B1** (a card over the window) and **F2 with several items selected opens it** (one item: in place, as before); the toolbar's, Windows menu's and palette's Rename do the same. Claude's choices: the rules work on the name before the ending (a folder's whole name), in the order find and replace, letters, number, date (`2026-08-11`, the date modified); taking a word out also takes the spaces it leaves at the ends; plain text is never a pattern; with the pattern tick `$1`, `$2`… are what its brackets found; numbers follow the list's order. The card starts with nothing set each time. Rename is greyed while any name is refused by Windows, the same twice or already taken (names in the folders, hidden items too, are read when the card opens); the engine checks again and **never replaces**. Items may take each other's names, swaps included; a swap is done whole or put back. An item inside a folder renamed in the same go is refused. Enter renames, Escape cancels, a click beside the card does nothing (it would lose what was typed). The outline of controls (tick boxes, drop-downs, outline buttons) went from `border` to `chip` everywhere: empty tick boxes could hardly be seen. |
| 2026-12-06 | **Archives** (Phase 6 task 2): owner picked mockup **Z1** (an archive opens like a folder, with a strip above the list holding Extract); and **K1** for making one (a card: name, kind, size or speed, optional password). Claude's choices: split into 2a–2d (§12). Opened by Shile: .zip, .7z, .tar, .tar.gz, .tgz (not .rar; not Office files, .jar and the like, which are zips inside but open with their program). **Read-only inside**: rename, delete, paste, new items, drags and the right-click menu are off or say why. Items whose path climbs out of the archive (`..`) are never shown; names Windows can't hold get `_`; two items with one name are both kept ("a (2).txt"); links are left out. An archive inside an archive is just a file. Folder sizes aren't shown inside. |
| 2026-12-06 | **Extracting** (Phase 6 task 2b-1; Claude's choices within Z1). 2b split in two: the button first, then opening packed files, Ctrl+C and drags out. "Extract all" is the whole archive, whichever of its folders shows; selected items arrive without the folders they're in. **All or nothing while unpacking**: into a temporary folder in the destination, and one damaged file, a wrong password, a full drive or Cancel means nothing arrives. Then names already taken are asked about; a new folder just takes a free name ("Holiday (2)"), and an archive holding only a folder of its own name isn't wrapped twice. Undo sends what arrived to the Recycle Bin; redo brings it back. Hostile archives: what it says it holds must fit on the drive, and a file that isn't exactly the size listed counts as damaged; 7z may use at most 2 GB of memory. The "downloaded from the internet" note goes onto every file. Passwords are kept in memory until Shile closes, never saved or logged. |
| 2026-12-06 | **Opening, copying and dragging out of archives** (Phase 6 task 2b-2; Claude's choices). Items are unpacked into Shile's own `%APPDATA%\Shile\unpacked` and **kept until Shile closes**, so a paste still works later and a second open or drag is instant; what a program still has open then goes at the next start. **A file that was changed is never cleared.** Opened files are **read-only copies** (so the program asks where to save; nothing goes back into the archive), and a notice says so once per run. **Programs, scripts and shortcuts aren't opened from inside an archive** (they need the files beside them, and it's how bad downloads hide): extract first. Always a copy, never a move or a shortcut. Ctrl+X is refused. Big items have to be unpacked before Windows' drag can start: let go too early and a notice says they can be dragged now. Ctrl+C leaves the clipboard alone if something else was copied meanwhile; closing Shile takes its unpacked items off the clipboard. |
| 2026-12-06 | **Making an archive** (Phase 6 task 2c; owner's pick K1, the rest Claude's choices). Ctrl+K, Z; "Compress…" in the right-click menu; the palette; no toolbar button. The archive goes **beside the items** (from search results: the folder they share, else the folder searched, else the first one's). Named after the only item, else the folder ("Archive" on a drive); the name offered is always a free one and is selected, so typing replaces it. **A taken name can't be chosen**; one taken while it's being made is asked about. Starts as ZIP / Normal each time; the password isn't kept. **All or nothing**: a file that can't be read, or Cancel, means no archive, never one with something missing. Links are left out and a notice says how many. Online-only files aren't downloaded: it stops and names the file. Ctrl+Z sends the archive to the Recycle Bin. Locks are AES-256 (zip: names still readable, and the card says so; 7z: names locked too, with 7-Zip's key strength, as the library's own default is weak). 7z packs about 1 GB together at a time, on up to 8 threads (2 for Smallest) to limit memory: 1.4 GB of random data took 72 s and 1.5 GB of memory on the owner's PC. |
| 2026-12-06 | **Previews of archives and packed files** (Phase 6 task 2d; Claude's choices, no mockup: the list uses the text preview's box). Selecting an archive lists what's in it; Space shows it bigger. Inside one, files preview as anywhere else. **Text, code, Markdown and SVG are unpacked in memory, never onto the disk.** Photos, videos, PDF, Office and fonts need a real file for Windows to show them: a read-only copy in `%APPDATA%\Shile\unpacked`, taken away once its preview is no longer kept (the last 24) or Shile closes. Never copied out for a preview: programs, archives in archives, files over 100 MB, types Windows can't show, and **anything from an archive whose password was typed** (it would leave unlocked files and Windows' own thumbnails of them behind just by moving past; opening still works). Documents in a downloaded archive aren't handed to Windows' previewers, as with downloaded files. Over 4 seconds it gives up and says to open it. No thumbnails on the cards of the icons view inside archives. |
| 2026-12-06 | **Colour tags** (Phase 6 task 3; owner picked **L1**, dots after the name, several per item, with the names Urgent, To do, Waiting, Done, Work, Personal; the rest Claude's choices). Kept in Shile's own `tags.json`, **never in the files**. They stay on an item through everything Shile does to it (rename, move, undo, redo, also everything inside a moved folder). In the Recycle Bin they wait for the item and come back with it, and aren't given to another item that takes the name. Renamed or moved by another program on the same NTFS drive: found by Windows' number for the file. A file saved by replacing it keeps its tags (what's at the path wins). **Copies don't get the tags.** Not followed: another program moving an item to another drive, FAT drives and network places. An item that can't be found keeps its tags but isn't counted. Tagging isn't a Ctrl+Z step: choosing the tag again takes it off. Items inside an archive and a computer's shares can't be tagged. A tag's list is details only; no pasting or new items there (no folder to put them in). Keys Alt+1 to Alt+6, Alt+0. Not built: renaming the tags, and a `tag:` search word (add them if the owner asks). |
| 2026-12-06 | **Collection tray** (Phase 6 task 4; owner picked **Y1**, a shelf under the list; the rest Claude's choices). Gathering never touches the files. One tray for all windows and tabs, kept over a restart, at most 10,000 items. Copy keeps the tray; what was moved or recycled leaves it, what was skipped or failed stays. Items already in the folder are left out; an item inside a gathered folder goes with that folder when moving or recycling. Names taken are asked about, one Ctrl+Z takes it all back (the files go back, not into the tray). Recycle asks nothing, like Del, and says how many went. Items stay gathered when Shile moves or renames them; **not followed: what other programs rename or move** (the item then can't be found; take it out with its X). Can't be gathered: whole drives, items in an archive or in the Recycle Bin. The toolbar button is icon-only like its neighbours (the mockup had words). In a split window both sides have the shelf. Not shown on Home or in the Recycle Bin. Keys: Ctrl+K, C (add / take out), Ctrl+K, V (copy here), Ctrl+K, M (move here); Recycle and Empty are in the palette, without keys. |
| 2026-12-07 | **Settings page** (Phase 6 task 5; owner picked **N2**, the rest Claude's choices). Settings the View menu also has keep its names ("Shade alternate rows"), so the two agree. The picture shows made-up files; in Sidebar and Home page it shows their sections in order. The System theme tile is half light, half dark. **Custom accent**: a labelled "Custom" button after a divider, always with its palette icon, the picked colour beside it. A list of sections is put back by one arrow at its heading. The whole-PC drives show only while that search is on. Narrow pages drop the picture (under 900 px), then the categories' names (under 620 px). Choosing a category leaves a search. |
| 2026-12-07 | **Collapsible sidebar sections** (Phase 6 task 5b; owner's request, the details Claude's, no mockup). A click anywhere on a heading collapses or opens it; an arrow before the name, lined up with the folder tree's, shows which. Remembered (`collapsed_sections` in `settings.json`'s `sidebar`), the same in every window. Separate from hiding: a section hidden and shown again is as it was, and resetting the sections in Settings doesn't open them. While NETWORK is collapsed Shile doesn't start looking for computers (S7), as when it's hidden. Dropping a folder on a collapsed FAVORITES heading still adds it. Opening DRIVES doesn't jump to the current folder. No hover hint (it covered the next heading). |
| 2026-12-07 | **Comparing two folders looks like mockup M1** (owner's pick; Phase 6 task 6): both lists of the split view stay, matching items opposite each other, a "Not here" gap where one is missing, labels Only here / Newer / Older, a strip above with the counts and the copy buttons. |
| 2026-12-07 | **How items are compared** (Claude's): by name (letter case ignored), size and date, never by reading the files; dates within 2 seconds are equal (USB sticks round them). A folder on both sides is compared at any depth, hidden items included. Links, files without a date and unreadable folders are "unsure", never "same" or "missing". Equal dates but another size: different, and no copy is suggested (which to keep is the user's to say). |
| 2026-12-07 | **Comparing, what M1 left open** (Claude's): started by a button beside the split button (while split), Ctrl+K, B or the palette; it splits the window side by side if needed. Both lists show as details, ungrouped, in one order; the folders' own views aren't changed. A filter in either box filters both lists. Opening a folder both sides have takes the other side along, and so does going up, no higher than where it started; anywhere else ends it, as do another tab, layout or grouping, a subfolder search, or a top / bottom split. An item hidden on one side only still shows, so it's never called missing. Nothing is compared until both folders are completely listed, and an unreadable one is never taken for empty. Changes deep inside folders made by other programs show after F5. Archives can't be compared. |
| 2026-12-07 | **Copying across while comparing** (Claude's, following M1): each button goes by the selection on the side it copies *from*: with something selected there it copies that ("Copy selected"), otherwise everything missing or older on the other side, subfolders included. A selected file goes even if the other side's is newer (the question says so). A folder both sides have is never copied whole, only what's missing or older inside it. A filter limits it. The buttons wait while a folder concerned is still being checked, and while a copy runs. The "name already exists" question starts on Keep both as everywhere, never Replace; with clashes in several folders each row now says where it is. Copies into several folders can be tried again from their card. |
| 2026-12-07 | **Checking copies** (Phase 6 task 7; Claude's choices, no mockup: the operations cards as they are). Off until turned on: Settings ▸ Files and folders ▸ Copying ▸ Check copies. Every byte compared, not a checksum; the copy is read from the drive, not from Windows' memory (a drive's own built-in memory can't be bypassed). **Only copies Shile makes itself**: not moves (the original is gone by then), not Ctrl+Y, not extracting, not drops handed to Windows' own handler. A wrong copy is **reported and left where it is**, with "Copy it again", which asks as always: it starts on Keep both, never Replace, and says the one there is the wrong one (not "most likely the same file"). Both files differing in date means one was changed after copying: said so, not called a bad copy. Links aren't checked. All matching: a notice says so. Cancel during the check keeps the copies and says what wasn't checked. Ctrl+Z waits until the check is over. |
| 2026-12-07 | **Custom shortcuts** (Phase 6 task 8; Claude's choices, no mockup: the Shortcuts page as it is, its key chips now buttons). Click a key, press the new one; + adds another; "Remove this key"; arrows and "Reset this page" as elsewhere. Works at once in every window. A key another command has is asked about ("Use it here"); the loser keeps its other keys, or goes back to its own if the user had moved it. Putting a command back takes its own keys from whoever has them. **Can't be changed**: undo, redo, cut, copy, paste, select all (many messages promise Ctrl+Z), runs of keys (Ctrl+1 to 8, tags, icon sizes), arrows, Escape. **Can't be used**: keys that type (typing finds items), arrows, Tab and Space on their own, the Windows key, Alt+F4, Ctrl+K alone. Two keys in a row only after Ctrl+K. The key that opens Quick Look or Properties also closes it. A moved Delete (or Open, or Back) never acts while typing in a field. Only commands in the list can be changed; those without a key of their own (palette only) can't get one yet. |
| 2026-12-07 | **Phase 6 sweep (task 9).** `/code-review` of all of Phase 6 found 10, all fixed. Archives: **one folder spelled two ways** ("Docs", "docs") made extracting fail: it's one folder, spelled as first met; **long names lost their extension**: only names over Windows' 255 are cut, before the extension; **an item in more than 500 folders, one inside the other, is left out** (a harmful archive could crash Shile); **the Extract button went missing** once five archives had been opened: what each holds is now kept in numbers for all of them; **an archive that took the name of a real folder** ("Holiday.zip") wasn't recognised until a restart. Checking copies: a file **added to the original folder while copying** is said to be that, not a bad copy, and "Copy it again" isn't offered for it. Compressing, copying or renaming thousands of items no longer compares each with every other first. Tag names are in `strings::tags`; "dates within 2 seconds are the same" is one rule, `core::same_time`. |
| 2026-12-07 | **One running Shile** (Phase 7 task 1). Owner: a folder opened from elsewhere goes in a **new tab** of the window used last (default; "New window" in Settings ▸ Start-up); no icon near the clock. Claude's choices: a plain second start brings the window forward (or opens a new one, with "New window"); when Shile wasn't running, the folder is always a tab beside what it normally opens with; a file shows its folder with the file selected, never run (S5); an archive opens like a folder; always a new tab, even if one shows that folder. One Shile per data folder (so trials with another `APPDATA` stay apart) and a separate one when run as administrator. A new Shile waits for one that's closing to finish saving, and starts on its own after 10 s without an answer. What's handed over is only text naming places, checked on arrival. |
| 2026-12-07 | **Replace Explorer** (Phase 7 task 2; Claude's choices). One switch, off by default. It sets the user's own "open" for folders and drives and Win+E's command, nothing else: This PC, Control Panel and the like stay Explorer's. What was there before is written down in `HKCU\Software\Shile` first (beside what it undoes, so a lost data folder doesn't matter; gone when turned off) and put back exactly; a value another program changed since is left to it. At start-up the switch follows Windows: if another app took over, it goes off and a notice says so; it's never turned on again by itself. If Shile was moved, folders follow at its next start. **While it's on and Shile is deleted, folders can't be opened by double-click**, so the setting says to turn it off first (the uninstaller, task 6, must do it). **"Show in folder"**: Windows makes the asking app wait 20 s for an Explorer window, so Shile answers as one for a moment, after opening the folder (nothing tells beforehand whether an app waits, and opening mustn't be slower); only the first of several items is selected. **Stays in Explorer**: apps that start `explorer.exe` themselves, Explorer's taskbar button. Folders double-clicked inside Explorer open in Shile too (the same lookup; can't be told apart). "Open in File Explorer" is on every folder's right-click menu, the empty space's and the palette. |
| 2026-12-07 | **Taskbar button's menu** (Phase 7 task 3; Claude's choices). Favorites first (own names, own order), then recent folders, then "New window". Windows gives room for about 10 folders: at least 4 stay for recent ones; a favorite isn't repeated under recent. A folder opens where the "from other apps" setting says; "New window" always opens one. "Remove from this list": a recent folder is forgotten until opened again; **a favorite stays a favorite** and only leaves this menu (removing and adding it again brings it back). **If recent items are turned off in Windows' settings** Windows refuses folder sections: the favorites then go above "New window" under Windows' "Tasks" heading, recent folders are left out. No setting of its own. Windows keeps the menu in its own folder (`Recent\CustomDestinations`), one per program file: **the uninstaller (task 6) must remove it** (`ICustomDestinationList::DeleteList`). Also: folders opened in a new tab or window from the start now count as recent (they didn't). |
| 2026-12-07 | **Cloud folders** (Phase 7 task 4). Owner: the sign goes at the **end of the name**, no Status column. A cloud = online only, a tick = on this PC, a filled tick = always kept, arrows = waiting to sync; hovering says it in words, the preview pane and Properties have a "Cloud" line. Claude's choices: read from the folder listing alone, so it works for any service that uses Windows' cloud folders (OneDrive, Proton Drive, iCloud…) and nothing is opened. **An item the service hasn't taken in yet has no sign.** **A folder gets a tick only once everything in it was seen to be here** (found while measuring folder sizes; without sizes it has no sign). **Looking never downloads** (S5, S7): an online-only file shows its type's icon (so does a shortcut to one) and only a thumbnail Windows already has; folder sizes, the search list and the preview pane don't ask the cloud for the list of a folder never opened. Opening such a folder, a subfolder search and Properties do ask for its list (names only). "Always keep on this device" and "Free up space" are left to Windows' part of the right-click menu. **Known**: Windows' own menu parts can download a program (.exe) when it's right-clicked; that isn't Shile's code. |
| 2026-12-07 | **Network folders** (Phase 7 task 5; Claude's choices, the owner agreed to the two parts). **Signing in**: a shared folder that wants a user name and password (or says "access denied") has a "Sign in…" button under the message, which opens **Windows' own sign-in window**; Shile never sees the password. Only on a click, never by itself (a tab reopened at start-up mustn't bring up a window). Windows allows one account per computer at a time; the notice says so. **Network drives Windows remembers but hasn't connected** show faded under DRIVES and on Home ("Not connected"), and are connected when a folder on them is opened, with no question asked; what Windows remembers isn't changed. If that computer doesn't answer, the tab stays there (F5 tries again). A network drive goes by its shared folder's name ("media (Z:)"), its address on hover. **Not added**: mapping a new drive. Also: the preview pane no longer says "Contains: Nothing" for a folder that couldn't be read. |
| 2026-12-07 | **Installer and portable version** (Phase 7 task 6; the owner agreed to Inno Setup, the rest Claude's choices). **Installer**: for the current user, no administrator rights, in `%LOCALAPPDATA%\Programs\Shile` unless another folder is chosen; Start menu shortcut, desktop one only if ticked; running a newer one updates. Its own entry in Windows' list of apps is the only registry writing (S6: the user ran it, uninstalling removes it). **It never closes Shile** (it may be copying): it says so and waits. **Uninstalling** first has Shile give folders back to Explorer, and stops if that fails unless the user insists; then asks whether Shile's data goes too (**No by default**, S10), and deletes only files Shile makes. **Portable**: the same program with a folder "Shile data" beside it, which holds everything; the installer refuses such a folder. If a portable Shile that opens folders is moved, folders follow at its next start. **The packaged program has Microsoft's C runtime built in**: the everyday build needs `VCRUNTIME140.dll`, which a fresh PC may not have. **Not signed**: on other PCs Windows may warn about an unknown publisher (a certificate costs money). |
| 2026-12-07 | **Check for updates** (Phase 7 task 7). Owner: versions are published on Shile's own GitHub page, which goes public **after a check for anything risky to the owner** (task 8); Shile **downloads and installs** the update itself; people should see what changed. Claude's choices: a new Settings category, About; nothing goes online until its button is clicked (S7), and looking, downloading and installing are a click each. GitHub is told only "Shile", no version or anything about the PC. Of its answer only the version, the text and the installer's size and fingerprint are used, never an address. The installer runs only if it's exactly the file GitHub has the fingerprint of, checked again right before and held meanwhile (S5). That catches damage and swapped files, **not someone who got into the owner's GitHub account**: a signature of Shile's own would, and can be added later. Shile doesn't close for an update while files are being changed. Only an installed Shile updates itself; a portable one opens the version's page. What's new is shown in Shile as plain words (no links or pictures), for the newer version found, else for this one. |
| 2026-12-07 | **Going public** (Phase 7 task 8). Checked: all files and all 185 commits, messages, tags, pictures and sample archives. No passwords or keys; commits carry only GitHub's no-reply address. Personal details were in the docs, one test and the history; every ordinary build of `shile.exe` names the user's folder. **Owner's choices: clean code with a fresh history** (one first commit; the old history stays private) and the **MIT licence**. No library's licence stands in the way. **From now on nothing personal goes into files or commit messages** (CLAUDE.md). |
| 2026-12-07 | **Phase 7 sweep** (Claude's choices). Fixed from the review: an update could close Shile during an undo or redo; the About page could stay on "Starting the installer"; the installer could miss an open Shile (one started while another was closing, or in a folder with a comma); a folder asked for while Shile quits was lost; a shortcut to a computer that's off held up the other icons; a folder taken out of the taskbar menu and opened again was forgotten; the preview pane's Cloud line could differ from the list's sign. Found besides: **closing Shile during an undo or redo didn't wait for it** (S4): it's now stopped and waited for like any operation; what wasn't put back stays where it was. **Smaller program**: the whole program is optimised at once (a release build takes 7 to 12 minutes) and Shile's window code and some libraries are built for size (`Cargo.toml`). |
| 2026-12-08 | **Back returns to search results** (owner agreed to the suggestion and both choices). Back and Forward bring back the search a place was left with: words, filters, reach, sort, scroll position, the opened item selected; a Ctrl+F filter too. The earlier results show at once and the search runs again quietly. Up stays the containing folder, Escape ends a search, nothing is kept once Shile closes. The Back / Forward menus say "Search: “garden” in Whole PC". Claude's choices: a search is kept with the place it was typed in, not as a stop of its own; opening the very folder that was searched counts as a step, so Back returns from it too; the opened item doesn't jump to the top as "often opened" on coming back. |
| 2026-12-08 | **Searching from Home** (owner: "I am unable to search from home"). Home has the search box; with no folder there, it always searches the whole PC (Ctrl+F, Ctrl+Shift+F and F3 alike), the panel lists only that, and results replace the page while something is typed. With the index off, typing shows the card offering it. Pasting and new folders are refused in those results, as in a tag's list. The sort and preview buttons join the toolbar once the keyboard leaves the box, so it doesn't jump while typing. |
| 2026-12-08 | **Folder tree deep down** (owner picked "Fold the levels above" of three). From five levels below the drive, the levels in between become one row ("… 4 folders above") and the tree starts again two levels above the current folder. A click on the row shows them, another folds them; hovering any tree row gives its full path. Claude's choices: the tree keeps its starting point while you move around just below it (up to five levels from it), so rows don't shift at every click; folders opened with the arrows alone, without going there, aren't folded. |
| 2026-12-08 | **Sidebar and preview pane can be dragged wider or narrower** (owner). Limits: sidebar 160–560, preview pane 220–800; double-click for the usual 220 / 290. One width for every window, remembered. The list keeps at least 400. Up to its usual width the preview pane leaves the list's columns whole; dragged wider, the list gives way and scrolls sideways. |
| 2026-12-08 | **Default view in Settings** (owner). Files and folders ▸ Folders gains "Show folders as" (Details or Icons), "Picture size" and "Group folders by" beside "Sort folders by"; folders with their own view keep it. Columns isn't offered: it's a tab's mode, never a default (2026-12-05). |
| 2026-12-08 | **Only the public repository from now on** (owner). `shile-private` is locked and kept to look back on. Pushing to the public one still needs the owner's word each time. |
| 2026-12-08 | **The folder tree folds when opened with the arrows too** (owner: it was still messy; with "Open to the current folder" off it never folded). Replaces "folders opened with the arrows alone aren't folded" above. At most four levels show below a drive or below the "folders above" row. Claude's choices: each drive folds on its own; opening another part of a drive closes what was open deeper than that elsewhere on it; closing the folder the tree starts from goes back up; the sidebar scrolls along so the clicked row stays put where it can. |
| 2026-12-08 | **Tab styles** (owner, after seeing the mockups: all of them, and more, with the user picking one in Settings; inactive tabs always have a faint see-through fill, not only on hover). Built the same day: §12, "Tab styles task list". They go into 0.1.1, which waits for them. Claude's choices: ten styles, Classic (today's) as the default, the names, the last four styles (E6 to E9). |
| 2026-12-08 | **A slider for how much inactive tabs' background shows** (owner), under the tab styles in Settings. Claude's choices: 0 to 100 % in steps of 5, for every style alike; 15 % is the faint look the owner had settled on and the default; 100 % is 8 % opaque, the most that keeps names readable. |
| 2026-12-08 | **Quiet index** (owner: the search list always up to date with the least work for the drives; agreed after a look at how Arke does it, RESEARCH.md §5). Order: save only the changes; test reading Windows' change journal without administrator rights, and catch up from it if that works; then "Keep running in the background" and "Start with Windows", two switches, **both off by default**; an administrator helper only if the journal test fails and the owner still wants it. The icon by the clock shows only while background running is on (replaces "no icon near the clock", 2026-12-07, for that case). Not copied: Arke's rule of reading again only once the list is 24 hours old, as new files could be missing from results without a word. Task list in §12. |
| 2026-12-08 | **"System tray"** is what Shile's texts and the installer call the place of its icon (owner: that's the name people know), not "by the clock". |
| 2026-12-08 | **Start with Windows** (Quiet index task 5; Claude's choices). Its own group "When Windows starts". No value in the settings file: the shortcut in the Startup folder is the setting, so the switch can't disagree with it. If the user turned Shile off in Windows' own Startup settings, Shile doesn't get round that: it says where to allow it. Something else called Shile in the Startup folder is never touched. No drive is read in the first 3 minutes; catching up from the journal isn't held up. |
| 2026-12-08 | **Keep running in the background** (Quiet index task 4). Owner: the wording as shown; the icon's menu is Open Shile and Quit Shile; **the icon is there the whole time the setting is on**, window or not; **closing the last window doesn't stop a copy**: it goes on, and the window opens again if Shile has to ask something or something wasn't done. Quitting from the icon stops it, as closing did. Claude's choices: the name question of a copy whose window closed is asked in another open window too, instead of cancelling it (also with the setting off); closing a window while such a question is open still cancels that copy; typed archive passwords are forgotten when the last window closes and nothing is being unpacked ("until you close Shile"); with no window, whatever is asked for opens in a tab, as at a start; Windows' own "too big for the Recycle Bin" question is asked without a window if that one has closed (before, Windows took it for a no). |
| 2026-12-08 | **Catching up from the change journal** (Quiet index task 3; Claude's choices, nothing visible). Only folders made or renamed are looked up by number, not files: their folder's listing shows them, compared by exact name, size, date and flags as a full read would see them. Nothing of the list's own format changed: the place in the journal is in the small file beside it, so lists from 0.1.1 are read once more, then followed. The place saved is always on the early side (changes replayed twice do no harm). A weekly full read comes after catching up, not instead of it. |

## 11. Open questions for the owner

Make a new version with the quiet index (0.1.2)? Asked 2026-12-08.

---

## 12. Status

**Current phase:** Phase 7 is finished and tagged `phase-7` (2026-12-07); the owner is skipping Phase 8 (speed extras) for now. **The repository `Shile` (remote `public`) is public since 2026-12-07**; work happens on the local branch `public`. The history before that stays in the private `shile-private` (remote `origin`, local `main`), locked since 2026-12-08: only for looking back. How to send changes to the public one: Phase 7 task 8, "Later changes".

**Back returns to search results, and searching from Home: built 2026-12-08, waiting for the owner to try them** (§10, §5, DESIGN.md "Search"). All tests pass, clippy and fmt clean, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): from Home with the index off (the card) and on; scrolled results, a folder opened, Back (same scroll, folder selected), a folder deleted meanwhile (gone from the results), Forward, the Back menu's line; a filter typed in the opened folder before Back; a Ctrl+F filter and a subfolder search come back to; New folder refused in Home's results; Escape; side by side. Not tried: Ctrl+V in Home's results (the same check as New folder's), "Open file location" then Back, a tag's filter, `content:` searches, light theme.

**Folded tree, draggable pane widths, default view settings: built 2026-12-08, waiting for the owner to try them** (§10, §5). The tree now folds with the arrows too, after the owner found it didn't; checked by script with "Open to the current folder" off, seven levels deep. Tests pass, clippy and fmt clean, self-review done. Checked by script with screenshots in a sandbox: a folder 11 levels deep (folded, unfolded, tooltips), both edges dragged, double-click on the sidebar's, the preview pane dragged past the columns, side by side with a wide sidebar, the new settings, Icons as the default with one folder kept on Details. Not tried: top / bottom split, another interface size, light theme, two windows, a Windows preview (PDF) while its pane is dragged.

**Tab styles, and a slider for inactive tabs' background: built and pushed 2026-12-08 (owner's word)** (the task list "Tab styles" below; §10, §5, DESIGN.md "Tab styles"). Tests pass, clippy and fmt clean, self-review done. Checked by script with screenshots in a sandbox: all ten styles in dark and light, at 80 % and 150 %, with Mica, crowded, left | right; top / bottom in Browser, Strip and Blocks; a tab dragged along the row (five styles); ✕ on hover (Slanted); the tiles, the slider, both reset arrows, the settings search, the page wide and narrow; the slider at 0, 50 and 100 % (four styles). **Not tried**: files dragged over a tab, a tab dragged out of its window, two windows. Known: in dark, with the slider from about half way, inactive tabs are as light as or lighter than the open one in the styles whose open tab is `surface` (Classic, Browser, Slanted, Blocks). E6 to E9 (Outline, Solid, Slanted, Blocks) are in; the owner was asked whether all four stay and hasn't said.

**Keep running in the background (quiet index task 4): built 2026-12-08, waiting for the owner to try it** (§10, §5; what was checked is in the task list "Quiet index" below). 1,520 tests pass, clippy and fmt clean, self-review done.

**Start with Windows (quiet index task 5): built 2026-12-08, waiting for the owner to try it** (§10, §5; what was checked is in the task list "Quiet index" below). 1,528 tests pass, clippy and fmt clean, self-review done.

**The quiet index is finished (2026-12-08; task list below). Next: ask the owner whether to make a new version** (0.1.2: its part in `CHANGELOG.md` and the version in `Cargo.toml` are still to write), and what comes after. Committed on `public`, not pushed. **Task 3 (catch up from the journal) built 2026-12-08**: nothing visible but the list being current at once after a start; new tests on a pretend journal and the fake disk, all pass, self-review done; checked on all internal drives and in the real app (results in the task list). **Task 1 (save only the changes) built 2026-12-08**: nothing visible; new tests, all pass, self-review done; checked in the real app with a scratch data folder (a file made, Shile closed in about 0.1 s having written 2.7 KB for C: instead of 55 MB, the changes there at the next start before any read). Not tried: the uninstaller's two new lines, signing out or shutting down with Shile open. **Task 2 (the change journal test) done 2026-12-08: good enough**, with the rule to build and the numbers in the task list.

**Also waiting: the owner updates from 0.1.0 to 0.1.1 inside Shile** (Settings ▸ About), the first real update, and says how it went.

**0.1.1 is published** (owner's word, 2026-12-08), built on GitHub from commit `439f966`, tag `v0.1.1` (in that repository only). Checked without signing in: the newest version's answer Shile asks for, and both downloads (same fingerprints as the build's). Not tried by Claude: running the installer, and the update inside Shile. A problem found now needs a 0.1.2.

**0.1.0 is published** (owner, 2026-12-08), built on GitHub from `public` at tag `v0.1.0` (in that repository only). Checked without signing in: the newest version's answer Shile asks for, both downloads (same fingerprints as the build's) and GitHub's proof of where they were made. The owner's banner is up. **Not tried: "Check for updates" in an installed Shile** (it should say 0.1.0 is the newest), and a real update: 0.1.1, with the search changes above, will be the first.

**Phase 7 (done):** task list agreed with the owner 2026-12-07 (below). **Task 1 (one running Shile) built 2026-12-07, waiting for the owner to try it** (§10, §5). Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): started with a folder, then a file (its folder, the file selected), a zip, `C:\`, a missing folder, each in a new tab; a minimised window brought back; a plain second start; closed and started again at once (waited, then opened with its tabs); three started together (one stayed, three windows); "New window"; over another app (came to the front); the setting. Not tried: a network folder that doesn't answer, run as administrator, light theme, a split window. A debug build started from elsewhere opens a console window, which can take the front from Shile (release builds have none). **Task 2 (replace Explorer) built 2026-12-07, waiting for the owner to try it** (§10, §5): Settings ▸ Start-up ▸ "Open folders with Shile". Checked for real on the owner's PC with their OK (turned on for moments, put back each time, the affected registry keys compared with a saved copy: no differences), with screenshots and `APPDATA` pointed at a scratch folder: a folder, a drive and a folder shortcut opened by other programs, Win+E, "show in folder" (Windows' own call) with Shile closed and running (item selected, the asking app answered in 0.2 s), the switch on and off, "Open in File Explorer" from the empty space's menu while it's on. Not tried: Windows 10, a real browser's "Show in folder", network folders, "New window" together with "show in folder", another file manager taking over, a moved Shile (tests only), light theme. **Task 3 (taskbar button's menu) built 2026-12-07, waiting for the owner to try it** (§10, §5): new tests, all pass, self-review done. Checked by script with screenshots (`APPDATA` pointed at a scratch folder), with recent items off in Windows: favorites with their pictures (known folders, a drive, a network share, an own name), more than fit, the dividing line, "New window"; the menu's command lines run by hand (a drive, a new window, a folder in a new window). **Not tried: clicking an entry in the real menu** (Windows would start Shile with the owner's own data), **the Favorites and Recent folders headings** (need recent items turned on in Windows), "Remove from this list", pinned entries, Windows 10. The owner's pinned taskbar button is the release build of Phase 6, which has none of Phase 7. The owner wants no release build for now (2026-12-07: more is still being added). **Task 4 (cloud folders) built 2026-12-07, waiting for the owner to try it** (§10, §5): checked by script with screenshots on a pretend cloud drive (`APPDATA` pointed at a scratch folder): all the signs, dark and light, in the list, icons and columns, the hover text, Properties, the preview pane on many kinds of online file, a file downloaded by another program (its sign changed by itself), an ordinary shortcut to an online program (found and fixed: it was downloaded for its icon). Shile itself downloaded nothing. **Not tried: a real service** (none was running), "Always keep" / "Free up space" in the menu, Windows 10, a split window. **Task 5 (network folders) built 2026-12-07, waiting for the owner to try it** (§10, §5): new tests, all pass, self-review done. Checked by script with screenshots (`APPDATA` pointed at a scratch folder) with a pretend network drive leading back to this PC, with the owner's OK and removed afterwards (nothing left in the registry): shown as not connected and not connected by itself, connected on opening (the drive and a deeper folder), a computer that doesn't exist, F5 once it did, disconnected by another program (the tab went Home), the Sign in button and Windows' window, dark and (the drive only) light. **Not tried: really signing in, a wrong password, Cancel** (Windows' window ignores scripted keys and clicks), a real other computer, the icons and column views, Windows 10. **Task 6 (installer and portable version) built 2026-12-07** (§10, §5): new tests, all pass, self-review done. Tried for real on the owner's PC with their OK as "Shile Trial" (debug build, a scratch folder, `APPDATA` pointed at a scratch folder), with screenshots: installing, updating, refused while Shile is open, uninstalling with "Open folders with Shile" on (folders back by themselves), keeping and deleting the data (a file of the user's and a linked folder left alone), a portable folder refused, the portable version and moving it. Afterwards the registry keys, Start menu, desktop, taskbar menus and the owner's data were the same as before. **Not tried: a release build of the packages** (the owner wants none yet: task 9 runs `installer\package.ps1` without `-Trial`), another PC, Windows 10, light theme, the desktop shortcut, uninstalling from Windows' Settings, the question when folders can't be given back. **Task 7 (check for updates, and what's new) built 2026-12-07, waiting for the owner to try it** (§10, §5): Settings ▸ About. New tests, all pass, self-review done. Checked by script with screenshots (`APPDATA` pointed at a scratch folder) against a pretend page on this PC: nothing sent before the click, a newer version, the same one, none published, downloading, Cancel, a damaged download (refused, nothing left), a copy that isn't installed (its page offered), dark and light; the real GitHub (answers "none published": the repository is private). With the owner's OK an installed "Shile Trial" 0.1.0 really updated itself to a pretend 0.2.0 (closed, installed, opened again in about 5 s, its installer cleared away), then was uninstalled: list of apps, shortcuts and the owner's data the same as before. **Not tried: a real published version**, "See it on GitHub" and "Open the download page" (the browser opening), updating while files are being copied, no internet connection (a test covers an unreachable server), a narrow window, Windows 10. **Task 8 (the check before Shile goes public) done 2026-12-07** (§10, task list): files cleaned, MIT licence, `README.md`, the packages carry `Licences.txt` and no longer name this PC's folders. Nothing is public yet; the steps are in the task list. Checked: the trial packages made (a debug build still holds the user's folder twice, from two libraries' debug-only code, so the trial only warns). **Not tried: a release build with the new flags and its strict check** (task 9), installing the trial with `Licences.txt` in it, uninstalling it. **Task 9 (the phase sweep) done 2026-12-07** (§10, task list). Phase 6 is finished and tagged `phase-6`.

**Phase 6 (done):** task list agreed with the owner 2026-12-06 (below). **Task 1 (batch rename) built 2026-12-06 (owner's pick B1), waiting for the owner to try it**: select several items, F2. **Phase 6 task 2 (archives; owner picked Z1): part 2a (going inside an archive, read-only) built 2026-12-06, waiting for the owner to try it**: double-click a zip, 7z or tar. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): zip, tar.gz, 7z, subfolders, dates, Up (the archive selected), subfolder search inside, Del / F2 / Ctrl+V / Enter refused, a broken zip's message, a real folder called "real folder.zip". Not tried: light theme, icons and column views, a split window, a big .tar.gz, a network drive. **Part 2b-1 (the Extract button, its menu, passwords) built 2026-12-06, waiting for the owner to try it** (§10, §5): new tests on the fake disk and on real temporary folders, all 1,206 tests pass, review pass done (nothing unsafe found). Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): into a new folder (contents, dates, download note), Ctrl+Z and Ctrl+Y, one selected file straight into a folder with its name taken (Keep both), a locked zip (wrong password, then right), a 7z whose list is locked (opened after the password), the card's progress, pause, resume and Cancel on a slow 858 MB one, and closing Shile part-way (nothing left behind after either). Not tried: "Choose a folder…", light theme, a USB stick or network drive, really running out of space. A power cut part-way would leave a folder called "Shile is extracting (temporary …)", safe to delete. **Part 2b-2 (opening packed files, Ctrl+C and drags out) built 2026-12-06, waiting for the owner to try it** (§10, §5): new tests on real temporary folders, all tests pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): a text file opened (read-only copy, the notice), a program refused, Ctrl+C of files and a folder pasted in another tab and undone, a folder dragged onto another tab ("Copy to out") and undone, Ctrl+C in a locked zip (the question, then copied), a drag let go before 1.5 GB was unpacked ("ready, drag it now"), the card on a slow one, closing (folder and clipboard cleared), Shile killed and started again (leftovers cleared, a file added there by hand kept). Not tried: dropping on Explorer or another program, right-button drags, a drag from the icons and column views, light theme, Cancel on the card here, Shile killed half-way through unpacking (a test covers it). **Part 2c (making an archive, card K1) built 2026-12-06, waiting for the owner to try it** (§10, §5): Ctrl+K, Z or right-click ▸ Compress…. New tests on the fake disk and on real temporary folders, all tests pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): a locked zip (7-Zip reads it as AES-256), a 7z (unpacked by Windows' own `tar`: same contents and dates), a tar.gz, a taken name, the free name offered, Ctrl+Z and Ctrl+Y, the right-click entry, opening the result in Shile, progress and Cancel on 1.4 GB (nothing left behind), dark and light, and that batch rename looks as before. Not tried in the app: pause, items from search results, links and OneDrive files, a name taken meanwhile, a network drive or USB stick, really running out of space. On big 7z files the progress bar moves in jumps and can show 0 bytes/s between them. A power cut part-way would leave a folder called "Shile is compressing (temporary …)", safe to delete. **Part 2d (an archive's contents in the preview pane; previews and Quick Look of packed files) built 2026-12-06, waiting for the owner to try it** (§10, §5): new tests, all pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): the contents of a zip, a tar.gz and a 7z in the pane, of a zip in Quick Look, 6,060 items (cut at 5,000), an empty, a broken and a locked one (listed after its password), a 60 GB tar.gz (gives up, says so); inside: text, code, Markdown, SVG, a folder's counts, a program (icon only), a photo and a PDF (pane and Quick Look), a PDF in a downloaded zip (refused, says why), a locked text file's note; nothing on the disk for text, everything cleared on closing; dark and light. Not tried in the app: a video, Office files, a photo in an archive whose password was typed (a test covers it), online-only archives, a network drive. Archives (task 2) are complete. **Task 3 (colour tags, owner's pick L1) built 2026-12-06, waiting for the owner to try it** (§10, §5): new tests, all pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): tagging by key and from the right-click menu, the Tag button's menu and the "⋯" menu, dots in the details list, icons and column views, a tagged file moved and a tagged folder renamed by another program, a tag's list (rename, delete, undo, paste refused, an empty tag, reopened after a restart), dark and light. Not tried in the app: dragging from a tag's list, moving to a favorite from it, network places, USB sticks, a drive that's unplugged. **Task 4 (collection tray, owner's pick Y1) built 2026-12-06, waiting for the owner to try it** (§10, §5): new tests on the fake disk, all pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): adding by key, by right-click and by dragging onto the shelf, taking one out, move with a name taken (skipped, stays in the tray) and Ctrl+Z, copy with Keep both, recycle and Ctrl+Z, kept over a restart, split side by side, a narrow window, a tag's list (buttons off), dark and light. Not tried in the app: the toolbar button and the "⋯" row by mouse, icons and column views, two windows, a long move with the tab closed meanwhile, network places, USB sticks, hundreds of items. **Task 4b (wrong message after deleting something too big for the Recycle Bin) fixed 2026-12-07, waiting for the owner to try it.** **Task 5 (settings redesign, owner's pick N2) built 2026-12-07, waiting for the owner to try it** (§10, §5): new tests, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): every category, the picture following the settings, reset arrows, dots, "Reset this page", search and Escape, a custom accent before and after picking, the Interface size drop-down, moving and hiding sections, renaming a workspace, whole-PC search turned on and off, a split window, 150 %, dark and light. Not tried in the app: choosing a start folder, hidden drives in the list, deleting a workspace, two windows; a settings page under about 250 px wide (a split 700 px window) runs over its edge. **Task 5b (collapsible sidebar sections) built 2026-12-07, waiting for the owner to try it** (§10, §5): new tests, all pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): each section collapsed, kept over a restart, the heading's right-click menu, Drives opened again while in a folder, Favorites collapsed while a favorite was being renamed, dark and light. Not tried in the app: dropping onto a collapsed heading, two windows, starting with Network collapsed. Next: task 6 (compare two folders): owner picked mockup M1; part 6a (the comparing) built 2026-12-07. **Part 6b (showing it, reads only) built 2026-12-07, waiting for the owner to try it** (§10, §5): new tests, all pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): the button, Ctrl+K, B, refused at Home, labels and gaps, scrolling either side and by key, hiding matching items, into a folder and up again, a folder only one side has, sorting, filtering, changes by another program, Ctrl+A, ending by layout and by new tab, from top / bottom, a narrow window, dark and light. Not tried in the app: a folder that can't be read, network places, USB sticks, huge folders (measured apart: lining up 10,000 items takes 8 ms, 100,000 about 100 ms per side, on the window's thread), two windows. **Part 6c (copying across) built 2026-12-07, waiting for the owner to try it** (§10, §5): new fake-disk tests, all pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): missing and newer to the right (5 items, two of them deep inside a folder, two replaced after the question), "nothing to copy", one Ctrl+Z (all back, the old versions too), a selected folder to the left (only what was missing inside), 1500 / 1150 / 640 px windows, dark and light. Not tried in the app: missing and newer to the left, a selected older file, Keep both / Skip / Cancel in the question, Ctrl+Y, a filter while copying (a test covers it), a long copy (pause, Cancel, ending the comparison meanwhile), "Try again", network places, USB sticks. Task 6 is complete. **Task 7 (checking copies) built 2026-12-07, waiting for the owner to try it** (§10, §5): new tests on the fake disk and on real temporary folders, all pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): 10 files (2.8 GB, hidden ones and ones deep inside a folder) all matching, one letter changed in a copy during the check (found, "Copy it again", Replace, checked again), pause and Cancel while copying and while checking, the setting found by searching "verify", dark and light. Not tried in the app: USB sticks, network places, a file in use, an original changed meanwhile (tests cover these two), turning the switch by mouse, two windows. **Task 8 (custom keyboard shortcuts) built 2026-12-07, waiting for the owner to try it** (§10, §5): new tests, all pass, self-review done. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): a key replaced, added and taken from another command, keys refused (a letter, Ctrl+Z), Ctrl+K and a second key, Ctrl+Shift+8, clicking away, "Remove this key", a reset arrow, "Reset this page", kept over a restart, Delete on F8 (works in the list, does nothing in the filter box, old key dead, Ctrl+Z), Quick Look on F9 (opens and closes), tooltips and the filter box's hint naming the new keys, dark and light. Not tried in the app: two windows, a split or narrow window, keyboards other than this PC's. **Task 9 (the phase sweep) done 2026-12-07** (§10, task list). **Phase 5 (search) finished and tagged `phase-5` 2026-12-06** (owner skipped the checklist; fix what comes up in use). Phase 5 notes: **Phase 4 finished and tagged `phase-4` 2026-12-06** (owner
skipped the checklist). Phase 5 task list agreed 2026-12-06 after studying Arke's search (§10,
RESEARCH.md §5). Task 0 (app icon) done 2026-12-06 (it was already in place). Task 1 done 2026-12-06: owner picked mockup **R1** (panel under the search box) and keys **A** (Ctrl+F this folder, Ctrl+Shift+F subfolders, F3 whole PC); §10, DESIGN.md "Search". Task 2 (search words, `core::search`) done 2026-12-06, nothing visible yet. Task 3 split in two (3a the walk and results, 3b the panel and highlights). **Task 3a (subfolder search) built 2026-12-06, waiting for the owner to try it**: Ctrl+Shift+F, type, results from every folder below stream into the list with a Folder column; "Similar results" for near-misses; right-click a result for "Open file location"; Escape goes back. **Task 3b (the panel under the search box, highlighted letters) built 2026-12-06, waiting for the owner to try it**: Ctrl+F or Ctrl+Shift+F shows the panel (where to search, with keys; Try examples); typed letters bold and underlined in results. **Task 4 (filter buttons) built 2026-12-06, waiting for the owner to try it**: Type, Date and Size rows of buttons in the panel; a click writes the word into the box (a second click takes it out), and typed filters light their button. **Task 5a (whole-PC name index: build and save) done 2026-12-06**, nothing visible: measured on the owner's drives, 3.3 million items in 122 MB, C: read in 17 s; loaded at start in a fraction of a second (§10). **Task 5b (keeping it current) done 2026-12-06**, nothing visible: each drive watched whole, changes kept beside the list and folded in and saved, the drive read again when changes are lost or the saved list is over 10 minutes old (§10, §5); checked in the app on C: (changes followed, idle CPU unchanged). **Task 5c (the whole-PC reach and Settings ▸ Search) built 2026-12-06, waiting for the owner to try it**: F3 searches every ticked drive's list at once; Settings ▸ Search has the switch (off), a tick per drive with its state, and "Rebuild now"; subfolder searches answer from the list where it covers the folder; a card offers to turn it on while it's off (§10, §5). **Task 6 (searching inside files, `content:`) built 2026-12-06, waiting for the owner to try it**: `content:word` or `content:"due date"` with Subfolders or Whole PC finds text, Office and PDF files by what's in them, the line found shown under the name (§10, §5, §5.5). **Task 7 (often-opened first) built 2026-12-06, waiting for the owner to try it**: what's opened in Shile comes first in Subfolders and Whole PC results; Settings ▸ Search ▸ What you open turns it off and clears it (§10, §5). **Task 8 (the phase sweep) done 2026-12-06** (§10): the review's findings fixed, among them names like `2026-report` not being found as typed; measurements and the Phase 5 checklist written. 

**Phase 4 (done):** **Task 4 (preview pane, part 2: Windows'
previewers) built 2026-12-05, waiting for the owner to try it** (§10, §5.5): PDF, fonts and any
type with a Windows previewer (Office's, Outlook's once installed) shown live in the pane by a
third helper; hidden while a menu covers it; downloaded files not previewed until unblocked.
Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): PDF
(Edge's previewer), font (Windows'), the View menu over the pane (previewer hides, comes back),
a downloaded PDF (the note), text after a PDF (Shile's own again), the helper killed (a new one
shows the PDF again by itself), arrow keys still move the list, idle CPU unchanged (16 ms in
10 s). Not tried: Office files, a pane scrolled part-way.
Archive contents: left for Phase 6 (§10). **Task 5 (Quick Look, owner's pick Q1) built
2026-12-05, waiting for the owner to try it**: Space opens a card over the window. Checked by
script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): a big photo (sharp,
fitted), a tiny one (kept small), Markdown, code, a PDF (Windows' previewer in the card; back in
the pane after closing), a folder (counts), arrows by key and by click, Enter on a folder (opened),
Space / Escape / × / click outside (closed, keyboard back on the list), "my n" typed fast (selects
"my notes.txt", no card). Not tried: light theme, a small window, Office files. **Task 6a (Properties card, owner's pick P1) built
2026-12-05, waiting for the owner to try it**: Alt+Enter shows the focused item (or the folder shown)
in a card: facts, dates, attributes, where a folder's space goes, a file's SHA-256 on request,
"Windows' Properties…". Checked by script with screenshots in a sandbox (`APPDATA` pointed at a
scratch folder): a folder (space rows, sizes, counts), a file (size on disk 0 bytes for a 78-byte
file, as Windows' own window showed), ↓ to the next item, the fingerprint (same as
`Get-FileHash`), Windows' Properties window opening from the helper, Escape (the list keeps the
keyboard), the folder itself with nothing selected, a click on a space row (opened that folder).
Found and fixed while checking: a crash on opening (the card read the view while it was busy).
Not tried: light theme, a small window, a huge folder or a network one. **Task 6b (Unblock and the
Read-only / Hidden ticks) built 2026-12-05, waiting for the owner to try it** (§10, §5): through
the engine, one Ctrl+Z each (also inside the card). 15 fake-disk tests, 7 real-disk tests, review
pass done (found and fixed: Windows refuses to change a read-only file's streams, so the mark is
lifted for that moment; a stale preview cache after unblocking). Checked by script with
screenshots in a sandbox (`APPDATA` pointed at a scratch folder): Unblock on a downloaded .exe
(note gone, date kept, "Unblocked. Ctrl+Z blocks it again."), Ctrl+Z in the card (the same note
back), Hidden and Read-only ticked (the file left the list, the card stayed on it), Unblock on that
read-only hidden file, three Ctrl+Z (all back as it was), ↓ to a folder (Hidden tick only), a
downloaded PDF (the pane's note, then the live preview after Unblock, the note again after Ctrl+Z
from the list). Not tried: light theme, several windows, a network drive. **Task 7 (folder sizes in
the Size column) built 2026-12-05, waiting for the owner to try it** (§10, §5): measured in the
background, remembered for 10 minutes, sorted by size, a switch in Settings. Checked by script with
screenshots in a sandbox (`APPDATA` pointed at a scratch folder): sizes right (7.6 MB, 391 KB,
1.2 KB, 0 bytes), sort by size (folders by size, then files), a file added by another program (shown
after F5, re-sorted), a paste in Shile (the folder's size updated without F5), C:\ ("…" while
measuring, "≥ 31 GB" for Program Files, done in seconds), the switch off (sizes gone). Not tried:
light theme, a network drive (skipped by design), a huge folder of folders. **Task 8a (group by,
in the details list) built 2026-12-05, waiting for the owner to try it** (§10, §5): View menu
"Group by" (None, Type, Date modified, Date created, Size), Ctrl+K, G, palette; remembered per
folder; a heading's click folds its group. Checked by script with screenshots in a sandbox
(`APPDATA` pointed at a scratch folder): by type (folders first, then A–Z), by date modified
(Today … 2025, 2024), by size (Folders, Empty, Tiny, Small, Medium), two groups folded (↓ skipped
their items), the View menu's new section, a box drawn across headings (5 selected), icons and
back to details (still grouped), the grouping kept after closing and reopening. Found and fixed
while checking (from task 2): the first switch to icons in a new window scrolled past every card.
Not tried: light theme, a huge folder (grouping runs on the window's thread; 100,000 items not
measured yet, do it in the sweep), a split window. **Task 8b (grouping in the icons view) built
2026-12-05, waiting for the owner to try it** (§10, §5): each group starts on a fresh line of cards
under the details list's heading; a heading's click folds it; the View menu's Group by shows in
both layouts (choosing one no longer switches to details). Checked by script with screenshots in a
sandbox (`APPDATA` pointed at a scratch folder): grouped by type (Folder, BIN, JSON, MD, RS, TXT),
two groups folded (↓ from a folder jumped over them into the next group), a box drawn across two
headings (exactly the 7 cards it touched), the View menu in icons, the grouping and layout kept
after a restart, System32 (5,110 items: End, Page Up ×3, quick), details still right. Found and
fixed while checking: Home (or any move to a group's first line) scrolled the heading out of
sight, in both layouts. Not tried: light theme, a split window, a network folder. **Task 9
(folders expanding inline) built 2026-12-05, waiting for the owner to try it** (§10, §5): "Expand
folders in the list" in the View menu (Ctrl+K, T; off by default) gives folder rows an arrow;
→ / ← open, step in, step out, close. Checked by script with screenshots in a sandbox (`APPDATA`
pointed at a scratch folder): arrows lined up, opening two levels, the keys, a file added by
another program inside an open folder (shown by itself), the filter (a match inside shows with its
folders above it), Windows' menu on two items from different folders (first refused by Windows:
fixed), Del on a nested file and Ctrl+Z, F2 on a nested file (renamed, still selected), grouped by
type (nested items stay under their folder), the switch off and on, icons and back (closed),
nested folder sizes. Found and fixed while checking: folder sizes never showed in the folder Shile
started in (until something changed), because the drive wasn't known to be local yet. Not tried:
dragging nested items out (several folders at once now go through the desktop's description, as
the menu does), light theme, a network folder, a folder of 100,000 items opened inline (the rows
are woven on the window's thread: measure in the sweep). **Task 10 (column view) built 2026-12-05,
waiting for the owner to try it** (§10, §5; DESIGN.md "Column view"): the folders above at the
left, the folder shown as the live column, the cursor's folder's items at the right; → / ← walk
the tree; a tab mode (leaving it forgets it everywhere); Ctrl+Shift+7. Checked by script with
screenshots in a sandbox (`APPDATA` pointed at a scratch folder): the columns and the marked path,
↓ onto a folder (its items at the right), → into it (first item selected, still columns), ← back
(the folder left selected), a click in a left column (moved there, item selected), the View menu
(three layouts, no Group by in columns), a restart in the folder it was chosen in (columns again),
Details chosen then a subfolder opened (stayed details), F2 in the column (field in place), a file
under the cursor (no right column; preview pane), an empty folder ("Nothing here"), System32 (5,110
items, quick; the parent column centred on it). Not tried: light theme, a split window, a network
share, dragging out of or onto the column, a side column changed by another program (shows after
F5 by design). **Task 11 (the Phase 4 sweep) done 2026-12-05 except the tag** (§10): 914 tests + 14 real-disk ones pass; the review's 7 findings fixed and committed; measurements in the task list (all targets met; the 100k-item grouping and inline checks the earlier tasks left for the sweep: 36–66 ms); Phase 4 checklist in CHECKLIST.md. **Next: the owner tries the Phase 4 checklist (or skips it, as for Phase 3), then tag `phase-4` and agree the Phase 5 (search) task list with the owner.**

**Phase 4 touch-ups (2026-12-05, owner's list, in progress):** (1) column view: a right-click on a side column's item (the last column too) moves there as a click does, then opens the item's menu (`after_load::Then::Menu`); right-click selecting the row (and so opening the column at the right) is kept, as Explorer and Finder do. (2) Right-click menus open faster: a spare menu helper now makes three unshown menus while it waits (`shell_menu::menu::warm_up`), so Windows' add-ons are loaded before the real one: measured 0.26–0.39 s → 0.04–0.07 s to make the menu. The first helper now starts 0.5 s after launch (was 3 s), and one started because no spare was ready skips the warm-up, so the first menu after launch is quick too. (3) The workspace picker uses the workspace (layers) icon. Committed and pushed 2026-12-05. (4) **Custom accent colour** (owner's request; §10, §5): a seventh swatch opens a colour picker card; the colour is used exactly as picked. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): the card (dark and light), dragging the hue bar (past its end too) and the square, a typed code (`#3A7BD5`), Use colour (settings file `"accent": "#3a7bd5"`; tab bar, swatch and switch pixels exactly `#3a7bd5` in dark and in light), reopened on the custom colour, Escape (nothing changed), a preset afterwards (the custom swatch kept the colour). 923 tests pass; release build made. Waiting for the owner to try it.
**Task 3 (preview pane, part 1) built
2026-12-05, waiting for the owner to try it**: code and text coloured, Markdown formatted, SVGs
drawn, photos (and anything Windows makes a thumbnail for) from the thumbnails, a selected
folder's counts; details gain "Language". Checked by script with screenshots in a sandbox (dark
and light; Shile run with `APPDATA` pointed at a scratch folder so the owner's settings weren't
touched). Not measured yet: exe size grows with the grammars (check in the sweep). **Next: task 4
(preview pane, part 2: Windows' preview handlers in a helper)** once the owner is happy.
**Task 2 (icons view) built 2026-12-05 and committed, still waiting for the owner to try it**
(G3 cards, owner's pick; §10). Checked by script with screenshots in a
test folder: thumbnails, Windows' big icons, sizes by keys / wheel / slider, box selection,
arrow keys, rename in a card, per-folder memory after a restart. Task list agreed with the owner 2026-12-05 (below; §10). **Done 2026-12-05: task 1
(thumbnails, groundwork, nothing visible yet)**: made in a second helper process (S8; §10), kept
in memory; for task 2 use `platform::thumbnails::ThumbnailWorker` (`cached` / `nearest` while
drawing, `request` for misses, the sink to redraw; probably a second worker for network folders,
as icons have, since a slow server's file can hold the helper up to its 15 s limit). Phase 3 is finished and tagged `phase-3`
(2026-12-05: the owner skipped the Phase 3 checklist, as with Phase 2; fix what comes up in use).
Phase 3 notes, kept for reference:
Phase 2 is finished and tagged
`phase-2` (2026-12-03: the owner skipped the checklist, "if stuff comes up later we can fix it").
**Done 2026-12-04, waiting for the owner to try it: 11a (the Recycle Bin view, reads only).** The
trash button at the right of the sidebar's bottom strip opens the Bin in the tab (a place like
Home, in Back / Forward, remembered with the tabs); every drive's Bin listed with Name, Original
location, Date deleted, Size, Type, Date modified; click a heading to sort; filter box; selection
and the list keys; status bar counts and sizes; it updates by itself when something is deleted.
Layout in §5 ("Recycle Bin view"), look in DESIGN.md ("Recycle Bin"). fmt, clippy, tests pass;
review pass done (nothing in it changes a file; every folder-only action is guarded by
`shows_folder`). After the owner's screenshot: headings lined up with their columns, long
locations shortened in the middle, and the button's **empty / full icons** (owner's request).
Checked by script with screenshots (a scratch helper, `SetCursorPos` + `CopyFromScreen` of the
window): empty icon at start (this PC's drives hold many leftover `$I` records without items,
which first made it wrongly "full": fixed and tested), a file recycled by another program turned
it full by itself, the open Bin listed new items by itself, the filter and the column alignment.
**Done 2026-12-04, waiting for the owner to try it: 11b (Restore).** The strip above the Bin's
list with Restore ("Restore all" / "Restore 3 items" / "Restore the 4 shown"), the same on
right-click; "name already exists" asked; folders gone since made again; one Ctrl+Z sends it all
back (§10). 11 fake-disk tests (`restore_tests`), one real-disk (`#[ignore]`d). Checked by script
with screenshots on the real Bin: a file whose folder was gone (folder made again; Ctrl+Z binned
both), the question on a taken name (Keep both), Restore with the filter, Restore all. Also fixed:
the real-disk test `a_folder_copy_stopped_part_way_is_tidied_away` left a folder "big" in the
Bin; it takes it out again now (the Bin is empty after all the `--ignored` tests).
**Done 2026-12-04, waiting for the owner to try it: 11c (deleting for good in the Bin).** Del /
Shift+Del on selected items and Empty Recycle Bin (strip's right, right-click menu), always asked
first; only the items listed are deleted (§10). Also: restores and deletes now take Windows'
leftover `$I` record away (the engine left it). 6 fake-disk tests (`purge_tests`), one real-disk
(`#[ignore]`d), all 12 `--ignored` platform tests pass. Checked by script with screenshots on the
real Bin (scratch files only): the question (Cancel focused, Enter cancels), Shift+Del → Delete
permanently, the menu, the Empty question (lists the whole Bin, not the filtered rows; cancelled).
**Done 2026-12-04, waiting for the owner to try it: 11d (the Bin's right-click menu, Windows'
own in Shile's style; owner's choice).** Rows: Restore, Cut, Delete, Properties; empty space:
Sort by ▸, Refresh, Undo / Redo, Empty Recycle Bin, Properties; Shift+F10 / menu key. Cut items
pasted in Shile are restored there under their own names (§10). Checked by script with
screenshots (see the task). **Done 2026-12-04, waiting for the owner to try it: task 12 (box selection, Explorer's way:
from empty space or a row's blank part; Ctrl toggles, Shift adds; scrolls at the edges; in the
Bin too).** Checked by script with screenshots (see the task). **Done 2026-12-04 and confirmed by the owner:
task 13 (drives: an always-shown eject button; drives show and leave within a second;
Shile lets go of a drive whenever Windows ejects it; a tab showing a drive that leaves goes
Home).** Checked on the owner's USB stick (see the
task). **Done 2026-12-05, waiting for the owner to try it: task 14 (toolbar buttons, T1 changing with
the selection; Move to = a menu of New folder… and the favorites; §10).** Checked by script with
screenshots (see the task). **Done 2026-12-05: task 15's sweep (rule fences, engine-flag tests, crash
log `%APPDATA%\Shile\shile.log`, review, measurements, Phase 3 checklist; §10).** The owner
skipped the Phase 3 checklist; Phase 3 tagged. Done 2026-12-05 (owner's request): side by
side, the file buttons fold into a "⋯" menu (§10); checked by script with screenshots (both
menus, New folder from the menu). Also done 2026-12-05 (owner): side by side, the filter box folds
into a search button that opens the box over the toolbar (§10); checked by script with screenshots
(open, typing filters, folded with the dot, Ctrl+F, Escape twice). Done 2026-12-04 (owner's request): Shile's logo and name back at the title
bar's left (also the program's icon), the workspace picker moved to a strip at the bottom of the
sidebar (§10); checked by script with screenshots (strip, menu opening upwards). Known: the
real-disk test `pausing_holds_the_engine_until_resumed` failed once while the PC was busy
building and passed on reruns (timing; watch it). Task 10 done 2026-12-04: the toolbar's favorites star
removed (Ctrl+D and dragging stay, owner's choice) and two menu entries that repeated Shile's
hidden (Windows' Copy as path, and its file "Add to favourites"); checked by screenshots (§10). The
sidebar's menus (10d's second part: Windows' menu on every sidebar row, the owner's choice) done
2026-12-04 after a self-review (§10); not tried in the running app yet. Move to new folder (10d's
first part) done 2026-12-04 after a review pass (§10); not tried in the running app yet, by
script or by the owner. Task 10c (Windows' right-click menu painted in Shile's style, inside Shile only;
Explorer's menu is untouched) done 2026-12-04 after a self-review (§10); the owner hasn't tried
it in Shile yet. Task 10b (menu key
and Shift+F10, Explorer's View / Sort by / Refresh / Undo on the empty space, Shile's own Open in
Terminal) done 2026-12-04 after a self-review (§10); the owner hasn't tried it yet. Task 10a (Windows' full menu in
a helper process, Shile's entries on top) done 2026-12-04 after a review pass (§10); the owner
hasn't tried it yet. Task 9 is complete. Task 9d (awkward drops go to
Windows' own drop handler, the owner's idea) done 2026-12-04 after a review pass (§10); owner to
try FileZilla. Task 9c
(right-drag menu and shortcuts) done 2026-12-04 after a review pass (§10); the owner hasn't tried
it yet. Task 9b (drags out of Shile) done
2026-12-04 after a review pass (§10); owner chose to allow add-ons in drags and copies (S8
exception); the owner hasn't tried it yet. Task 9a (drops into Shile from anywhere) done
2026-12-04 after a review pass (§10); the owner hasn't tried it yet. Task 8 (operations panel, design O2) done 2026-12-04
after a review pass (§10); the owner hasn't tried it yet. Task 7 (the "name already exists"
question, design C2, with Merge for folders) done 2026-12-03 after a review pass (§10); the owner
hasn't tried it yet. Task 6 (copy / cut / paste, Copy path) done 2026-12-03 after a review pass
(§10); the owner hasn't tried it yet. Task 5
(Del and Shift+Del) done 2026-12-03 after a review pass (§10); the owner hasn't tried it yet
(owner used Shift+Del and sent a screenshot: as designed). Every "Ctrl+K, X" also works with Ctrl held. Task 4 (new folder / new file)
done 2026-12-03 after a review pass (§10); the owner hasn't tried it or task 3 yet (sandbox steps
were given). Task 3 (rename + undo/redo) done 2026-12-03 after two review passes (§10). Task 2 (the engine) done
2026-12-03 after two review passes (§10). Real-disk tests that use the Recycle Bin are
`#[ignore]`d: run `cargo test -p shile-platform file_ops -- --ignored` after changing the engine.
The Phase 3 task list below was agreed with the owner.
Phase 2 notes, kept for reference: The Phase 2 task list below was agreed with the owner. Untested by the
owner so far (fix if reported): the snap-layout flyout, Windows 10, a real NAS or other PC.
Known, harmless: GPUI logs a few "Invalid window handle" errors as the window closes (it did
before task 5 too); nothing is lost.
Fixed 2026-12-03 (owner report): the address bar reaches the window's left edge again, as in the
mockup, in every split layout (§10). Checked by script with screenshots: one side, left | right
(divider drag still lands under the mouse), top / bottom, settings page in the left side.

### Quiet index task list — work through in order
Agreed with the owner 2026-12-08 (§10). **Goal:** whole-PC search always current, with as little reading and
writing as possible. One task per conversation is about right. Today (§5.1 "Keeping it current"): every start
reads every covered drive again after 30 s and saves its whole list; while running, a drive with any change has
its whole list saved every 30 minutes (about 130 MB for 3.3 M items on all drives). The wear is small; the gain
is quieter hard drives and a list that's current sooner.

1. [x] **Save only the changes** (`core::search::index`; built 2026-12-08).
   - A small file beside each list (`C.changes`) holds what `LiveIndex` keeps beside its list: gone, updated,
     added. It names the exact list it belongs to; one that doesn't match, or is damaged, is ignored. Checked on
     loading as strictly as `store` does, and swapped in place the same way.
   - Written about every 10 minutes if something changed, and when Shile closes (bounded: closing never waits
     noticeably; a list stopped part-way through a batch is never saved, as now).
   - The whole list is written only after a full read, or once many changes have piled up (the 20,000 of
     `Timing::fold_at`; drop the 30-minute fold). Order matters: new list first, then the old changes file goes.
   - Leave room in the file's format for task 3's journal position. "Rebuild now", turning the index off and
     uninstalling treat the new file like the list (check `shile.iss`, which deletes only files Shile makes).
   - **Limit:** the read at each start, and its save, stay until task 3.
   - Log how many bytes are written, and measure an hour's use before and after.

   **Measured (2026-12-08, the old and the new build side by side for 62 minutes, all internal drives, each with its
   own scratch data folder):** the saves this task is about went from **about 208 MB to 3.6 MB**. Everything written
   after the first read and its save: about 375 MB before, 170 MB now. The rest (167 MB, the same in both) is whole
   lists of C:, written once because over 20,000 changes piled up (30,000 test files) and twice because C: was read
   again after its watch lost changes. Those two reads probably came from task 2's tests making and deleting
   thousands of files, but the log doesn't say why a drive is read again: worth a line in task 3, which also
   replaces such reads. Closing took 79 ms (67 ms before).

2. [x] **Test: the change journal without administrator rights** (2026-12-08: **good enough**, see the result) (a measuring program in `platform/examples`,
   nothing in the app). **Read only: never create, resize or delete a journal.** Run it not elevated, on real
   NTFS drives, with a sandbox folder for the changes. `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` on a handle to the
   drive's root is the way in; Arke's tests use it, but only to notice that something changed. To find out:
   - Can the journal's number, its oldest and its newest position be had without administrator rights?
   - Do records carry names, the item's ID and its folder's ID? For which items are they missing?
   - Can a folder's ID be turned into its path (`OpenFileById`)? How fast, for 10,000 and 100,000 records?
   - Are all of these seen: create, write, delete, rename, move between folders, a folder moved in with its
     contents, a folder deleted with its contents, a hard link?
   - If names are missing but folder IDs are there, is listing those folders again enough?
   - How far back does each drive's journal reach? Does every internal drive have one? Windows 10 as well as 11?
   - **Result to write here:** good enough or not, with the numbers. **Not good enough:** skip task 3, tell the
     owner, and go on with task 4. Say plainly then that each start of Shile still reads the drives once.

   **Result (2026-12-08, Windows 11, not elevated, internal NTFS drives): good enough, go on with task 3.**
   Program: `cargo run -p shile-platform --example change_journal -- [--catch-up <minutes>] <sandbox> [letters…]`.
   - On a handle to the drive's root (`C:\`, attributes access is enough) `FSCTL_QUERY_USN_JOURNAL` gives the
     journal's number and positions, and `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` its records. Not on `\.\C:`.
   - **Names are always missing** (every one of 12 million records). The item's ID, its folder's ID, the reason and
     the time are always there. So the folders are looked at again instead.
   - **The rule that works**: (1) each folder ID that still opens (`OpenFileById`, then its path) is listed again and
     compared with the list, its own date too; (2) each item made, renamed or given a hard link (reasons create,
     rename, hard link) that still opens is rechecked with everything inside. (2) is needed: a folder that took over
     another's name looks the same in its folder's listing.
   - **Tried for real** (read the drive, change things, catch up from records alone, compare with a fresh read): every
     internal drive over 15 minutes, millions of items: **nothing missing, nothing extra**. With folders swapping names,
     deleted and made again, renamed twice, moved with contents, a parent renamed after a change inside, a hard link,
     upper and lower case, and 30,000 files made, a third deleted, a third in renamed folders. Only differences: 14
     sizes or dates on C:, of files another program holds open (the journal says nothing more until they're closed)
     and of folders that can't be opened by ID. The weekly full read puts those right.
   - **Speed** (debug build, optimised core): C: 117,523 records in 7.3 s (3.4 s of it 32,500 IDs), against 8.1 s for
     a full read with the disk cache warm (11 to 17 s in the app at background priority); 5,816 records in 1.3 s;
     2,879 on another drive in 0.8 s; nothing new 0.01 to 0.3 s. So **past roughly 100,000 records a full read is as quick**:
     that's the "too many changes" limit. Newest 100,000 records: at most 4,214 folders, 0.28 s to turn into paths.
   - Errors by ID: 0x80070057 = gone (its own folder's record covers it); 0x80070005 = not allowed (system folders the
     index can't list either, and Windows' own folder for items being deleted): safe to skip.
   - A wrong journal number gives 0x80070057 and a dropped position 0x8007049D, but **a position ahead of the newest
     gives no error and no records: compare it with the newest position ourselves**.
   - **Every drive has a journal.** C: reached back 2.4 hours (busy with building and testing), quiet
     drives months to years. So after a night C: may often need a full read unless task 4's switch is on. A
     journal can be far bigger than usual (1.2 GB, 11 million records, 22 s to read in full): always count from the saved position, and give up
     early rather than read that much.
   - Not tried: Windows 10, ReFS (its IDs are longer; treat as "no journal"), a PC where the journal is off.

3. [x] **Catch up from the journal** (built 2026-12-08). `platform` reads the journal behind a neutral
   type; `core`'s keeper decides, tested with a fake journal.
   - The journal's number and position are saved with the list. The position is taken **before** a read begins,
     and a saved one never goes past what has been applied. Replaying too much does no harm, since every change
     is checked against the disk; replaying too little loses files.
   - At start: the drive's watch first, then the journal's newest position, then everything from the saved
     position up to it, as a `ChangeBatch`. Then the list is `Current`, with no read.
   - Changes the watch lost (`Overflow`, watching stopped) are caught up the same way instead of by a read.
   - **Reads the drive as today whenever in doubt**: no journal or not NTFS, another journal number, the saved
     position already dropped or ahead of the newest, any record that can't be placed safely, too many changes.
   - A full read once a week anyway, for changes the journal never saw (another system writing to the drive).
   - Tests: each of those cases, a crash between the saves, a folder renamed twice, a deleted folder's contents.
     Check for real: close Shile, make changes in a sandbox, start it, and find them without a read in the log.

   **Checked (2026-12-08, debug build, optimised core, Windows 11, five internal drives, 3.5 million items):**
   - In the app with a scratch data folder: closed, a folder renamed with its contents and a file made, started
     again: both there, the old name gone, no drive read, each drive caught up in 0.01 s or less. Written in that
     session: 0.2 MB for C:, 112 bytes for another drive, nothing for the rest (a start used to write every whole list, 132 MB).
   - The example's comparison with a fresh read, awkward renames included: **nothing missing, nothing extra**.
     27,912 records on C: in 0.44 s, 11,402 on another drive in 0.08 s (task 2's first try: 5,816 in 1.3 s). 9 sizes or
     dates on C: differed, the known kind (files held open, folders that can't be opened by number).
   - 18,000 files made in a burst while running were all followed.
   - **Not tried for real**: Windows losing changes (the burst wasn't enough; tests cover it), a drive ejected or
     locked while followed, the weekly read, a night with C:'s journal turned over, Windows 10, ReFS, no journal.
   - Known: a changed item that can't be looked at just then (other than gone or not allowed) keeps its old entry
     until the weekly read or its next change, as the watch has always done.

4. [x] **Keep running in the background** (Settings ▸ Start-up, off by default; built 2026-12-08, wording and menu
   agreed first).
   - Closing the last window leaves Shile running with an icon by the clock. Click: the window comes back as a
     normal start would open it. Right-click: Open Shile, Quit Shile. The icon comes back if Explorer restarts.
     A "Quit Shile" command in the palette too. Turning the switch off with no window open can't happen; with
     one open, the icon goes.
   - The first time a window closes this way, say once that Shile is still running and how to quit it.
   - With no window: pictures and other caches freed, low priority and Windows' power-saving mode, full speed
     again as soon as a window is asked for. Nothing drawn, no network search, no timers that only serve a window.
   - **Check what today relies on "last window closed = Shile ends"**: saving the session, waiting for file
     operations and undo (S4), `single_instance` (`stop_listening`), one Shile handing over to the next, the
     index's last save, sign-out and shutdown. Drives must still eject.
   - **Installer, update and uninstall**: they wait for an open Shile and never close it. With no window to
     close, their message must say how to quit it from the icon; the update inside Shile must really end it.
   - Measure memory and processor use with no window over an hour, and the time to open a window against a
     normal start. Memory must not grow with each window opened and closed.
   - In code, call it `background` / `notification_icon`: `tray` already means the collection tray.

   **Checked (2026-12-08, debug build, Windows 11, sandbox, `APPDATA` pointed at a scratch folder, screenshots):**
   - The icon, its menu (dark) and both clicks with a real mouse; the window in front; the switch off and on (icon
     gone and back); closing with it off ends Shile; a folder asked for with no window open.
   - 30,000 files copying, the window closed: went on at normal priority, its card there when opened again; a
     second paste waiting in line, whose name was taken: the window came back with the question, nothing replaced;
     a locked file: it came back with the card saying why. Quit from the icon part-way: 0.12 s, only whole files
     left, originals untouched.
   - A file made with no window open was in the whole-PC results at once.
   - Opened and closed 30 times: 120 MB before and after, no handles or threads more. A window came in about 0.3 s.
   - **An hour with no window**, C: covered (1.5 million items), the PC otherwise in use: 11 s of processor time (0.3 % of
     one core), 1.7 MB written, nothing read, memory steady at 156 MB.
   - Too big for the Recycle Bin, its window gone (`too_big_tests::no_when_the_window_has_gone…`): Windows asks; No keeps it.
   - **Not tried**: the one-time notification (notifications are off in Windows on the test PC), Explorer restarting,
     the installer's new message (not built), an update or signing out with no window, ejecting a drive with no
     window, several windows or workspaces, an archive failing with no window, light theme, another screen scaling, Windows 10.

5. [x] **Start with Windows** (built 2026-12-08; Settings ▸ Start-up, its own switch, off by default; needs task 4's, and turns it
   on). A shortcut in the user's own Startup folder, so no registry writing (S6); it starts Shile with no window.
   Removed when the switch goes off and by the uninstaller; only Shile's own shortcut is ever touched. The switch
   shows what's really so, also when Windows' own Startup settings turned it off. A portable Shile doesn't offer
   it. The index waits a few minutes after sign-in before any full read, so the PC's own start isn't slowed.
   Checked for real only with the owner's OK, and put back.

   **Checked (2026-12-08, debug build, Windows 11, `APPDATA` pointed at a scratch folder, screenshots; the Startup
   folder with the owner's OK, empty again afterwards):**
   - One click turned on both switches and made the shortcut; Shile started through it had no window; a window
     opened by a normal start showed both switches on; turning "Keep running" off turned both off and took the shortcut away.
   - Started this way: low priority, 64 MB, no window; a second such start ended and opened nothing; with "Keep
     running" off it ended by itself.
   - C: with no saved list was first read exactly 3 minutes after the start.
   - By chance, what task 3 couldn't try: Windows really lost changes on C: (the tests were running), and the list caught
     up from the journal by itself (17,925 records in 0.13 s, no read).
   - **Not tried**: really signing in, Windows' own Startup settings turning it off (a test covers reading that) and the
     notice then, the notice when the name is taken, the uninstaller, a portable Shile, light theme, Windows 10.
   - A debug build started this way shows its log window; a release build has none.

6. [x] **Sweep** (2026-12-08): review, measurements, README and Settings texts ("Search" says how the list is kept
   current). Then ask the owner about a new version. Task 2 worked, so no administrator helper is needed.

   **Done:** the code of tasks 1 to 5 read through again, nothing to fix; 1,528 tests pass, clippy and fmt clean. New
   texts in Settings ▸ Search, the "turn it on" card and the README; new lines in [CHECKLIST.md](CHECKLIST.md).
   Checked (debug build, Windows 11, `APPDATA` pointed at a scratch folder, screenshots):
   - Five internal drives, 3.5 million items: read once (1 to 31 s each) and saved (132 MB). Started again: every drive
     current within a second, nothing read; a file made while Shile was closed was found.
   - 34,621 journal records on C: caught up in 0.54 s.
   - **The weekly read**, with the saved date of the last one put back 8 days (C: and another drive): caught up first,
     searchable all the while, read 30 s after the start.
   - The hour's measurements are under tasks 1 and 4.
   - Still not tried: what tasks 3 to 5 list (but for the weekly read and lost changes); the new text in the "turn it on" card.

### Tab styles task list (for 0.1.1) — work through in order

**What the owner asked for (2026-12-08):** they like every tab mockup, so all of them go in, plus a few more good-looking
ones, and the user picks one in Settings. And **inactive tabs must look like tabs**: today one is only an icon and text
on the title bar until the mouse is over it. A see-through fill like the one seen on hover, but fainter, should always be there, in every style.

**The styles.** Mockups: private design canvas, page "Tabs" (boards `Tabs*.dc.html`; their `LOOK` line has the exact
values). All ten are there, inactive fill included (`--rest`, on hover `--rest2`).

| Name | Mockup | The open tab |
|---|---|---|
| Classic (default) | Classic (`TabsToday`) | As now: 34 px, top corners 8 px, `surface`, joined to the toolbar, 2 px accent bar on top |
| Floating | E1 | 30 px, centred in the title bar, 8 px corners all round, 4 px apart, `raised`, name in weight 500 |
| Browser | E2 | 34 px, `surface`, its bottom corners curve outwards (8 px) into the toolbar, no bar |
| Underline | E3 | The title bar's full height, square, name in weight 600, 2 px accent line at the bottom, 10 px in from the sides |
| Tinted | E4 | Floating's shape, accent at 20 % with a 1 px accent outline at 45 % |
| Strip | E5 | All tabs in one rounded box (34 px, `panel`, 1 px `border`, 3 px padding, 9 px corners); the open one `raised`, 28 px, 6 px corners, a small shadow |
| Outline | E6 | Floating's shape, no fill, 1 px accent outline; inactive tabs a 1 px `border` one |
| Solid | E7 | Fully round ends, filled with the accent; name, icon and ✕ near-black or white, whichever reads better (the primary button's rule) |
| Slanted | E8 | 34 px, both sides leaning the same way (10 px) so neighbours fit together 2 px apart, `surface`, joined to the toolbar, 2 px accent bar on top |
| Blocks | E9 | The title bar's full height, square, no gaps, 1 px `border` lines between tabs, `surface`, 2 px accent bar on top |

The owner asked for all of Classic and E1 to E5. E6 to E9 are Claude's ideas, mocked up afterwards: **ask the owner whether
all four stay** if they haven't said. Names, and Classic as the default (so nobody's Shile changes by itself), are Claude's choices.

**Rules for every style**
- **Inactive tabs**: always a see-through fill in the style's own shape, **barely there**: 1.2 % (white in dark,
  black in light); on hover 3 %. (The owner had it toned down twice, from 4.5 % and then 2.2 %: don't make it stronger.) See-through, not solid, so the title bar (and Mica) shows through. New theme
  tokens for both, light and dark; check they can be seen on `chrome`, on `panel` (Strip) and over Mica, and that names
  keep 4.5:1. With a fill on every tab, Browser needs no divider lines: a 2 px gap instead.
- **Side by side**: only the side in use shows the accent (`Place::in_use`). On the other side the open tab uses `chip`
  grey instead, and must still differ from its inactive tabs, in Tinted, Outline and Solid too. In Floating and Strip
  only the icon changes, as in the mockups.
- **✕ on inactive tabs**: Classic always shows it, as now; the others on hover only, as in the mockups (its space stays
  reserved, so names don't move).
- Everything else stays: widths, shrinking to 40 px, scrolling, pinned tabs, right-click menu, middle click, drag marks,
  the drop outline (it takes the style's corners), tooltips, at least 48 px of title bar to drag the window by.

**Tasks**
1. [x] **The setting**: `core::tab_style` (`TabStyle`, `ALL`, `label`, like `core::row_density`), `Settings::tab_style`,
   default Classic. Tests: an old settings file without it, an unknown value (Classic, and the other settings kept), each
   style saved and read back.
2. [x] **The looks in one place**: a `ui` module, `tab_look`, turning a `TabStyle` plus open / in use into shape and
   colours (height, corners, gap, fill, hover fill, outline, line, text and icon colours, font weight, ✕ always or on
   hover). Sizes in `metrics`, colours from the theme. Both the real tabs and the settings page's pictures use it, so there's
   no second version. Tests: text contrast for every style, light and dark, for every built-in accent.
3. [x] **The real tabs**: `app::pane::tab_strip` draws from `tab_look`. First Classic with the new inactive fill, then the
   plain shapes (Floating, Tinted, Outline, Solid, Underline, Blocks), then Strip (a box around the tabs, which must shrink
   and scroll with them, the `+` outside it), then the two that need drawn shapes (Browser's outward corners, Slanted). Watch out:
   the tab has `overflow_hidden` and the row scrolls, so both cut off anything drawn outside a tab: leave room inside the tab
   or the row. A slanted tab's clickable area may stay a rectangle. Move the drawn shapes to a module of their own.
   Also check who else uses `TAB_HEIGHT` / `TAB_RADIUS`: `tab_moving` (where a new window opens under the mouse),
   `ui::components::drag_chip`, and `shell::split`'s bottom row (38 px, not the title bar's 42: the full-height and centred
   styles must fit both).
4. [x] **Settings ▸ Appearance**: "Tab style" as small picture tiles, like the theme's (`settings_page::theme_tiles`), in
   a module of its own, `tab_style_tiles`: each shows an open tab and an inactive one; they wrap, the one in use has the
   accent outline. Found by the settings search, the reset arrow works, and the picture at the right
   (`settings_page::picture`, its `tabs`) shows the chosen style with an inactive tab beside the open one. Changes show at once
   in every window.
5. [x] **Check by script with screenshots** (sandbox, `APPDATA` pointed at a scratch folder): all ten styles in dark and
   light; inactive, hovered, pinned, one tab, so many that they shrink and scroll; left | right and top / bottom; a tab
   dragged along the row and out of the window; files dragged over a tab; 80 % and 150 % interface size; Mica on; the settings
   page wide and narrow. Look at each picture and fix what isn't nice.
6. [x] **Finish**: DESIGN.md (the Tabs row, the new tokens, and the accent rule, which now says "never for large areas":
   Tinted and Solid are the exception, since the user picks them), §5 and §10 here, a point in `CHANGELOG.md` under 0.1.1
   (choose how tabs look, in Settings ▸ Appearance; inactive tabs are easier to see). fmt, clippy, tests, review of the
   changes, a final build. Then the owner tries it; after that, 0.1.1 (§12).

### How to build and check (for any session)
- `cargo test --workspace`, `cargo clippy --workspace --all-targets` (must be warning-free),
  `cargo fmt --all`.
- Run: `cargo run -p shile` (debug, with console logs) or `cargo build --release -p shile`, which
  gives `target\release\shile.exe` (no console; about 35 MB; a release build takes 7 to 12 minutes).
- In PowerShell sessions, prepend `$env:USERPROFILE\.cargo\bin` to `PATH` if `cargo` isn't found.

### Phase 0 checklist
- [x] Owner's PC set up: Rust 1.100.1 installed via winget/rustup; Git, GitHub CLI
  and VS Build Tools 2019
- [x] Git repository initialised; private GitHub repo `shile` created and pushed
- [x] Workspace skeleton (`core`, `platform`, `app`) + lints + test command
- [x] GPUI version chosen and pinned; gpui-component compatibility checked (see §10)
- [x] Virtual-list spike built and measured (`crates/app/src/spike.rs`); results below
- [x] `Fs` trait + fake file system skeleton (`crates/core/src/fs.rs`, `fake.rs`)
- [x] Owner ran the spike (2026-12-02): "ran fine and felt fine", no problems noticed
- [x] Visual direction chosen: **Graphite Crisp** (see §10 and [DESIGN.md](DESIGN.md)). History:
  Mockups made 2026-12-02 (private design canvas):
  **A · Graphite** (dark, dense, mono numbers, vertical tabs, preview pane, mint accent),
  **B · Daylight** (light, airy, rounded card, pill tabs, grid view, indigo accent),
  **C · Signal** (dark sidebar + light content, bold headings, colour-coded type chips, split view,
  workspaces, orange accent). Owner liked **A** most but wasn't won over; noted that tabs must be
  obvious (A's vertical tabs went unnoticed) and that **light/dark mode and accent choice are
  required**. Round 2 (same canvas, page 2): **A2 · Graphite Crisp** (browser-style top tabs,
  flat, dense, theme/accent in the title bar) and **A3 · Graphite Soft** (pill tabs, floating
  rounded panels, colour-coded type chips, Light/Dark/System + accent swatches in the sidebar).
  Owner picked **A2** and asked for rounded window corners, which were added and approved.

### Phase 1 task list (read-only browser) — work through in order
1. [x] **`ui` crate + theme**: tokens from DESIGN.md (dark/light), accent presets, Light/Dark/System
   following Windows live, bundled Inter + JetBrains Mono. Theme gpui-component to match.
   *(Done 2026-12-02. The spike window has a temporary theme/accent bar for trying it; the real
   controls move to the title bar in task 3. Exe grew by ~1.5 MB of fonts.)*
2. [x] **Settings file** (`core`: model + JSON load/save in `%APPDATA%\Shile\settings.json`, tested
   with a temp dir; corrupt file → defaults + keep a backup, never crash).
   *(Done 2026-12-02. Theme and accent are saved. Reviewed with /code-review; all findings fixed.
   Known: GPUI logs "Invalid window handle" errors while closing the window; check in task 3.)*
3. [x] **Window shell**: custom title bar (drag, double-click maximise, snap layouts on maximise
   button, window buttons), rounded corners (DWM on Win11; Win10 per DESIGN.md), one tab shown.
   *(Done 2026-12-02. Theme and accent pickers are in the title bar. Checked by script: drag,
   double-click maximise, restore and close buttons, pickers, light theme, saving. Owner to check
   by hand: the snap-layout flyout when hovering maximise (can't be simulated), and Windows 10.
   Known: GPUI logs "Invalid window handle" while closing, harmless shutdown noise inside GPUI.)*
4. [x] **Fast listing** (`platform`): `FindFirstFileExW` + `FIND_FIRST_EX_LARGE_FETCH`, basic info,
   reparse points → `EntryKind::Link`; implements `Fs`. Tests on a temp folder.
   *(Done 2026-12-02. System32, 5,109 items: whole listing ~2 ms, first 500 in 0.3 ms (release,
   warm cache). Junctions/symlinks → Link; OneDrive placeholders stay files. 11 real-disk tests.)*
5. [x] **Background loader** (`core`): listing + sorting off the UI thread, streamed in batches,
   generation-tagged, stale results dropped, errors reported. Tested with `FakeFs` (slow, denied,
   missing folders).
   *(Done 2026-12-02. Quick folders send one result; folders still loading after 50 ms send sorted
   snapshots every 150 ms. Part-read folders keep what was read ("Partial"). 9 tests.)*
6. [x] **Navigation model** (`core`): current path, back/forward history, up, path parsing/validation
   (drive roots, UNC paths, typed paths). Tested.
   *(Done 2026-12-02. Accepts `c:`, `C:/x`, quoted paths, `%VARS%`, `..`, relative paths, `\?\`
   forms; Up names the folder left so it can be selected. 18 tests.)*
7. [x] **Explorer view** (`app`): toolbar (back/forward/up, breadcrumb with clickable segments, typed
   path), styled details table (DESIGN.md), sort by header, status bar, keyboard (Enter, Backspace,
   Alt+←/→/↑, arrows, Home/End, PageUp/Down).
   *(Done 2026-12-02. Own virtual list (not gpui-component's table) for multi-select. Also: Ctrl/
   Shift click, Shift+arrows, Ctrl+A, F5 refresh without flicker, Ctrl+L/Alt+D/F4 typed paths,
   mouse back/forward buttons, Up selects the folder left. Verified with scripted input and
   screenshots. Opens in the user's folder. Backspace = Back, as in Explorer.)*
7b. [x] **Column resize/reorder** (feature list, P1): drag header edges to resize, drag headers to
   reorder; widths remembered in settings. Letter-spacing on uppercase headings (GPUI has no
   letter-spacing; check before doing by hand).
   *(Done 2026-12-02. Verified by script with screenshots: dragging the Name/Date edge 100 px left
   widened Date modified by exactly 100 px and saved once; Size dragged onto Name moved first and
   was remembered after a restart; a heading click still sorts; double-clicking an edge reset the
   width without sorting; Size dragged onto Type went back to the end. Letter-spacing left out
   (GPUI has none; see §10).)*
8. [x] **Sidebar**: favorites from Windows known folders, drives with usage bars (`platform`).
   *(Done 2026-12-02. Home, Desktop, Documents, Downloads, Pictures, Music, Videos; drives with
   name, usage bar and free space; current folder highlighted; free space also in the status bar.
   User-editable favorites come in Phase 2.)*
9. [x] **File icons** (`platform`): system icons via the shell on a background thread, cached by
   extension (per file for .exe/.lnk/.ico), placeholder until loaded.
   *(Done 2026-12-02. Folders keep Shile's accent folder icon (DESIGN.md). Found: the shell's icon
   call rejects `\?\` paths and is flaky from several threads at once, so all lookups go through
   one thread, with one retry. Also fixed: Home/End with nothing selected.)*
10. [x] **Open with default app** (`ShellExecuteExW`), and open folders in place.
   *(Done 2026-12-02. On a helper thread; only the focused item opens, never a whole selection
   by accident (S5); unassociated types get Windows' "How do you want to open this?"; errors show
   as a notice; folder shortcuts open inside Shile. Owner to try: opening a few file types.)*
11. [x] **Live updates**: `ReadDirectoryChangesW` watcher, shared completion port, incremental
    apply, overflow → relist. Separate port for network folders.
    *(Done 2026-12-02. Verified by script in a sandbox folder: 30 files added, a rename, 25
    deletions and a file growing all showed up within a second without F5. Watched folders can
    still be renamed or deleted by other programs. Known: a change made in the instant between the
    listing being read and the watch starting can be missed (F5 fixes it); could be closed by
    starting the watch first, later.)*
12. [x] **Filter as you type** (fuzzy, current folder) and **type-ahead** jump.
    *(Done 2026-12-02. Verified by script in a sandbox folder: filter "inv" → 2 of 14, Enter
    selects the first match, Esc clears and keeps the selection, "no match" message, opening a
    folder clears the filter, typing "rep" jumps to "Report 2023.pdf", repeated "p" steps through.
    Possible later: highlight the matched letters in names.)*
13. [x] **Hidden files / extensions toggles**.
    *(Done 2026-12-02. Eye button in the toolbar: Hidden items (Ctrl+H), Protected system files,
    File name extensions; remembered in settings. Verified by script in a sandbox folder with a
    hidden file, a hidden folder and a hidden+system `desktop.ini`: each switch updates the list at
    once, the status bar shows "5 items · 3 hidden".)*
14. [x] **Network resilience**: unreachable shares show "connecting…" and never block the UI; timeouts.
    *(Done 2026-12-02. Verified by script with a made-up server `\\10.255.255.1\share`: "Connecting
    to … 3 s" in the list and status bar, then Windows' answer after ~20 s ("can't be reached. Press
    F5 to try again"); with the limit briefly set to 5 s, Shile gave up itself and ignored Windows'
    late answer. System32 unaffected. Owner to try: a real NAS that's asleep or switched off, and
    unplugging the network while a share is open.)*
15. [x] **Preview pane (basic)**: details of the selected item (name, type, size, dates). Rich
    previews come in Phase 4.
    *(Done 2026-12-02. Verified by script with screenshots: nothing selected (folder counts and
    size of files), one folder, one file (exact size, modified, created, attributes, location),
    four files (count and total), Alt+P hides and shows it. Owner to try: resizing the window
    narrow, where the pane steps aside.)*
16. [x] Replace the spike with the real view. Owner sandbox checklist, measurements vs §5.6, commit.
    *(Done 2026-12-02. The spike was already gone (task 7). All §5.6 targets met; see "Phase 1
    measurements" below. Debug-level timing logs added for listings and the filter. Owner
    checklist written: [CHECKLIST.md](CHECKLIST.md).)*
17. [x] Owner works through the Phase 1 checklist; fix what they find; tag `phase-1`.
    *(In progress. Fixed 2026-12-02: compact drive rows, icon/text alignment, Size alignment by
    position. Found: the feature catalogue (§6) puts a **Network** section and a **folder tree** in
    the Phase 1 sidebar, but the task list missed them. Mapped network drives already show under
    DRIVES. Owner chose to add them to Phase 1 (tasks 18 and 19). Sidebar text needed 2 px, not
    1, to look centred beside its line icons (`SIDEBAR_TEXT_NUDGE`).)*
18. [x] **Network section** in the sidebar (missed from the original task list; §6 "Sidebar").
    Mapped network drives and Windows' saved network locations, plus computers found on the
    network, read in the background so nothing ever waits on the network (S7: only when the
    section is shown/opened; check with the owner). Ask the owner what they have (NAS, other PCs).
    *(Done 2026-12-02. Owner chose searching at every start (§10).
    Opening `\\computer` lists its shares. Verified by script with screenshots: NETWORK under
    DRIVES with "No computers found", the refresh button shows "Looking for computers…" (~2 s),
    `\\localhost` says "This computer doesn't share any folders.", `\\localhost\C$\Users` shows
    the breadcrumb `\\localhost › C$ › Users` and Up twice reaches `\\localhost`. Saved locations
    are tested with shortcuts in a temp folder (none exist on this PC). Owner to try: a NAS or
    another PC when there is one.)*
19. [x] **Folder tree** in the sidebar (missed likewise): expandable folders under each drive,
    children listed in the background, current folder revealed.
    *(Done 2026-12-02. Arrows left of drives and folders; clicking an arrow only opens/closes,
    clicking a name goes there. The folders above the current one open by themselves and close
    again when the user moves elsewhere, unless the user opened them by hand; the sidebar scrolls
    once to show the current folder. Each listing runs on its own helper thread; the view's own
    listings keep the tree current. Hidden folders follow Ctrl+H. Verified with scripted clicks and
    screenshots: start in the home folder reveals C: › Users › (the user) scrolled into view; the
    arrow beside it opened its folders without leaving the folder; a click on a tree folder
    went there. Only drives have a tree (not network computers). Owner: keep auto-opening for
    now; Phase 2 settings get a switch for it and a choice of start folder (§6).)*

### Phase 2 task list (tabs, panes and comfort) — work through in order
Still read-only: nothing in this phase changes the user's files. Owner choices (2026-12-02): split
view splits the **whole window**, each side with its own tabs; the settings page opens **as a
tab** and comes early, so later tasks add their switches to it as they arrive.

1. [x] **Tabs**: tab strip in the title bar (DESIGN.md: 190 px, shrink when crowded, accent bar on
   the active one), `+` and Ctrl+T new tab, Ctrl+W / middle-click / ✕ close, Ctrl+Tab /
   Ctrl+Shift+Tab / Ctrl+1–9 switch, middle-click or Ctrl+click a folder to open it in a new tab.
   Each tab keeps its own folder, history, selection, filter and scroll position. Closing the last
   tab closes the window. Tabs belong to a *side* of the window (one side for now), ready for the
   split in task 5.
   *(Done 2026-12-02. Verified by script with screenshots: middle-clicking two folders opened them
   in the background in order beside the current tab; Ctrl+T added a home-folder tab at the end;
   Ctrl+2, a click, Ctrl+Tab, Ctrl+Shift+Tab (wraps) and Ctrl+9 switched; ✕ on a background tab
   closed it without switching; Ctrl+W moved to the right-hand neighbour; middle-click on a tab
   closed it; each tab kept its own folder and Back history; closing the last tab closed Shile.
   29 tabs shrink to their icons and the row scrolls to keep the current one in view. The
   taskbar shows "folder - Shile". Ctrl+Enter opens the selected folder in a new tab.)*
2. [x] **Settings page** (Ctrl+,, opens as a tab): grouped (Appearance, Start-up, Sidebar, Files
   and folders, Shortcuts), changes apply at once. Starts with today's settings: theme, accent,
   hidden items, protected files, extensions, preview pane, column reset.
   *(Done 2026-12-02. Owner asked for categories and a search box (§10). Verified by script with
   screenshots, settings file backed up and restored: Ctrl+, and the gear button open it (window
   title "Settings - Shile"); typing "hidden" leaves the two hidden-file switches, "blue" finds
   Accent colour; Tab reaches the category list; the Hidden items switch showed hidden folders in
   the folder tab, and Ctrl+H there turned the switch back off; choosing Dark re-themed everything
   at once. Light mode's switch knob made white. Owner then asked for an **All** category at the
   top (opens on it; a search from another category with no match there moves to All): verified
   the same way.)*
3. [x] **Tab extras**: drag to reorder, pin (small, stays left, can't be closed by Ctrl+W),
   duplicate, close others / close to the right, reopen closed tab (Ctrl+Shift+T, last 20), the
   tab's right-click menu.
   *(Done 2026-12-03. Verified by script with screenshots: the right-click menu (items that would
   do nothing are greyed; Ctrl+W and Ctrl+Shift+T hints); Pin moved "Windows" to the left as an
   icon; Ctrl+W and middle-click left the pinned tab open; dragging "Program Files" onto
   the user folder's tab showed a ghost and an accent line and moved it there; "Close tabs to the right" then
   Ctrl+Shift+T twice brought both back in place, and Back in the reopened tab went to its earlier
   folder; Duplicate put a copy beside; "Close other tabs" kept the copy and the pinned tab;
   Settings closed and reopened; Unpin. Pinned tabs aren't remembered after closing Shile yet:
   that comes with sessions (task 4; now done). Known: if the mouse rests on a tab before right-clicking, its
   tooltip can show over the menu until the mouse moves (fixed in task 6).)*
4. [x] **Sessions and start folder**: remember open tabs (and window size/position) when closing;
   setting "Start in": home folder / a chosen folder / the tabs from last time.
   *(Done 2026-12-03. Verified by script with screenshots, the owner's settings backed up and
   restored: a planted session brought back a pinned tab, three others with Settings chosen, at
   the remembered place and size; moving the window, Ctrl+2 and Ctrl+T, then closing saved the new
   place and five tabs, which came back the next time; a maximised window came back maximised;
   "Home folder" and "A chosen folder" opened the pinned tab plus that folder; Choose… opened
   Windows' folder picker and the folder picked was saved and "Start in" switched to it. A
   deliberately damaged session file was kept as a backup and Shile started fresh. Found and
   fixed while testing: Windows reports an empty window while it closes (now ignored), and the
   keyboard was left in the last tab created instead of the chosen one.)*
5. [x] **Split view** (whole window): a left and a right side (or top and bottom), each with its
   own tabs; switch on/off with a button and a shortcut, draggable divider, the side being used is
   marked and the other dimmed, a key to move between sides. Mockup for the owner first (where
   each side's tabs sit).
   *(Done 2026-12-03. Mockups S1/S2 on the design canvas, page "Split view"; the owner liked S2's
   clear tabs but not losing the title bar, and suggested moving the title bar's buttons out:
   mockup S3, approved (§10). Verified by script with screenshots, the owner's settings and session
   backed up and restored: Ctrl+\ split the window with the first side's folder on the right, each
   side's tabs above it, the right side faded; a click in the right side made it the side in use
   and the sidebar followed it; Ctrl+L there went to C:\Windows; the divider dragged and
   double-clicked back to even; the corner button went to top / bottom (bottom side's own tab row),
   then one side, then left | right again with the second side's tabs (including Settings) back;
   F6 switched sides; Ctrl+, opened Settings in the side in use with the sidebar still there; Ctrl+W
   on a side's only tab closed that side; the split, divider and side in use came back after
   closing Shile. Found and fixed while testing: the columns didn't fit a half-width list (now it
   scrolls sideways with a scrollbar, the wheel only scrolling rows), the breadcrumb could squeeze
   out the current folder's name, and F6's fading only redrew on the next mouse move.)*
6. [x] **Favorites you can edit**: pin a folder (drag it onto the sidebar, or a button / Ctrl+D),
   drag to reorder, rename the label without renaming the folder, remove. The Windows known
   folders become ordinary favorites that can be removed and restored.
   *(Done 2026-12-03. Verified by script with screenshots in a sandbox folder, the owner's
   settings and session backed up and restored: the star added "sandbox" (star filled in the
   accent); "Projects" dragged from the list onto Desktop went just above it; Videos dragged onto
   the heading became first (drag chip and accent line shown); the right-click menu (Restore greyed
   while nothing is missing); Rename → typed "My code" → Enter kept it and gave the keyboard back
   to the list; Ctrl+D in Photos added it; everything came back after a restart; Music removed,
   then the heading's "Restore Windows folders" put it back after Pictures; AMD dragged from the
   tree went to the end; Escape cancelled a rename. Found and fixed while testing: a tooltip
   waiting to show popped up over the right-click menu (tabs had this too, noted in task 3); now
   tooltips stay quiet just after a menu opens. Not tried by script: the empty-list hint.)*
7. [x] **Sidebar layout**: reorder the sections (e.g. Drives first), hide single items or whole
   sections, bring them back from the settings page; switch for the tree opening by itself.
   *(Done 2026-12-03. Verified by script with screenshots, the owner's settings and session
   backed up and restored: the settings page's new Sidebar category moved Drives above Favorites
   and switched Network off, and the sidebar followed at once (saved); right-click on a drive
   → "Hide from sidebar" took it out and listed it on the settings page, whose Show button brings
   it back; turning "Open to the current folder" off closed the tree's opened folders at once;
   FAVORITES' menu "Move section up" (with "down" greyed while nothing shown is below); hiding
   every section left "Right-click to show sections", whose menu has "Show all sections";
   "Sidebar settings…" opens the settings page on Sidebar; the category's reset put everything
   back. With NETWORK hidden at start, Shile didn't look for computers until it was shown.
   Favorites aren't hidden one by one: they're removed (task 6).)*
8. [x] **Home page**: a "Home" place in the sidebar and the default for new tabs (setting):
   favorites, drives with free space, recent files (from Windows' Recent list, read-only).
   Owner (2026-12-03, after seeing "Start in: Home folder" open the user folder): the Home page
   becomes a "Start in" choice **and its default**; the current "Home folder" choice is renamed
   "Your user folder" then (not before).
   *(Done 2026-12-03. Verified by script with screenshots, the owner's settings and session backed
   up and restored: a fresh start opened on Home (Home row at the top of the sidebar; favorites and
   drives as tiles; recent files); four sandbox files given shortcuts in Windows' Recent folder
   (removed afterwards) showed newest first with "Just now / 30 min ago / 1 h ago"; the folder
   button on hover opened the sandbox with that file selected; Alt+← came back to Home; the D:
   tile opened D:; Ctrl+T opened a Home tab, and after "New tabs show: Your user folder" opened
   the user folder; "Show recent files" off hid the section; closing and reopening came back on
   Home. Found and fixed while checking: the sidebar tree opened to the user folder while Home was
   shown (now Home counts as no folder and closes what the tree opened); this PC has Windows' own
   "Show recently opened items" off, so the list is always empty: the Home page now says so and
   where to turn it on (it only reads that setting). Added the Home page to DESIGN.md.
   Owner then asked (same day) to reorder and hide the Home page's sections like the sidebar's:
   the sidebar's arrangement became a shared piece used by both; each Home heading has the
   right-click menu (move up / down, hide, "Home page settings…"), a new Home page settings
   category has the arrows and switches, and hiding Recent files replaces the "Show recent files"
   switch. Verified by script with screenshots, settings backed up and restored: Drives moved
   above Favorites, Recent files hidden ("Move section down" greyed where only hidden ones
   follow), the settings category showed the same and its arrow moved Favorites back; every
   section hidden left the "Every section is hidden" line whose "Show all sections" brought them
   back (saved); the sidebar's own heading menu still worked.)*
9. [x] **Per-folder memory**: each folder remembers its sort order (and column widths if changed
   there); a default for everything else. View mode joins in Phase 4.
   *(Done 2026-12-03. Owner chose: columns changed in a folder stay with that folder (§10).
   Verified by script with screenshots, the owner's settings and session backed up and restored:
   C:\Windows sorted by Date modified, C:\ (Up) still by name, Back to Windows came back newest
   first; a column moved in Windows stayed there only; the headings' right-click menu; "Reset this
   folder's view" put Windows back to name order and the usual columns; sorting by Size then "Use
   this view for every folder" made C:\ open by size and emptied the per-folder list; after a
   restart Windows' own sort came back and the settings page said "1 folder"; "Sort folders by"
   set back to "Name, A to Z" left Windows by date and C:\ by name. Found and fixed while checking:
   gaps in two settings descriptions. Not tried by script: two tabs on the same folder following
   each other.)*
10. [x] **Path and history catch-ups** (Phase 1 catalogue items that missed its task list): a
    drop-down of sibling folders from the breadcrumb's separators, the back/forward history
    drop-down (right-click or hold), sorting by a second column (Shift+click a heading), and
    touchpad back/forward swipe if GPUI reports it.
    *(Done 2026-12-03. Verified by script with screenshots, the owner's settings backed up and
    restored: in C:\Windows\System32\drivers the `›` after "Windows" opened C:\Windows' folders
    with System32 ticked and scrolled into view; choosing SysWOW64 went there; after visiting
    Windows › System32 › drivers, right-click on Back listed System32, Windows, Home, and Home
    jumped three steps back; Forward's menu then listed Windows, System32, drivers and drivers
    jumped there; Type then Shift+click Size sorted each type largest first (Size's arrow fainter)
    and `folder_views.json` kept both. Found and fixed while checking: tooltips ("Click to type a
    path", Back's) covered the new menus; the toolbar buttons' tooltips are now menu-aware and the
    path field's tooltip no longer shows over its folder names and `›`. **Not possible with GPUI
    on Windows** (§10): touchpad swipe and press-and-hold.)*
10b. [x] **Sort button and more columns** (owner, 2026-12-03): a sort button in the toolbar whose
    menu lists every sort key (with a tick on the current one) and Ascending / Descending, so
    sorting works without the column headings. New optional columns **Date created**,
    **Extension** and **Attributes** (sortable like the others; shown or hidden from the column
    headings' right-click menu, and remembered per folder like the other columns).
    *(Done 2026-12-03. Verified by script with screenshots, the owner's settings backed up and
    restored: the sort button (beside the eye) opened "Sort by" with all seven keys, Name ticked,
    and "Order" with Ascending ticked; choosing Date created sorted C:\Windows newest-created
    first and moved the tick, Ascending then turned it round, the menu staying open; the headings'
    right-click menu lists the columns with ticks (Name greyed) above the two view items; ticking
    Date created, Extension and Attributes added them at the right with the right text ("A",
    "SA", "exe"); clicking the ATTRIBUTES heading sorted by it; Extension unticked again; after a
    restart C:\Windows came back the same and C:\ kept the usual view. Found and fixed while
    checking: the Attributes heading's arrow was cut off at 90 px (now 110). Attributes now also
    know archive, compressed and encrypted (letters R H S A C E, Explorer's order). The "Sort
    folders by" setting offers the new keys too.)*
11. [x] **Command palette** (Ctrl+Shift+P): every action, searchable with the same fuzzy matcher,
    shows each one's shortcut; also jumps to favorites and recent folders.
    *(Done 2026-12-03. Verified by script with screenshots, the owner's settings and session
    backed up and restored: Ctrl+Shift+P opened it over the Home page and over C:\Users with the
    familiar keys shown (Alt+Left, Ctrl+L, F5, Ctrl+F); typing "do" listed matching commands,
    then favorites; Escape closed it with the list keeping the keyboard; "win" showed C:\Windows
    under Recent folders (the folder shown is left out), ↓ moved the highlight and Enter went
    there; "new tab" + Enter opened a tab; a click outside closed it and ↓ then moved in the list;
    on the settings page only tab, window and settings commands were offered, and "desktop" +
    Enter opened Desktop in a new tab; "split" split the window, and the palette over a split
    window offered "Remove this folder from favorites" for Desktop. Found and fixed while
    checking: the shortcut shown was the last one bound, often the less familiar key (keymap
    reordered); a command found only through its extra words ranked above names that matched,
    and "Open the selected folder in a new tab" above "New tab" (names first, then shorter).)*
12. [x] **Shortcut sweep**: every action has a shortcut; a list of shortcuts (in the palette and
    on the settings page). Custom keybindings stay Phase 6.
    *(Done 2026-12-03; keys and the Ctrl+K rule in §10. Verified by script with screenshots, the
    owner's settings and session backed up and restored: F1 opened Settings on Shortcuts (note,
    groups, a chip per key: "Alt+Left  Backspace", "Ctrl+1 to Ctrl+8", "Ctrl+K, Right"); the
    search "tab" kept the tab rows, "sort" the Sorting group; in C:\Windows Ctrl+K, 2 sorted
    newest first, Ctrl+K, R turned it round, Ctrl+Shift+H showed protected files (4 hidden → 3),
    Ctrl+K, Backspace put the folder back in name order; Ctrl+K, P pinned the tab, Ctrl+K, D
    duplicated it; Ctrl+K, E hid extensions (eye menu unticked); Ctrl+K, S stepped one side →
    left | right → top / bottom → one side; on the Home page the folder-only keys do nothing; the
    eye and sort menus show their keys (eye menu widened to 280 px); the palette lists "Pin tab
    Ctrl+K, P" and the other new commands. Alt+F4 closes Shile.)*
13. [x] **Look and feel**: alternating row shading (setting), Mica backdrop on Windows 11 with the
    solid colours on Windows 10 (setting), UI scale 80–150 % (setting, Ctrl+= / Ctrl+-).
    **Row density** Compact / Standard / Comfortable (owner, 2026-12-03): only the list's row
    spacing changes, unlike UI scale. **The eye button becomes a "View" button** whose menu holds
    density and the show switches (hidden items, protected files, extensions); Phase 4 adds
    layout (Details / Icons / Columns), grouping and "expand folders in the list" to the same menu.
    - [x] **13a** View button, row density, alternating shading. *(Done 2026-12-03. Rows 26 / 32 /
      40 px; the shade is the new `stripe` colour (dark `#15161a`, light `#f5f6f8`; every text
      colour still 4.5:1 on it), off by default. The View button (Lucide layout-list, tooltip
      "View") opens: ROWS (Compact / Standard / Comfortable ticked, "Shade alternate rows" with
      Ctrl+K, A), then SHOW (the three switches). Settings page: Appearance gains a "File list"
      group (Row spacing drop-down, Shade alternate rows). Keys: Ctrl+K, L goes round the
      densities, Ctrl+K, A shades; the palette offers the two other densities, "Change row
      spacing" and the shading switch; both keys are in the shortcut list. Page Up / Down follow
      the row height. Verified by script with screenshots in C:\Windows (settings backed up and
      restored): Comfortable 40 px rows, Compact + shaded 26 px rows with every other row
      shaded.)*
    - [x] **13b** Mica backdrop on Windows 11 (setting), solid colours on Windows 10. *(Done
      2026-12-03. Settings → Appearance → Colours → "Mica title bar", off by default. Only the
      title bar lets Mica through (its colour at 40 %); the owner can ask for the sidebar too
      (see §10). Windows is asked for Mica and for its light / dark frame to match Shile's
      theme; if it refuses (Windows 10, Windows 11 before 22H2) the title bar stays solid.
      Verified by script with screenshots (settings backed up and restored): dark title bar
      `#1a151f` and light `#f0eff5` (the desktop's purple tint) instead of `#0a0b0d` /
      `#e9ebef`; the content below unchanged.)*
    - [x] **13c** UI scale 80–150 % (setting, Ctrl+= / Ctrl+-). *(Done 2026-12-03; how in §5 and
      §10. Every size is now a rem of 13 design px; the theme sets the base text size to
      13 px × scale. Settings → Appearance → Size → "Interface size" (80 % to 150 %); Ctrl+= or
      Ctrl++ bigger, Ctrl+- smaller, Ctrl+0 back to 100 %; in the palette and the shortcut list.
      Verified by script with screenshots (settings and session backed up and restored): the Home
      page at 100 % and 150 % (title bar, tabs, toolbar, sidebar, tiles, window buttons all
      larger together); C:\Windows after Ctrl+= twice (saved as 120, list drawn at 120 %); the
      settings page at 80 % with "size" searched (Interface size, the three new shortcuts, chips
      read "Ctrl+=  Ctrl++", "Ctrl+-", "Ctrl+0"); Ctrl+0 from 140 % saved 100; top / bottom split
      at 150 % with the divider in place. Found and fixed while doing it: three setting
      descriptions (Mica, Row spacing and the new one) had a run of spaces mid-sentence.
      Not tried by script: dragging a column edge or the divider at a scale other than 100 %.)*
14. [x] **Workspaces**: save the open tabs under a name, switch between saved sets, rename/delete.
    *(Done 2026-12-03; owner's choices and rules in §10. Verified by script with screenshots, the
    owner's settings and session backed up and restored: the title bar read "Main ▾"; its menu
    listed Main (ticked, "1 tab"), New workspace (Ctrl+K, N), Rename "Main" (Ctrl+K, F2), Delete
    greyed, Workspace settings…; New workspace opened "Workspace 2" on the Home page with its name
    selected in the title bar; typing "Photos" + Enter renamed it and gave the keyboard back to the
    list (Ctrl+L worked at once); a work folder and a new tab there; Ctrl+K, W brought Main back on
    C:\Windows; Ctrl+\ split Main; the palette's "phot" showed WORKSPACES › Photos · 2 tabs and
    choosing it brought Photos back (one side, Home chosen); Delete once read "Click again to
    delete "Photos""; after closing and reopening Shile, Photos came back with both tabs although
    "Start in" is the Home page; the settings page's Workspaces category showed both with live
    tab counts; Rename in Main's row → "Everyday"; Photos' up arrow moved it first; Delete twice on
    Photos (in use) switched to Everyday, split top / bottom as left. Found and fixed while
    checking: Rename and Delete had no icons, so the menu's text didn't line up (pencil and bin
    added). The favorites' rename field became the shared `name_field`.)*
15. **Windows** (split in two, 2026-12-03).
    - [x] **15a** Several windows, Ctrl+N. *(Done 2026-12-03; owner's choice and rules in §10.
      Verified by script with screenshots, the owner's settings folder backed up and restored;
      their real version-1 session read as "Main" with both sides: Ctrl+N opened "Workspace 2"
      32 px down-right; its menu showed "Main · 1 tab · other window", the tick on its own, "New
      window Ctrl+N"; clicking Main brought the first window forward; closing the unnamed window
      removed it from the session; a new window renamed "Photos" (Ctrl+K, F2) on C:\Windows and
      closed was kept (named, not open); Ctrl+K, W in Main's window brought Photos in; the
      palette listed Photos as "1 tab · other window"; the settings page's "Show window" brought
      the other window forward; deleting Photos (two clicks) from its own window brought Main
      into it; deleting "Workspace 2" from its own window while Main was shown elsewhere closed
      that window; "Quit Shile, keeping every window for next time" then a restart brought both
      windows back, the last in front on top. Found and fixed while checking: the settings
      page's workspace rows were crushed in a split (half-width) window (now the buttons wrap
      under the name), and "N tabs · other window" squeezed names in the title bar's menu (the
      menu says only "other window").)*
    - [x] **15b** Drag a tab out into its own window, and onto another window's tabs. *(Done
      2026-12-03; rules in §10. Verified by script with screenshots, the owner's settings and
      session backed up and restored: "Users" dragged onto the desktop opened "Workspace 2" with
      the tab under the mouse; dragged back between Home and Windows it landed there and the
      second window closed (its unnamed workspace forgotten); a tab whose folder had been opened
      inside Users kept its history (Back in the new window went to Users; Forward still worked
      after it came back); let go over the other window's file list it went to the end; in a
      left | right split a tab from the left side went to a new window and then onto the right
      side's row, which became the side in use; a one-tab window's tab let go over the desktop
      did nothing, and over the first window's title bar joined it (the window closed); a pinned
      tab stayed pinned both ways; dragging within a row still reorders. Found and fixed while
      checking: the tabs' places came back empty (a scrolling row keeps them in its scroll handle
      instead). Not tried: two screens with different scaling, the settings tab.)*
16. [ ] Owner checklist for Phase 2, measurements vs §5.6, tag `phase-2`.
    *(Measured and checklist written 2026-12-03: all §5.6 targets met, see "Phase 2 measurements"
    below; the Phase 2 checklist is in [CHECKLIST.md](CHECKLIST.md). Waiting on the owner to work
    through it; fix what they find, then tag `phase-2`.)*

### Phase 3 task list (file operations) — work through in order
Agreed with the owner 2026-12-03. Every task that writes, moves or deletes files needs tests on the
fake file system and a review pass (`/code-review`) before it's ticked (CLAUDE.md, §3, §7). The
owner tries each visible task in a sandbox folder first.

1. [x] **Exact names**: entries keep Windows' real name (`OsString`) beside the display `String`
   (§10, 2026-12-02), and every path built for opening, watching or (later) changing a file comes
   from the real name, so a name that isn't valid Unicode can never be confused with another.
   *(Done 2026-12-03; rules in §10. `Entry::os_name` is set only for such names (nearly never), so
   ordinary listings cost nothing extra; paths come from `Entry::path_in`, places from
   `Entry::location_in`. Tested with a real file named "a" + a lone surrogate beside a real "a�"
   lookalike shown the same way (both readers list two items and each path leads to its own file),
   the watcher, the selection through a refresh, the live-update merge and the fake file system.
   Nothing for the owner to try: such names only come from faulty programs.)*
2. [x] **The engine**: one background thread (COM, `IFileOperation`) runs every change; progress
   sink, cancel, results per item; a plan/undo record in `core` tested on `FakeFs` (S2–S4).
   *(Done 2026-12-03; rules in §10, modules in §5.1. 52 fake-disk tests in `core::file_ops`, 12
   real-disk tests (3 use the Recycle Bin and are `#[ignore]`d). Nothing for the owner to try yet:
   the app doesn't use it until task 3.)*
3. [x] **Rename** (F2, in place in the list) and **Undo / Redo** (Ctrl+Z / Ctrl+Y).
   *(Done 2026-12-03; rules in §10, modules in §5.1. Tried on the real disk by script: file and
   folder renames, capitals-only rename and its undo, taken and invalid names, Escape, Backspace
   and Enter staying in the field, undo/redo. Two `/code-review` passes, 17 findings fixed; the
   worst was Enter in the field also opening the item behind it.)*
4. [x] **New folder** (Ctrl+Shift+N) and **new file**, named in place.
   *(Done 2026-12-03; rules in §10, modules in §5.1. Tried on the real disk by script with
   screenshots: offered "New folder (2)" beside an existing "New folder"; typed names; a new
   file's stem selected; Escape made nothing; a taken name refused with a notice; a blank name;
   two new folders in quick succession got (3) and (4); Ctrl+Z removed the last. One
   `/code-review` pass, 5 findings fixed.)*
5. [x] **Delete** to the Recycle Bin (Del, no question; undo restores) and **Shift+Del**
   permanent delete with a confirmation dialog (Shile's first dialog: mockup first).
   *(Del half done 2026-12-03: selection moves to the item sliding into place, as in Explorer;
   Windows itself asks before anything that can't go to the Bin is deleted for good (S1); real
   Recycle Bin round trip test passes. Shift+Del: the owner picked mockup D2 (DESIGN.md
   "Dialogs"). One `/code-review` pass: 8 minor findings, all fixed.)*
6. [x] **Copy / cut / paste** (Ctrl+C / X / V) both ways with Explorer and other apps
   (`CF_HDROP`, "Preferred DropEffect"); **Copy path** (Ctrl+Shift+C).
   *(Done 2026-12-03; rules in §10, modules in §5.1. Tried on the real disk by script with
   screenshots: copy and paste into another folder, the pasted item selected; pasting again
   (name taken: left alone, notice); Ctrl+Z; cut (faded, clipboard says "move"), pasted (moved,
   clipboard emptied); a cut put on the clipboard the way Explorer does it, pasted in Shile;
   "a - Copy.txt" in the same folder; Copy path; select-all including the destination folder
   (4 of 5 copied, "a folder can't go inside itself"); the filter box keeping Ctrl+C / Ctrl+V;
   the fading going once another program replaced the clipboard. Found and fixed on the way:
   Enter (and Ctrl+Enter) typed in the path box or filter box also opened the item selected in
   the list (S5). One review pass: a leak of clipboard memory when another program held the
   clipboard, fixed. The owner should still try copying between Shile and Explorer by hand.)*
7. [x] **"Name already exists" dialog**: replace / skip / keep both / compare (size, date,
   picture), "do this for the rest" (mockup first).
   *(Done 2026-12-03; owner picked mockup C2 (design canvas, page "Name already exists"); rules
   in §10, modules in §5.1. Folders get Merge, asked again inside. Pictures aren't previewed
   (C2 has none; Phase 4 brings thumbnails). Tried on the real disk by script with screenshots:
   copy with keep both / skip / merge and a second round inside the merged folder; Ctrl+Z; cut
   with "For all: Replace / Merge", Replace inside; undo restoring every file exactly; redo;
   Escape changing nothing; Tab / Space / Enter. 8 new fake-disk tests, 2 real-disk ones (one
   uses the Recycle Bin). One review pass, 9 findings fixed.)*
8. [x] **Operations panel**: progress, speed, time left, pause, cancel; one queue per destination
   drive; a failed or cancelled operation says exactly what was and wasn't done (mockup first).
   *(Done 2026-12-04; owner picked mockup O2 (design canvas, page "Operations panel"); rules in
   §10, modules in §5.1, look in DESIGN.md "Operations". Checked by script with screenshots: the
   card with counts, speed and time left; pause; waiting behind another copy; cancel; Hide and the
   status bar button; a new folder made while a big copy runs (doesn't wait); closing Shile
   mid-copy (stopped in under 1 s, the part-made folder taken away). Real-disk test of pausing.
   One review pass, 9 findings fixed. Known: with thousands of files the counts line can be cut
   short ("655/4000 fi…").)*
9. [x] **Drag and drop** within Shile (list, tree, tabs, other side, favorites) and with Explorer
   and other apps both ways; right-drag menu (copy / move / create shortcut). Split in three
   (2026-12-04):
   - 9a. [x] **Drops into Shile** from anywhere (Explorer, other apps, other Shile windows):
     Shile's own drop handler, Explorer's rules and captions, drop zones and highlights.
     *(Done 2026-12-04; rules in §10, modules in §5.1, look in DESIGN.md "Drag and drop".
     Tried on the real disk by script with real mouse drags from Explorer: a file onto a folder
     row (moved, "Move to inner"), Ctrl onto the empty list (copied, the whole list outlined,
     the copy selected, Ctrl+Z took it away), a folder onto the FAVORITES heading (added first),
     a file onto the middle of a favorite (moved into it). One review pass, 9 findings fixed.)*
   - 9b. [x] **Drags out of Shile**: list rows (the selection) and tree folders start Windows'
     own drag (`SHDoDragDrop` with the shell's data object, started outside any app borrow), so
     they reach Explorer, the desktop, other apps, other Shile windows and Shile itself through
     9a. Replaces `FolderDrag` (favorites then take the drop through 9a). Never delete sources
     after a drag (S1): a target that does the move does it itself.
     *(Done 2026-12-04; rules in §10, modules in §5.1. Tried on the real disk by script with real
     mouse drags: two selected files onto an Explorer window (moved; Explorer's picture with a
     "2" badge and "Move to dest"), a file onto a folder row in Shile ("Move to inner", outlined;
     Ctrl+Z put it back), Ctrl-drag onto it (copied), a folder onto the FAVORITES heading (added
     first, "Add to favorites"), Ctrl+A then a click narrowing to one item, a drag let go on its
     own folder (refused). One review pass: 8 findings, 7 fixed, one decided by the owner (S8 exception).)*
   - 9c. [x] **Right-drag menu** (Copy here / Move here / Create shortcuts here / Cancel, the
     usual effect in bold) and **shortcuts** (Alt or Ctrl+Shift): a new engine action making
     `.lnk` files ("name - Shortcut"), undone to the Recycle Bin; fake-disk tests and a review.
     *(Done 2026-12-04; rules in §10, modules in §5.1, look in DESIGN.md "Drag and drop". Tried
     on the real disk by script with real mouse drags: a right-drag of a file onto a folder row
     ("Move to inbox", menu with Move here in bold), Create shortcuts here (the shortcut leads to
     the file, which stayed put), Ctrl+Z, Cancel, Escape, Ctrl+Shift drag ("Create link in
     inbox"), a right-drag onto its own folder (only Copy here, bold, and shortcuts), Move here
     and its Ctrl+Z. Alt-drags couldn't be tried by script: another program moved windows on
     Alt + drag. 12 fake-disk tests, 3 real-disk ones (one uses the Recycle Bin). One review
     pass: 9 findings, 8 fixed, one moved to 9d. Owner asked for the extra: a drag held still
     over a tab for 0.6 s switches to it; tried by script: a file dragged from one tab, rested
     on the other (it switched), dropped in its list (moved there), Ctrl+Z.)*
   - [x] **9d. Drops from programs that don't hand over real files** (owner, 2026-12-04: "broad
     compatibility needs to happen"). Found with **FileZilla**: dragging a folder from it into
     Shile gave FileZilla's message "Could not determine the target of the Drag&Drop operation".
     **Approach agreed with the owner (2026-12-04, §10): ordinary drops keep Shile's own handling;
     awkward ones are passed to the dropped-on folder's own Windows drop handler** (the one
     Explorer uses), so every program that works with Explorer works with Shile, without code
     per program. Awkward means: the drag carries no plain file list (virtual files from Outlook,
     browsers, zip folders, phones; shell items such as Control Panel entries), or every item
     sits in Windows' temporary folder and the source didn't describe them as shell items, as
     Explorer and Shile always do (FileZilla's placeholder folder `fz3-…`, 7-Zip's unpacked
     files). Windows then shows its own progress and "replace?" box, and Shile's Ctrl+Z doesn't
     cover those drops. Findings: FileZilla 3.67's add-on (a copy hook, loaded by Windows' copy
     engine inside the program doing the copy) reacts when a folder named `fz3-…` is copied while
     FileZilla's 64 KB shared block `FileZilla3DragDropExtMapping` (version byte ≥ 2, state 1,
     the placeholder's path) is set up; it writes the destination there and cancels the copy.
     Checked with a faked handshake: Shile's own engine triggers it too.
     *(Done 2026-12-04; rules in §10, modules in §5.1. Tried on the real disk by script with real
     mouse drags: 7-Zip 21.07 (a file and a folder landed; the same file again got Windows'
     "Replace or Skip Files"), a file and a folder out of a zip folder in Explorer (Explorer's
     picture and "+ Copy to dest"; a right-button drag got Windows' Copy here / Move here menu),
     and an ordinary Explorer drag still got Shile's own question. 7-Zip starts no right-button
     drags. Owner to try: FileZilla (needs a server), an archive program, Outlook attachments, a picture
     from a browser, a phone.)*
10. [x] **Right-click menu** (owner, 2026-12-03): the full Windows menu, shown by the separate
    helper process (§5.5) with a warm spare ready, and Shile's own items added at the top: Open in
    new tab, Open on the other side, Add to / Remove from favorites, Copy path, Open in terminal,
    Move to new folder. On empty space it's the shown folder's menu. Afterwards review the
    favorites star and Ctrl+D with the owner (§10). Split in two (2026-12-04):
    - 10a. [x] **Windows' menu in the helper**, on list rows and the empty space, with Shile's
      Open in new tab, Open on the other side, Add to / Remove from favorites and Copy path on
      top; Windows' open, cut, copy, paste, delete, rename, copy as path and new folder done by
      Shile itself; dark menus; warm spare; crash and hang handling.
      *(Done 2026-12-04; rules in §10, modules in §5.1. Tried on the real disk by script: the
      helper alone (menus for a file, a folder and the empty space, dark and light; Escape;
      Shile's entry; Delete handed back with the file untouched; Properties kept the helper
      alive until closed, then it quit), and in Shile with real right-clicks: Windows' Delete
      (Recycle Bin, Ctrl+Z brought it back), Open on the other side (split, new tab), New ▸
      Folder (named in place), Copy then Paste on a folder (pasted into it, Ctrl+Z), Escape
      giving the keyboard back, a helper killed with its menu open ("Shile is fine" notice, the
      next menu fine), Add to favorites on the empty space, a menu left open 15 s (still
      answering), Properties, right-clicks while naming a new folder, closing Shile (no helper
      left). One review pass: 9 findings, all fixed. Owner to try: the add-ons' entries
      (archive programs, editors), Send to, Open with, a network folder.)*
    - 10b. [x] **Keyboard and Explorer's empty-space entries**: the menu key and Shift+F10;
      View ▸ / Sort by ▸ / Refresh / Undo / Redo on the empty space; Shile's own Open in
      Terminal. *(Done 2026-12-04; rules in §10. Owner to try: Shift+F10 and the menu key, on a
      row and on empty space; Open in Terminal; the View and Sort by submenus.)*
    - 10c. [x] **Shile's look for the menus**: Windows' real menu painted in Shile's colours,
      font and spacing (owner's choice, notes below). *(Done 2026-12-04; rules in §10, modules in
      §5.1. Tried by script with the helper alone and screenshots: a file's menu dark and light,
      the empty space's with Sort by open (dot, tick, shortcuts), a folder's at 150 %, 7-Zip's and
      Open with's submenus (icons kept), the "h" key opening Open with, Escape closing all.
      Owner to try in Shile: the look, add-ons' entries and icons, the keyboard in the menu.)*
    - 10d. [x] **The rest**: [x] Move to new folder (writes files: fake-disk tests and a review;
      done 2026-12-04, §10; owner to try: right-click two files ▸ Move to new folder, type a
      name, Enter; Ctrl+Z; a name already in use);
      [x] the sidebar's menus (owner: Windows' menu on every row; done 2026-12-04, §10; owner to
      try: right-click a drive, a favorite, a network place and a folder in the tree; on a tree
      folder in the sandbox, Rename, New ▸ Folder, Delete and Ctrl+Z);
      [x] then review the favorites star and Ctrl+D with the owner (done 2026-12-04, §10: star
      removed, Ctrl+D and dragging kept; menus checked for repeats, two hidden). Known: if
      Shile closes while a menu is open, that menu's helper stays until the menu is closed.
      Owner's notes after 10a (2026-12-04):
      - **The menu's look: Windows' real menu painted in Shile's style (owner, 2026-12-04).**
        Colours, font and spacing from DESIGN.md / the theme; every entry kept; the outer frame
        and shadow stay Windows'; entries add-ons draw themselves stay theirs. (Not chosen:
        keeping Windows' look; Shile drawing its own copy.)
      - **"Open in Terminal" missing on empty space.** *(Resolved in 10b: the site didn't bring
        it back on this PC, so Shile has its own entry; see §10.)* Original note: Explorer's empty-space
        menu has it, Shile's doesn't. Cause: it's a *packaged* add-on (Windows Terminal's
        `OpenTerminalHere`, registered for folders and folder empty space). On empty space no
        item is passed, so it asks the menu's *site* (the view showing the menu) which folder
        is open; Shile's helper gives the menu no site, so the add-on hides itself. Proved by a
        throwaway probe: the same folder's empty-space menu with a stand-in site (answers
        `IServiceProvider`, `IFolderView::GetFolder`) gained "Open in Terminal" and another
        packaged add-on's entry (a second missing one, same cause; it then showed
        twice, beside that add-on's classic one: tidy duplicates). Fix: the helper sets a site
        on the empty-space menu that names the shown folder (`menu.rs`, `shell_menu_for`); check
        that choosing the entries opens the right folder. Folder rows pass the folder as an
        item, so they should already have it: confirm. Then decide whether Shile's own planned
        "Open in terminal" is still needed.
      - **Shile's own View / Sort by / Refresh / Undo entries on the empty-space menu**, as
        Explorer has (owner said yes, 2026-12-04). *(Done in 10b.)*
    - 10e. [x] **Owner's notes after 10d** (2026-12-04): Pin to Quick access hidden; the busy cursor
      on every right-click fixed; empty space right of the columns and after the last row (§10).
      Owner's idea, **parked** (owner, 2026-12-04: "don't plan it, I'll keep thinking about if
      it's worth it"): **Shile's favorites follow Explorer's Quick access**, so both show the same
      pinned folders. Points raised: Quick access can't rename entries (Shile would keep its own
      names), the order may not carry back to Explorer, and it changes Explorer's list (an opt-in
      setting). Don't start it unless the owner brings it back.
11. [x] **Recycle Bin view**: what's in it (original place, date deleted), restore, empty.
    Owner (2026-12-04, §10): reached from a button at the right of the sidebar's bottom strip
    (the workspace picker is at its left, moved there from the title bar the same day); a slim
    strip above the list with Restore (selected, or all) and Empty Recycle Bin; right-click and
    keys too; emptying always asks. Split in three:
    - 11a. [x] **The view**: list the Bin (name, original location, date deleted, size, type) on
      a helper thread, sort, filter, the bottom strip's button (highlighted while shown), Back /
      Forward stop, live updates.
    - 11b. [x] **Restore** (selected or all; "name already exists" asked; one Ctrl+Z sends them
      back to the Bin) and the strip above the list. *(Done 2026-12-04; rules in §10, modules in
      §5.1. Owner to try: delete a few files in the sandbox, open the Bin, restore one, Ctrl+Z;
      restore one whose name has been used again since; delete a folder's files then the
      folder, and restore just a file.)*
    - 11c. [x] **Empty Recycle Bin** and **delete for good** (Del / Shift+Del in the Bin), always
      asking first (S1). *(Done 2026-12-04; rules in §10, modules in §5.1. Owner to try: delete
      a couple of sandbox files, open the Bin, select one, press Del (Cancel, then again and
      Delete permanently); right-click for the same; open Empty Recycle Bin's question and look
      at it, Cancel unless the Bin really should be emptied.)*
    - 11d. [x] **The Bin's right-click menu, like Explorer's** (owner, 2026-12-04). Today it only
      has Restore. On items: Restore, Cut, Delete (for good, asks), Properties; on the empty
      space: Sort by ▸, Refresh, Undo / Redo, Empty Recycle Bin, Properties. Suggested approach
      (confirm with the owner): Windows' real Bin menu in the helper, painted in Shile's style
      like the rest (task 10), with Shile doing Restore, Delete and Empty itself (so Ctrl+Z, the
      questions and the cards work) and Windows doing the rest (Properties).
      *(Done 2026-12-04; owner chose this approach; rules in §10, modules in §5.1. Tried on the
      real Bin by script with screenshots: a row's menu (Restore, Cut, Delete, Properties),
      Restore and Ctrl+Z, the empty space's menu with Sort by ▸ (Name chosen), Cut then Ctrl+V in
      a sandbox folder (arrived under its own name, the Bin's record gone, Ctrl+Z sent it back),
      Delete and Empty asking (cancelled), Shift+F10 on a row and on the empty space, Properties.
      Owner to try: the same in a sandbox; cutting in Explorer's Bin and pasting in Shile.)*
12. [x] **Box selection** (owner, 2026-12-04: "left click an empty area and drag, to highlight
    folders/files"; next, before drives). Press on empty space in the list and drag: a see-through
    box (theme colours, DESIGN.md) selects every row it touches, live as it grows. Ctrl adds to
    the selection (toggling what the box covers), Shift extends from the cursor's row; a plain
    box replaces it. Dragging past the list's top or bottom edge scrolls it. Starts only on empty
    space (the strip right of the columns, past the last row, or the blank part of a row beyond
    its name, as in Explorer's details view: check with the owner), so pressing on a name still
    starts a file drag (task 9b); a press without moving still clears the selection. In the
    Recycle Bin's list too. Reads only: no file is touched.
    *(Done 2026-12-04; owner chose Explorer's way (rules in §10, modules in §5.1). Checked by
    script with screenshots in a sandbox of 60 files: a box from a row's Date column (rows 3–7,
    live, preview "5 items selected"), from the empty strip at the right dragged up-left, a Ctrl
    box toggling, dragging below and above the list scrolled it to the end / top, a plain click
    on a row's blank part still selects it, pressing a name still starts Windows' file drag
    (cancelled with Esc, nothing moved), and in the Bin a box from below the rows dragged up
    (found and fixed: the box wasn't drawn when dragged up or left). Owner to try: draw boxes in
    a sandbox folder, with Ctrl and Shift, and past the bottom of a long folder.)*
13. [x] **Drives**: eject; removable drives come and go by themselves.
    *(Done 2026-12-04; owner chose an always-shown eject button (rules in §10, modules in §5.1).
    Checked by script with screenshots on a USB stick: the eject icon on it only,
    it opened in the tab, eject pressed → "Safe to remove", it left the sidebar by itself (the
    tab then said it couldn't open the folder; owner: go Home instead, done). **Owner tried it
    2026-12-04: works.** Watcher tests play Windows' warnings (let go, open again,
    gone). Owner to try: plug the stick back in (it should show within a second); eject it from
    the taskbar or Explorer while Shile shows it (that should work now too); eject while a copy
    to it runs (Shile says to wait).)*
14. [x] **Toolbar buttons** for cut / copy / rename / delete: mockups, owner decides.
    *(Mockups T1–T3 on the design canvas, page "Toolbar buttons", 2026-12-04. Owner picked T1 but changing with
    the selection like Arke: nothing selected = Paste, New folder (labelled); selected = Move to, Cut, Copy,
    Rename, Delete (icons). Rules in §10. **Built 2026-12-05** (§10). Checked by script with
    screenshots in a sandbox folder: Paste + New folder with nothing selected; five icons with one
    item; Rename greyed with two; Move to's menu; Move to ▸ New folder… moved two files into a new
    folder; Copy then Paste made "beta - Copy.txt"; Delete sent it to the Bin; Rename and New
    folder typed names in place; Move to ▸ a favorite (temporarily added, settings restored
    afterwards) moved a file and Ctrl+Z brought it back. Owner to try: the same in a sandbox.)*
15. [x] **Safety sweep**: every §3 rule covered by tests, independent review, sandbox checklist,
    measurements, tag `phase-3`.
    *(Done 2026-12-05 except the last step: rules checked and fenced (§10, §5.1), crash log added
    (§7.8), `/code-review` of the sweep (its 10 findings, all in the new log, fixed: lines lost at
    exit, a locked old log stopping logging, two processes setting the log aside at once, crash
    I/O on the UI thread, fence gaps, nameless crash reports), all 726 tests and the 14
    `--ignored` real-disk ones pass, measurements below, Phase 3 checklist in
    [CHECKLIST.md](CHECKLIST.md). Checked in the running app: a trial warning and crash reached
    the log in order; a normal run writes no log. Owner (2026-12-05): **skip the Phase 3 checklist**;
    tagged `phase-3`.)*

### Phase 7 task list (integration and release) — work through in order
Agreed with the owner 2026-12-07. No icon near the clock (owner's choice; can be added later). Anything that writes
to the registry follows S6: opt-in, current user only, fully put back when turned off.

1. [x] **One running Shile**: a folder opened from elsewhere goes to the Shile that's already open, in a new tab (the
   owner's default) or a new window. Built 2026-12-07, waiting for the owner to try it.
2. [x] **Replace Explorer** (a setting, off by default): Win+E, folders opened from other apps, folder shortcuts; also
   "show in folder" from other apps where Windows allows it. Explorer always one click away. Built 2026-12-07, waiting
   for the owner to try it.
3. [x] **Taskbar right-click menu** (jump list): favorites, recent folders, New window. Built 2026-12-07, waiting for
   the owner to try it.
4. [x] **OneDrive and other cloud folders**: status shown, browsing never starts a download. Built 2026-12-07, waiting
   for the owner to try it.
5. [x] **Network folders**: signing in, and network drives that aren't connected yet. Built 2026-12-07, waiting for the
   owner to try it.
6. [x] **Installer and portable version**. Built 2026-12-07, tried for real as "Shile Trial"; the real (release) ones are
   made in task 9.
7. [x] **Check for updates**, only when asked (S7), and what's new in each version. Built 2026-12-07, waiting for the owner
   to try it.
8. [x] **Check before Shile goes public** (owner, 2026-12-07: the GitHub page will be public, but first checked for
   anything that could be a security risk to them). Everything in the repository **and its whole history** (old versions
   of files, commit messages, names and e-mail addresses in commits, tags): passwords and keys; personal details (the
   owner's name, folders, drives, apps and files named in the docs, tests or screenshots); licences (Shile's own, and
   those of what it's built from). Report to the owner in plain language and agree what to do, including whether to
   publish the history or start a fresh one. **Claude never makes the repository public, and publishes no version,
   without the owner saying so at that moment.** Nothing pushed counts as private afterwards.
   *(Done 2026-12-07; findings and the owner's choices in §10. Files cleaned, `LICENSE`, `README.md` and
   `Licences.txt` added, the packages no longer name this PC's folders. Nothing is public yet.)*
   **Steps for going public, after task 9 and only when the owner says so at that moment:** (1) search the files again
   for personal details; (2) push everything to the private repository, then rename it on GitHub to `shile-private`
   (it keeps the full history and tags, and stays private for good; point the local `origin` at it); (3) make a **new**
   repository `shile` (Shile looks for updates there), private at first, and push one parentless commit of the
   current files to it: no tags, no other branches; (4) look through it on GitHub, then the owner agrees and it's made
   public; (5) publish the version (§5, Updates). Never push the old `main` or the `phase-*` tags to the new one.
   **Later changes** (changed 2026-12-08, owner): `shile-private` is finished and locked (archived on GitHub: read-only,
   for looking back). Work and commit on the local branch `public`; with the owner's OK, `git push public public:main`.
   The local `main` is the old history: never commit to it, push it or merge it into `public`.
   Search the files for personal details first: compare them with the names of
   the PC's real folders and programs, which found what searching for likely words had missed.
9. [x] **Phase sweep**: tests, review, checklist, measurements, a smaller program file, tag `phase-7`.
   *(Done 2026-12-07: all 1,448 tests pass, and 10 of the 19 `--ignored` ones (not run: the clipboard one, the network
   one, the 4 that need Windows' question answered, the 3 that only print); clippy and fmt clean; `/code-review` of
   `phase-6..HEAD`, its 9 findings and one more fixed (§10); measurements below; Phase 7 checklist in
   [CHECKLIST.md](CHECKLIST.md). Checked by script in a sandbox: 5.5 GB moved to another drive, Ctrl+Z, Shile closed
   part-way (it ended in about a second; all 8 files whole, by fingerprint, each in one place). The real packages were
   made and passed the check for this PC's folder names; the portable one was unzipped and started. Not tried: running
   the real installer (only the trial was, in task 6), the other fixes in the app (tests cover the taskbar menu's
   rule, the running name and the network check; not the update page's, quitting while a folder is asked for or the
   preview pane's line), Windows 10.)*

### Phase 7 measurements (2026-12-07, the packaged release build, same PC; its own data folder)
| Scenario | Result | Target |
|----------|--------|--------|
| Launch to window | GPUI running at 183–186 ms, theme ready 5–8 ms later | < 300 ms ✅ |
| 100,000 files: first rows / all sorted | 79–85 ms / 137–139 ms | < 100 ms / < 1 s ✅ |
| Idle CPU (10 s, 6 s after launch, on Home) | 31–250 ms = at most 2.5 % of one core | ~0 % ✅ |
| Memory, one window on Home | 85–96 MB | < 150 MB ✅ |
| Program / installer / portable zip | 35.0 MB (44.0 in Phase 6) / 11.2 MB / 13.2 MB | |

The same program without the small-code settings is 42.1 MB and no faster in the first two rows.

### Phase 6 task list (power features) — work through in order
Agreed with the owner 2026-12-06 ("that order is fine"). Mockups first for anything with a new look,
as in earlier phases. Everything that writes, moves or deletes files goes through the engine and the
undo history and follows §3 (fake-disk tests, a review pass). Split a task into parts where it's big.

1. [x] **Batch rename**: many files at once with a live preview (find and replace, regex, numbering,
   case, dates, extension); one Ctrl+Z undoes the lot. Built 2026-12-06 (B1; F2 with several
   selected), waiting for the owner to try it.
2. [x] **Archives**: browse zip / 7z / tar like folders, extract, create; their contents in the
   preview pane too (left over from Phase 4, §10). Owner picked Z1. In four parts:
   - [x] **2a. Going inside** (read-only), with the strip above the list. Built 2026-12-06.
   - [x] **2b-1. Extracting**: the strip's "Extract all ▾" / "Extract N selected ▾" (into a new folder
     named after the archive, straight into its folder, or choose one), and passwords. Asks about names
     already taken, one Ctrl+Z, nothing half-written, the download note carried over, hostile archives
     stopped. Built 2026-12-06, waiting for the owner to try it.
   - [x] **2b-2. Taking items out directly**: opening a packed file (a read-only copy), Ctrl+C and drags
     out, through a folder of Shile's own that's cleared when Shile closes (§10). Built 2026-12-06,
     waiting for the owner to try it.
   - [x] **2c. Making one** (card K1 on the design canvas, approved by the owner 2026-12-06): zip, 7z or
     tar.gz, size or speed, an optional password. Built 2026-12-06, waiting for the owner to try it.
   - [x] **2d. Contents in the preview pane**, and previews / Quick Look of packed files. Built
     2026-12-06, waiting for the owner to try it.
3. [x] **Colour tags** on files and folders, stored by Shile, not inside the files; they survive
   renames where possible. Built 2026-12-06 as L1, waiting for the owner to try it.
4. [x] **Collection tray**: gather files from several folders, then copy, move or delete them together.
   Built 2026-12-06 as Y1, waiting for the owner to try it.
4b. [x] **Bug: wrong message after deleting a folder too big for the Recycle Bin** (owner, 2026-12-07, screenshot).
   Fixed 2026-12-07, waiting for the owner to try it. Reproduced with hollow (sparse) files on a drive whose Bin was empty.
   Windows asks first (`FOF_WANTNUKEWARNING`: never drop that flag, the item listener can't tell a too-big item
   beforehand); after a yes it reports a folder once as "not handled yet", empties it, and never reports it again.
   Now `removal` (`platform/src/file_ops`) asks the disk: gone = deleted for good (nothing to say, no undo);
   part gone = "only partly deleted", why and where the rest is, Try again; a no = "still where they were, untouched".
   Also found and fixed: a too-big *file* was recorded as being in the Bin, and redo would have recycled a new item of
   its name; undoing a delete that was partly for good now says what can't come back.
   4 real-Windows tests need the question answered (`too_big_tests`, `#[ignore]`d). Checked in the app by script with
   screenshots: yes, no, and yes with a file inside in use. Not tried: several too-big items at once, Cancel part-way.
5. [x] **Settings redesign** (owner, 2026-12-06: the page is "so basic and horrible to use"). Mockups
   first; ask what bothers them most. Today's page is gpui-component's ready-made settings screen.
   Before tasks 7 and 8, so their settings are built into the new page.
   *(Mockups made 2026-12-06, **owner picked N2**, built 2026-12-07, waiting for the owner to try it: N1 cards in a centred column, N2 the same with a
   live picture of Shile at the right, N3 a panel beside the open folder. In all three: no All page, icons on the
   categories, short descriptions, shortcuts as key chips, buttons in place of short drop-downs, theme tiles, a
   reset arrow on each changed setting and a dot on its category.)*
   - [x] **Build N2** (`SettingsPreview` on the design canvas, page "Settings (Phase 6 task 5)").
   - [x] **Custom accent colour must be clearly custom** (owner, 2026-12-06): today's custom swatch looks fine
     before a colour is picked, but afterwards it looks like one more of the default colours. It has to be obvious,
     before and after picking, that it's the place for your own colour. The N2 mockup leaves the custom swatch out,
     so Claude's suggestion was built (the owner hasn't seen it yet): set apart from the
     default colours with a thin divider, as a button labelled "Custom" that always keeps its palette icon and
     shows the picked colour beside it.
5b. [x] **Collapsible sidebar sections** (owner, 2026-12-07): Favorites, Tags, Drives and Network can each be
   collapsed to just their heading and opened again by clicking it. Built 2026-12-07 (§10), waiting for the owner to
   try it.
6. [x] **Compare two folders** in the split view: what's missing or different.
   *(Mockups made 2026-12-07, **owner picked M1**: design canvas page "Compare folders (Phase 6 task 6)".
   M1 both lists stay, lined up, with gaps and labels; M2 one list in a tab, with what to do per item in the middle;
   M3 a card sorted into groups. In all three: compared by name, size and date, subfolders included; nothing is
   deleted; copies go through the engine, ask before replacing (S2) and undo with Ctrl+Z.)* In three parts:
   - [x] **6a. The comparing** (`core::compare`, §5), nothing visible. Built 2026-12-07.
   - [x] **6b. Showing it** (read-only): starting and stopping it, the strip with the counts, both lists lined up
     and scrolling together, "Not here" gaps, the labels, Hide matching items. Built 2026-12-07 (§10).
   - [x] **6c. Copying across**, built 2026-12-07, waiting for the owner to try it (§10): "Copy missing and newer" and
     "Copy selected", each way, as one operation and one Ctrl+Z (`Request::CopyEach`).
7. [x] **Verify after copy** (optional): check that a copy matches the original exactly. Built 2026-12-07 as "Check
   copies" (§10), waiting for the owner to try it.
8. [x] **Custom keyboard shortcuts** in Settings. Built 2026-12-07 (§10), waiting for the owner to try it.
9. [x] **Phase sweep**: tests, review, checklist, measurements, tag `phase-6`.
   *(Done 2026-12-07: all 1,376 tests pass, and 12 of the 18 `--ignored` ones (not run: the clipboard one, the network
   one, the 4 that need Windows' question answered); clippy and fmt clean; `/code-review` of `phase-5..HEAD`, its 10
   findings fixed (§10); measurements below; Phase 6 checklist in [CHECKLIST.md](CHECKLIST.md). Checked in the release
   build by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder): a zip with "Docs" and "docs",
   a 244-character PDF name and an item 30,000 folders deep (listed, extracted, the PDF still a PDF, the deep one left
   out), six archives open in tabs (the first keeps its Extract button), Compress with 5,000 folders selected (the card
   within a second or so). Not tried in the app, only by tests: an archive taking a folder's name, files added while a
   checked copy runs. Not timed: renaming or copying 10,000 items.)*

### Phase 6 measurements (2026-12-07, release build, same PC; `APPDATA` pointed at a scratch folder)
Three launches on Home, whole-PC search off. Folder listings weren't measured again.

| Scenario | Result | Target |
|----------|--------|--------|
| Launch to window | GPUI running at 180–201 ms, theme ready 7–10 ms later | < 300 ms ✅ |
| Idle CPU (10 s, 6 s after launch) | 0–141 ms = 0–0.04 % of the machine | ~0 % ✅ |
| Memory, one window on Home | 81–82 MB | < 150 MB ✅ |
| Exe size | 44.0 MB (36.4 MB in Phase 4) | worth trimming before release (Phase 7) |

### Phase 5 task list (search) — work through in order
Agreed with the owner 2026-12-06 after studying Arke's search (RESEARCH.md §5; ideas only). All
read-only: nothing here changes a file. Safety notes: links and junctions never followed; online-only
cloud files never opened (S5, no downloads); no network or removable drives in the index, and
subfolder search on a share only when the user starts it there (S7); the index and the history live
under `%APPDATA%\Shile` (S10); every disk read on background threads at low priority.

0. [x] **App icon**: the owner's logo (`docs/shile-logo.zip`) on the exe, the window, the taskbar
   and Alt+Tab; the logo files kept in the repo (`assets/`), the zip removed.
   *(Done 2026-12-06: already in place since 2026-12-04 — `crates/app/assets/shile.ico` is the
   owner's `.ico` byte for byte, built in by `crates/app/build.rs`; the source files stay in
   `docs/shile-logo`, which the zip matched exactly, so the zip was deleted.)*
1. [x] **Mockups** (design canvas, owner picks; R1–R3 made 2026-12-06, page "Search (Phase 5 task 1)"; **owner picked R1 and keys A**, §10): the search box with its three reaches (this folder
   = today's filter, subfolders, whole PC) and the panel under it (where to search, filter buttons,
   the index's status); the results list (a Folder column, the "Similar results" row, a snippet
   line for text found inside files); the keys (Ctrl+F stays this folder; Ctrl+K is taken as the
   two-step prefix, so the whole-PC key is chosen here).
2. [x] **Search words** (`core`, pure, tested): names as typed first, fuzzy only for "Similar
   results", `'exact`, `folder\name`, and the filters `ext:` / `*.pdf`, `size:` (`>10mb`,
   `1mb..10mb`, size words), `dm:` (today, 7d, 2026-11, ranges), `type:` (image, video,
   document…), `file:` / `folder:`, `content:`. Unknown `xxx:` is part of the name; filters with
   no name list newest first.
   *(Done 2026-12-06: `core::search`, 51 tests (§5). Choices made: size words use the Size
   group's limits (so `size:tiny` = the "Tiny" heading); `dm:7d` counts back 7 × 24 hours from
   now, `thisweek` etc. are calendar periods; `size:` lists files only; a filter not understood
   (`size:big`) does nothing and is listed for the panel to mention, a half-typed one (`size:`)
   just does nothing. Nothing to see in the app until task 3.)*
3. **Subfolder search**, in two parts:
   - [x] **3a: the walk and the results**: a background walk, results streaming into the list as
     found, stoppable, only the newest search's results accepted; hidden items follow the show
     switches. Results are ordinary rows: open, open the containing folder, preview, Quick Look,
     Properties, copy / cut / delete / rename (through the engine, Ctrl+Z), Windows' menu, drag.
     Exact matches first, near misses behind one closed "Similar results" row.
     *(Built 2026-12-06 (§10, §5): Ctrl+Shift+F; the box's "Subfolders" tag; a Folder column;
     "Open file location" in the menu; the status line. Checked by script with screenshots in a
     sandbox (`APPDATA` pointed at a scratch folder): results from three levels, near-misses
     opening by themselves, Escape back to the folder, Open file location (went to `Work\Old`
     with the file selected), Delete on a result and Ctrl+Z (gone, then back), C:\Windows for
     "notepad" (first results within a second, 177,093 folders in 22 s in the debug build, 53
     unreadable). Not tried: light theme, a split window, the icons view, a network share,
     rename in place on a result, sorting by a heading while results show.)*
   - [x] **3b: the panel and the highlights**: the panel under the box (SEARCH IN with the three
     reaches and their keys, the TRY examples, the reminder line; FILTERS come in task 4), and the
     typed letters in bold with a thin accent underline in result names.
     *(Built 2026-12-06 (§5): the panel floats over the list and never takes the keyboard; a
     click on a reach switches as its key does; Whole PC is shown faded ("Not ready yet") with
     no key until task 5 (F3 not bound yet); a TRY example switches to Subfolders (the
     this-folder filter doesn't read `ext:` and the like) and writes itself into the box
     (Ctrl+Z undoes). Reminder line for now: "The examples write into the box…"; task 4 changes
     it to the buttons' line. Highlights in the details list only (not icons or columns).
     Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch folder):
     the panel (one side and side by side, the folded box), "report" (letters bold, accent
     underline, zoomed), a click on This folder (filter), an example (`*.jpg dm:7d`: switched
     to Subfolders, found the photo, keyboard kept), a click on the list (panel closed), a click
     on Subfolders in the folded box (stayed open, then typed). Not tried: light theme, a very
     narrow window. Noticed (from 3a): the preview pane steps aside while results show,
     because the Folder column leaves too little room at ~1300 px.)*
4. [x] **Filter buttons** in the panel (type, size, date, files / folders) that write the same
   text as typing them, so the two always agree.
   *(Built 2026-12-06 (§5): the mockup's rows Type (Documents, Pictures, Videos, Folders), Date
   (Today, Last 7 days, Last 30 days), Size (Under 1 MB, Over 1 MB, Over 100 MB); files / folders
   is the Type row's Folders, as in the mockup. A click on This folder switches to Subfolders
   first, like the examples; the reminder line is now the buttons' one. Checked by script with
   screenshots in a sandbox (`APPDATA` pointed at a scratch folder): the panel's new section,
   Pictures (switched to Subfolders, both pictures found), Over 1 MB (narrowed to the big one),
   Pictures again (taken out), Under 1 MB (swapped with Over 1 MB), `dm:today` typed by hand
   (Today lit). Not tried: light theme, the folded box (split side by side).)*
5. [x] **Whole-PC name index** (off until turned on; every internal drive, a tick per drive). In
   parts:
   - [x] **5a: build and save**: drives read on background threads at low priority; a compact
     list (each distinct name kept once); saved, and loaded at start so it answers at once.
     Measure build time and memory on the owner's drives.
     *(Done 2026-12-06 (§10, §5): nothing visible yet (the switch is off and has no place in
     Settings until 5c). 36 tests on the fake disk (every depth, links, hidden flags, unreadable
     folders, Windows' bookkeeping folders, stop, a panicking listing) and on saving (round trip,
     cut-short, padded and byte-flipped files refused or harmless, no temp file left). Measured
     on the owner's drives (§10): 3.3 M items, 122 MB. Checked in the app with `APPDATA`
     pointed at a scratch folder and the switch on for C: and E: in the settings file: first
     start read both in the background (C: 7.3 s) and saved them, second start loaded both at
     once; start-up time unchanged (204 / 215 ms).)*
   - [x] **5b: keep it current**: watching each drive; changes kept beside the list and folded in;
     a lost change or a list too old rebuilds in the background while the old one keeps answering.
     *(Done 2026-12-06 (§10, §5): nothing visible yet. 46 new tests on the fake disk (every kind
     of change checked against a fresh read of the disk, before and after folding; the keeper's
     loading, reading, stale lists, lost changes, spaced-out reads, watching stopped, folding and
     saving, changes made while reading) and one on the real disk (the whole-tree watch).
     Measured on the owner's drives: the folder table 0.01 s and 1.4 MB for C: (2.2 MB for D:); a
     fold of 1.3 M items 0.21 s. Checked in the app with `APPDATA` pointed at a scratch folder and
     the index on for C:: read in 3 s, then about 1–3 changes a second followed (a burst of
     ~1,650 at start-up); a sandbox folder made, renamed and deleted came and went; idle CPU no
     different from the index off (both vary 16–440 ms per 20 s).)*
   - [x] **5c: the whole-PC reach and its settings**: results from the index; Settings ▸ Search
     (the switch, the drive ticks, status, "Rebuild now"); subfolder searches use the index where
     it covers the folder (instant), the walk elsewhere.
     *(Built 2026-12-06 (§10, §5): F3 and the panel's Whole PC row (its line says what the index
     is doing); full folder paths in the Folder column, middle folders left out; a card with
     "Turn on in Settings ▸ Search" while the index is off. 16 new tests, 12 of them on answers: below a
     folder the answer equals the walk's (18 searches × 4 show settings × 5 folders, before and
     after changes, a folder in another letter case), folders left to the walk (links, hidden
     ones, Windows' bookkeeping folders, unknown ones), whole-PC paths and drive roots, the show
     switches, the cap, stopping, order; plus Rebuild now in the keeper and a whole-PC result's
     place. Checked by script with screenshots in a sandbox (`APPDATA` pointed at a scratch
     folder): F3 with the index off (card, panel line, status line), the card's button
     (Settings ▸ Search), the switch on and some drives unticked straight away (C: read in about
     20 s in the debug build, E: at once, a line per drive), after a restart F3 "notepad.exe"
     (7 found in 0.44 s from 1.5 M names, debug build), Windows' menu on a result, Open file
     location (went to System32 with notepad.exe selected), Ctrl+Shift+F in the sandbox, Rebuild
     now (C: read again while its list answered). Found and fixed: the preview pane gave a search
     result's location as the folder searched (since 3a); turning the index off and on quickly
     could have let old and new helpers save the same list. Not tried: light theme, the release
     build's speed (phase sweep), whole PC with hidden items shown.)*
6. [x] **Searching inside files** (`content:`): Shile's own readers: text and code (UTF-8 / UTF-16,
   streamed; binary files skipped), Word / Excel / PowerPoint (the text inside), PDF. Size caps, a
   time limit per file, online-only files skipped; the first matching line shown under the name.
   *(Built 2026-12-06 (§10, §5, §5.5): tests on the finder, the search itself (fake disk), each
   reader (cut-short and scrambled documents too) and the real PDF helper; a fence keeps the PDF
   library out of Shile's own process. Checked by script with screenshots in a sandbox (`APPDATA`
   pointed at a scratch folder): "due date" found in txt, UTF-16 txt, md (over a line break), code,
   docx, xlsx and pdf, a fake docx counted as unreadable; Delete and Ctrl+Z on a result, F2 in
   place; `crates` for "uniform_list" (the same 5 files as grep, 432 files in 0.4 s); a work folder
   (65,000 files in 40 s, not run to the end); Whole PC with E: (progress out of 62,468, Escape
   stops it); the text of four PDFs read by eye. Not tried: the icons and column views,
   a split window, a network share, a real online-only file, a hostile PDF (the memory limit),
   real Excel and PowerPoint files (a real Word file was found, light theme, Whole PC).)*
7. [x] **Often-opened ranks higher**: a local history of opened files and visited folders that fades
   with time (kept apart from settings; Settings ▸ Search turns it off and clears it), used to put
   the copy you actually use first.
   *(Built 2026-12-06 (§10, §5): 12 new tests (fading, one visit, a clock set back, the cap, a
   damaged file, the order, items past the whole-PC cap). Checked by script with screenshots in a
   sandbox (`APPDATA` pointed at a scratch folder): three files of the same name, one opened (it
   came first, above a folder), a click on Name (plain order), the switch off (plain order, a
   visit not recorded), a restart (still remembered), Whole PC for "plan" and "a" (first in both;
   "a" is cut off at 50,000), Clear ("Nothing yet", file emptied). Not tried: light theme, the
   icons and column views, `content:` with a name, a network share.)*
8. [x] **Phase sweep**: tests, review, checklist, measurements (search speed, index build time and
   memory), tag `phase-5`.
   *(Tagged `phase-5` 2026-12-06; the owner skipped the checklist.)*
   *(Done 2026-12-06: all 1,137 tests and the 14 `--ignored` real-disk ones pass, clippy
   and fmt clean; `/code-review` of `phase-4..HEAD`, everything found fixed (§10); measurements below;
   Phase 5 checklist in [CHECKLIST.md](CHECKLIST.md). Checked by script with screenshots in a sandbox
   (`APPDATA` pointed at a scratch folder): `2026-report…` and `menü` found and highlighted, ← / → on a
   result three folders deep, Delete on a whole-PC result and Ctrl+Z, a restart (lists loaded at once,
   drives read again 30 s later). **A slip while checking:** the script pressed Del on one of the
   owner's real files shown in whole-PC results; Ctrl+Z put
   it back straight away (same size and dates, nothing left in the Bin). Rule since: look at a
   screenshot before any key that changes files.)*

### Phase 5 measurements (2026-12-06, same PC, all internal drives)
Index and searches: `cargo run --release -p shile-platform --example index_drives` (each search the
middle of five). The app itself: the debug build with C: and E: indexed (no release build made, the
owner's wish, so exe size and release start-up aren't measured: do it in Phase 7).

| Scenario | Result | Target |
|----------|--------|--------|
| Reading a drive | an SSD with 1.3 M items 39 s, then 9.7 s once warm; hard drives 23–47 s | in the background |
| The index's memory, all drives (3.3 M items) | 123 MB (saved files the same size) | 60–120 MB estimated |
| Loading the saved lists | 0.05 s or less per drive | at once ✅ |
| Whole-PC search for a name (3.3 M items) | 31–66 ms (`report`, `notepad.exe`, `2026-`, nothing found) | instant ✅ |
| Whole-PC search with filters | `*.pdf` 53 ms, pictures over 10 MB 52 ms | instant ✅ |
| Whole-PC searches with more than 50,000 results | `a` 0.3 s, `dm:7d` 0.7 s | — |
| Launch to window (debug build, index on) | 201–207 ms | < 300 ms ✅ |
| Idle CPU (10 s, debug build, index on) | 63–484 ms = 0.02–0.15 % of the machine (following C:'s changes) | ~0 % ✅ |
| Memory (debug build, C: and E: indexed) | 164–188 MB, of which the index 55 MB | < 150 MB without the index; not measured in release |

### Phase 4 task list (views and preview) — work through in order
Agreed with the owner 2026-12-05. Mockups first for anything the owner sees new (grid view, Quick
Look, Properties panel), as in earlier phases. Still mostly read-only; "unblock" (task 6) changes
a file and follows §3 (fake-disk tests, review).

1. [x] **Thumbnails** (`platform`): Windows' thumbnails (`IShellItemImageFactory`) on background
   threads, cached in memory (and on disk in `%APPDATA%\Shile` only if needed, S10); nothing
   shown yet, the groundwork for task 2.
   *(Done 2026-12-05. Made in a helper process, `shile.exe --thumb-host` (S8; §10, §5.5); memory
   cache only (Windows' own cache covers restarts). Tested on the real disk through the real
   helper (`app/tests/thumbnail_helper.rs`), the logic in `core::thumbnails`; S8 fence added.
   Nothing to see in the app until task 2.)*
2. [x] **Icons / grid view**: thumbnails in a grid, any size (Ctrl+wheel), chosen from the
   toolbar's View menu; remembered per folder like the other view settings.
   *(Built 2026-12-05: G3 cards (§10); waiting for the owner to try it.)*
3. [x] **Preview pane, part 1** (new `formats` crate, §5.1): images (incl. SVG), text and code with
   highlighting, Markdown, folder summary.
   *(Built 2026-12-05 (§10, §5.1); waiting for the owner to try it.)*
4. [x] **Preview pane, part 2**: PDF, Office, video still frame, archive contents. **Windows'
   preview handlers, run in a helper process** like the right-click menu (S8; owner's choice
   over Shile's own readers), so a bad handler can't crash Shile.
   *(Built 2026-12-05 (§10, §5.5): live in the pane; video still frames come from the thumbnails
   (task 3). Archive contents not done: Windows has no .zip previewer (§11). Waiting for the
   owner to try it.)*
5. [x] **Quick Look** (Space): full-window preview; arrow keys move to the next file.
   *(Built 2026-12-05: owner picked mockup Q1, a card over the window (design canvas page "Quick
   Look"; §10, DESIGN.md "Quick Look"). Checked by script with screenshots; waiting for the owner
   to try it.)*
6. [x] **Properties panel** (Alt+Enter): size, where a folder's space goes, dates, attributes,
   SHA-256, "unblock" downloaded files, a button for Windows' own dialog. Owner picked mockup P1
   (design canvas page "Properties panel"; §10). In two parts:
   - [x] **6a: the card, showing only** (nothing changes a file). *(Built 2026-12-05; checked by
     script with screenshots; waiting for the owner.)*
   - [x] **6b: what changes a file**: Unblock for downloads (Ctrl+Z blocks again), Read-only /
     Hidden as ticks (Ctrl+Z undoes). Through the engine and undo history, fake-disk tests (§3),
     a review pass. *(Built 2026-12-05 (§10, §5): 15 fake-disk tests (`marks_tests`), 7 real-disk
     (`in_place`), review pass done; checked by script with screenshots; waiting for the owner.)*
7. [x] **Folder sizes** in the Size column: background, cached, can be turned off.
   *(Built 2026-12-05 (§10, §5): checked by script with screenshots; waiting for the owner.)*
8. [x] **Group by** type, date, size; collapsible groups. In two parts:
   - [x] **8a: the details list** (View menu "Group by", remembered per folder, Ctrl+K, G,
     palette; a heading's click folds its group). *(Built 2026-12-05 (§10, §5): checked by script
     with screenshots; waiting for the owner.)*
   - [x] **8b: the icons view** (headings across the grid; needs a list whose lines can differ
     in height, as a heading is shorter than a line of cards). *(Built 2026-12-05 (§10, §5):
     checked by script with screenshots; waiting for the owner.)*
9. [x] **Folders expanding inline** in the details view (tree list).
   *(Built 2026-12-05 (§10, §5): View menu switch, off by default; checked by script with
   screenshots; waiting for the owner.)*
10. [x] **Column (Miller) view**.
   *(Built 2026-12-05 (§10, §5; DESIGN.md "Column view"): Claude's design, no mockup; a tab mode;
   checked by script with screenshots; waiting for the owner.)*
11. [x] **Phase sweep**: tests, review, checklist, measurements, tag `phase-4`.
    *(Tagged `phase-4` 2026-12-06; the owner skipped the checklist.)*
    *(Done 2026-12-05 except the tag: all 914 tests and the 14 `--ignored` real-disk ones pass,
    clippy and fmt clean; `/code-review` of all of Phase 4 (`phase-3..HEAD`) found 7, all fixed
    (§10); measurements below; Phase 4 checklist in [CHECKLIST.md](CHECKLIST.md). Waiting for the
    owner: try the checklist or skip it, then tag `phase-4`.)*

### Phase 4 measurements (2026-12-05, release build, same PC; `APPDATA` pointed at a scratch folder)
Three launches on Home; huge-folder runs on a test folder of 100,000 empty files (20 types).
Row timings from a new debug log line (`rows rebuilt`, `explorer/filtering.rs`): the work done on
the window's thread whenever the list's rows are rebuilt (hidden items, filter, inline folders,
groups).

| Scenario | Result | Target |
|----------|--------|--------|
| Launch to window | GPUI running at 170–177 ms, theme ready ~6 ms later | < 300 ms ✅ |
| Idle CPU (10 s, 5 s and 20 s after launch) | 0–141 ms of CPU per 10 s = 0–0.04 % of the machine (32 threads) | ~0 % ✅ |
| Memory, one window on Home / on the 100k folder grouped | 78–84 MB / 114–121 MB | < 150 MB ✅ |
| 100k folder grouped by type (window's thread) | 36 ms | no visible lag ✅ |
| 100k folder grouped by date modified | 66 ms (each file's calendar day worked out; the slowest grouping) | no visible lag ✅ |
| 100k folder opened inside the list (inline) | 38 ms | no visible lag ✅ |
| Exe size | 36.4 MB (+3.3 MB since Phase 3: mostly the code grammars of the preview pane) | worth trimming before release (Phase 7) |

### Phase 3 measurements (2026-12-05, release build, same PC; the owner's session, opening on Home)
Three launches, the owner's `%APPDATA%\Shile` backed up and restored afterwards.

| Scenario | Result | Target |
|----------|--------|--------|
| Launch to window | GPUI running at 177–229 ms, theme ready ~5 ms later | < 300 ms ✅ |
| Idle CPU (10 s, 5 s after launch) | 0–0.04 % of the machine | ~0 % ✅ |
| Memory, one window on Home | 78–90 MB | < 150 MB ✅ |
| Folder listings | not re-measured (listing code unchanged since Phase 2) | ✅ in Phase 2 |
| Exe size | 33.1 MB (+ `shile.pdb`, 82 MB, beside it; not needed to run) | worth trimming before release (Phase 7) |

### Phase 2 measurements (2026-12-03, release build, same PC and method as Phase 1)
Each run started Shile on a planted session (the owner's settings folder backed up and restored
byte-for-byte afterwards); test folders of empty files in a temp folder; keys sent by script.

| Scenario | Result | Target |
|----------|--------|--------|
| Launch to window | GPUI running at 175–190 ms, theme ready ~5 ms later | < 300 ms ✅ |
| User folder (88) / `System32` (5,109) shown | ~20 ms each (measured at start-up, alongside everything else starting) | < 50 ms ✅ |
| 100,000 files: first rows / fully sorted | ~51–56k rows at 55 ms / all at 77–80 ms | < 100 ms / < 1 s ✅ |
| Filter in a 10,000-item folder, per keystroke | 0.6–2.3 ms | no visible lag ✅ |
| Five tabs at once in a split window (incl. the 100k folder) | every tab ready within 21 ms, the 100k one in 80 ms | — |
| Idle CPU (10 s) | 0.01–0.07 % of the machine | ~0 % ✅ |
| Memory: one tab / five tabs (split, incl. 100k folder) | 80–96 MB / 95 MB | < 150 MB ✅ |
| Unreachable share | not re-measured (unchanged since Phase 1) | ✅ in Phase 1 |
| Exe size | 30.4 MB (Phase 1: ~18 MB) | worth trimming before release (Phase 7) |

### Phase 1 measurements (2026-12-02, release build, fast PC, Windows 11, warm disk cache)
Measured by script (`RUST_LOG=shile=debug`, stderr redirected to a file; the timings are logged by
`explorer/patience.rs` and `explorer/filtering.rs`). Test folders of empty files were made in a
temp folder.

| Scenario | Result | Target |
|----------|--------|--------|
| Launch to window | ~250 ms (GPUI running at ~180–220 ms, theme ready ~5 ms later) | < 300 ms ✅ |
| Home folder (88 items) shown | ~17 ms after the view starts | < 50 ms ✅ |
| `C:\Windows\System32` (5,109 items) / `C:\Windows` (132) | 5–11 ms / 2.5 ms | < 50 ms ✅ |
| 100,000 files: first rows / fully sorted | ~70–84k rows at 82–92 ms / all at 134 ms | < 100 ms / < 1 s ✅ |
| Filter in a 10,000-item folder, per keystroke | 0.3–0.8 ms | no visible lag ✅ |
| Unreachable share | UI usable, "Connecting… N s" (task 14) | ✅ |
| Idle CPU (10 s, after browsing) | 0.02–0.06 % of the machine | ~0 % ✅ |
| Memory after browsing (incl. the 100k folder) | ~90–100 MB working set | < 150 MB ✅ |

### Spike measurements (Phase 0; release build, fast PC, Windows 11)
| What | Result | Target |
|------|--------|--------|
| Launch to first frame, with 100k items generated + sorted on the UI thread | ~270 ms | < 300 ms ✅ |
| of which GPUI platform start (DirectX device, fonts) | ~190 ms | Arke moves DirectX device creation to another thread (one of its GPUI patches), worth investigating later |
| Natural sort of 100k names | 42 ms (was 149 ms before the allocation-free rewrite) | < 1 s ✅ |
| Exe size | 17.9 MB | (Arke is "a small exe" too; revisit with feature trimming) |

In Phase 1 the listing and sorting move to a background thread, so the window won't wait for
them at all.

### Log
- 2026-12-02 — Studied Arke's architecture; researched popular file managers; wrote this plan,
  RESEARCH.md and CLAUDE.md.
- 2026-12-02 — Owner answered the open questions: name Shile, Windows 10 + 11, distinct style,
  replace Explorer (opt-in), private GitHub repo.
- 2026-12-02 — Phase 0 build-out: toolchain installed, workspace + lints, core (`Entry`, `Fs`,
  `FakeFs`, natural sort, formatting; 13 tests), GPUI spike with 100k-row table, measured. Owner
  asked for the code to be kept well organised (rules in CLAUDE.md).
- 2026-12-02 — Design rounds 1 and 2. Owner chose **Graphite Crisp** with rounded corners; wrote
  DESIGN.md. Phase 1 broken into tasks above.
- 2026-12-02 — Phase 1 task 1: `ui` crate with the Graphite Crisp theme (palette, sizes, bundled
  fonts, live Light/Dark/System, six accents), gpui-component themed to match. 21 tests.
- 2026-12-02 — Phase 1 task 2: settings file (theme + accent saved to `%APPDATA%\Shile`), safe
  load/save with backups, notices for problems. Code review found 8 issues (e.g. a newer version's
  settings could be lost, a last-second change could be lost on quit); all fixed. 37 tests.
- 2026-12-02 — Phase 1 task 3: window shell. Custom title bar (app mark, one tab, theme and accent
  pickers, window buttons) on the native frame; rounded corners and outline on Windows 11. Verified
  with scripted clicks and screenshots. 40 tests.
- 2026-12-02 — Phase 1 task 4: fast listing (`WindowsFs`) with batching, long paths, link
  detection; real-disk tests. 61 tests (+1 opt-in speed test).
- 2026-12-02 — Phase 1 task 5: background loader (generation-tagged jobs, streamed sorted
  snapshots, background re-sort, stale results ignored). 70 tests.
- 2026-12-02 — Phase 1 task 6: navigation model (`Location` parsing, breadcrumb segments,
  `History`). 88 tests.
- 2026-12-02 — Phase 1 task 7: the explorer view replaces the spike. Toolbar with breadcrumb and
  typed paths, sortable details list with multi-select and keyboard control, status bar.
  ~105 tests.
- 2026-12-02 — Phase 1 task 8: sidebar with known folders and drives (usage bars, free space),
  read in the background. ~110 tests.
- 2026-12-02 — Phase 1 task 9: Windows file icons, fetched in the background and cached.
  ~115 tests.
- 2026-12-02 — Phase 1 task 10: open files with their program (helper thread), folder shortcuts
  open in Shile. ~120 tests.
- 2026-12-02 — Phase 1 task 11 started: change coalescing and background merge (core) done.
  ~125 tests.
- 2026-12-02 — Phase 1 task 11 finished: Windows folder watcher (one thread per watcher, local and
  network kept apart), the view updates itself as files change. ~135 tests.
- 2026-12-02 — Phase 1 task 12: filter box in the toolbar (fuzzy, keeps order) and type-ahead in
  the list; Backspace in an empty text box no longer goes Back. ~150 tests.
- 2026-12-02 — Phase 1 task 13: show/hide hidden items, protected system files and file
  extensions (toolbar eye menu, Ctrl+H, saved in settings). ~156 tests.
- 2026-12-02 — Phase 1 task 14: network resilience. "Connecting… N s" for slow folders, gives up
  after 30 s of silence, friendly "can't be reached" errors with an F5 hint, network icons on their
  own thread. ~163 tests.
- 2026-12-02 — Phase 1 task 15: preview pane with the selected item's details (or the folder's,
  or several items' totals); created dates now come with the listing; Alt+P / toolbar button.
  ~176 tests.
- 2026-12-02 — Phase 1 task 7b: resize columns by dragging their edges (double-click to reset),
  move them by dragging headings; remembered in settings. ~195 tests.
- 2026-12-02 — Phase 1 task 16: measured everything against the §5.6 targets (all met), added
  debug timing logs, wrote the owner's Phase 1 checklist (docs/CHECKLIST.md). 189 tests. Phase 1
  waits on the owner's checklist before the `phase-1` tag.
- 2026-12-02 — Owner's first Phase 1 feedback: compact drive rows, text lined up with icons, Size
  aligns by position. Network section and folder tree found missing from the Phase 1 task list.
- 2026-12-02 — Owner: favourites text still looked high (now 2 px nudge); add Network section and
  folder tree to Phase 1; sidebar reordering/hiding is a Phase 2 feature (added to §6); the
  settings page is already Phase 2.
- 2026-12-02 — Phase 1 task 18: NETWORK section in the sidebar (saved network locations,
  computers found at start-up or on refresh); `\\computer` opens and lists its shared folders;
  breadcrumb and Up go through the computer. ~205 tests.
- 2026-12-02 — Phase 1 task 19: folder tree in the sidebar (arrows beside drives and folders,
  current folder revealed and scrolled into view, background listings). ~215 tests. Owner wants
  two Phase 2 settings: the start folder, and turning the tree's auto-opening on/off (§6).
- 2026-12-02 — Owner checked part of the checklist (the rest was verified by script while
  building): all fine. Phase 1 finished, tagged `phase-1`. Phase 2 starts in a new conversation.
- 2026-12-02 — Phase 2 planned with the owner (16 tasks; whole-window split view, settings page as
  an early tab). Task 1: tabs in the title bar (new, close, switch, middle-click to open a folder
  in a background tab, shrinking and scrolling row). ~225 tests.
- 2026-12-02 — Phase 2 task 2: settings page as a tab (Ctrl+, or the gear button), with
  categories and search as the owner asked; theme, accent, the three "show" switches, preview
  pane and column reset. ~226 tests.
- 2026-12-03 — Phase 2 task 3: tab extras (pin, drag to reorder, duplicate, close others / to the
  right, reopen closed tabs with Ctrl+Shift+T, right-click menu). 244 tests.
- 2026-12-03 — Phase 2 task 4: sessions (`session.json`: tabs, pinned, chosen tab, window place)
  and the "Start in" setting (last tabs / home / a chosen folder) in a new Start-up settings
  category. The settings file's safe store became a shared `JsonStore`. 264 tests.
- 2026-12-03 — Phase 2 task 5: split view (mockups S1–S3; owner chose S3: tabs stay in the title
  bar, gear and split button in the bottom-right corner, theme/accent only on the settings page).
  One sidebar per window; Ctrl+\, F6, draggable divider; remembered in the session. 273 tests.
- 2026-12-03 — Phase 2 task 6: favorites you can edit (star button and Ctrl+D, drag folders in
  from the list or tree, drag to reorder, rename in place, remove, restore Windows folders), kept
  in the settings. Shared drag chip; tooltips no longer cover right-click menus. 285 tests.
- 2026-12-03 — Phase 2 task 7: sidebar layout (section order and hiding, hidden drives and
  network places, from right-click menus and a new Sidebar settings category; switch for the tree
  following the current folder). 295 tests.
- 2026-12-03 — Phase 2 task 8: Home page (sidebar Home row; favorites, drives and recent files
  from Windows' Recent list; default for "Start in" and new tabs; "Home folder" renamed "Your user
  folder"; "Show recent files" switch; says when Windows itself keeps no Recent list). 311 tests.
- 2026-12-03 — Owner: Home page sections can be reordered and hidden like the sidebar's. Shared
  `section_order` / `arrangement` / `section_list` pieces; Home page settings category; the
  recent-files switch folded into hiding that section. 316 tests.
- 2026-12-03 — Phase 2 task 9: per-folder memory (each folder's own sort and columns, in
  `folder_views.json`; "Sort folders by" default; headings' right-click menu with "Use this view
  for every folder" / "Reset this folder's view"; "Folders with their own view" on the settings
  page). Shared `kept_file` for the session and folder views. 328 tests.
- 2026-12-03 — Owner asked for another app's toolbar ideas: View menu (task 13, filled in by
  Phase 4), sort button and three new columns (new task 10b), row density (task 13), and a Phase 3
  decision on file-operation buttons. Added to §6, §8 and the task list.
- 2026-12-03 — Phase 2 task 10: breadcrumb `›` folder lists, Back/Forward right-click history
  menus, Shift+click to sort by a second column (remembered per folder). Touchpad swipe and
  press-and-hold aren't reported by GPUI on Windows. 331 tests.
- 2026-12-03 — Phase 2 task 10b: toolbar sort button (every key, Ascending / Descending), new
  Date created, Extension and Attributes columns (hidden at first; ticked on or off in the
  headings' right-click menu, remembered per folder). 339 tests.
- 2026-12-03 — Phase 2 task 11: command palette (Ctrl+Shift+P): commands with their shortcuts,
  favorites and recent folders, fuzzy search with best matches first; recent folders remembered.
  357 tests.
- 2026-12-03 — Phase 2 task 13a: the eye button became the View button (row density Compact /
  Standard / Comfortable, shade alternate rows, the show switches); Appearance settings gain a
  File list group; Ctrl+K, L and Ctrl+K, A. 367 tests.
- 2026-12-03 — Phase 2 task 13b: Mica title bar (Windows 11 22H2+, setting off by default);
  Windows' frame now follows Shile's light / dark theme. 368 tests.
- 2026-12-03 — Phase 2 task 13c: UI scale ("Interface size", 80–150 %, Ctrl+= / Ctrl+- / Ctrl+0).
  Every size became a rem (`metrics::dp`); the theme sets gpui-component's base text size from
  the scale. 376 tests.
- 2026-12-03 — Phase 2 task 14: workspaces (live named sets of tabs, in the session file): the
  title bar's app mark shows the one in use and opens its menu (switch, new, rename in place,
  two-click delete, settings); Workspaces settings category; palette section and commands;
  Ctrl+K, W / N / F2. With more than one workspace, start-up always brings back the one in use.
  The favorite rename field became the shared `name_field`. 398 tests.
- 2026-12-03 — Owner asked for sharp file icons at larger sizes: icons are fetched at their real
  drawn size from Windows' bigger icon sets and shrunk to fit (`core::shrink`). 381 tests.
- 2026-12-03 — Phase 2 task 15a: several windows, each showing its own workspace (owner's choice);
  Ctrl+N; session file version 2 (version 1 still read); "Quit Shile" in the palette. 408 tests.
- 2026-12-03 — Phase 2 task 15b: drag a tab out of its window: onto the desktop it opens in a new
  window, onto another Shile window it joins that window's tabs (where let go). 410 tests.
- 2026-12-03 — Phase 2 task 16: measured against §5.6 (all met; exe now 30 MB), wrote the Phase 2
  owner checklist. Waiting on the owner before the `phase-2` tag.
- 2026-12-03 — Owner skipped the Phase 2 checklist (issues get fixed as they come up); tagged
  `phase-2`. Phase 3 planned with the owner: 14 tasks; the full Windows right-click menu from the
  start, with Shile's items added; Delete to the Recycle Bin doesn't ask.
- 2026-12-03 — Phase 3 task 1: exact names (`Entry::os_name`, `path_in`, `location_in`); the
  long-path helper works on UTF-16 units; the watcher asks for a re-read on such names. 419 tests.
- 2026-12-03 — Phase 3 task 2 written, review pending: `core::file_ops` (plan, run, safe replace =
  temp name + recycle old + rename, undo/redo history), fake writer with a fake Recycle Bin,
  `platform::file_ops` (`IFileOperation` writer, per-item listeners, worker `Engine`, restore
  through the Recycle Bin folder). Findings: Windows reports a permanently deleted folder before
  emptying it (judged from the disk afterwards); recycled items carry flag 0x80, and anything
  without it is refused (S1). Restoring leaves the Bin's small `$I` file, which Windows ignores.
- 2026-12-03 — Phase 3 task 2 done after two `/code-review` passes (15 findings fixed): items
  stopped or failing part-way are tidied away or reported exactly (`FsError::Interrupted`,
  `run::after_failure`); taken targets refused before Windows sees them; no action ever done
  twice; `Binned` (in the Bin / not found / no Bin); "keep both" skips later items' names. Found
  by a real-disk test: Windows calls a copied folder done before copying what's in it. 481 tests (+5 `#[ignore]`d).
- 2026-12-03 — Phase 3 task 3: rename in place (F2) and app-wide undo / redo (Ctrl+Z / Ctrl+Y)
  through the engine (`app::file_ops`, `explorer::renaming`, notices with tested wording; palette
  "Rename the selected item" / "Undo rename"; shortcuts list group "Changing files"). Two review
  passes. 491 tests (+5 `#[ignore]`d).
- 2026-12-03 — Owner: the rename box looked horrid. Restyled (text size, place and padding match the
  list at every interface size and row density; slim fixed-height box).
- 2026-12-03 — Phase 3 task 4: new folder (Ctrl+Shift+N) and new file (Ctrl+K, F), named in place
  in a row above the list; made only when the name is kept (one undo step). List cursor keys moved
  to `explorer::cursor_keys`. One review pass, 5 findings fixed. 492 tests (+5 `#[ignore]`d).
- 2026-12-03 — Phase 3 task 5 (first half): Del sends the selected items to the Recycle Bin, one
  undo step. Shift+Del dialog mockups (D1–D3) on the design canvas, waiting for the owner. 493 tests.
- 2026-12-03 — Owner picked D2. Phase 3 task 5 done: Shift+Del asks (item list, what's inside
  counted on a helper thread, "Recycle Bin instead", Cancel focused, red "Delete permanently").
  New `core::measure`, danger colours, warning icon. One review pass, 8 findings fixed. 500 tests.
- 2026-12-03 — Owner: Ctrl+K, F seemed broken (Ctrl held, so F became Ctrl+F = filter). Every
  "Ctrl+K, X" now also works as "Ctrl+K, Ctrl+X" (keymap::with_ctrl_held; the list shows the plain
  form only). Owner saw the Shift+Del question (D2) on screen and used it: looks right.
- 2026-12-03 — Owner: the question box was see-through (gpui-component paints dialogs in the
  window base colour, transparent with the Mica title bar on). It now uses solid `panel`.
- 2026-12-03 — Phase 3 task 6: copy / cut / paste with the Windows clipboard (both ways with
  Explorer), cut items faded, pasted items selected, Copy path; text fields keep Enter and the
  clipboard keys (Enter in the path box was opening the selected item). Checked by script; one
  review pass (a clipboard memory leak fixed).
- 2026-12-03 — Phase 3 task 7: the "name already exists" question (C2): per-row Replace / Keep
  both / Skip, Merge for folders with a second round inside, For all; Replace sends the old item
  to the Recycle Bin. Real-disk undo of a merged move fixed (Windows runs split where a folder
  comes back). Checked by script; one review pass (9 findings fixed).
- 2026-12-04 — Phase 3 task 8: operations panel (O2): cards in the corner with progress, speed,
  time left, pause and cancel; copies and moves queue per drive, work on the same items waits;
  planned at its turn; endings say what wasn't done, with "try again"; quitting stops running
  work safely. Checked by script; one review pass (9 findings fixed).
- 2026-12-04 — Phase 3 task 9 split into 9a / 9b / 9c. Task 9a: drops into Shile from anywhere
  (own Windows drop handler, Explorer's move/copy rules and captions, drop zones on folder rows,
  the list, tree, drives, tabs and favorites). Checked with real mouse drags from Explorer; one
  review pass (9 findings fixed). 561 tests.
- 2026-12-04 — Phase 3 task 9b: drags out of Shile with Windows' own drag (list rows and tree
  folders; to Explorer, other programs and Shile itself); pressing a selected item keeps the
  selection for dragging. Checked with real mouse drags; one review pass (8 findings, 7 fixed).
  Owner allowed Windows' copy engine and drag and drop to load add-ons (S8 exception).
- 2026-12-04 — Phase 3 task 9c: right-drag menu (Copy here / Move here / Create shortcuts here /
  Cancel, the usual one in bold), right-button drags out of Shile, and shortcuts (Alt or
  Ctrl+Shift, "report.pdf - Shortcut.lnk", never replacing anything, undone to the Recycle Bin).
  Checked with real mouse drags; one review pass (9 findings, 8 fixed, one moved to 9d). Also,
  at the owner's request: a drag resting on a tab switches to that tab.
- 2026-12-04 — Phase 3 task 9d: drops Shile can't serve itself (zip folders, virtual files,
  shell items, and items a program only hands over for the drop, such as FileZilla's and
  7-Zip's) are passed to the folder's own Windows drop handler, as Explorer takes them; ordinary
  drops unchanged. Checked with real mouse drags from 7-Zip and a zip folder; one review pass.
- 2026-12-04 — Phase 3 task 10a: right-click shows Windows' full menu (add-ons included, dark to
  match Shile) from a separate helper process, with Shile's entries on top; Windows' delete,
  rename, copy, cut, paste, open, copy as path and new folder are done by Shile (undo works). A
  spare helper waits ready; a crashed or stuck one is dropped with a notice. Checked with real
  right-clicks; one review pass (9 findings, all fixed).
- 2026-12-04 — Phase 3 task 10d, first part: Move to new folder (right-click items, name the
  folder in place; one undo; nothing moves unless the folder is made; the folder is binned on
  undo only if empty). Runner does batches in rounds. 12 fake-disk tests, 1 real-disk one. One
  review pass (5 of 6 findings fixed).
- 2026-12-04 — Phase 3 task 10d, second part: Windows' right-click menu on every sidebar row
  (owner's choice), Shile's entries on top; Rename and New folder from the tree open the folder
  and type the name in the list. Self-review.
- 2026-12-04 — Phase 3 task 10d done: the toolbar's favorites star removed (Ctrl+D and dragging
  kept, owner's choice); every menu checked for repeated entries (printout and screenshots);
  Windows' Copy as path and its file "Add to favourites" hidden. Task 10 complete.
- 2026-12-04 — Owner's notes after 10d: Pin to Quick access hidden; the right-click menu's busy
  cursor fixed (seconds → 10–30 ms); empty space right of the file list's columns and after its
  last row. Checked by script with screenshots and cursor readings.
- 2026-12-04 — Owner's request before task 11: logo and "Shile" back at the title bar's left
  (logo also the exe's icon); workspace picker moved to a new strip at the bottom of the sidebar,
  where the Recycle Bin button will go. Task 11 planned with the owner (§10) and split in three.
- 2026-12-04 — Phase 3 task 11a: the Recycle Bin view (looking only), its empty / full button.
- 2026-12-04 — Phase 3 task 11b: Restore from the Bin (strip above the list, right-click), the
  "name already exists" question, folders gone since made again, one Ctrl+Z, redo after undo.
  Checked by script with screenshots; a real-disk test that left a folder in the Bin fixed.
- 2026-12-04 — Phase 3 task 11c: deleting for good in the Bin (Del / Shift+Del, Empty Recycle
  Bin), always asked first, only the items listed. Windows' leftover `$I` records now tidied
  after restores and deletes. Checked by script with screenshots on the real Bin.
- 2026-12-05 — Phase 4 task 1: thumbnails (groundwork). Windows' thumbnails made in a second
  helper process (`--thumb-host`, S8), memory cache, retry-alone-then-give-up after a crash or
  hang; tested through the real helper; S8 fence extended. Nothing visible until task 2.
- 2026-12-05 — Phase 4 task 2: icons view (G3 cards). Thumbnails and Windows' big icons in a
  grid of cards, sizes by Ctrl+wheel / keys / status-bar slider / View menu, remembered per
  folder; arrow keys, box selection, rename and drag work in the grid. Checked by script with
  screenshots; waiting for the owner.
- 2026-12-05 — Phase 4 task 3: preview pane, part 1. New `formats` crate (text in any common
  encoding, code colouring with syntect, SVG drawing); the pane shows coloured code, formatted
  Markdown, SVGs, Windows' thumbnails for photos, and a selected folder's counts, all made on two
  helper threads. Online-only files aren't read; Markdown and SVG never fetch anything (new S7
  fence). Checked by script with screenshots in dark and light; waiting for the owner.
- 2026-12-05 — Phase 4 task 4: Windows' previewers (PDF, fonts, Office…) live in the preview pane,
  from a third helper process (`--preview-host`); hidden while a menu covers the box; a helper
  that hangs is stopped and a new one takes over; downloaded files wait to be unblocked. New S8
  fence. Checked by script with screenshots; waiting for the owner.
- 2026-12-05 — Phase 4 task 5: Quick Look (owner's pick Q1). Space shows the focused item big in a
  card over the window (photos up to 1600 px, text, Markdown, Windows' previewers, folders); arrows
  step through the list, Enter opens, Space / Escape close. Archive contents in the pane left for
  Phase 6. Checked by script with screenshots; waiting for the owner.
- 2026-12-05 — Phase 4 task 6a: the Properties card (owner's pick P1). Alt+Enter shows the focused
  item or the folder shown: facts, dates, attributes, where a folder's space goes, a file's SHA-256
  on request, Windows' own Properties from the menu helper. Nothing changes a file yet (6b).
  Checked by script with screenshots; waiting for the owner.
- 2026-12-05 — Phase 4 task 6b: the Properties card's Unblock (downloaded files) and Read-only /
  Hidden ticks, through the file engine with Ctrl+Z (the very same note put back, the date kept).
  15 fake-disk and 7 real-disk tests, review pass; checked by script with screenshots.
- 2026-12-05 — Phase 4 task 7: folder sizes in the Size column (background, 10-minute memory,
  sorted by size, a switch in Settings). Checked by script with screenshots.
- 2026-12-05 — Phase 4 task 8 split into 8a / 8b. Task 8a: group by type, date modified, date
  created or size in the details list (View menu, Ctrl+K, G, palette; per folder; headings fold
  their group). New `core::grouping`. Also fixed the first switch to icons scrolling past the
  cards. Checked by script with screenshots. 883 tests (+14 `#[ignore]`d).
- 2026-12-05 — Phase 4 task 8b: grouping in the icons view (headings across the grid, groups
  start on fresh lines, folding, ↑ ↓ cross groups, box selection across headings). New
  `core::card_lines` and `ui::components::varied_list` (lines of different heights). Also: a
  group's heading stays in view with its first line (both layouts). Checked by script with
  screenshots. 888 tests (+14 `#[ignore]`d).
- 2026-12-05 — Phase 4 task 9: folders expanding inline in the details list ("Expand folders in
  the list": View menu, Ctrl+K, T, palette, Settings; off by default). Arrows, → / ←, nested items
  work with everything (selection, copy, delete, rename, drag, menus, preview, sizes), open
  folders kept current. New `core::inline_tree`, `app::explorer::inline_folders`. Also fixed:
  folder sizes missing at start-up; Windows' menu and drags for items from several folders.
  Checked by script with screenshots. 904 tests (+14 `#[ignore]`d).
- 2026-12-05 — Phase 4 task 10: column (Miller) view. The folders above at the left (path marked),
  the folder shown as the live column, the cursor's folder's items at the right; → / ← walk the
  tree; clicks in side columns move; a tab mode (leaving it forgets columns in every folder);
  View menu, Ctrl+Shift+7, palette. New `core::column_view`, `app::explorer::column_view`. Checked
  by script with screenshots. 912 tests (+14 `#[ignore]`d).
- 2026-12-06 — Phase 4 tagged `phase-4` (owner skipped the checklist). Studied Arke's search
  (RESEARCH.md §5); Phase 5 task list agreed: the whole-PC name index moves in from Phase 8
  (no admin, off until turned on, every drive with a tick each), Shile's own readers for text
  inside files. Next: the logo as the app icon, then the search mockups.
- 2026-12-06 — Phase 5 tasks 0–2 done (icon already in place; mockup R1 and keys A picked;
  `core::search` words). Task 3 split; **3a built**: Ctrl+Shift+F searches the folder and its
  subfolders on a background-priority thread, results streaming into the list with a Folder
  column, "Similar results", "Open file location", a status line. New `core::search::walk`,
  `core::search::reach`, `platform::background`, `app::explorer::searching`. Checked by script
  with screenshots. 985 tests (+14 `#[ignore]`d). Next: task 3b (the panel under the box).
- 2026-12-06 — Phase 5 task 3b: the panel under the search box (SEARCH IN with keys, Whole PC
  shown as not ready, Try examples that write into the box) and the typed letters bold with an
  accent underline in result names. New `app::explorer::search_panel`,
  `core::search::Highlighter`. Checked by script with screenshots. Next: task 4 (filter buttons).
- 2026-12-06 — Phase 5 task 4: filter buttons in the search panel (Type, Date, Size rows from
  mockup R1) that write their word into the box and light up when it's typed. Checked by script
  with screenshots. Next: task 5a (the whole-PC index: build and save).
- 2026-12-06 — Phase 5 task 5a: the whole-PC name index built, saved and loaded
  (`core::search::index`, `app::search_index`), off by default with no switch shown yet.
  Measured on the owner's drives: 3.3 M items, 122 MB, C: in 17 s. Next: task 5b (keep it
  current).
- 2026-12-06 — Phase 5 task 5b: the whole-PC index kept current while Shile runs: each drive
  watched whole, changes kept beside the list and folded in (saved), the drive read again when
  changes are lost or the saved list is over 10 minutes old. New `core::search::index::{lookup,
  batch, live, keeper}`, `Watcher::watch_tree`. Nothing visible yet. 1,064 tests (+14
  `#[ignore]`d). Next: task 5c (the whole-PC reach and Settings ▸ Search).
- 2026-12-06 — Phase 5 task 5c: whole-PC search (F3) from the index, Settings ▸ Search (switch, drive
  ticks, status, Rebuild now), subfolder searches from the index where it covers the folder. New
  `core::search::index::answer`, `app::explorer::whole_pc`, `app::settings_page::search`. Next: task 6
  (searching inside files).
- 2026-12-06 — Phase 5 task 7: what's opened most comes first in search results, with a switch and
  Clear in Settings ▸ Search. New `core::search::{opened, order}`, `app::opened`. Next: task 8 (the
  phase sweep).
- 2026-12-06 — Phase 5 task 8 (the sweep) except the tag: review findings fixed, new
  `core::search::contains` and `app::explorer::search_highlights`, measurements, Phase 5 checklist.
  1,137 tests (+14 `#[ignore]`d). Next: the owner's checklist, tag `phase-5`, then Phase 6's task list.
- 2026-12-06 — Phase 5 finished and tagged `phase-5` (owner skipped the checklist). Next: agree the
  Phase 6 task list.
- 2026-12-06 — Phase 6 task list agreed. Next: task 1 (batch rename), mockups first.
- 2026-12-06 — Phase 6 task 1: batch rename mockups B1 (card), B2 (strip above the list), B3 (names as text) on the design canvas, waiting for the owner's pick.
- 2026-12-06 — Phase 6 task 1 (batch rename) built as B1, F2 with several items selected: rules, engine
  (names handed along and swapped, one undo), card; checked in the app on sandbox files, dark and light.
  Next: task 2 (archives).
- 2026-12-06 — Phase 6 task 2: archive mockups Z1 (opens like a folder, Extract strip), Z2 (card with ticks),
  Z3 (preview pane) and K1 (the card for making one) on the design canvas, waiting for the owner's pick.
- 2026-12-06 — Phase 6 task 2: owner picked Z1; part 2a built (archives open like folders, read-only):
  `core::archive`, `formats::archive`, `app::archives`, `app::explorer::archive_place`. Next: 2b (extracting).
- 2026-12-06 — Phase 6 task 2b split in two; 2b-1 built (Extract button and menu, passwords, temporary
  folder, undo to the Recycle Bin). Next: 2b-2 (opening packed files, Ctrl+C and drags out).
- 2026-12-06 — Phase 6 task 2b-2 built (opening packed files, Ctrl+C and drags out of archives):
  `file_ops::shelf`, `archives::take_out`, `explorer::taking_out`. Next: 2c (making an archive, K1).
- 2026-12-06 — Phase 6 task 2c built (making an archive, K1): `archive::packing`, `archive::pack`,
  `archives::compress`, `explorer::compressing`, `explorer::card_parts`. Next: 2d (contents in the
  preview pane).
- 2026-12-06 — Phase 6 task 2d built (an archive's contents in the preview pane, previews and Quick Look of
  packed files): `archive::outline`, `archives::look`, `previews::packed`, `explorer::archive_contents`.
  Archives are complete. Next: task 3 (colour tags), mockups first.
- 2026-12-06 — Phase 6 task 3: colour tag mockups L1 (dots), L2 (coloured rows), L3 (Tags column) on the design canvas,
  waiting for the owner's pick.
- 2026-12-06 — Phase 6 task 3 (colour tags) built as L1: `core::tags`, `platform::file_ids`, `app::tags`,
  `explorer::{tagged, tagging}`, `sidebar::tags`. Next: task 4 (collection tray), mockups first.
- 2026-12-06 — Phase 6 task 4: collection tray mockups Y1 (shelf), Y2 (side panel), Y3 (sidebar place) on the design canvas,
  waiting for the owner's pick.
- 2026-12-06 — Phase 6 task 4 (collection tray) built as Y1: `core::tray`, `app::tray`, `explorer::{tray, name_marks}`.
  Next: task 5 (compare two folders), mockups first.
- 2026-12-06 — Owner asked for a settings redesign: added as Phase 6 task 5, the later tasks moved down one.
- 2026-12-06 — Phase 6 task 5: settings mockups N1 (cards), N2 (cards and a live picture), N3 (panel beside the files) on the design canvas,
  waiting for the owner's pick.
- 2026-12-06 — Owner picked N2 for settings, with a clearer custom accent colour (task 5). Next: build it.
- 2026-12-07 — Owner asked for collapsible sidebar sections: added as Phase 6 task 5b, after the settings redesign.
- 2026-12-07 — Owner reported a wrong message after deleting a folder too big for the Recycle Bin: Phase 6 task 4b, to do first.
- 2026-12-07 — Phase 6 task 4b: the message after deleting an item too big for the Recycle Bin fixed, waiting for the
  owner to try it. Next: task 5, build N2 (settings).
- 2026-12-07 — Phase 6 task 5 (settings redesign) built as N2, with the labelled Custom accent button, waiting for the
  owner to try it. Next: task 5b (collapsible sidebar sections).
- 2026-12-07 — Phase 6 task 5b (collapsible sidebar sections) built: `sidebar::headings`. Next: task 6 (compare two
  folders), mockups first.
- 2026-12-07 — Phase 6 task 6: compare mockups M1 (both lists lined up), M2 (one list), M3 (card) on the design canvas;
  owner picked M1. Part 6a (`core::compare`) built, nothing visible.
- 2026-12-07 — Phase 6 task 6b (comparing shown: `app::compare`, `explorer::comparing`, `shell::comparing`) built.
  Next: part 6c (copying across).
- 2026-12-07 — Phase 6 task 6c (copying across: `core::compare::across`, `core::file_ops::copy_each`,
  `app::compare::copying`) built; task 6 complete. Next: task 7 (verify after copy).
- 2026-12-07 — Phase 6 task 7 (checking copies: `core::file_ops::verify`, `platform::file_ops::contents`,
  `app::operations::checking`) built. Next: task 8 (custom keyboard shortcuts).
- 2026-12-07 — Phase 6 task 8 (custom keyboard shortcuts: `core::shortcuts`, `app::custom_keys`,
  `settings_page::key_capture`) built. Next: task 9 (the phase sweep).
- 2026-12-07 — Phase 6 task 9 (the sweep): 10 review findings fixed, measurements, checklist, release build, tagged
  `phase-6`. Next: agree the Phase 7 task list with the owner.
- 2026-12-07 — Phase 7 task list agreed. Task 1 (one running Shile: `core::launch`, `platform::single_instance`,
  `app::launch`) built. Next: task 2 (replace Explorer).
- 2026-12-07 — Phase 7 task 2 (replace Explorer: `core::replace_explorer`, `platform::{registry, show_in_folder}`,
  `app::replace_explorer`, `explorer::elsewhere`) built. Next: task 3 (taskbar right-click menu).
- 2026-12-07 — Phase 7 task 3 (taskbar button's menu: `core::jump_list`, `platform::jump_list`, `app::jump_list`) built.
  Next: task 4 (OneDrive and other cloud folders).
- 2026-12-07 — Phase 7 task 4 (cloud folders: `core::cloud`, `platform::cloud`, `explorer::cloud_sign`) built. Next: task 5
  (network folders).
- 2026-12-07 — Phase 7 task 5 (network folders: `platform::connections`, `explorer::signing_in`) built. Next: task 6
  (installer and portable version).
- 2026-12-07 — Phase 7 task 6 (installer and portable version: `installer/`, `core::data_folder`, `app::uninstall`) built.
  Next: task 7 (check for updates, only when asked).
- 2026-12-07 — Phase 7 task 7 (check for updates and what's new: `core::{update, whats_new}`, `platform::{web, update_file}`,
  `app::updates`, `CHANGELOG.md`) built. Next: task 8 (the check before Shile goes public).
- 2026-12-07 — Phase 7 task 8 (the check before Shile goes public: `LICENSE`, `README.md`, `installer/licences.ps1`, personal
  details taken out of the files) done. Next: task 9 (the phase sweep).
- 2026-12-07 — Phase 7 task 9 (the sweep): 10 problems fixed, `shell::{opening, palette_opening}` split off, program 44 → 35 MB,
  measurements, checklist, packages of 0.1.0 made (not published), tagged `phase-7`. Next: the owner decides (§12).
- 2026-12-07 — Going public, steps 1–3: the files checked again (a few details about the PC taken out of this plan), the history
  kept in a private repository, a new one, still private, made for the cleaned files. Next: the owner's go-ahead (§12).
- 2026-12-07 — `README.md` rewritten with pictures (`docs/screenshots`), for the page that goes public. They show made-up files only:
  the portable version on a temporary drive letter (`subst`), with its own data folder, real drives and the network hidden, and the
  disk's free space painted out of the status bar. Take new ones the same way, and look for file icons that name installed programs.
- 2026-12-07 — Owner: Shile is made for their own use and shared as it is. The README says so and points people to forking; it
  doesn't invite bug reports or feature requests.
- 2026-12-07 — Owner: versions are built on GitHub, not on this PC. `.github/workflows/version.yml` added (started by hand, makes a
  draft only). The Issues tab of the new repository is off (owner).
- 2026-12-07 — The new repository's description and topics set, its wiki and projects tabs off; `docs/social-preview.png` made for links
  to it (GitHub only takes that by hand: the repository's Settings, General, Social preview; the owner uploads it).
- 2026-12-07 — Owner: the new repository is called `Shile`, with a capital S (GitHub takes either spelling). The banner can only be
  uploaded once the repository is public.
- 2026-12-07 — Owner: the Issues tab is on again; they may look at what people post, without promising anything.
- 2026-12-07 — The first run on GitHub: packages made in 32 minutes; 10 tests failed, all from a temporary folder given by its short
  name (`RUNNER~1`). Nine were only the tests' own comparing. **One was a bug, fixed:** in a folder
  reached by its short name, names swapped in one batch rename failed, and undoing a line of renames refused (nothing was lost,
  but the report was wrong). Windows reports such a folder in full: what it reports is now spelled as it was asked
  (`platform::file_ops::sink::as_asked`), and `core::file_ops::swap` compares names only. Fake-disk and real-disk tests.
- 2026-12-07 — The second run on GitHub: one test failed that had passed before (Windows had no icon ready at once). The icon tests now
  ask again, as the app does; the platform tests then passed 35 times in a row here.
- 2026-12-07 — The third run on GitHub passed (tests 41 minutes, packages 32) and made the draft. Next: §12.
- 2026-12-07 — **Owner: "make it public and publish 0.1.0".** Fuller notes for 0.1.0 in `CHANGELOG.md` (owner's wish). Then the steps in §12.
- 2026-12-07 — The repository made public; final build of 0.1.0 started. Owner: Back should return to search results (talked through,
  written down in §12, not built). Next: that, and the owner's choice about publishing 0.1.0.
- 2026-12-08 — **0.1.0 published** (owner's word). Next: Back returns to search results, for 0.1.1 (§12; ask the owner first).
- 2026-12-08 — Back returns to search results (`core::navigation::left_search`, `explorer::search_return`), and the Home page has the
  search box (`explorer::search_reach`). Next: the owner tries them, then 0.1.1 (§12).
- 2026-12-08 — The search changes committed and pushed to both repositories (owner's word). Then: the folder tree folds deep levels,
  the sidebar and preview pane can be resized (`pane_widths`), and the default view is in Settings. Next: §12.
- 2026-12-08 — Those three committed and pushed to the public repository (owner's word); the private one is locked, work goes on on
  the branch `public` (Phase 7 task 8, "Later changes"). Next: §12.
- 2026-12-08 — The folder tree also folds for folders opened with the arrows (`core::folder_tree::fold`); pushed (owner's word). Next: §12.
- 2026-12-08 — Version raised to 0.1.1 on this PC only, then put on hold (owner): tab mockups made, and a plan for ten tab styles to
  pick from in Settings. No code yet. Next: the tab styles, then 0.1.1 (§12).
- 2026-12-08 — Ten tab styles and the slider for inactive tabs' background built, pushed with version 0.1.1 (owner's word). Next: build
  0.1.1 (§12).
- 2026-12-08 — 0.1.1 built on GitHub as a draft; README updated for it and pushed (owner's word). Next: the owner tries the draft (§12).
- 2026-12-08 — **0.1.1 published** (owner's word), to try updating inside Shile. Next: how that went (§12).
- 2026-12-08 — The quiet index planned with the owner after another look at Arke (RESEARCH.md §5); no code. Next: its task 1 (§12).
- 2026-12-08 — Quiet index task 1 (save only the changes) built, and task 2 (the journal without administrator rights) tested: good enough, though names are never given. Next: task 3 (§12).
- 2026-12-08 — Quiet index task 3 (catch up from the change journal) built: no drive is read at start any more unless the journal is in doubt, plus once a week. Next: task 4, beginning with its wording and menu for the owner (§12).
- 2026-12-08 — Quiet index task 4 (keep running in the background, with an icon by the clock) built, waiting for the owner to try it. Next: task 5 (start with Windows).
- 2026-12-08 — Quiet index task 5 (start with Windows) built; "by the clock" became "system tray" in all texts. Next: task 6 (sweep).
- 2026-12-08 — Quiet index task 6 (sweep) done: nothing to fix, texts and README updated, the weekly read tried for real. Next: the owner decides about a new version (§12).
