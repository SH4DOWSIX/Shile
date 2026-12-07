//! The "delete for good?" question (Shift+Del, Phase 3 task 5; design D2, DESIGN.md "Dialogs").
//!
//! Lists the items (up to five, then "and N more"), adds up what's inside the folders on a helper
//! thread ([`shile_core::measure`]; stopped when the question closes), says the items skip the
//! Recycle Bin and can't be undone, and offers three answers: **Recycle Bin instead**, **Cancel**
//! and **Delete permanently**. Cancel has the keyboard focus, so Enter pressed without reading
//! deletes nothing; Escape and a click outside cancel too (rule S1).
//!
//! The question only asks: whoever opened it acts on the [`Answer`], through [`request`].
//!
//! **In the Recycle Bin** (Phase 3 task 11c, [`ask_in_bin`]) the same question asks before items
//! there are deleted for good, or before the Bin is emptied: their sizes are known already (from
//! Windows' records, folders included), and there's no "Recycle Bin instead".

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    App, AppContext as _, Context, FocusHandle, IntoElement, ParentElement as _, Render,
    Styled as _, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{WindowExt as _, h_flex, v_flex};
use shile_core::file_ops::Request;
use shile_core::measure::{self, Measured};
use shile_core::{Entry, EntryKind, format};
use shile_platform::WindowsFs;
use shile_ui::components::FileIcon;
use shile_ui::{ActiveColors as _, fonts, icons::Icon, metrics};

use crate::strings::{self, file_ops as text};

/// What the user chose (cancelling chooses nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Delete the items for good.
    DeleteForGood,
    /// Send them to the Recycle Bin after all.
    RecycleInstead,
}

/// What to do with `items` for an answer: only "Delete permanently" deletes for good.
pub fn request(answer: Answer, items: Vec<PathBuf>) -> Request {
    match answer {
        Answer::DeleteForGood => Request::Delete { items },
        Answer::RecycleInstead => Request::Recycle { items },
    }
}

/// Called with the answer, after the question has closed.
pub type OnAnswer = Rc<dyn Fn(Answer, &mut Window, &mut App)>;

/// How far adding up what's inside has got.
enum Counting {
    Running,
    /// Each item's numbers, and all of them together.
    Done(Vec<Measured>, Measured),
    /// It couldn't start.
    Failed,
    /// Nothing to count: each item's size is known (items in the Recycle Bin).
    Known,
}

/// What's being asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// Items in a folder (Shift+Del).
    Folder,
    /// Items in the Recycle Bin, or (`emptying`) every item in it.
    Bin { emptying: bool },
}

/// The question's contents.
pub struct DeleteQuestion {
    items: Vec<Entry>,
    asked: Asked,
    counting: Counting,
    /// Tells the helper thread to stop (set when the question goes).
    stop: Arc<AtomicBool>,
    cancel_focus: FocusHandle,
    on_answer: OnAnswer,
}

impl Drop for DeleteQuestion {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Asks whether to delete `items` (listed in `folder`) for good, in `window`.
pub fn ask(
    folder: PathBuf,
    items: Vec<Entry>,
    on_answer: OnAnswer,
    window: &mut Window,
    cx: &mut App,
) {
    let question = cx.new(|cx| DeleteQuestion::new(folder, items, on_answer, cx));
    open(question, window, cx);
}

/// Asks whether to delete `items` in the Recycle Bin for good (`emptying`: they're everything in
/// it, and the question says "Empty the Recycle Bin?"), in `window`. Each item's size is its
/// record's (a folder's: everything inside).
pub fn ask_in_bin(
    items: Vec<Entry>,
    emptying: bool,
    on_answer: OnAnswer,
    window: &mut Window,
    cx: &mut App,
) {
    let question = cx.new(|cx| DeleteQuestion {
        items,
        asked: Asked::Bin { emptying },
        counting: Counting::Known,
        stop: Arc::new(AtomicBool::new(false)),
        cancel_focus: cx.focus_handle(),
        on_answer,
    });
    open(question, window, cx);
}

/// Shows `question` as a dialog in `window`, with the focus on Cancel.
fn open(question: gpui::Entity<DeleteQuestion>, window: &mut Window, cx: &mut App) {
    let cancel = question.read(cx).cancel_focus.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        dialog
            // Solid: gpui-component paints dialogs in the window's base colour, which is
            // see-through while the Mica title bar is on.
            .bg(cx.colors().panel)
            .w(metrics::to_px(metrics::DIALOG_WIDTH, window))
            .p(metrics::DIALOG_PADDING)
            .close_button(false)
            .child(question.clone())
    });
    // After the dialog has taken the focus for itself: Cancel is what Enter presses.
    window.defer(cx, move |window, cx| cancel.focus(window, cx));
}

