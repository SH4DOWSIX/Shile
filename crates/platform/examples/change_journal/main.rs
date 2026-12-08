//! Finds out whether Windows' change journal can be followed **without administrator rights**
//! ("Quiet index" task 2): whether its number and positions can be had, what its records carry,
//! whether folder IDs can be turned into paths and how fast, how far back each drive's journal
//! reaches, and which changes it sees.
//!
//! Only asks and reads: it never creates, resizes or deletes a journal. The only files it changes
//! are in a new folder it makes inside the one given, and removes again.
//!
//! `cargo run --release -p shile-platform --example change_journal -- <sandbox folder> [letters…]`
//! (every internal drive when no letters are given). Run it as an ordinary user.
//!
//! With `--catch-up <minutes>` first, it instead tries following the journal for real: see
//! [`catch_up`].

mod catch_up;
mod journal;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Storage::FileSystem::{FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, SYNCHRONIZE};
use windows::Win32::System::Ioctl::{FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, FSCTL_READ_USN_JOURNAL};

use journal::{Handle, Record, id_of, open, path_of, query, read, read_all, root_handle};

/// The reasons worth naming.
const REASONS: &[(u32, &str)] = &[
    (0x0000_0001, "overwrite"),
    (0x0000_0002, "extend"),
    (0x0000_0004, "truncate"),
    (0x0000_0100, "CREATE"),
    (0x0000_0200, "DELETE"),
    (0x0000_0800, "security"),
    (0x0000_1000, "RENAME-FROM"),
    (0x0000_2000, "RENAME-TO"),
    (0x0000_8000, "basic-info"),
    (0x0001_0000, "HARD-LINK"),
    (0x8000_0000, "close"),
];

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let minutes = args
        .next_if(|a| a == "--catch-up")
        .and_then(|_| args.next())
        .and_then(|m| m.parse().ok());
    let Some(sandbox) = args.next().map(PathBuf::from) else {
        eprintln!("usage: change_journal [--catch-up <minutes>] <sandbox folder> [letters…]");
        return;
    };
    let mut letters: Vec<char> = args.filter_map(|a| a.chars().next()).collect();
    if letters.is_empty() {
        letters = shile_platform::drives::internal();
    }
    if let Some(minutes) = minutes {
        if let Err(e) = catch_up::run(&sandbox, minutes, &letters) {
            println!("failed: {e}");
        }
        return;
    }
    for letter in letters {
        println!("\n===== {letter}: =====");
        drive(letter);
    }
    println!("\n===== changes in the sandbox =====");
    if let Err(e) = sandbox_changes(&sandbox) {
        println!("failed: {e}");
    }
}

