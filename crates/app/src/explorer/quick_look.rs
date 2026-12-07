//! Quick Look (Phase 4 task 5; owner's pick Q1, DESIGN.md "Quick Look"): Space on the list shows
//! the focused item big, in a card over the dimmed window.
//!
//! The card is a dialog that holds the keyboard while it's open: ← ↑ and → ↓ step to the item
//! before or after (the list's cursor and selection follow, so closing leaves you there), Enter
//! opens the item with its program (a folder opens in place), and Space or Escape closes it.
//!
//! It shows what the preview pane would ([`super::preview_content`]), only bigger: Windows'
//! thumbnails (up to 1600 px; a final one is never blown up past its own size), text and code,
//! Markdown, Windows' own previewers (its own preview place, so it never fights the pane's; the
//! pane shows the icon meanwhile), a folder's counts, or the big icon. The arrows sit in the
//! space beside the item, never over it, since nothing can be drawn over a live previewer.
//!
//! Nothing here touches the disk: the previews and thumbnails are made on other threads.

use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Pixels, Render,
    RenderImage, Size, Styled as _, StyledImage as _, Subscription, WeakEntity, Window, div, img,
    prelude::FluentBuilder as _, px, size,
};
use gpui_component::dialog::DialogEntrance;
use gpui_component::{WindowExt as _, h_flex, v_flex};
use shile_core::{Entry, EntryKind, format};
use shile_ui::components::{BigIcon, BigIconKind, IconButton, LabelButton, key_chip};
use shile_ui::{ActiveColors as _, Colors, fonts, icons::Icon, metrics};

use super::preview_content::{self, FolderState, Found, Shown, Spot};
use super::{ExplorerView, archive_contents, columns, preview_pane};
use crate::keymap::{self, QUICK_LOOK};
use crate::shortcut_list;
use crate::strings::{self, preview as preview_text, quick_look as text};

/// Quick Look's card: what's in it is read from the folder view each time it's drawn.
pub struct QuickLook {
    view: WeakEntity<ExplorerView>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// The item shown and where it is in the list.
struct Current {
    entry: Entry,
    index: usize,
    count: usize,
}

impl ExplorerView {
    /// Whether Quick Look is open over this view.
    pub(super) fn quick_look_open(&self) -> bool {
        self.quick_look
            .as_ref()
            .is_some_and(|look| look.upgrade().is_some())
    }

    /// Space on the list: Quick Look for the focused item. A Space typed while type-ahead is
    /// under way stays part of the name being typed, and one aimed at a field inside the view is
    /// left to it.
    pub(super) fn quick_look_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typing = self.type_ahead.under_way(std::time::Instant::now());
        if typing || !self.focus.is_focused(window) {
            cx.propagate();
            return;
        }
        self.open_quick_look(window, cx);
    }

    /// Opens Quick Look on the focused item (nothing focused: nothing happens).
    fn open_quick_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_look_open() || self.selection.cursor().is_none() {
            return;
        }
        let view = cx.entity().downgrade();
        let look = cx.new(|cx| QuickLook::new(view, cx));
        // When the card has gone (however it was closed), the pane gets its previewer back.
        cx.observe_release(&look, |view, _, cx| {
            view.quick_look = None;
            cx.notify();
        })
        .detach();
        self.quick_look = Some(look.downgrade());
        open_card(look, window, cx);
        cx.notify();
    }
}

/// Shows `look` as a dialog over the window, with the keyboard.
fn open_card(look: Entity<QuickLook>, window: &mut Window, cx: &mut App) {
    let focus = look.read(cx).focus.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let card = card_size(window);
        dialog
            // Solid: gpui-component paints dialogs in the window's base colour, which is
            // see-through while the Mica title bar is on.
            .bg(cx.colors().panel)
            .w(card.width)
            .h(card.height)
            .p(px(0.))
            .rounded(metrics::QUICK_LOOK_RADIUS)
            .close_button(false)
            .centered()
            .entrance(DialogEntrance::Fade)
            .child(look.clone())
    });
    // After the dialog has taken the focus for itself.
    window.defer(cx, move |window, cx| focus.focus(window, cx));
}

