//! What the cards' buttons do (pause, resume, cancel, dismiss, try again), and what happens to
//! running work when Shile quits ([`stop_all`]).

use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Window};

use super::{OpId, State, board, pump};

/// The longest quitting waits for running copies and moves to stop. Stopping is quick (Windows
/// stops between chunks of a file and takes away a part-made copy); this is only a safety net.
const QUIT_WAIT: Duration = Duration::from_secs(15);

/// Pauses (`true`) or resumes (`false`) the running operation `id`.
pub fn set_paused(id: OpId, paused: bool, cx: &mut App) {
    board(cx).update(cx, |board, cx| {
        if let Some(op) = board.op_mut(id) {
            op.tracker.set_paused(paused);
            // The time paused isn't averaged into the speed.
            op.speed.reset();
            cx.notify();
        }
    });
}

/// Cancels the operation `id`: one waiting is taken out of line (nothing changed; whoever asked
/// for it hears so); one running stops as soon as it safely can, and its card then says what was
/// and wasn't done. One being prepared can't be cancelled here (its question has a Cancel).
pub fn cancel(id: OpId, cx: &mut App) {
    let entity = board(cx);
    let took_out = entity.update(cx, |board, cx| {
        let n = board.position(id)?;
        cx.notify();
        match board.ops[n].state {
            State::Running => {
                board.ops[n].tracker.cancel();
                None
            }
            State::Waiting => {
                board.queues.remove(&id);
                // Dropping its turn tells whoever asked that it was cancelled.
                drop(board.ops.remove(n));
                Some(())
            }
            State::Preparing | State::Finished(_) => None,
        }
    });
    if took_out.is_some() {
        pump(&entity, cx);
    }
}

/// Takes away the finished card `id`.
pub fn dismiss(id: OpId, cx: &mut App) {
    board(cx).update(cx, |board, cx| {
        board
            .ops
            .retain(|op| op.id != id || !matches!(op.state, State::Finished(_)));
        cx.notify();
    });
}

/// "Try again": takes away the finished card `id` and starts its retry from `window` (asking
/// there about any name already taken), then says there how it went. If no change may start
/// now (an undo is running), the card stays and the window says why.
pub fn retry(id: OpId, window: &mut Window, cx: &mut App) {
    if let Some(why) = crate::file_ops::refusal(cx) {
        crate::file_ops::tell(&crate::file_ops::unavailable(why.to_owned()), window, cx);
        return;
    }
    let retry = board(cx).read(cx).op(id).and_then(|op| match &op.state {
        State::Finished(end) => end.retry.clone(),
        _ => None,
    });
    let Some(super::ending::Retry { request, wrong, .. }) = retry else {
        return;
    };
    dismiss(id, cx);
    let owner = crate::shell::native_window(window);
    let asker = crate::file_ops::asking_about(wrong, window);
    let result = crate::file_ops::perform_asking(request, owner, Some(asker), cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let Ok(performed) = result.await else {
            return;
        };
        if let Some(notice) = performed.notice() {
            let shown = cx.update_window(handle, |_, window, cx| {
                crate::file_ops::tell(&notice, window, cx);
            });
            if shown.is_err() {
                log::debug!("a retry finished after its window closed");
            }
        }
    })
    .detach();
}

/// Shile is quitting: operations waiting in line never start, and running ones (an undo too) are stopped
/// (as the Cancel button would), then waited for, so Windows isn't left writing after Shile has
/// gone. A part-made copy is taken away as usual; work already done stays done. Blocks: GPUI
/// gives a quit hook too little time to wait any other way.
pub fn stop_all(cx: &mut App) {
    let mut running = board(cx).update(cx, |board, _| {
        let mut running = Vec::new();
        for op in &board.ops {
            if matches!(op.state, State::Running) {
                op.tracker.cancel();
                running.push(op.tracker.clone());
            }
        }
        board.ops.retain(|op| !matches!(op.state, State::Waiting));
        running
    });
    // An undo or redo has no card.
    if let Some(step) = crate::file_ops::stepping(cx) {
        step.cancel();
        running.push(step);
    }
    let until = Instant::now() + QUIT_WAIT;
    for tracker in running {
        if !tracker.wait_ended(until) {
            log::warn!("an operation was still stopping as Shile quit");
        }
    }
    // What was taken out of archives; and an extraction waiting for an answer about a name has its
    // files unpacked already.
    crate::archives::take_out::close();
}
