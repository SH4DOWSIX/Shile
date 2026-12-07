//! [`Engine`]: the file-operation workers, so the UI thread never touches the disk. One
//! background thread plans (and opens up merges), one job at a time; each run gets a thread of
//! its own, so operations for different drives can go at once. **Which runs may go together is
//! the caller's choice** (the app's queues, `shile_core::file_ops::queue`): the engine runs
//! whatever it's handed.
//!
//! Results come back through the reply each job carries, on the worker's thread: the app passes
//! them on to its windows.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::SystemTime;

use shile_core::FsError;
use shile_core::file_ops::{self, Checked, Plan, Progress, Report, Request};

use super::ShellWriter;
use super::contents::DiskContents;
use crate::WindowsFs;
use crate::window_frame::WindowId;

/// Hears a plan once it's ready.
pub type PlanReply = Box<dyn FnOnce(Result<Plan, FsError>) + Send>;
/// Hears an operation's report once it's over, and how checking its copies went, if that was asked.
pub type RunReply = Box<dyn FnOnce(Report, Option<Checked>) + Send>;

/// Hears a plan once its merges are opened up.
pub type MergeReply = Box<dyn FnOnce(Plan) + Send>;

enum Job {
    Plan { request: Request, reply: PlanReply },
    Merge { plan: Plan, reply: MergeReply },
}

/// The handle to the file-operation worker. The worker ends when every handle is gone and its
/// last job is done.
#[derive(Clone, Debug)]
pub struct Engine {
    jobs: mpsc::Sender<Job>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Plan { request, .. } => write!(f, "Plan({request:?})"),
            Self::Merge { plan, .. } => write!(f, "Merge({} steps)", plan.steps.len()),
        }
    }
}

/// Why the worker couldn't take a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the file-operation worker has stopped")]
pub struct EngineGone;

impl Engine {
    /// Starts the worker thread.
    pub fn start() -> std::io::Result<Self> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("shile-file-ops".to_owned())
            .spawn(move || work(&inbox))?;
        Ok(Self { jobs })
    }

    /// Plans `request` (reading the disk, so on the worker); `reply` gets the plan.
    pub fn plan(&self, request: Request, reply: PlanReply) -> Result<(), EngineGone> {
        self.jobs
            .send(Job::Plan { request, reply })
            .map_err(|_gone| EngineGone)
    }

    /// Opens up the steps of `plan` answered "merge" (reading the folders, so on the worker);
    /// `reply` gets the plan with what's inside them in their place ([`file_ops::merge`]).
    pub fn merge(&self, plan: Plan, reply: MergeReply) -> Result<(), EngineGone> {
        self.jobs
            .send(Job::Merge { plan, reply })
            .map_err(|_gone| EngineGone)
    }

    /// Runs `plan` now, on a thread of its own; `progress` hears how it goes (and can pause or
    /// stop it), `reply` gets the report. `owner` is the window any question from Windows
    /// belongs to. `check`: then compare what was copied with its originals
    /// ([`file_ops::verify`]), before the answer.
    pub fn run(
        &self,
        plan: Plan,
        owner: Option<WindowId>,
        check: bool,
        progress: Arc<dyn Progress>,
        reply: RunReply,
    ) -> Result<(), EngineGone> {
        log::debug!(
            "file operation: run {:?}, {} steps",
            plan.kind,
            plan.steps.len()
        );
        std::thread::Builder::new()
            .name("shile-file-run".to_owned())
            .spawn(move || {
                crate::shell_open::com();
                let began = SystemTime::now();
                let report = file_ops::run(&plan, &WindowsFs, &ShellWriter { owner }, &progress);
                let checked = check.then(|| {
                    file_ops::verify(&plan, &report, began, &WindowsFs, &DiskContents, &*progress)
                });
                reply(report, checked);
            })
            .map(drop)
            .map_err(|e| {
                log::error!("could not start a file-operation thread: {e}");
                EngineGone
            })
    }
}

fn work(inbox: &mpsc::Receiver<Job>) {
    crate::shell_open::com();
    while let Ok(job) = inbox.recv() {
        log::debug!("file operation: {job:?}");
        match job {
            Job::Plan { request, reply } => reply(file_ops::plan(&request, &WindowsFs)),
            Job::Merge { mut plan, reply } => {
                file_ops::merge(&mut plan, &WindowsFs);
                reply(plan);
            }
        }
    }
}
