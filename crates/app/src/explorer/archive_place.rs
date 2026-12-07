//! A folder view inside an archive ([`crate::archives`]): the strip above the list that says so,
//! and what can't be done in there. Nothing can be changed; and since the files aren't on the disk,
//! they have to be taken out before Windows or another program can have them: with the strip's Extract
//! button ([`super::extracting`]), or by opening, copying or dragging them ([`super::taking_out`]).

use gpui::{Context, IntoElement, ParentElement as _, Styled as _, Window, div};
use gpui_component::h_flex;
use shile_core::format;
use shile_core::loader::Status;
use shile_core::search::Reach;
use shile_ui::ActiveColors as _;
use shile_ui::icons::Icon;
use shile_ui::metrics::{self, dp};

use super::{ExplorerView, extracting};
use crate::archives;
use crate::file_ops::{self, notices::Notice};
use crate::strings::archives as text;

impl ExplorerView {
    /// Whether the folder shown is an archive or inside one.
    pub(super) fn in_archive(&self) -> bool {
        self.shows_folder() && archives::inside(&self.folder.path())
    }

    /// Whether the items listed are packed in an archive (whole-PC results never are, wherever
    /// the search was started).
    pub(super) fn items_in_archive(&self) -> bool {
        self.in_archive() && !(self.searching() && self.search_reach() == Reach::WholePc)
    }

    /// Says nothing can be changed here, if the folder shown is inside an archive.
    pub(super) fn refuse_change(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        refuse(self.in_archive(), text::READ_ONLY, window, cx)
    }

    /// Says the items listed can't be changed, if they're packed in an archive.
    pub(super) fn refuse_item_change(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        refuse(self.items_in_archive(), text::READ_ONLY, window, cx)
    }

    /// Says the items listed have to be extracted first, if they're packed in an archive.
    pub(super) fn refuse_item_use(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        refuse(self.items_in_archive(), text::EXTRACT_FIRST, window, cx)
    }
}

fn refuse(
    refused: bool,
    why: &'static str,
    window: &mut Window,
    cx: &mut Context<ExplorerView>,
) -> bool {
    if refused {
        file_ops::tell(&Notice::plain(why), window, cx);
    }
    refused
}

/// The strip above the list while an archive shows.
pub(super) fn strip(
    view: &ExplorerView,
    cx: &Context<ExplorerView>,
) -> Option<impl IntoElement + use<>> {
    if !view.in_archive() {
        return None;
    }
    let c = *cx.colors();
    let says = match (view.contents.status(), archives::facts(&view.folder.path())) {
        (Status::Failed(_), _) => text::NOT_READ.to_owned(),
        (_, Some(facts)) => text::strip(
            &format::count(facts.files),
            facts.files == 1,
            &format::size(facts.packed),
            &format::size(facts.unpacked),
        ),
        (_, None) => text::READING.to_owned(),
    };
    Some(
        h_flex()
            .flex_none()
            .h(metrics::ARCHIVE_STRIP_HEIGHT)
            .px(dp(16.))
            .gap(dp(10.))
            .bg(c.surface)
            .border_b_1()
            .border_color(c.border)
            .text_size(metrics::TEXT_BASE)
            .text_color(c.muted)
            .child(Icon::Archive.render(dp(16.), c.muted))
            .child(div().flex_1().min_w_0().truncate().child(says))
            .children(extracting::button(view, cx)),
    )
}
