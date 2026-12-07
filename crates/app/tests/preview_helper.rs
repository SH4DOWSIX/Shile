//! The preview helper for real: Shile's own exe started as `--preview-host`, asked to open
//! Windows' own font previewer (on every Windows) and a previewer that doesn't exist
//! (Phase 4 task 4). The previews are kept hidden: nothing is placed in any window.
//!
//! This lives with the app because only here does Cargo say where `shile.exe` is built.

// A test: anything unexpected should stop it loudly.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use shile_core::exact_path::ExactPath;
use shile_core::preview_host::protocol::{Colours, Command, PixelRect, Placement, Reply};
use shile_platform::preview_handlers::{HostEvent, PreviewHost, Previewer, previewer_for};

fn hidden() -> Placement {
    let rect = PixelRect {
        x: 0,
        y: 0,
        width: 300,
        height: 400,
    };
    Placement {
        rect,
        clip: rect,
        shown: false,
    }
}

fn show(slot: u64, id: u64, path: &Path, handler: &str) -> Command {
    Command::Show {
        slot,
        id,
        path: ExactPath::new(path),
        handler: handler.to_owned(),
        // Never used: a hidden preview isn't placed in a window.
        parent: 0,
        placement: hidden(),
        colours: Colours::default(),
    }
}

fn listen(exe: PathBuf) -> (PreviewHost, mpsc::Receiver<HostEvent>) {
    let (tx, rx) = mpsc::channel::<HostEvent>();
    let tx = std::sync::Mutex::new(tx);
    let host = PreviewHost::start_from(
        exe,
        Arc::new(move |event| {
            let _gone = tx.lock().unwrap().send(event);
        }),
    )
    .expect("host");
    (host, rx)
}

/// The next answer about a preview (pings and "ready" skipped).
fn next_answer(rx: &mpsc::Receiver<HostEvent>) -> HostEvent {
    loop {
        let event = rx.recv_timeout(Duration::from_secs(30)).expect("an answer");
        if !matches!(event, HostEvent::Reply(Reply::Ready | Reply::Pong { .. })) {
            return event;
        }
    }
}

#[test]
fn the_helper_opens_windows_font_previewer_and_refuses_a_made_up_one() {
    let folder = tempfile::tempdir().expect("temp folder");
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let font = folder.path().join("font.ttf");
    std::fs::copy(Path::new(&windir).join(r"Fonts\arial.ttf"), &font).expect("font copied");
    let Previewer::Handler(handler) = previewer_for(&font) else {
        panic!("Windows has a font previewer");
    };

    let (host, rx) = listen(PathBuf::from(env!("CARGO_BIN_EXE_shile")));
    host.send(vec![show(1, 1, &font, &handler)]);
    assert_eq!(
        next_answer(&rx),
        HostEvent::Reply(Reply::Shown { id: 1 }),
        "the font is previewed"
    );

    host.send(vec![show(
        2,
        2,
        &font,
        "{0badf00d-0000-4000-8000-000000000001}",
    )]);
    match next_answer(&rx) {
        HostEvent::Reply(Reply::Failed { id: 2, .. }) => {}
        other => panic!("a made-up previewer should fail, got {other:?}"),
    }

    // Still answering after both.
    host.send(vec![Command::Close { slot: 1 }, Command::Ping { id: 77 }]);
    loop {
        match rx.recv_timeout(Duration::from_secs(30)).expect("a pong") {
            HostEvent::Reply(Reply::Pong { id: 77 }) => break,
            HostEvent::Reply(Reply::Pong { .. } | Reply::Ready) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn a_helper_that_dies_is_reported_lost() {
    // A program that isn't a helper: it ends at once (complaining about `--preview-host`), as a
    // helper would if a previewer crashed it.
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let not_a_helper = Path::new(&windir).join(r"System32\whoami.exe");
    let (host, rx) = listen(not_a_helper);
    host.send(vec![show(1, 1, Path::new(r"C:\nowhere\a.pdf"), "{x}")]);
    assert_eq!(next_answer(&rx), HostEvent::Lost);
}