/// The card's size for `window`: a share of the window, within limits, always inside it.
fn card_size(window: &Window) -> Size<Pixels> {
    let view = window.viewport_size();
    let to_px = |rems| metrics::to_px(rems, window);
    let edge = to_px(metrics::QUICK_LOOK_EDGE) * 2.;
    let width = (view.width * metrics::QUICK_LOOK_WIDTH_SHARE)
        .max(to_px(metrics::QUICK_LOOK_MIN_WIDTH))
        .min(to_px(metrics::QUICK_LOOK_MAX_WIDTH))
        .min((view.width - edge).max(px(0.)));
    let height = (view.height * metrics::QUICK_LOOK_HEIGHT_SHARE)
        .max(to_px(metrics::QUICK_LOOK_MIN_HEIGHT))
        .min((view.height - edge).max(px(0.)));
    size(width, height)
}

/// The space the item is drawn in, inside a card of `card` size (borders, strips and the
/// arrows' gutters taken off).
fn stage_size(card: Size<Pixels>, window: &Window) -> Size<Pixels> {
    let to_px = |rems| metrics::to_px(rems, window);
    let width = card.width - px(2.) - to_px(metrics::QUICK_LOOK_GUTTER) * 2.;
    let height = card.height
        - px(2.)
        - to_px(metrics::QUICK_LOOK_HEADER_HEIGHT)
        - to_px(metrics::QUICK_LOOK_FOOTER_HEIGHT)
        - to_px(metrics::QUICK_LOOK_STAGE_PADDING_Y) * 2.;
    size(width.max(px(1.)), height.max(px(1.)))
}

impl QuickLook {
    fn new(view: WeakEntity<ExplorerView>, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = vec![
            // Redraw as previews and thumbnails arrive.
            crate::previews::observe(cx, |_, cx| cx.notify()),
            crate::thumbnails::observe(cx, |_, cx| cx.notify()),
        ];
        // Redraw as the list changes (the cursor moved, the item went away…).
        if let Some(view) = view.upgrade() {
            subscriptions.push(cx.observe(&view, |_, _, cx| cx.notify()));
        }
        Self {
            view,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Steps to the item `delta` rows away (the list's selection follows).
    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(view) = self.view.upgrade() {
            view.update(cx, |view, cx| view.move_cursor(delta, false, cx));
        }
    }

    /// Closes the card, then opens the item shown, as Enter on the list would.
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.view.upgrade() else {
            return;
        };
        window.close_dialog(cx);
        view.update(cx, |view, cx| {
            if let Some(row) = view.selection.cursor() {
                view.open_row(row, window, cx);
            }
        });
    }
}

/// The list's focused item, and where it is.
fn current(view: &ExplorerView) -> Option<Current> {
    let index = view.selection().cursor()?;
    let entry = view.rows().get(index)?.clone();
    Some(Current {
        entry,
        index,
        count: view.rows().len(),
    })
}

impl Render for QuickLook {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let card = card_size(window);
        let stage = stage_size(card, window);
        let slot = cx.entity_id().as_u64();
        let scale = window.scale_factor();
        let picture_px = (f32::from(stage.width.max(stage.height)) * scale).round() as u32;
        let shown = self.view.upgrade().and_then(|view| {
            view.update(cx, |view, cx| {
                // Gone from the list (deleted, another folder shown): nothing to look at.
                let current = current(view)?;
                let found =
                    preview_content::find_item(view, &current.entry, Spot { slot, picture_px }, cx);
                let facts = facts(&current.entry, &found);
                let stage = render_stage(found, &current.entry, stage, scale, &c, cx);
                Some((current, facts, stage))
            })
        });
        let Some((current, facts, stage)) = shown else {
            window.defer(cx, |window, cx| window.close_dialog(cx));
            return div().into_any_element();
        };
        let first = current.index == 0;
        let last = current.index + 1 >= current.count;

