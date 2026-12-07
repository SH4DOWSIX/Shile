//! What the preview pane's box shows of a file's contents (Phase 4 task 3; DESIGN.md, "Preview
//! pane"): a picture (Windows' thumbnail, or an SVG drawn), text and code with colours, or
//! Markdown formatted; and for a selected folder, what's inside it. An archive shows its contents
//! ([`super::archive_contents`]), and files packed in one show as any others (Phase 6 task 2d).
//!
//! [`find`] works out what to show from [`crate::previews`] and [`crate::thumbnails`] (both made
//! on other threads; until they're ready the pane shows the item's icon), and the `render_*`
//! functions draw it. Markdown never loads pictures or opens links on its own (S7): pictures
//! are left out and clicking a link does nothing.
//!
//! Files Windows has a previewer for (PDF, Office…, Phase 4 task 4) get a live box
//! ([`render_live`]), which [`crate::live_preview`] fills with the previewer's own window.

use std::hash::{Hash as _, Hasher as _};
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, ElementId, HighlightStyle, HitboxBehavior, ImageSource, IntoElement,
    ObjectFit, ParentElement as _, RenderImage, SharedString, Styled as _, StyledImage as _,
    StyledText, Window, canvas, div, img, prelude::FluentBuilder as _, uniform_list,
};
use gpui_component::{h_flex, v_flex};
use shile_core::archive::Outline;
use shile_core::details::{self, Subject as DetailSubject};
use shile_core::preview_host::slots::{LiveFile, Status};
use shile_core::thumbnails::FileStamp;
use shile_core::{Entry, EntryKind};
use shile_formats::kind::Kind;
use shile_ui::metrics::{self, dp};
use shile_ui::{Colors, fonts};

use super::ExplorerView;
use crate::archives;
use crate::live_preview::{self, LiveBox, LivePreviews};
use crate::previews::{self, FolderSummary, Preview, Previews, Subject, TextPreview};
use crate::strings::{self, preview as text};
use crate::thumbnails::Thumbnails;

/// What the box shows instead of the icon.
pub enum Shown {
    /// A picture, fitted to the pane's width. `exact`: made at the size asked for (a thumbnail
    /// standing in for a bigger one being made isn't).
    Picture {
        image: Arc<RenderImage>,
        exact: bool,
    },
    /// Text or code.
    Text(Arc<TextPreview>),
    /// Markdown, formatted.
    Markdown { source: SharedString, cut: bool },
    /// What's in an archive.
    Contents(Arc<Outline>),
    /// Windows' own previewer, live, in preview place `slot` (how it's doing: `status`).
    Live {
        slot: u64,
        file: LiveFile,
        status: Option<Status>,
    },
    /// A short message under the icon (empty file, online-only, couldn't read…).
    Note(String),
}

/// A selected folder's contents, as far as they're known.
pub enum FolderState {
    /// Still being counted.
    Counting,
    /// Counted.
    Counted(FolderSummary),
    /// Couldn't be listed (the message to show).
    Failed(String),
}

/// What [`find`] found.
#[derive(Default)]
pub struct Found {
    /// What the box shows, if not the icon.
    pub shown: Option<Shown>,
    /// For one selected folder: what's in it.
    pub folder: Option<FolderState>,
    /// For coloured text: its language.
    pub language: Option<&'static str>,
    /// Tells one file's preview from another's (a fresh scroll position for each).
    pub key: u64,
}

/// Where a preview is drawn: which preview place it is (for Windows' previewers) and how big a
/// picture it wants, in real pixels (the longer side).
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub slot: u64,
    pub picture_px: u32,
}

/// Works out what the pane's box shows for `view`'s selection, asking for what isn't ready yet.
pub fn find(view: &ExplorerView, window: &Window, cx: &mut Context<ExplorerView>) -> Found {
    let DetailSubject::Item(entry) = details::subject(view.rows(), view.selection().rows()) else {
        return Found::default();
    };
    let real = f32::from(metrics::to_px(dp(1.), window)) * window.scale_factor();
    let spot = Spot {
        slot: cx.entity_id().as_u64(),
        picture_px: (metrics::PREVIEW_INNER_WIDTH_DP * real).round() as u32,
    };
    find_item(view, entry, spot, cx)
}

