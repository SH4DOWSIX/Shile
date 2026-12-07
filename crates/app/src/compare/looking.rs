//! Looking inside the folders both sides have ([`shile_core::compare::look_inside`]), on a helper
//! thread, so the window never waits for a disk.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::channel::mpsc::UnboundedSender;
use shile_core::compare::lines::Dates;
use shile_core::compare::{Inside, Verdict, look_inside};
use shile_platform::WindowsFs;

/// Two folders to look into.
pub struct Ask {
    /// What the pair is known by, and its dates as it was asked.
    pub key: OsString,
    pub dates: Dates,
    pub left: PathBuf,
    pub right: PathBuf,
}

/// What was found in them.
pub type Found = (OsString, Dates, Inside);

/// Stops the looking it was given to when dropped.
#[derive(Default)]
pub struct Stopper(Arc<AtomicBool>);

impl Drop for Stopper {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Looks into each of `asks`, sending what's found as it goes, until `stopper` is dropped.
pub fn look(asks: Vec<Ask>, stopper: &Stopper, found: UnboundedSender<Found>) {
    if asks.is_empty() {
        return;
    }
    let stop = stopper.0.clone();
    let names: Vec<(OsString, Dates)> = asks.iter().map(|a| (a.key.clone(), a.dates)).collect();
    let to_thread = found.clone();
    let spawned = std::thread::Builder::new()
        .name("compare-folders".to_owned())
        .spawn(move || {
            for ask in asks {
                let Some(inside) = look_inside(&ask.left, &ask.right, &WindowsFs, &stop) else {
                    return;
                };
                if to_thread
                    .unbounded_send((ask.key, ask.dates, inside))
                    .is_err()
                {
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("could not look inside the folders compared: {e}");
        for (key, dates) in names {
            let unsure = Inside {
                verdict: Verdict::Unsure,
                copies: Vec::new(),
            };
            if found.unbounded_send((key, dates, unsure)).is_err() {
                return;
            }
        }
    }
}