        v_flex()
            .key_context(QUICK_LOOK)
            .track_focus(&self.focus)
            .on_action(cx.listener(|look, _: &keymap::QuickLookPrevious, _, cx| look.step(-1, cx)))
            .on_action(cx.listener(|look, _: &keymap::QuickLookNext, _, cx| look.step(1, cx)))
            .on_action(cx.listener(|look, _: &keymap::QuickLookOpen, w, cx| look.open(w, cx)))
            .on_action(cx.listener(|_, _: &keymap::CloseQuickLook, w, cx| w.close_dialog(cx)))
            // The dialog's inner area: its borders aside, the card's whole size.
            .w(card.width - px(2.))
            .h(card.height - px(2.))
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(header(&current, &c, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .bg(c.bg)
                    .child(gutter(Arrow::Previous, !first, cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .py(metrics::QUICK_LOOK_STAGE_PADDING_Y)
                            .justify_center()
                            .items_center()
                            .child(stage),
                    )
                    .child(gutter(Arrow::Next, !last, cx)),
            )
            .child(footer(facts, &c, cx))
            .into_any_element()
    }
}

/// The strip at the top: name, position, Open, close.
fn header(current: &Current, c: &Colors, cx: &mut Context<QuickLook>) -> impl IntoElement + use<> {
    h_flex()
        .flex_none()
        .h(metrics::QUICK_LOOK_HEADER_HEIGHT)
        .px(metrics::QUICK_LOOK_STRIP_PADDING)
        .gap(metrics::DIALOG_GAP)
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .min_w_0()
                .text_ellipsis()
                .text_size(metrics::TEXT_PREVIEW_TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(current.entry.name.clone()),
        )
        .child(
            div()
                .flex_none()
                .font_family(fonts::MONO_FAMILY)
                .text_size(metrics::TEXT_MONO_SMALL)
                .text_color(c.faint)
                .child(text::position(current.index, current.count)),
        )
        .child(div().flex_1())
        .child(
            LabelButton::new(
                "quick-look-open",
                Icon::OpenExternal,
                text::OPEN,
                text::OPEN,
            )
            .on_click(cx.listener(|look, _, window, cx| look.open(window, cx))),
        )
        .child(
            IconButton::new(
                "quick-look-close",
                Icon::Close,
                text::close(shortcut_list::hint(&keymap::QuickLook, cx).as_deref()),
            )
            .on_click(|_, window, cx| window.close_dialog(cx)),
        )
}

/// Which way an arrow steps.
#[derive(Clone, Copy)]
enum Arrow {
    Previous,
    Next,
}

/// The space at a side of the item, with its round arrow (none at that end of the list).
fn gutter(arrow: Arrow, usable: bool, cx: &mut Context<QuickLook>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let (id, icon, tip, delta) = match arrow {
        Arrow::Previous => ("quick-look-previous", Icon::ChevronLeft, text::PREVIOUS, -1),
        Arrow::Next => ("quick-look-next", Icon::ChevronRight, text::NEXT, 1),
    };
    h_flex()
        .flex_none()
        .w(metrics::QUICK_LOOK_GUTTER)
        .h_full()
        .justify_center()
        .items_center()
        .when(usable, |this| {
            this.child(
                div()
                    .rounded_full()
                    .overflow_hidden()
                    .bg(c.panel)
                    .border_1()
                    .border_color(c.border)
                    .child(
                        IconButton::new(id, icon, tip)
                            .size(metrics::QUICK_LOOK_ARROW_SIZE)
                            .on_click(cx.listener(move |look, _, _, cx| look.step(delta, cx))),
                    ),
            )
        })
}

/// The strip at the bottom: the item's facts, and the keys.
fn footer(facts: String, c: &Colors, cx: &App) -> impl IntoElement + use<> {
    h_flex()
        .flex_none()
        .h(metrics::QUICK_LOOK_FOOTER_HEIGHT)
        .px(metrics::QUICK_LOOK_STRIP_PADDING)
        .gap(metrics::QUICK_LOOK_STRIP_PADDING)
        .border_t_1()
        .border_color(c.border)
        .text_size(metrics::TEXT_SMALL)
        .text_color(c.muted)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_ellipsis()
                .font_family(fonts::MONO_FAMILY)
                .child(facts),
        )
        .children(
            text::key_hints(shortcut_list::hint(&keymap::QuickLook, cx)).map(|(keys, job)| {
                h_flex()
                    .flex_none()
                    .gap(metrics::DIALOG_GAP)
                    .child(key_chip(keys.into(), cx))
                    .child(job)
            }),
        )
}

/// The facts at the bottom left: type, size and date for a file ("PNG file · 6.0 MB · 15 Aug
/// 2026, 14:32"), type and what's inside for a folder.
fn facts(entry: &Entry, found: &Found) -> String {
    let mut facts = vec![columns::type_label(entry)];
    if entry.kind == EntryKind::File {
        facts.push(format::size(entry.size));
    }
    match &found.folder {
        Some(FolderState::Counting) => facts.push(preview_text::COUNTING.to_owned()),
        Some(FolderState::Failed(why)) => facts.push(why.clone()),
        Some(FolderState::Counted(summary)) if summary.more => {
            facts.push(preview_text::at_least_items(
                summary.folders + summary.files,
            ));
        }
        Some(FolderState::Counted(summary)) => facts.push(strings::folders_and_files(
            summary.folders as usize,
            summary.files as usize,
        )),
        None => {}
    }
    if let Some(language) = found.language {
        facts.push(language.to_owned());
    }
    facts.extend(preview_pane::full_date(entry.modified));
    facts.join(text::FACT_SEPARATOR)
}

/// The item itself, drawn to fit `stage` (logical pixels; `scale` real pixels per logical one).
fn render_stage(
    found: Found,
    entry: &Entry,
    stage: Size<Pixels>,
    scale: f32,
    c: &Colors,
    cx: &mut App,
) -> AnyElement {
    let key = found.key;
    let fill = |content: AnyElement| v_flex().size_full().child(content).into_any_element();
    match found.shown {
        Some(Shown::Picture { image, exact }) => render_picture(image, exact, stage, scale),
        Some(Shown::Text(text)) => fill(preview_content::render_text(&text, key, c)),
        Some(Shown::Contents(outline)) => fill(archive_contents::render(&outline, key, c)),
        Some(Shown::Markdown { source, cut }) => {
            fill(preview_content::render_markdown(source, cut, key, c, cx))
        }
        Some(Shown::Live { slot, file, status }) => {
            fill(preview_content::render_live(slot, file, status, c))
        }
        Some(Shown::Note(note)) => big_icon(entry, Some(note), c),
        None => big_icon(entry, None, c),
    }
}

/// A picture as big as fits. A thumbnail made at the size asked for keeps its own size if it's
/// smaller (a small picture isn't blown up); one standing in for it while it's made is stretched
/// to fit, so the picture doesn't jump when the real one comes.
fn render_picture(
    image: Arc<RenderImage>,
    exact: bool,
    stage: Size<Pixels>,
    scale: f32,
) -> AnyElement {
    let natural = image.size(0);
    let natural = size(
        px(natural.width.0.max(1) as f32 / scale),
        px(natural.height.0.max(1) as f32 / scale),
    );
    let shown = picture_fit(natural, stage, !exact);
    img(image)
        .w(shown.width)
        .h(shown.height)
        .object_fit(ObjectFit::Contain)
        .into_any_element()
}

/// The size a picture of `natural` size is drawn at inside `room`: shrunk to fit, and grown to
/// fit only when `grow`.
fn picture_fit(natural: Size<Pixels>, room: Size<Pixels>, grow: bool) -> Size<Pixels> {
    let factor = f32::min(room.width / natural.width, room.height / natural.height);
    let factor = if grow { factor } else { factor.min(1.0) };
    size(natural.width * factor, natural.height * factor)
}

/// The item's big icon (a folder or a file with its type), with a note under it if there is one.
fn big_icon(entry: &Entry, note: Option<String>, c: &Colors) -> AnyElement {
    let link = entry.kind == EntryKind::Link;
    let kind = if entry.opens_as_folder() {
        BigIconKind::Folder
    } else {
        BigIconKind::File(entry.extension().to_uppercase())
    };
    v_flex()
        .items_center()
        .gap(metrics::DIALOG_SECTION_GAP)
        .child(BigIcon::new(kind, metrics::QUICK_LOOK_ICON_SIZE).link(link))
        .when_some(note, |this, note| {
            this.child(
                div()
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.muted)
                    .text_center()
                    .child(note),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sz(w: f32, h: f32) -> Size<Pixels> {
        size(px(w), px(h))
    }

    #[test]
    fn big_pictures_shrink_to_fit_keeping_their_shape() {
        let shown = picture_fit(sz(1600., 1000.), sz(800., 800.), false);
        assert_eq!(shown, sz(800., 500.));
    }

    #[test]
    fn small_pictures_keep_their_size_unless_standing_in() {
        assert_eq!(
            picture_fit(sz(200., 100.), sz(800., 800.), false),
            sz(200., 100.)
        );
        assert_eq!(
            picture_fit(sz(200., 100.), sz(800., 800.), true),
            sz(800., 400.)
        );
    }
}