fn drive(letter: char) {
    // Which handle the questions work on.
    for (what, path, access) in [
        (
            "root, attributes",
            format!("{letter}:\\"),
            FILE_READ_ATTRIBUTES.0,
        ),
        (
            "root, listing",
            format!("{letter}:\\"),
            (FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE).0,
        ),
        ("volume, no access", format!(r"\\.\{letter}:"), 0),
        ("volume, read", format!(r"\\.\{letter}:"), 0x8000_0000),
    ] {
        match open(&path, access) {
            Err(e) => println!("{what}: not opened: {e}"),
            Ok(handle) => match query(&handle) {
                Err(e) => println!("{what}: opened, journal's state refused: {e}"),
                Ok(j) => {
                    let mut buffer = vec![0_u64; 1 << 13];
                    let mut tried =
                        |code| match read(&handle, code, j.UsnJournalID, j.FirstUsn, &mut buffer) {
                            Ok((_, records)) => format!("{} records", records.len()),
                            Err(e) => format!("refused ({e})"),
                        };
                    println!(
                        "{what}: state OK; unprivileged read: {}; ordinary read: {}",
                        tried(FSCTL_READ_UNPRIVILEGED_USN_JOURNAL),
                        tried(FSCTL_READ_USN_JOURNAL)
                    );
                }
            },
        }
    }
    let root = match root_handle(letter) {
        Ok(root) => root,
        Err(e) => return println!("root not opened: {e}"),
    };
    let state = match query(&root) {
        Ok(state) => state,
        Err(e) => return println!("no journal state: {e}"),
    };
    println!(
        "journal {:016x}: first {}, next {}, lowest valid {}, holds {:.1} MB, may grow to {:.1} MB (+{:.1})",
        state.UsnJournalID,
        state.FirstUsn,
        state.NextUsn,
        state.LowestValidUsn,
        (state.NextUsn - state.FirstUsn) as f64 / 1e6,
        state.MaximumSize as f64 / 1e6,
        state.AllocationDelta as f64 / 1e6,
    );
    let started = Instant::now();
    let (end, records) = match read_all(&root, state.UsnJournalID, state.FirstUsn) {
        Ok(read) => read,
        Err(e) => return println!("not read: {e}"),
    };
    println!(
        "{} records read in {:.2} s, up to {end}",
        records.len(),
        started.elapsed().as_secs_f64()
    );
    describe(&records);
    resolve(&root, &records);
    for (what, number, from) in [
        (
            "another journal number",
            state.UsnJournalID ^ 1,
            state.FirstUsn,
        ),
        ("a position already dropped", state.UsnJournalID, 1),
        (
            "a position ahead of the newest",
            state.UsnJournalID,
            end + (1 << 30),
        ),
    ] {
        match read_all(&root, number, from) {
            Ok((next, records)) => println!("{what}: {} records, next {next}", records.len()),
            Err(e) => println!("{what}: {e}"),
        }
    }
}

/// Seconds since 1970 of a record's time.
fn seconds(time: i64) -> f64 {
    time as f64 / 1e7 - 11_644_473_600.0
}

fn describe(records: &[Record]) {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    if let (Some(first), Some(last)) = (records.first(), records.last()) {
        println!(
            "oldest record {:.1} hours ago, newest {:.1} minutes ago",
            (now - seconds(first.time)) / 3600.0,
            (now - seconds(last.time)) / 60.0
        );
    }
    let nameless = records.iter().filter(|r| r.name.is_empty()).count();
    let no_id = records.iter().filter(|r| r.id == 0).count();
    let no_folder = records.iter().filter(|r| r.folder == 0).count();
    let items: HashSet<u64> = records.iter().map(|r| r.id).collect();
    let folders: HashSet<u64> = records.iter().map(|r| r.folder).collect();
    println!(
        "without a name {nameless}, without an ID {no_id}, without a folder's ID {no_folder}; \
         {} different items in {} folders",
        items.len(),
        folders.len()
    );
    let mut by_reason: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for record in records {
        for &(bit, name) in REASONS {
            if record.reason & bit != 0 {
                let counts = by_reason.entry(name).or_default();
                counts.0 += 1;
                counts.1 += usize::from(record.name.is_empty());
            }
        }
    }
    println!("by reason (all, without a name): {by_reason:?}");
}

/// Turns the folder IDs of the newest 10,000 and 100,000 records into paths, and those of the
/// items without a name.
fn resolve(root: &Handle, records: &[Record]) {
    for count in [10_000, 100_000] {
        let newest = &records[records.len().saturating_sub(count)..];
        let folders: HashSet<u64> = newest.iter().map(|r| r.folder).collect();
        report(
            root,
            &format!("folders of the newest {}", newest.len()),
            &folders,
        );
    }
    let nameless: HashSet<u64> = records
        .iter()
        .filter(|r| r.name.is_empty())
        .map(|r| r.id)
        .take(5_000)
        .collect();
    report(root, "items without a name", &nameless);
    let nameless_folders: HashSet<u64> = records
        .iter()
        .filter(|r| r.name.is_empty())
        .map(|r| r.folder)
        .take(20_000)
        .collect();
    report(root, "folders of items without a name", &nameless_folders);
}

