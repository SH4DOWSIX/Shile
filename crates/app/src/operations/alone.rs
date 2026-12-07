//! Work of Shile's own that has a card like any operation (progress, pause, cancel) but nothing for
//! the engine to do after it: unpacking items to open, copy or drag them ([`crate::archives::take_out`]).
//! It waits for work on the same items, but in no drive's queue: opening a file doesn't wait for a
//! long copy.

use futures::channel::oneshot;
use gpui::App;
use shile_core::file_ops::Request;

use super::{Before, add, release, run_before};

/// Does `before` once its turn has come. `like` is the change its card shows it as. Answers once it's
/// over, with whether the work was done (`false`: stopped, or it failed and said so its own way).
pub fn run_alone(like: &Request, before: Before, cx: &mut App) -> oneshot::Receiver<bool> {
    let (send, done) = oneshot::channel();
    let (id, turn) = add(like, None, None, cx);
    cx.spawn(async move |cx| {
        if turn.await.is_err() {
            // Cancelled while it waited: whoever asked hears so as `send` goes.
            return;
        }
        let worked = cx.update(|cx| run_before(id, before, cx));
        let went = matches!(worked.await, Ok(Some(_)));
        cx.update(|cx| release(id, cx));
        // The view that asked may have closed meanwhile.
        if send.send(went).is_err() {}
    })
    .detach();
    done
}
