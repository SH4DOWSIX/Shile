//! What the list says in place of items, near its top: why there are none, and the Sign in button
//! where that would help ([`super::signing_in`]). Shared by the details list, the icons view and
//! the column view.

use gpui::{AnyElement, Context, IntoElement, ParentElement as _, Styled as _, div};
use gpui_component::v_flex;
use shile_core::loader::Status;
use shile_ui::ActiveColors as _;
use shile_ui::metrics::dp;

use super::{ExplorerView, signing_in};
use crate::{keymap, shortcut_list, strings};

/// The message over an empty list (or grid), if there's something to say.
pub(super) fn render(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> Option<AnyElement> {
    let message = text(view, cx)?;
    let c = *cx.colors();
    Some(
        v_flex()
            .absolute()
            .top(dp(40.))
            .left_0()
            .right_0()
            .px(dp(16.))
            .gap(dp(12.))
            .items_center()
            .text_color(c.muted)
            .child(div().child(message))
            .children(signing_in::button(view, cx))
            .into_any_element(),
    )
}

/// Why there are no items (a failure, a slow folder, a filter
/// matching nothing, everything hidden, an empty folder).
fn text(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> Option<String> {
    // The whole-PC card shows instead ([`super::whole_pc`]).
    if view.whole_pc_off() {
        return None;
    }
    if let Some(message) = view.tagged_message() {
        return view.rows().is_empty().then_some(message);
    }
    if let Some(message) = view.compared_message() {
        return Some(message.to_owned());
    }
    let contents = view.contents();
    // Headings and gaps count: with every group folded away, or every item only in the folder
    // compared with, the list isn't blank.
    let count = view.arrangement().line_count();
    let new_row = view.new_row();
    // Search results (see [`super::searching`]): only their own messages.
    if let Some(message) = view.search_message(cx) {
        return (count == 0).then_some(message);
    }
    match (contents.status(), view.filter_query()) {
        (Status::Failed(e), _) if view.in_archive() => {
            Some(strings::archives::failed(&e.to_string()))
        }
        (Status::Failed(e), _) => Some(strings::folder_failed(
            &e.to_string(),
            e.is_worth_retrying(),
            shortcut_list::hint(&keymap::Refresh, cx).as_deref(),
        )),
        // Nothing to show yet: say so if the folder is slow to answer.
        (Status::Loading, _) if count == 0 => view.waiting_message(true, cx),
        (Status::Loading, _) => None,
        (_, Some(query)) if count == 0 => Some(strings::filter_no_match(query)),
        (Status::Ready, None) if count == 0 && view.hidden_count() > 0 => Some(
            strings::all_items_hidden(&shile_core::format::count(view.hidden_count())),
        ),
        (Status::Ready, None) if count == 0 && view.folder().is_server() => {
            Some(strings::COMPUTER_NO_SHARES.to_owned())
        }
        (Status::Ready, None) if count == 0 => Some(strings::FOLDER_EMPTY.to_owned()),
        _ => None,
    }
    // The new item's row takes the place of "empty" and "nothing matches" (not of a failure or
    // the wait for a slow folder).
    .filter(|_| new_row.is_none() || contents.status() != &Status::Ready)
}