/// Works out what a preview of `entry` (an item of `view`'s folder) shows at `spot`, asking for
/// what isn't ready yet (the pane, and Quick Look's card).
pub fn find_item(view: &ExplorerView, entry: &Entry, spot: Spot, cx: &mut App) -> Found {
    let here = view.folder().clone();
    let folder = here.path();
    let network = view.is_across_network(entry, cx);
    let path = entry.path_in(&folder);
    let key = {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut hasher);
        hasher.finish()
    };
    if entry.opens_as_folder() {
        // Counting what's in it would ask the cloud for its list.
        if entry.attributes.online_only {
            return Found {
                folder: Some(FolderState::Failed(strings::cloud::NOT_LISTED.to_owned())),
                key,
                ..Found::default()
            };
        }
        let subject = Subject::Folder {
            path,
            modified: entry.modified,
            visibility: *view.visibility(),
        };
        let state = match Previews::global(cx).update(cx, |p, _| p.get(&subject, network)) {
            Some(preview) => match &*preview {
                Preview::Folder(summary) => FolderState::Counted(*summary),
                Preview::Failed(e) => FolderState::Failed(text::couldnt_list(e)),
                _ => FolderState::Counting,
            },
            None => FolderState::Counting,
        };
        return Found {
            folder: Some(state),
            key,
            ..Found::default()
        };
    }
    if entry.kind != EntryKind::File {
        return Found::default();
    }
    let mut stamp = FileStamp {
        path,
        modified: entry.modified,
        len: entry.size,
        online_only: entry.attributes.online_only,
    };
    let kind = Kind::of(&entry.name);
    let mut network = network;
    let packed = archives::is_packed(&stamp.path);
    if packed || archives::is_archive(&stamp.path) {
        let subject = if packed {
            Subject::packed(stamp.clone(), kind)
        } else {
            Subject::archive(stamp.clone())
        };
        let preview = Previews::global(cx).update(cx, |p, _| p.get(&subject, network));
        match preview.as_deref() {
            // Only Windows can show it: on with the copy, as with any file.
            Some(Preview::TakenOut(look)) => {
                stamp.path = look.path().to_path_buf();
                network = false;
            }
            preview => return in_archive(preview, packed, key),
        }
    }
    let subject = Subject::File {
        stamp: stamp.clone(),
        kind,
    };
    let preview = Previews::global(cx).update(cx, |p, _| p.get(&subject, network));
    // Windows' own previewer (PDF, Office…), unless it couldn't show this file.
    if let Some(Preview::Handler(handler)) = preview.as_deref() {
        let file = LiveFile {
            stamp: stamp.clone(),
            handler: handler.to_string(),
        };
        let slot = spot.slot;
        let status = LivePreviews::global(cx).read(cx).status(slot, &file);
        if status != Some(Status::Failed) {
            return Found {
                shown: Some(Shown::Live { slot, file, status }),
                key,
                ..Found::default()
            };
        }
    }
    // Other files not known as text by name: Windows' thumbnail first (photos, videos).
    if kind == Kind::Unknown {
        let thumb = Thumbnails::global(cx).update(cx, |t, _| {
            t.picture_sized(stamp.clone(), spot.picture_px, network)
        });
        if let Some(picture) = thumb {
            return Found {
                shown: Some(Shown::Picture {
                    image: picture.image,
                    exact: picture.exact,
                }),
                key,
                ..Found::default()
            };
        }
    }
    let mut found = Found {
        key,
        ..Found::default()
    };
    if let Some(preview) = preview {
        found.show(&preview, kind != Kind::Unknown);
    }
    found
}

