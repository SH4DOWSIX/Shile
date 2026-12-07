//! A preview helper thread: takes requests newest first and hands back what it made.
//!
//! Only the few newest requests are kept waiting ([`WAITING`]): moving quickly through a list asks
//! for many previews, and only the latest matter. Requests pushed out are handed back to the
//! asker, which forgets it asked (so a view still showing one asks again when it next draws).

use std::collections::VecDeque;
use std::sync::Arc;

use parking_lot::{Condvar, Mutex};

use super::{Preview, Subject, reading};

/// How many requests wait at most.
const WAITING: usize = 4;

/// Hands a finished preview to the cache (from the helper thread).
pub type Deliver = Box<dyn Fn(Subject, Preview) + Send>;

struct Queue {
    waiting: VecDeque<Subject>,
    closed: bool,
}

/// One helper thread and its requests.
pub struct Worker {
    shared: Arc<(Mutex<Queue>, Condvar)>,
}

impl Worker {
    /// Starts a helper thread named `name`.
    pub fn start(name: &str, deliver: Deliver) -> std::io::Result<Self> {
        let shared = Arc::new((
            Mutex::new(Queue {
                waiting: VecDeque::new(),
                closed: false,
            }),
            Condvar::new(),
        ));
        let theirs = shared.clone();
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                while let Some(subject) = next(&theirs) {
                    let preview = reading::load(&subject);
                    deliver(subject, preview);
                }
            })?;
        Ok(Self { shared })
    }

    /// Asks for `subject`'s preview, ahead of the others. Returns the request pushed out to make
    /// room, if any.
    pub fn ask(&self, subject: Subject) -> Option<Subject> {
        let (queue, wake) = &*self.shared;
        let mut queue = queue.lock();
        queue.waiting.push_front(subject);
        let dropped = (queue.waiting.len() > WAITING)
            .then(|| queue.waiting.pop_back())
            .flatten();
        wake.notify_one();
        dropped
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let (queue, wake) = &*self.shared;
        queue.lock().closed = true;
        wake.notify_one();
    }
}

/// Waits for the next request; `None` once the worker is dropped.
fn next(shared: &(Mutex<Queue>, Condvar)) -> Option<Subject> {
    let (queue, wake) = shared;
    let mut queue = queue.lock();
    loop {
        if queue.closed {
            return None;
        }
        if let Some(subject) = queue.waiting.pop_front() {
            return Some(subject);
        }
        wake.wait(&mut queue);
    }
}
