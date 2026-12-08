# Research notes

Background for [PLAN.md](PLAN.md). Gathered 2026-12-02.

## 1. Arke: what makes it fast

Source: <https://github.com/Koimsurai/Arke> (AGPL-3.0, Rust, about 300k lines including about 60k
lines of tests). Study it; don't copy it.

| Technique | Where in Arke | Notes for us |
|-----------|---------------|--------------|
| UI thread only draws; all I/O in the background; generation-tagged results | `docs/architecture.md`, `crates/core/src/loader.rs`, `search.rs` | The single biggest reason it feels fast. Core of our design. |
| GPUI rendering, virtualized lists, no per-frame copies | `crates/ui`, `crates/app` | Lists are shared as `Arc<[T]>`; revision counters decide what to redraw. |
| Batched listing with `FindFirstFileExW` (large fetch) | `crates/core/src/winfs.rs` | Fewer round trips, which matters a lot on network shares. |
| `ReadDirectoryChangesExW` with extended records, one completion port, separate port for network | `winfs.rs` (`DirWatcher`) | Avoids re-reading each changed file. On buffer overflow it rescans rather than going stale. |
| Out-of-process shell context menu with a warm spare host | `crates/app/src/shell_host.rs` | Crash isolation, and the full menu is ready fast. |
| Thumbnail cache in a few big segment files, JPEG/WebP-compressed | `crates/core/src/thumb_cache.rs` | Avoids per-file antivirus scans. Doesn't use Windows' thumbcache. |
| Fast Recycle Bin: rename into `$Recycle.Bin\<SID>` and write a `$I` v2 record | `crates/platform/src/windows/fast_recycle.rs` | 0.2 s vs 47 s for 20k files. Many safety conditions, with fallback to the engine. Phase 8 for us. |
| Parallel `CopyFile2` on SSDs | `crates/platform/src/windows/fast_copy.rs` | Only for conflict-free, link-free trees on local SSDs. Phase 8. |
| MFT + USN journal index in an optional admin service | `crates/indexd/src/mft.rs` | Same approach as Everything. Phase 8. |
| Folder sizes from directory listings only (no file opens) | `crates/core/src/dirsize.rs` | Doesn't trigger antivirus or cloud downloads. |

Size of Arke's Windows layer: about 40k lines. The basics are small: icons about 400, file-ops
engine about 1,600, Recycle Bin about 540. The bulk is optional extras: fast recycle 2.6k, cloud
folder workaround 3.4k, Explorer takeover 2k, virtual-file drops.

Arke carries 35 patches on GPUI (`third_party/README.md`). Most are polish: right-to-left text,
touch, accessibility, Acrylic, odd drag-drop sources, a Windows 10 border. **That list is a map of
Windows edge cases worth reading before we hit them.**

## 2. Ecosystem available to us