/// What to show for an archive, or for a file `packed` in one.
fn in_archive(preview: Option<&Preview>, packed: bool, key: u64) -> Found {
    let mut found = Found {
        key,
        ..Found::default()
    };
    let note = match preview {
        None => return found,
        Some(Preview::Archive(outline)) => {
            found.folder = Some(FolderState::Counted(FolderSummary {
                folders: outline.folders as u64,
                files: outline.files as u64,
                file_bytes: outline.bytes,
                more: false,
            }));
            if !outline.lines.is_empty() {
                found.shown = Some(Shown::Contents(outline.clone()));
                return found;
            }
            text::EMPTY_ARCHIVE
        }
        Some(Preview::TooLong) if !packed => text::ARCHIVE_TOO_LONG,
        Some(Preview::Downloaded) => text::PACKED_DOWNLOADED,
        Some(preview) => {
            found.show(preview, true);
            return found;
        }
    };
    found.shown = Some(Shown::Note(note.to_owned()));
    found
}

impl Found {
    /// Shows `preview`; `say_failed`: also that it couldn't be read, if so.
    fn show(&mut self, preview: &Preview, say_failed: bool) {
        self.shown = match preview {
            Preview::Text(t) if t.lines.is_empty() => {
                Some(Shown::Note(text::EMPTY_FILE.to_owned()))
            }
            Preview::Text(t) => {
                self.language = t.language;
                Some(Shown::Text(t.clone()))
            }
            Preview::Markdown { source, cut } => Some(Shown::Markdown {
                source: source.clone(),
                cut: *cut,
            }),
            // (An SVG, drawn at its preview size.)
            Preview::Picture(image) => Some(Shown::Picture {
                image: image.clone(),
                exact: true,
            }),
            Preview::NotHere => Some(Shown::Note(text::NOT_HERE.to_owned())),
            Preview::TooBig => Some(Shown::Note(text::TOO_BIG.to_owned())),
            // (Reached only when the previewer couldn't show it.)
            Preview::Handler(_) => Some(Shown::Note(text::PREVIEWER_FAILED.to_owned())),
            Preview::Downloaded => Some(Shown::Note(text::DOWNLOADED.to_owned())),
            // Only worth saying for files that should have had a preview.
            Preview::Failed(e) if say_failed => Some(Shown::Note(text::couldnt_read(e))),
            Preview::Failed(_) => None,
            Preview::Locked => Some(Shown::Note(text::LOCKED.to_owned())),
            Preview::KeptLocked => Some(Shown::Note(text::KEPT_LOCKED.to_owned())),
            Preview::TooLong => Some(Shown::Note(text::PACKED_TOO_LONG.to_owned())),
            Preview::NotText | Preview::Folder(_) | Preview::Archive(_) | Preview::TakenOut(_) => {
                None
            }
        };
    }
}

/// A picture, as wide as the pane and as tall as its shape needs (within limits).
pub fn render_picture(image: Arc<RenderImage>, c: &Colors) -> AnyElement {
    let size = image.size(0);
    let (w, h) = (size.width.0.max(1) as f32, size.height.0.max(1) as f32);
    let tall = metrics::PREVIEW_INNER_WIDTH_DP * h / w;
    let max = metrics::PREVIEW_PICTURE_MAX_HEIGHT.0 * metrics::BASE_TEXT_PX;
    let min = metrics::PREVIEW_BOX_HEIGHT.0 * metrics::BASE_TEXT_PX;
    h_flex()
        .flex_none()
        .w_full()
        .h(dp(tall.clamp(min, max)))
        .justify_center()
        .items_center()
        .rounded(metrics::PREVIEW_BOX_RADIUS)
        .bg(c.panel)
        .overflow_hidden()
        .p(metrics::PREVIEW_PICTURE_PADDING)
        .child(img(image).size_full().object_fit(ObjectFit::Contain))
        .into_any_element()
}

