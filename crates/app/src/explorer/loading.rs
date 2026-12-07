//! Connects the background [`Loader`] to the view: workers send their results through a channel,
//! and a GPUI task on the UI thread hands each one to the view. The UI thread never reads the disk.

use std::sync::Arc;

use crate::archives::BrowseFs;
use futures::StreamExt as _;
use gpui::{Context, Task};
use shile_core::loader::{Loader, Sink, Tagged};

use super::ExplorerView;

/// A loader reading the real disk, and the task that delivers its results to `cx`'s view.
pub fn connect(cx: &mut Context<ExplorerView>) -> (Loader, Task<()>) {
    let (sender, mut receiver) = futures::channel::mpsc::unbounded::<Tagged>();
    let sink: Sink = Arc::new(move |event| {
        if sender.unbounded_send(event).is_err() {
            log::debug!("a folder view closed while its folder was loading");
        }
    });
    let loader = Loader::new(Arc::new(BrowseFs), sink)
        .with_folder_sizes(crate::folder_sizes::for_loader(cx));
    let delivery = cx.spawn(async move |view, cx| {
        while let Some(event) = receiver.next().await {
            if view
                .update(cx, |view, cx| view.apply_load_event(event, cx))
                .is_err()
            {
                break;
            }
        }
    });
    (loader, delivery)
}
