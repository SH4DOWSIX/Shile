<div align="center">

<img src="docs/shile-logo/shile-logo-128.png" width="96" alt="">

# Shile

**A fast, careful file manager for Windows 10 and 11.**

Tabs, split view, instant previews and real undo, in one tidy window.

[![Licence: MIT](docs/badges/licence.svg)](LICENSE)
[![Windows 10 and 11](docs/badges/windows.svg)](#get-shile)
[![Made with Rust](docs/badges/rust.svg)](https://www.rust-lang.org)

[**Download**](https://github.com/SH4DOWSIX/Shile/releases) · [Features](#features) · [Shortcuts](#handy-shortcuts) · [Build it yourself](#build-it-yourself)

<br>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/photos-light.png">
  <img src="docs/screenshots/photos-dark.png" alt="Shile showing a folder of photos as large pictures, with favorites and colour tags on the left and a preview on the right">
</picture>

</div>

## Why Shile

- **It's quick.** On a fast PC it opens in about 0.2 seconds, and a folder of 100,000 files shows its first rows in
  under 0.1.
- **It's careful.** Deleting goes to the Recycle Bin, nothing is replaced without asking, and Ctrl+Z undoes copies,
  moves, renames and deletes.
- **It's private.** No telemetry, no account. Shile only looks for updates when you click the button.

> [!NOTE]
> **I built Shile for my own use, and I'm sharing it in case you like it too.** You're welcome to
> [post bugs and ideas](https://github.com/SH4DOWSIX/Shile/issues), and I may take a look, but I can't promise to answer,
> fix or add anything. If you want something changed, the surest way is to
> [fork it](https://github.com/SH4DOWSIX/Shile/fork) and make it your own. The [licence](LICENSE) lets you change it
> however you want.

## A closer look

### See what's inside without opening it

The preview pane shows pictures, text, code, Markdown, PDFs, what's in an archive and more.

<img src="docs/screenshots/preview.png" alt="A folder list with colour tags, and a Markdown file shown with its headings, tick boxes and table in the preview pane">

Press <kbd>Space</kbd> for Quick Look, and use the arrow keys to go through the folder.

<img src="docs/screenshots/quick-look.png" alt="Quick Look showing a photo large over the window">

### Find it as you type

Search this folder, everything below it, or the whole PC (turn that one on in Settings first), even straight from the
Home page. Narrow it down by type, date or size, or look inside files with `content:`. Open a result, and Back returns
to your results just as you left them.

The whole-PC list stays current without reading your drives over and over: Shile follows changes while it runs, and
on NTFS drives catches up from Windows' own record of changes when it starts. If you like, it can keep running in the
system tray and start with Windows. Both are off unless you turn them on.

<img src="docs/screenshots/search.png" alt="Search results from several folders, with the search panel open showing where to search and the filters">

### Compare two folders

See what's missing, newer or older on each side, then copy across only what's needed.

<img src="docs/screenshots/compare.png" alt="Two folders side by side with labels saying which files are newer, older or only on one side">

### Rename many files at once

Every new name is shown before anything changes, and one Ctrl+Z puts them all back.

<img src="docs/screenshots/rename.png" alt="The rename card listing six photos with their names now and after">

## Features

| Area | What you get |
|------|---------------|
| **Getting around** | Tabs, split view, named workspaces, favorites, a folder tree that stays readable however deep you go, and a command palette for everything |
| **Views** | Details, icons and columns, grouping, folder sizes, a default view you choose, and a view remembered for each folder |
| **Files** | Undo and redo, pause and cancel, a clear question when a name is taken, and optional checking of copies |
| **Archives** | Open zip, 7z and tar files like folders, extract them, and make new ones, with a password for zip and 7z |
| **Organising** | Six colour tags, and a tray to gather files from different folders and move or copy them together |
| **Windows** | Network and cloud folders, Windows' own right-click menu, opening folders instead of File Explorer if you want, and running in the system tray |
| **Your way** | Light and dark, any accent colour, ten tab styles, a sidebar and preview pane you can drag wider, interface size, row height, and your own keyboard shortcuts |

## Handy shortcuts

| Keys | What they do |
|------|--------------|
| <kbd>Space</kbd> | Quick Look |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | Command palette: find any command by name |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> / <kbd>F3</kbd> | Search this folder / its subfolders / the whole PC |
| <kbd>Ctrl</kbd>+<kbd>\\</kbd> | Split view on or off |
| <kbd>Ctrl</kbd>+<kbd>K</kbd>, then <kbd>B</kbd> | Compare the two sides |
| <kbd>F2</kbd> | Rename, or rename many when several are selected |
| <kbd>Alt</kbd>+<kbd>1</kbd> to <kbd>6</kbd> | Colour tags |
| <kbd>F1</kbd> | Every shortcut |

You can change them in Settings.

## Get Shile

Download it from the [releases page](https://github.com/SH4DOWSIX/Shile/releases):

- **The installer** installs Shile for you alone, with no administrator rights needed.
- **The portable version** is a zip. Unpack it anywhere, and its settings stay beside it.

Shile isn't signed with a paid certificate, so Windows may warn about an unknown publisher the first time. If you'd
rather not trust a download, you can build it yourself.

Shile is new, and has been used and tested mostly on Windows 11.

## Build it yourself

With [Rust](https://rustup.rs) and Visual Studio's C++ build tools installed:

```
git clone https://github.com/SH4DOWSIX/Shile
cd Shile
cargo run --release -p shile
```

Shile is written in Rust with [GPUI](https://www.gpui.rs), the interface toolkit made for the Zed editor. How it's put
together, and the safety rules it keeps to, are in [docs/PLAN.md](docs/PLAN.md).

## How it's made

Shile's code is written by Claude, Anthropic's AI model, directed and tested by its owner. Anything that changes files
is tested on a pretend disk first, and the safety rules are written down in plain language in
[the plan](docs/PLAN.md#3-safety-rules-non-negotiable).

Some of the ideas were inspired by the file manager Arke. None of its code is used.

## Licence

[MIT](LICENSE). What Shile is built from has licences of its own; their texts come with every version, in
`Licences.txt`.
