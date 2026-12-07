//! The "Start folder" setting (Start-up category): the folder Shile opens with when Start in is
//! "A chosen folder", and the button that chooses it in Windows' folder picker.

use gpui::{
    App, IntoElement, ParentElement as _, PathPromptOptions, SharedString, Styled as _, div,
};
use gpui_component::h_flex;
use shile_core::Location;
use shile_core::session::StartIn;
use shile_ui::ActiveColors as _;
use shile_ui::metrics::{self, dp};

use super::controls::button;
use super::item::{Item, Reset};
use crate::{settings, strings};

/// The setting.
pub fn item() -> Item {
    Item::new(strings::SETTING_START_FOLDER)
        .about(strings::SETTING_START_FOLDER_ABOUT)
        .control(|_, cx| start_folder_row(cx))
        .reset(Reset::new(
            |cx| settings::current(cx).start_folder.is_some(),
            |cx| settings::update(cx, |s| s.start_folder = None),
        ))
}

/// The chosen start folder (or "None chosen yet") and a button to choose one.
fn start_folder_row(cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let (text, colour) = match &settings::current(cx).start_folder {
        Some(path) => (SharedString::from(path.clone()), c.muted),
        None => (strings::START_FOLDER_NONE.into(), c.faint),
    };
    h_flex()
        .gap_2()
        .max_w(dp(300.))
        .child(
            div()
                .min_w_0()
                .text_size(metrics::TEXT_SMALL)
                .text_color(colour)
                .text_ellipsis()
                .child(text),
        )
        .child(button(
            "choose-start-folder",
            strings::START_FOLDER_CHOOSE,
            |_, cx| {
                choose_start_folder(cx);
            },
        ))
}

/// Opens Windows' folder picker; the folder chosen becomes the start folder, and "Start in"
/// switches to it.
fn choose_start_folder(cx: &mut App) {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(strings::START_FOLDER_PICK.into()),
    });
    cx.spawn(async move |cx| {
        let folder = match picked.await {
            Ok(Ok(Some(paths))) => paths.into_iter().next(),
            Ok(Ok(None)) | Err(_) => None,
            Ok(Err(e)) => {
                log::error!("the folder picker failed: {e:#}");
                None
            }
        };
        let Some(folder) = folder else { return };
        let text = folder.to_string_lossy();
        let path = match Location::parse_with(&text, None, &|_| None) {
            Ok(location) => location.to_string(),
            Err(e) => {
                log::warn!("the chosen folder {text} can't be used: {e:?}");
                return;
            }
        };
        cx.update(|cx| {
            settings::update(cx, |s| {
                s.start_folder = Some(path);
                s.start_in = StartIn::Folder;
            });
        });
    })
    .detach();
}
