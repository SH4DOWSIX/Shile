//! File operations on the real disk, through Windows' own engine (docs/PLAN.md §3, §5.2).
//!
//! The rules (what's planned, never overwriting, safe replace, undo) live in
//! `shile_core::file_ops`; this module only carries them out:
//! - [`ShellWriter`] (in `shell`): does a batch of actions with `IFileOperation`.
//! - `in_place`: marks (Read-only, Hidden) and download notes, changed by Shile itself.
//! - `shortcut`: making shortcut files (`.lnk`), which Windows' engine can't do.
//! - `recycle_bin`: finding a recycled item in the Recycle Bin, to bring it back properly.
//! - `removal`: what became of an item being removed (recycled, deleted for good, part of it).
//! - `contents`: opening copies and originals to compare them, past Windows' memory.
//! - `sink`: the listeners Windows reports each item's result and the progress to.
//! - [`staging`]: the temporary folder an archive is unpacked into.
//! - [`shelf`]: where files opened or copied straight out of an archive are kept meanwhile.
//! - [`Engine`] (in `engine`): the background worker every plan and change goes through.

mod contents;
mod engine;
pub(crate) mod in_place;
pub(crate) mod recycle_bin;
mod removal;
pub mod shelf;
mod shell;
pub(crate) mod shortcut;
mod sink;
pub mod staging;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod too_big_tests;

pub use engine::{Engine, EngineGone, MergeReply, PlanReply, RunReply};
pub use shell::ShellWriter;
