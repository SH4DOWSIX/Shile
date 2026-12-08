//! Measures the whole-PC name index (Phase 5 task 5a) on this PC's real drives: how long each
//! drive takes to read, how many items and distinct names it holds, the memory the index uses,
//! the saved file's size and how long loading it back takes; and for keeping it current (task 5b)
//! how long working out each folder's items and folding changes in take; then how long whole-PC
//! searches over all those drives take. Only reads the drives;
//! the files are written to the folder given (never anywhere else).
//!
//! `cargo run --release -p shile-platform --example index_drives -- <folder for files> [threads]
//! [letters…]` (every internal drive when no letters are given).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Instant, SystemTime};

use shile_core::format::LocalTime;
use shile_core::search::index::answer::{self, AnswerJob};
use shile_core::search::index::{self, BuildJob, LiveIndex, store};
use shile_core::search::{Query, ResultOrder};
use shile_core::visibility::Visibility;
use shile_platform::listing::WindowsFs;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(out) = args.next().map(PathBuf::from) else {
        eprintln!("usage: index_drives <folder for files> [threads] [letters…]");
        return;
    };
    let threads: usize = args.next().and_then(|t| t.parse().ok()).unwrap_or(8);
    let mut letters: Vec<char> = args.filter_map(|a| a.chars().next()).collect();
    if letters.is_empty() {
        letters = shile_platform::drives::internal();
    }
    println!("drives {letters:?}, {threads} reading threads");
    let mut total_memory = 0;
    let mut lists = Vec::new();
    for letter in letters {
        let root = PathBuf::from(format!("{letter}:\\"));
        let job = BuildJob {
            root: root.clone(),
            volume: shile_platform::drives::serial(&root).unwrap_or(0),
            threads,
            prepare_thread: &shile_platform::background::lower_this_thread,
            now: SystemTime::now(),
        };
        let started = Instant::now();
        let built = index::build(&job, &WindowsFs, &AtomicBool::new(false), &mut |p| {
            eprint!("\r  {letter}: {} folders, {} items   ", p.folders, p.items);
        });
        eprintln!();
        let built = match built {
            Ok(built) => built,
            Err(e) => {
                println!("{letter}: failed: {e}");
                continue;
            }
        };
        let took = started.elapsed();
        let file = store::file_for(&out, letter);
        let saving = Instant::now();
        if let Err(e) = store::save(&built, &file) {
            println!("{letter}: not saved: {e}");
        }
        let saved_in = saving.elapsed();
        let size = std::fs::metadata(&file).map_or(0, |m| m.len());
        let loading = Instant::now();
        let loaded = store::load(&file);
        let loaded_in = loading.elapsed();
        let same = loaded.as_ref().is_ok_and(|(l, _)| *l == built);
        total_memory += built.memory_bytes();
        let items = built.len();
        let looking_up = Instant::now();
        let live = LiveIndex::new(Arc::new(built.clone()));
        let looked_up_in = looking_up.elapsed();
        let folding = Instant::now();
        let folded = live.fold(SystemTime::now());
        let folded_in = folding.elapsed();
        println!(
            "{letter}: folder table {:.2} s ({:.1} MB more), fold {:.2} s ({} items)",
            looked_up_in.as_secs_f64(),
            (live.memory_bytes() - built.memory_bytes()) as f64 / 1e6,
            folded_in.as_secs_f64(),
            folded.map_or(0, |f| f.len()),
        );
        assert_eq!(items, built.len());
        println!(
            "{letter}: {} items, {} distinct names, {} unreadable folders; read in {:.1} s; \
             memory {:.1} MB; file {:.1} MB saved in {:.2} s, loaded in {:.2} s (same: {same})",
            built.len(),
            built.names().len(),
            built.unreadable(),
            took.as_secs_f64(),
            built.memory_bytes() as f64 / 1e6,
            size as f64 / 1e6,
            saved_in.as_secs_f64(),
            loaded_in.as_secs_f64(),
        );
        lists.push(Arc::new(live));
    }
    println!("all drives: {:.1} MB of memory", total_memory as f64 / 1e6);
    search(&lists);
}

/// Times whole-PC searches of `lists`, each the middle of five.
fn search(lists: &[Arc<LiveIndex>]) {
    let local_time = |at: SystemTime| shile_platform::time::local_time(at);
    let now = local_time(SystemTime::now()).unwrap_or(LocalTime {
        year: 1970,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
    });
    for text in [
        "a",
        "report",
        "notepad.exe",
        "2026-",
        "zzqxv",
        "*.pdf",
        "type:image size:>10mb",
        "dm:7d",
        r"system32\note",
    ] {
        let query = Query::parse(text);
        let job = AnswerJob {
            query: &query,
            visibility: Visibility::default(),
            now,
            local_time: &local_time,
            order: &ResultOrder::default,
            prepare_thread: &shile_platform::background::lower_this_thread,
        };
        let mut times = Vec::new();
        let mut found = (0, 0);
        for _ in 0..5 {
            let started = Instant::now();
            if let Some(shown) = answer::whole(&job, lists, &AtomicBool::new(false)) {
                found = (shown.as_typed.len(), shown.similar.len());
            }
            times.push(started.elapsed());
        }
        times.sort();
        println!(
            "search {text:?}: {} found, {} similar, {:.0} ms",
            found.0,
            found.1,
            times[times.len() / 2].as_secs_f64() * 1000.0
        );
    }
}