/// Text or code, one line per row, coloured by kind; long lines are cut at the box's edge.
pub fn render_text(preview: &TextPreview, key: u64, c: &Colors) -> AnyElement {
    let lines = preview.lines.clone();
    let spans = preview.spans.clone();
    let syntax = c.syntax;
    let list = uniform_list(
        ElementId::NamedInteger("preview-text".into(), key),
        lines.len(),
        move |range, _, _| {
            range
                .map(|i| {
                    let highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = spans
                        .get(i)
                        .map(|line| {
                            line.iter()
                                .map(|span| {
                                    let style = HighlightStyle {
                                        color: Some(previews::token_colour(&syntax, span.token)),
                                        ..HighlightStyle::default()
                                    };
                                    (span.range.clone(), style)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    div()
                        .h(metrics::PREVIEW_CODE_LINE_HEIGHT)
                        .whitespace_nowrap()
                        .child(StyledText::new(lines[i].clone()).with_highlights(highlights))
                })
                .collect()
        },
    )
    .flex_1()
    .w_full()
    .font_family(fonts::MONO_FAMILY)
    .text_size(metrics::TEXT_MONO_SMALL)
    .text_color(c.text);
    text_box(list.into_any_element(), start_only(preview.cut), c)
}

/// Markdown, formatted, with code blocks coloured. Pictures are left out and links do nothing
/// (a preview never goes online by itself, S7).
pub fn render_markdown(
    source: SharedString,
    cut: bool,
    key: u64,
    c: &Colors,
    cx: &mut App,
) -> AnyElement {
    let highlighter = Previews::global(cx).update(cx, |p, _| p.code_highlighter(c.syntax));
    let view = gpui_base::TextView::markdown(
        ElementId::NamedInteger("preview-markdown".into(), key),
        source,
    )
    .scrollable(true)
    .selectable(true)
    .shared_code_block_highlighter(highlighter)
    .on_link_click(|_, _, _, _| {})
    .image_source(|_| ImageSource::Custom(Arc::new(|_, _| None)))
    .size_full();
    text_box(
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .text_size(metrics::TEXT_BASE)
            .child(view)
            .into_any_element(),
        start_only(cut),
        c,
    )
}

/// The live box Windows' previewer is shown in: fills the pane's free height like text, with
/// "Opening the preview…" until the previewer's window covers it. The previewer goes inside the
/// box's padding, so the rounded corners stay Shile's.
pub fn render_live(slot: u64, file: LiveFile, status: Option<Status>, c: &Colors) -> AnyElement {
    let live = LiveBox {
        slot,
        file,
        background: c.panel,
        text: c.text,
    };
    let waiting = status != Some(Status::Shown);
    div()
        .relative()
        .flex_1()
        .min_h(metrics::PREVIEW_TEXT_MIN_HEIGHT)
        .w_full()
        .rounded(metrics::PREVIEW_BOX_RADIUS)
        .bg(c.panel)
        .overflow_hidden()
        .when(waiting, |this| {
            this.child(
                h_flex()
                    .absolute()
                    .size_full()
                    .justify_center()
                    .items_center()
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.muted)
                    .child(text::OPENING),
            )
        })
        .child(
            div()
                .absolute()
                .top(metrics::PREVIEW_PICTURE_PADDING)
                .bottom(metrics::PREVIEW_PICTURE_PADDING)
                .left(metrics::PREVIEW_PICTURE_PADDING)
                .right(metrics::PREVIEW_PICTURE_PADDING)
                .child(
                    canvas(
                        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                        move |bounds, hitbox, window, cx| {
                            live_preview::drawn(live, bounds, hitbox, window, cx);
                        },
                    )
                    .size_full(),
                ),
        )
        .into_any_element()
}

/// The note under a preview that's `cut` short.
fn start_only(cut: bool) -> Option<SharedString> {
    cut.then(|| text::START_ONLY.into())
}

/// The box around text, Markdown and an archive's contents: fills the pane's free height (down to a
/// minimum), with a note at the bottom when only the first part is shown.
pub(super) fn text_box(content: AnyElement, cut: Option<SharedString>, c: &Colors) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h(metrics::PREVIEW_TEXT_MIN_HEIGHT)
        .w_full()
        .rounded(metrics::PREVIEW_BOX_RADIUS)
        .bg(c.panel)
        .overflow_hidden()
        .p(metrics::PREVIEW_TEXT_PADDING)
        .gap(dp(6.))
        .child(content)
        .when_some(cut, |this, cut| {
            this.child(
                div()
                    .flex_none()
                    .text_size(metrics::TEXT_MONO_SMALL)
                    .text_color(c.faint)
                    .child(cut),
            )
        })
        .into_any_element()
}
