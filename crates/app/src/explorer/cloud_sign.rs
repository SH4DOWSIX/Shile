//! The small sign at the end of a name in a cloud folder (Phase 7 task 4; owner's pick: in the Name
//! column, no column of its own): a cloud for online only, a tick for on this PC, a filled tick for
//! always kept, arrows for waiting to sync. Ordinary items have none.

use gpui::{
    AnyElement, App, ElementId, Hsla, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, div,
};
use gpui_component::h_flex;
use shile_core::cloud::{self, CloudStatus};
use shile_core::{Entry, EntryKind};
use shile_ui::ActiveColors as _;
use shile_ui::components::text_tooltip;
use shile_ui::icons::Icon;
use shile_ui::metrics;

use super::ExplorerView;
use crate::strings::cloud as text;

impl ExplorerView {
    /// Where `entry`, in the folder shown, stands with its cloud service.
    pub(super) fn cloud_status(&self, entry: &Entry) -> Option<CloudStatus> {
        let folder = entry.kind == EntryKind::Dir;
        let measured = folder.then(|| self.sizing.measured(entry)).flatten();
        cloud::shown(entry.attributes.cloud, folder, measured)
    }
}

/// The sign for an item standing at `status` (arrows and the filled tick stand out
/// in the accent colour, unless the row is selected).
pub(super) fn sign(
    id: impl Into<ElementId>,
    status: CloudStatus,
    folder: bool,
    selected: bool,
    cx: &App,
) -> AnyElement {
    let c = cx.colors();
    let (icon, color): (Icon, Hsla) = match status {
        CloudStatus::OnlineOnly => (Icon::Cloud, c.muted),
        CloudStatus::OnThisPc => (Icon::CloudHere, c.muted),
        CloudStatus::AlwaysKept => (Icon::CloudKept, c.accent),
        CloudStatus::Waiting => (Icon::Refresh, c.accent),
    };
    let color = if selected { c.selected_text } else { color };
    div()
        .id(id)
        .flex_none()
        .pl(metrics::CLOUD_SIGN_GAP)
        .child(icon.render(metrics::CLOUD_SIGN_SIZE, color))
        .tooltip(text_tooltip(text::tip(status, folder)))
        .into_any_element()
}

/// An icon and name filling its column, with `sign` at the column's end.
pub(super) fn at_end(name: AnyElement, sign: AnyElement) -> AnyElement {
    h_flex()
        .w_full()
        .min_w_0()
        .child(div().flex().flex_1().min_w_0().child(name))
        .child(sign)
        .into_any_element()
}