- GPUI docs: [official README](https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md),
  [GPUI Community Edition guides](https://gpui-ce.github.io/learn/getting-started/),
  [hedge-ops tutorial](https://github.com/hedge-ops/gpui-tutorial). Pre-1.0, frequent breaking
  changes, so pin one version.
- [gpui-component](https://longbridge.github.io/gpui-component/docs/): virtualized
  [DataTable](https://longbridge.github.io/gpui-component/docs/components/data-table), lists,
  inputs, menus.
- Zed has been stable on Windows since
  [Oct 2025](https://zed.dev/blog/zed-for-windows-is-here) (DirectX 11 + DirectWrite).
- `windows` crate: [samples](https://github.com/microsoft/windows-rs/tree/master/crates/samples),
  [Kenny Kerr's guide](https://kennykerr.ca/rust-getting-started/).
- Shell helpers to study:
  [win-context-menu](https://docs.rs/win-context-menu),
  [win-desktop-utils](https://docs.rs/crate/win-desktop-utils/0.2.2/source/src/shell.rs) (IFileOperation),
  [drag](https://github.com/spacedriveapp/drag-rs) (drag out to Explorer).
- Indexing: [ntfs-reader](https://docs.rs/crate/ntfs-reader/0.4.6),
  [usn-journal-rs](https://docs.rs/usn-journal-rs),
  [everything-ipc](https://docs.rs/crate/everything-ipc/0.1.3).
- Other GPUI file managers (listed in [awesome-gpui](https://github.com/zed-industries/awesome-gpui)):
  nohrs (macOS), zex (Linux), and a Windows "GPUI File Browser". These are references for patterns.

## 3. What people love in popular file managers

| App | Loved for | Take-away |
|-----|-----------|-----------|
| **Files** (open source, most recommended free option) | Native Windows 11 look, tabs, dual pane, column layout, colour tags, preview (via QuickLook add-on) | Polish and tags matter. Its weak spot is speed (complaints on Windows 10), which is our advantage. |
| **File Pilot** | Extreme speed, about 2 MB, keyboard-first, command palette (Ctrl+Shift+P), batch rename, flexible split layouts, inspector/preview, themes, alternating rows, dimmed inactive pane | Speed + command palette + batch rename. Its gap is that it can't be the default file manager. |
| **OneCommander** | Miller columns, dual pane, colour-coded relative dates, previews, customisation | Column view and relative dates are well liked. |
| **Arke** | Never freezes, instant search, fast deletes/copies, vertical tabs + workspaces, split view, Quick Look, own Properties panel | The performance bar we aim for. |
| **Dolphin** (KDE) | Tabs + split view, light by default but powerful once configured, batch rename, open terminal here | "Simple surface, depth underneath." |
| **Explorer++ / Q-Dir** | Small, portable, multi-pane | Lightweight matters. |
| Directory Opus, Total Commander, XYplorer, FreeCommander | Huge power-user feature sets | **Excluded**: too geeky per the owner. |

## 4. Common complaints about Windows Explorer (what to beat)

- Slow and laggy, especially with large folders, OneDrive syncing, mapped drives or network paths.
- Search that is slow or unreliable.
- No batch rename.
- Clutter (AI/recommendation features, duplicate sidebar entries) and little customisation
  (toolbar).
- Too many clicks for basic actions (e.g. rename in the new context menu).

Sources: [Neowin: top 10 wanted features](https://www.neowin.net/news/top-10-features-and-changes-windows-11-users-want-for-file-explorer/),
[TechRadar on sluggishness](https://techradar.com/computing/windows/finding-windows-11-sluggish-when-youre-working-with-files-and-folders-youre-not-alone-and-its-high-time-for-microsoft-to-sort-out-file-explorer),
[Microsoft Tech Community thread](https://techcommunity.microsoft.com/discussions/windows11/anyone-else-think-windows-11s-file-explorer-is-getting-worse-with-every-update/4563438),
[Windows Central on the toolbar](https://www.windowscentral.com/software-apps/file-explorer-feels-outdated-again-after-this-files-update),
[AlternativeTo list](https://alternativeto.net/software/windows-explorer/?platform=windows),
[XDA on Files](https://www.xda-developers.com/replace-windows-file-explorer-with-a-free-open-source-alternative/),
[files.community](https://files.community/),
[File Pilot](https://filepilot.tech/), [Windows Latest on File Pilot](https://windowslatest.com/2025/02/24/hands-on-with-file-pilot-a-new-alternative-to-windows-11s-file-explorer),
[OneCommander](https://www.onecommander.com), [MakeTechEasier on OneCommander](https://maketecheasier.com/onecommander-file-explorer-alternative),
[Opensource.com on Dolphin](https://opensource.com/article/22/12/linux-file-manager-dolphin).

## 5. Arke's search, studied 2026-12-06

Read from Arke's source (commit `fff996f`, 2026-12-05) to plan Phase 5. Ideas only (AGPL).

**Why it feels instant: a ready-made list of every file name, not a fast scan.** Three parts:

| Part | How it works | Notes for us |
|------|--------------|--------------|
| **Whole-PC index, no admin** (`core/index*.rs`, `app/global_search.rs`) | Off by default. Background threads at the lowest I/O priority walk every local fixed drive (no network or removable drives; links and junctions not followed; a few system folders skipped). Kept compact: each item 8 bytes (parent + flags + name offset) plus 8 for size and date; each distinct name stored once in one big string with a letter mask, so a search first checks the ~distinct names (one AND rejects most), then threads scan items in chunks; full paths built only for the winners. Saved to disk and mapped back without copying at start (a few hundred ms), so it answers at once. Kept current with one recursive folder watch per drive; changes go into a small "overlay" merged into results, folded in when it grows; a lost watch event or too many changes rebuilds in the background while the old index keeps answering. A rebuild if the saved one is too old. | The part that matters most. About 130 MB for 4 million files: memory is the price. Subfolder searches use it too where it covers the folder (#563), and folder sizes come from it. |
| **Optional admin service** (`indexd/`) | Installed with a UAC prompt as a demand-started Windows service (copied to Program Files, privileges stripped, only named users may start it, named pipe with checks). Reads the NTFS master file table directly (whole drive listed in ~10 s for 4 M files) and follows the change journal, so changes made while Arke was closed are caught up at start; a journal that has wrapped forces a rebuild. Never resizes the journal. Hides other users' profile folders. | Our Phase 8. Writes under HKLM (a service), so needs an S6 decision. |
| **Subfolder search** (`core/search.rs`) | Breadth-first walk feeding a fuzzy matcher (nucleo) on a coordinator thread; top N sent to the UI; generation numbers drop stale results. Several folders at once on a file server. Hidden items skipped by default. | Our Phase 5 task 2. |

**Keeping the list current, looked at again 2026-12-08** (commit `7676050`, 0.12.1), for PLAN.md's "Quiet index":
- **Without its service**, Arke reads the drives again only once the list is over 24 hours old (also while
  running), and otherwise watches folders. Changes made while it was closed can be missing until then.
- **With it**, it resumes from a saved change journal position; the service starts on demand and ends after 5 idle
  minutes. A journal is 32 MB by default, about a day of normal use (a few hours on a busy drive); closed for
  longer, the list is rebuilt. Windows can enlarge a journal but never shrink it, so leave its size alone.
- **Saving**: a small checkpoint (changes since the build, and journal positions) at 20,000 changes or every 10
  minutes, and on quitting; the whole list only when rebuilt or merged.
- **Background**: "keep running" and the tray icon are on by default, starting with Windows is off. With no window
  it frees its picture caches and lowers its memory priority and power use; it doesn't force its memory out.
- **No administrator rights**: only its tests use `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`, to wait for a change.
  Whether its records are enough to follow changes isn't answered there.

**The search box** (`app/explorer/scope.rs`): one box, three scopes: this folder (the live
filter), subfolders, this PC (Ctrl+F, Ctrl+Shift+F, one more key). A panel under the box picks the
scope and shows filter chips; the chips edit the typed text, so typing and clicking are one model.
"This PC" results reuse the subfolder result list, so open, menu, preview need no extra code.

**Query syntax** (`core/index_query.rs`, close to Everything): `ext:pdf;docx` / `*.pdf`,
`size:>10mb` / `size:1mb..10mb` / `size:large` (Everything's size words), `dm:today` /
`dm:7d` / `dm:2026-11` / `dm:>2026-01-01`, `type:image;video`, `file:` / `folder:`,
`docs\report` (folder part + name part), `content:"due date"`, `'report` (exact only). Unknown
`xxx:` is part of the name. Filters with no name: newest first.

**Matching** (`app/explorer/similar.rs`): names containing the text as typed come first;
fuzzy-only matches (`rprt` → report) wait behind one closed "Similar results" row and aren't even
looked for until it's opened; shown at once when nothing matches as typed.

**Inside files** (`core/content.rs`): its own readers, not Windows' IFilters: text (UTF-8 /
UTF-16 streamed, binaries sniffed and skipped), Word / Excel / PowerPoint (the XML inside the zip),
PDF page by page; old binary Office formats not read. Size caps, a time limit per document, cloud
placeholders never opened. The first matching line is shown as a snippet.

**Ranking** (`core/frecency.rs`, `app/search_history.rs`): each opened file / visited folder
gets a weight that fades with a half-life; capped list; saved apart from settings (machine paths,
kept out of exports); can be turned off and cleared. Used to put the copy you actually use first
in whole-PC results.

**For scale (measured 2026-12-06):** on a fast SSD with over a million names, `dir /s` took 112 s
single-threaded.