impl DeleteQuestion {
    fn new(
        folder: PathBuf,
        items: Vec<Entry>,
        on_answer: OnAnswer,
        cx: &mut Context<Self>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (send, counted) = futures::channel::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("delete-measure".to_owned())
            .spawn({
                let items = items.clone();
                let stop = stop.clone();
                move || {
                    let measured = measure::items(&folder, &items, &WindowsFs, &stop);
                    // The question has closed meanwhile: nobody needs the numbers.
                    if send.send(measured).is_err() {}
                }
            });
        let counting = match spawned {
            Ok(_) => {
                cx.spawn(async move |question, cx| {
                    // `None`: stopped because the question closed.
                    if let Ok(Some((each, all))) = counted.await {
                        let heard = question.update(cx, |q, cx| {
                            q.counting = Counting::Done(each, all);
                            cx.notify();
                        });
                        if heard.is_err() {
                            log::debug!("counting finished after the delete question closed");
                        }
                    }
                })
                .detach();
                Counting::Running
            }
            Err(e) => {
                log::warn!("could not count the items to delete: {e}");
                Counting::Failed
            }
        };
        Self {
            items,
            asked: Asked::Folder,
            counting,
            stop,
            cancel_focus: cx.focus_handle(),
            on_answer,
        }
    }

    /// Closes the question, then hands over the answer.
    fn answer(&self, answer: Option<Answer>, window: &mut Window, cx: &mut App) {
        window.close_dialog(cx);
        if let Some(answer) = answer {
            (self.on_answer)(answer, window, cx);
        }
    }

    /// The text at the right of an item's row: a file's size, a folder's once counted ("at
    /// least" if part of it couldn't be read), or "link only".
    fn item_size(&self, index: usize) -> String {
        let entry = &self.items[index];
        if entry.kind == EntryKind::Link {
            return text::LINK_ONLY.to_owned();
        }
        match &self.counting {
            Counting::Done(each, _) => match each.get(index) {
                Some(m) => sized(m),
                None => format::size(entry.size),
            },
            Counting::Running | Counting::Failed if entry.kind == EntryKind::Dir => {
                text::NOT_COUNTED_YET.to_owned()
            }
            _ => format::size(entry.size),
        }
    }

    /// The line under the list, and the total size at its right.
    fn summary(&self) -> (String, String) {
        match &self.counting {
            Counting::Running => (text::COUNTING.to_owned(), String::new()),
            Counting::Failed => (text::COULDNT_COUNT.to_owned(), String::new()),
            Counting::Known => (
                text::in_all(&strings::operations::items(self.items.len())),
                format::size(self.items.iter().map(|e| e.size).sum()),
            ),
            Counting::Done(_, all) => {
                let what = strings::folders_and_files(
                    usize::try_from(all.folders).unwrap_or(usize::MAX),
                    usize::try_from(all.files).unwrap_or(usize::MAX),
                );
                (text::in_all(&what), sized(all))
            }
        }
    }
}

/// A size, with "at least" when some folder inside couldn't be read.
fn sized(m: &Measured) -> String {
    let size = format::size(m.bytes);
    if m.unreadable > 0 {
        text::at_least(&size)
    } else {
        size
    }
}

impl Render for DeleteQuestion {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let several = self.items.len() > 1;
        let one = self
            .items
            .first()
            .filter(|_| !several)
            .map(|e| e.name.as_str());
        let (title, warning, go_label) = match self.asked {
            Asked::Bin { emptying: true } => (
                text::EMPTY_BIN_TITLE.to_owned(),
                text::delete_from_bin_warning(several),
                text::EMPTY_BIN,
            ),
            Asked::Bin { emptying: false } => (
                text::delete_for_good_title(one, self.items.len()),
                text::delete_from_bin_warning(several),
                text::DELETE_FOR_GOOD,
            ),
            Asked::Folder => (
                text::delete_for_good_title(one, self.items.len()),
                text::delete_for_good_warning(several),
                text::DELETE_FOR_GOOD,
            ),
        };
        let offers_recycling = self.asked == Asked::Folder;
        let shown = self.items.len().min(metrics::DIALOG_LIST_MAX_ROWS);
        let more = self.items.len() - shown;

