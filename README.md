# Shile

A fast, careful file manager for Windows 10 and 11.

- Tabs, split view, workspaces, and a sidebar with your favorites, drives and network
- Copy, move, rename and delete with undo; nothing is replaced without asking
- Search this folder, its subfolders or the whole PC, also inside files
- Previews, Quick Look with the Space key, colour tags, comparing two folders
- Opens, makes and extracts zip, 7z and tar files
- No telemetry. Shile only looks for updates when you click the button.

## Getting it

Versions are on the [releases page](https://github.com/SH4DOWSIX/shile/releases): an installer (for you alone,
no administrator rights needed) and a portable version that keeps its settings beside it.

## Building it

With [Rust](https://rustup.rs) and Visual Studio's C++ build tools installed:

```
cargo run -p shile
```

How it's put together, and the safety rules it keeps to, are in [docs/PLAN.md](docs/PLAN.md).
Shile's code is written by Claude, Anthropic's AI model, directed and tested by its owner.

## Licence

[MIT](LICENSE). What Shile is built from has licences of its own; their texts come with every version,
in `Licences.txt`.
