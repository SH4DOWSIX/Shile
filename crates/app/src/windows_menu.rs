//! Showing Windows' right-click menu from any of Shile's views (Phase 3 tasks 10 and 11d): the
//! folder list's and the sidebar's ([`crate::explorer`]) and the Recycle Bin's
//! ([`crate::recycle_bin`]).
//!
//! [`request`] words what the menu is for, painted in Shile's look; [`show`] asks the menu helper
//! ([`shile_platform::shell_menu`], a separate process, S8) on a helper thread, so the window
//! never waits for it, and hands back how the menu closed; [`couldnt_show`] says why one didn't
//! open. What each choice does is up to the view that asked. [`run_at_once`] runs one of
//! Windows' entries without showing the menu (the Properties card's "Windows' Properties…").

use std::path::{Path, PathBuf};

use gpui::{App, Context, Window};
use shile_core::Brightness;
use shile_core::shell_menu::{Choice, ExactPath, HIDDEN_VERBS, MenuRequest, OwnItem, TakenVerb};
use shile_platform::shell_menu::{self, MenuError};

use crate::file_ops::{self, notices::Notice};
use crate::strings::context_menu as text;

/// The request for Windows' menu for `items` in `folder` (none: its empty space), with Shile's
/// `own` entries on top, at `at` (screen pixels) or the pointer, painted in Shile's look; the
/// folder list's taken and hidden entries. `None` if there's no pointer or window to show it at.
pub(crate) fn request(
    folder: &Path,
    items: &[PathBuf],
    extended: bool,
    own: Vec<OwnItem>,
    at: Option<(i32, i32)>,
    window: &Window,
    cx: &App,
) -> Option<MenuRequest> {
    let (x, y) = at.or_else(shile_platform::pointer::screen_position)?;
    let return_to = crate::shell::native_window(window)?;
    let theme = shile_ui::theme::Theme::global(cx);
    Some(MenuRequest {
        folder: ExactPath::new(folder),
        items: items.iter().map(|p| ExactPath::new(p)).collect(),
        x,
        y,
        extended,
        dark: theme.brightness == Brightness::Dark,
        own,
        taken: TakenVerb::all_verbs(),
        hidden: HIDDEN_VERBS.iter().map(|v| (*v).to_owned()).collect(),
        return_to: return_to.0,
        look: Some(shile_ui::windows_menu::look(theme.brightness, theme.scale)),
        bin: false,
        run: None,
    })
}

/// Runs Windows' menu entry `verb` (such as `properties`) for `items` in `folder` (none: the
/// folder itself) at once, without showing the menu, in the menu helper (S8): the Properties
/// card's "Windows' Properties…" button. `then` hears whether it ran ([`Choice::Nothing`]: the
/// menu had no such entry).
pub(crate) fn run_at_once<T: 'static>(
    folder: &Path,
    items: &[PathBuf],
    verb: &str,
    window: &mut Window,
    cx: &mut Context<T>,
    then: impl FnOnce(&mut T, Result<Choice, MenuError>, &mut Window, &mut Context<T>) + 'static,
) {
    let Some(mut request) = request(folder, items, false, Vec::new(), None, window, cx) else {
        return;
    };
    // Nothing is taken over or left out: Windows' own entry runs, whatever it is.
    request.taken.clear();
    request.hidden.clear();
    request.run = Some(verb.to_owned());
    show(request, window, cx, then);
}

/// Shows `request`'s menu (on a helper thread, so the window never waits for it); `then` gets how
/// it closed, unless the view that asked has closed meanwhile.
pub(crate) fn show<T: 'static>(
    request: MenuRequest,
    window: &mut Window,
    cx: &mut Context<T>,
    then: impl FnOnce(&mut T, Result<Choice, MenuError>, &mut Window, &mut Context<T>) + 'static,
) {
    let (send, closed) = futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("right-click-menu".into())
        .spawn(move || {
            // The view may have closed meanwhile; then nobody needs the answer.
            if send.send(shell_menu::show(&request)).is_err() {}
        });
    if let Err(e) = spawned {
        log::error!("couldn't start the right-click menu: {e}");
        return;
    }
    cx.spawn_in(window, async move |view, cx| {
        let Ok(closed) = closed.await else {
            return;
        };
        let heard = view.update_in(cx, |view, window, cx| then(view, closed, window, cx));
        if heard.is_err() {
            log::debug!("a right-click menu closed after its view did");
        }
    })
    .detach();
}

/// Says the menu couldn't be shown, and why.
pub(crate) fn couldnt_show(e: &MenuError, window: &mut Window, cx: &mut App) {
    log::warn!("right-click menu: {e:?}");
    let notice = Notice::warning(text::COULDNT_SHOW.to_owned(), text::reason(e));
    file_ops::tell(&notice, window, cx);
}