        let rows = (0..shown).map(|i| {
            let entry = &self.items[i];
            let icon = if entry.opens_as_folder() {
                FileIcon::folder()
            } else {
                FileIcon::file(entry.extension())
            }
            .link(entry.kind == EntryKind::Link);
            h_flex()
                .h(metrics::DIALOG_LIST_ROW_HEIGHT)
                .px(metrics::DIALOG_LIST_PADDING_X)
                .gap(metrics::DIALOG_LIST_PADDING_X)
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_ellipsis()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .font_family(fonts::MONO_FAMILY)
                        .text_size(metrics::TEXT_MONO)
                        .text_color(c.muted)
                        .child(self.item_size(i)),
                )
        });
        let more_row = (more > 0).then(|| {
            h_flex()
                .h(metrics::DIALOG_LIST_ROW_HEIGHT)
                .px(metrics::DIALOG_LIST_PADDING_X)
                .text_color(c.muted)
                .child(text::and_more(more))
        });
        let (summary, total) = self.summary();
        let button = |id: &'static str, label: &'static str| {
            Button::new(id)
                .label(label)
                .h(metrics::DIALOG_BUTTON_HEIGHT)
        };

        v_flex()
            .text_size(metrics::TEXT_BASE)
            .text_color(c.text)
            .child(
                h_flex()
                    .gap(metrics::DIALOG_ICON_GAP)
                    .mb(metrics::DIALOG_SECTION_GAP)
                    .child(Icon::Warning.render(metrics::DIALOG_ICON_SIZE, c.danger_icon))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(metrics::TEXT_PREVIEW_TITLE)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title),
                    ),
            )
            .child(
                v_flex()
                    .py(metrics::DIALOG_LIST_PADDING_Y)
                    .bg(c.surface)
                    .border_1()
                    .border_color(c.border)
                    .rounded(metrics::RADIUS_LARGE)
                    .children(rows)
                    .children(more_row),
            )
            .child(
                h_flex()
                    .justify_between()
                    .mt(metrics::DIALOG_GAP)
                    .px(metrics::DIALOG_SUMMARY_INSET)
                    .text_size(metrics::TEXT_SMALL)
                    .text_color(c.muted)
                    .child(summary)
                    .child(div().font_family(fonts::MONO_FAMILY).child(total)),
            )
            .child(
                div()
                    .mt(metrics::DIALOG_SECTION_GAP)
                    .text_color(c.muted)
                    .child(warning),
            )
            .child(
                h_flex()
                    .mt(metrics::DIALOG_PADDING)
                    .gap(metrics::DIALOG_GAP)
                    .when(offers_recycling, |row| {
                        row.child(
                            button("recycle-instead", text::RECYCLE_INSTEAD)
                                .outline()
                                .on_click(cx.listener(|q, _, w, cx| {
                                    q.answer(Some(Answer::RecycleInstead), w, cx);
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        button("cancel-delete", text::CANCEL)
                            .track_focus(&self.cancel_focus)
                            .on_click(cx.listener(|q, _, w, cx| q.answer(None, w, cx))),
                    )
                    .child(
                        button("delete-for-good", go_label)
                            .danger()
                            .on_click(cx.listener(|q, _, w, cx| {
                                q.answer(Some(Answer::DeleteForGood), w, cx);
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_delete_permanently_deletes_for_good() {
        let items = vec![PathBuf::from(r"C:\a\x.txt")];
        assert_eq!(
            request(Answer::DeleteForGood, items.clone()),
            Request::Delete {
                items: items.clone()
            }
        );
        assert_eq!(
            request(Answer::RecycleInstead, items.clone()),
            Request::Recycle { items }
        );
    }

    #[test]
    fn sizes_say_at_least_when_part_couldnt_be_read() {
        let whole = Measured {
            bytes: 2048,
            ..Measured::default()
        };
        assert_eq!(sized(&whole), "2.0 KB");
        let part = Measured {
            unreadable: 1,
            ..whole
        };
        assert_eq!(sized(&part), "at least 2.0 KB");
    }
}