fn report(root: &Handle, what: &str, ids: &HashSet<u64>) {
    let started = Instant::now();
    let mut found = 0;
    let mut errors: HashMap<String, usize> = HashMap::new();
    for &id in ids {
        match path_of(root, id) {
            Ok(_) => found += 1,
            Err(e) => *errors.entry(format!("{:08x}", e.code().0)).or_default() += 1,
        }
    }
    println!(
        "{what}: {} IDs, {found} paths in {:.2} s; errors {errors:?}",
        ids.len(),
        started.elapsed().as_secs_f64()
    );
}

/// Makes each kind of change in a new folder inside `sandbox` and prints the records it leaves.
fn sandbox_changes(sandbox: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let base = sandbox.join(format!("journal test {}", std::process::id()));
    std::fs::create_dir_all(sandbox)?;
    // Fails if it's there already, so only a folder made here is ever removed.
    std::fs::create_dir(&base)?;
    let done = each_change(&base);
    std::fs::remove_dir_all(&base)?;
    done
}

fn each_change(base: &Path) -> Result<(), Box<dyn std::error::Error>> {
    type Step<'a> = (&'a str, Box<dyn Fn() -> std::io::Result<()> + 'a>);
    let letter = base
        .to_string_lossy()
        .chars()
        .next()
        .ok_or("the sandbox needs a drive letter")?;
    let root = root_handle(letter)?;
    let journal = query(&root)?.UsnJournalID;
    let p = |name: &str| base.join(name);
    let steps: Vec<Step<'_>> = vec![
        (
            "set up (two folders)",
            Box::new(|| {
                std::fs::create_dir(p("one"))?;
                std::fs::create_dir(p("two"))
            }),
        ),
        (
            "create a file",
            Box::new(|| std::fs::write(p(r"one\a.txt"), "a")),
        ),
        (
            "write to it",
            Box::new(|| std::fs::write(p(r"one\a.txt"), "more")),
        ),
        (
            "rename it",
            Box::new(|| std::fs::rename(p(r"one\a.txt"), p(r"one\b.txt"))),
        ),
        (
            "move it to another folder",
            Box::new(|| std::fs::rename(p(r"one\b.txt"), p(r"two\b.txt"))),
        ),
        (
            "a second name for it (hard link)",
            Box::new(|| std::fs::hard_link(p(r"two\b.txt"), p(r"one\linked.txt"))),
        ),
        (
            "remove that second name",
            Box::new(|| std::fs::remove_file(p(r"one\linked.txt"))),
        ),
        (
            "delete it",
            Box::new(|| std::fs::remove_file(p(r"two\b.txt"))),
        ),
        (
            "a folder with contents",
            Box::new(|| {
                std::fs::create_dir_all(p(r"one\tree\deep"))?;
                std::fs::write(p(r"one\tree\deep\x.txt"), "x")
            }),
        ),
        (
            "move that folder",
            Box::new(|| std::fs::rename(p(r"one\tree"), p(r"two\tree"))),
        ),
        (
            "delete it with its contents",
            Box::new(|| std::fs::remove_dir_all(p(r"two\tree"))),
        ),
    ];
    // The folders' IDs, to pick out their records (a folder made later is added by its records).
    let mut ours: HashSet<u64> = HashSet::from([id_of(base)?]);
    for (what, step) in &steps {
        let before = query(&root)?.NextUsn;
        step()?;
        std::thread::sleep(Duration::from_millis(100));
        let (_, records) = read_all(&root, journal, before)?;
        println!("{what}:");
        for record in &records {
            if ours.contains(&record.folder) || ours.contains(&record.id) {
                ours.insert(record.id);
                let reasons: Vec<&str> = REASONS
                    .iter()
                    .filter(|(bit, _)| record.reason & bit != 0)
                    .map(|&(_, name)| name)
                    .collect();
                let folder = path_of(&root, record.folder).map_or_else(
                    |e| format!("({:08x})", e.code().0),
                    |path| {
                        path.file_name()
                            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
                    },
                );
                println!("  {:?} in {folder}: {}", record.name, reasons.join(" "));
            }
        }
    }
    Ok(())
}
