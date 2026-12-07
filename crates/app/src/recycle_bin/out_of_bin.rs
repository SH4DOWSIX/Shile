//! Items brought out of the Recycle Bin by a paste (Phase 3 task 11d): Windows' Cut in the Bin's
//! menu (Shile's or Explorer's) puts the items on the clipboard where the Bin stores them
//! (`…\$Recycle.Bin\<user>\$R…`). (Drops of such items are refused before they get here, by
//! `shile_core::drop_effect`.)
//! Moved as they are, they'd arrive under those made-up names and leave the Bin's records behind.
//! So they're **restored** into the folder instead, under their own names, through Shile's
//! restore (a taken name asked about, never overwritten; one Ctrl+Z sends them back to the Bin).
//!
//! They can only be moved out: a copy of them is refused with a notice, as is a mix of Bin items
//! and others, or items that have left the Bin meanwhile.

use std::path::PathBuf;

use gpui::{App, AppContext as _, Task};
use shile_core::drop_effect::{self, Effect};
use shile_core::file_ops::Request;
use shile_core::recycle_bin;

use crate::file_ops::notices::Notice;
use crate::strings::recycle_bin as text;

/// The request for bringing `sources` into `dest` with `effect`, as
/// [`drop_effect::request`] makes it (`None`: nothing to do), except that items stored in the
/// Recycle Bin are restored into `dest`. Reads their records on a helper thread; other sources
/// are answered at once.
pub(crate) fn request_bringing_in(
    effect: Effect,
    sources: Vec<PathBuf>,
    dest: PathBuf,
    cx: &App,
) -> Task<Result<Option<Request>, Notice>> {
    if !sources.iter().any(|s| recycle_bin::is_stored_item(s)) {
        return Task::ready(Ok(drop_effect::request(effect, sources, dest)));
    }
    if effect != Effect::Move {
        return Task::ready(Err(Notice::plain(text::ONLY_MOVED_OUT)));
    }
    cx.background_spawn(async move {
        let items = shile_platform::recycle_bin::stored_items(&sources)
            .ok_or_else(|| Notice::plain(text::NOT_IN_BIN))?;
        let items = items.into_iter().map(|item| item.going_to(&dest)).collect();
        Ok(Some(Request::Restore { items }))
    })
}
