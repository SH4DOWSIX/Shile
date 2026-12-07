//! Where Shile's log messages go: the console (debug builds, `RUST_LOG` as usual) and, for
//! warnings, errors and crashes, the log file `%APPDATA%\Shile\shile.log`
//! ([`shile_core::log_file`]), so the owner can send it when something goes wrong (PLAN.md §7).
//!
//! The file is written on its own thread, because the UI thread never does I/O; a crash goes the
//! same way, so it lands after the warnings that led to it. [`finish`] (as the process ends) and
//! a crash wait a moment for the thread to write everything sent so far. Only if that thread is
//! gone or stuck is a crash written straight away on the thread that crashed: the process is
//! ending and there is no later (§10). Each process (the app, or its right-click menu helper)
//! starts its part of the log with a heading line, written only once it has something to say.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record};
use shile_core::data_folder::app_data_dir;
use shile_core::log_file::{self, LogFile};

/// Messages from elsewhere (GPUI and other libraries) reach the file only from this level up;
/// Shile's own from [`Level::Warn`] up.
const OTHERS_LEVEL: Level = Level::Error;

/// Known harmless messages left out of the file (GPUI says this a few times as every window
/// closes; PLAN.md §12).
const HARMLESS: &[&str] = &["Invalid window handle"];

/// How long the end of the process, or a crash, waits for the file to catch up.
const CATCH_UP: Duration = Duration::from_secs(2);

/// What this process tells its log thread.
enum Message {
    /// A line (or a crash's lines) to add.
    Line(String),
    /// Say so once everything sent before has been written.
    CaughtUp(mpsc::SyncSender<()>),
}

/// Sets up logging for this process. `helper`: this is one of Shile's helper processes (its
/// name, for the log's heading), which only adds to the log (the app itself sets a full log
/// aside).
pub fn start(helper: Option<&str>) {
    let console =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).build();
    let file = app_data_dir().and_then(|dir| {
        let log = LogFile::in_dir(dir);
        let who = helper.unwrap_or("Shile");
        let sink = Arc::new(Sink {
            log: if helper.is_some() {
                log.adding_only()
            } else {
                log
            },
            heading: format!(
                "--- {who} {} started (process {}) ---",
                env!("CARGO_PKG_VERSION"),
                std::process::id()
            ),
            headed: Mutex::new(false),
        });
        let sender = writer(Arc::clone(&sink))?;
        catch_crashes(sink, sender.clone());
        Some(sender)
    });
    let max = console.filter().max(LevelFilter::Warn);
    if log::set_boxed_logger(Box::new(Logger { console, file })).is_ok() {
        log::set_max_level(max);
    }
}

/// Waits (briefly) for every line logged so far to reach the file: call as the process ends.
pub fn finish() {
    log::logger().flush();
}

/// The log file and this process's heading.
struct Sink {
    log: LogFile,
    heading: String,
    /// Whether the heading is written; held while writing, so lines never mix.
    headed: Mutex<bool>,
}

impl Sink {
    /// Adds `text` to the file, after the heading if this is the process's first line.
    fn write(&self, text: &str) {
        // A crash while writing leaves the flag as it was: still usable.
        let mut headed = self.headed.lock().unwrap_or_else(PoisonError::into_inner);
        let result = if *headed {
            self.log.append(text)
        } else {
            let heading = stamped("INFO", "shile", &self.heading);
            self.log.append(&format!("{heading}{text}"))
        };
        match result {
            Ok(()) => *headed = true,
            // Nowhere else to put it but the console.
            Err(e) => eprintln!("couldn't write to the log file {:?}: {e}", self.log.path()),
        }
    }
}

/// Starts the thread that writes lines to the file; returns where to send them.
fn writer(sink: Arc<Sink>) -> Option<Sender<Message>> {
    let (send, receive) = mpsc::channel::<Message>();
    let started = std::thread::Builder::new()
        .name("log file".into())
        .spawn(move || {
            for message in receive {
                match message {
                    Message::Line(text) => sink.write(&text),
                    // The asker may have stopped waiting: nothing to do then.
                    Message::CaughtUp(done) => drop(done.try_send(())),
                }
            }
        });
    match started {
        Ok(_) => Some(send),
        Err(e) => {
            eprintln!("couldn't start the log file's thread; logging to the console only: {e}");
            None
        }
    }
}

/// Sends `text` to the log thread and waits up to [`CATCH_UP`] for it to be written. False if
/// the thread is gone or didn't get there in time.
fn send_and_wait(file: &Sender<Message>, text: Option<String>) -> bool {
    let (done, written) = mpsc::sync_channel(1);
    let sent = text.is_none_or(|t| file.send(Message::Line(t)).is_ok())
        && file.send(Message::CaughtUp(done)).is_ok();
    sent && written.recv_timeout(CATCH_UP).is_ok()
}

/// Writes a crash (Rust's "panic") to the file before the usual report.
fn catch_crashes(sink: Arc<Sink>, file: Sender<Message>) {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("unnamed");
        let text = stamped(
            "ERROR",
            "crash",
            &format!("Shile crashed on thread '{thread}': {info}\n{backtrace}"),
        );
        // The log thread itself crashed, or is stuck: write it here, now.
        let on_log_thread = thread == "log file";
        if on_log_thread || !send_and_wait(&file, Some(text.clone())) {
            sink.write(&text);
        }
        usual(info);
    }));
}

/// A log line stamped with the local time now.
fn stamped(level: &str, target: &str, message: &str) -> String {
    let now = SystemTime::now();
    let second = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| (d.as_secs() % 60) as u8);
    log_file::line(
        shile_platform::time::local_time(now),
        second,
        level,
        target,
        message,
    )
}

/// Whether a message goes to the file.
fn for_the_file(level: Level, target: &str, message: &str) -> bool {
    let wanted = if target.starts_with("shile") {
        Level::Warn
    } else {
        OTHERS_LEVEL
    };
    level <= wanted && !HARMLESS.iter().any(|h| message.contains(h))
}

/// The console logger, with warnings and errors also sent to the file's thread.
struct Logger {
    console: env_logger::Logger,
    file: Option<Sender<Message>>,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.console.enabled(metadata) || metadata.level() <= Level::Warn
    }

    fn log(&self, record: &Record) {
        if self.console.matches(record) {
            self.console.log(record);
        }
        let Some(file) = &self.file else {
            return;
        };
        if record.level() > Level::Warn {
            return;
        }
        let message = record.args().to_string();
        if for_the_file(record.level(), record.target(), &message) {
            let text = stamped(record.level().as_str(), record.target(), &message);
            // Fails only once the file's thread has ended.
            if file.send(Message::Line(text)).is_err() {
                eprintln!("the log file's thread has ended; this line went to the console only");
            }
        }
    }

    fn flush(&self) {
        self.console.flush();
        if let Some(file) = &self.file
            && !send_and_wait(file, None)
        {
            eprintln!("the log file didn't catch up in time; its last lines may be missing");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shiles_warnings_and_everyones_errors_go_to_the_file() {
        assert!(for_the_file(Level::Warn, "shile::explorer", "x"));
        assert!(for_the_file(Level::Error, "shile_platform::watcher", "x"));
        assert!(!for_the_file(Level::Info, "shile", "x"));
        assert!(!for_the_file(Level::Warn, "gpui", "x"));
        assert!(for_the_file(Level::Error, "gpui", "x"));
    }

    #[test]
    fn known_harmless_messages_stay_out() {
        assert!(!for_the_file(
            Level::Error,
            "gpui_windows",
            "Invalid window handle (0x80070578)"
        ));
    }
}
