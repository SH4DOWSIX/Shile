//! Fences around the safety rules (PLAN.md §3) that behaviour tests can't hold on their own.
//!
//! These read Shile's source code (every crate, test code and comments left out) and check that
//! the calls able to break a rule appear only in the places that were reviewed for it: deleting
//! for good only behind its question (S1), files written only by the engine and Shile's own data
//! files (S5), programs started only where the user asked (S5), registry writes only for the
//! setting that opens folders with Shile (S6), the
//! network used only to look for updates (S7), Windows' menu add-ons only in the helper process (S8), app data only in
//! `%APPDATA%\Shile` (S10).
//!
//! A failure here doesn't mean something is wrong: it means a new place can now do something
//! risky. Review that place against the rule named in the message, then add it to the list.

// A test: a source that can't be read should stop it loudly.
#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};

/// Every Rust source file of the workspace's crates, with its path from `crates/` (forward
/// slashes) and its code: test files, test modules and comment lines left out.
fn sources() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates folder")
        .to_path_buf();
    let mut files = Vec::new();
    collect(&crates, &mut files);
    assert!(files.len() > 100, "found only {} source files", files.len());
    files
        .into_iter()
        .filter_map(|path| {
            let name = path
                .strip_prefix(&crates)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            let in_src = name.split('/').nth(1) == Some("src");
            let test_file = name.ends_with("_tests.rs") || name.ends_with("/tests.rs");
            (in_src && !test_file).then(|| {
                let text = std::fs::read_to_string(&path).expect("readable source");
                (name, code_only(&text))
            })
        })
        .collect()
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name() != "target" {
                collect(&path, files);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
}

/// `text` without comment lines and without its test modules (`#[cfg(test)]` then `mod x {`, up
/// to the `}` at the same indent that closes it, as `cargo fmt` writes them). A `#[cfg(test)]`
/// before anything else (a test module kept in its own file, `mod x;`) drops only those lines,
/// so the fences see more code, never less.
fn code_only(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut kept = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_start();
        if line.starts_with("#[cfg(test)]") {
            // Skip attributes up to the item they belong to.
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim_start().starts_with("#[") {
                j += 1;
            }
            let item = lines.get(j).copied().unwrap_or("");
            let trimmed = item.trim();
            if trimmed.starts_with("mod ") && trimmed.ends_with('{') {
                let closing = format!("{}}}", &item[..item.len() - item.trim_start().len()]);
                while j < lines.len() && lines[j].trim_end() != closing {
                    j += 1;
                }
            }
            i = j + 1;
            continue;
        }
        if !line.starts_with("//") {
            kept.push(lines[i]);
        }
        i += 1;
    }
    kept.join("\n")
}

/// Fails unless every file using any of `words` is in `allowed`.
fn fence(rule: &str, words: &[&str], allowed: &[&str]) {
    let mut strays: Vec<String> = sources()
        .into_iter()
        .filter(|(name, code)| {
            !allowed.contains(&name.as_str()) && words.iter().any(|w| code.contains(w))
        })
        .map(|(name, _)| name)
        .collect();
    strays.sort();
    assert!(
        strays.is_empty(),
        "{rule}\nNew places use {words:?}: {strays:#?}\nReview each against the rule, then add it \
         to this fence's list."
    );
}

#[test]
fn deleting_for_good_is_asked_for_only_behind_its_question() {
    fence(
        "S1: nothing is deleted for good unless the user chose to and confirmed it.",
        &["Request::Delete", "Request::Purge"],
        &[
            // Shift+Del's question and the Recycle Bin's (they build the requests).
            "app/src/explorer/delete_question.rs",
            "app/src/recycle_bin/purging.rs",
            // Only read them (titles, retries, queueing, planning).
            "app/src/operations/mod.rs",
            "core/src/file_ops/plan.rs",
            "core/src/file_ops/queue.rs",
        ],
    );
    fence(
        "S1: only a planned delete for good becomes a delete action.",
        &["Action::Delete", "Action::Purge"],
        &[
            "core/src/file_ops/plan.rs",
            "core/src/file_ops/purge.rs",
            "core/src/file_ops/run.rs",
            "core/src/fake/write.rs",
            "platform/src/file_ops/shell.rs",
            "app/src/operations/ending.rs",
        ],
    );
}

#[test]
fn files_are_written_only_by_the_engine_and_shiles_own_files() {
    fence(
        "S5: the app never changes files except through an explicit user action (the engine), \
         and its own data files.",
        &[
            "fs::write",
            "File::create",
            "fs::remove",
            "fs::rename",
            "fs::copy",
            "remove_dir",
            "create_dir",
            "OpenOptions",
            "DeleteFile",
            "MoveFile",
            "CopyFile",
            "CreateDirectory",
            "RemoveDirectory",
            "SetFileAttributes",
            "File::options",
            "use std::fs::",
            "std::fs::{",
            "hard_link",
            "symlink_file",
            "symlink_dir",
            "set_permissions",
            "set_len",
            "SHFileOperation",
            "IFileOperation",
        ],
        &[
            // Windows' engine, which carries out every change the user asks for.
            "platform/src/file_ops/mod.rs",
            "platform/src/file_ops/shell.rs",
            "platform/src/file_ops/sink.rs",
            // Shortcuts (made new only, never replacing) and the Bin's leftover records.
            "platform/src/file_ops/shortcut.rs",
            // Marks and download notes (task 6b): one attribute bit at a time, the note stream
            // deleted alone, a note written only as a new stream (never replacing one).
            "platform/src/file_ops/in_place.rs",
            "platform/src/file_ops/recycle_bin.rs",
            // Unpacking archives (Phase 6 task 2b): new files in a new temporary folder only; what it
            // takes away again is exactly what it made there.
            "platform/src/file_ops/staging.rs",
            // Where files taken straight out of an archive are kept while Shile runs (2b-2), only in
            // Shile's own folder: clears what Shile made there, never a file that was written to
            // since, never through a link.
            "platform/src/file_ops/shelf.rs",
            // Starting with Windows: only Shile's own shortcut in the user's Startup folder, recognised
            // by what it starts and how, is made (never replacing anything else) or taken away.
            "platform/src/start_with_windows.rs",
            // Shile's own files in %APPDATA%\Shile.
            "core/src/json_store.rs",
            "core/src/log_file.rs",
            // The whole-PC name index's saved lists and the changes beside them
            // (`%APPDATA%\Shile\index`; a temporary file swapped in place, never anyone else's
            // file).
            "core/src/search/index/saved_file.rs",
            // A newer Shile's installer (Phase 7 task 7), in Shile's own folder: made new, and only
            // that one file taken away.
            "platform/src/update_file.rs",
            // Previews and fingerprints: `OpenOptions` with `read(true)` only (never write, create or truncate),
            // sharing everything so no other program is blocked.
            "platform/src/file_start.rs",
            // Checking copies (Phase 6 task 7): the same, `read(true)` only, past Windows' memory.
            "platform/src/file_ops/contents.rs",
            // The Properties card's size on disk: `OpenOptions` with `FILE_READ_ATTRIBUTES`
            // access only (not even the contents), sharing everything.
            "platform/src/file_facts.rs",
            // The numbers tagged items are found by: the same, attributes only.
            "platform/src/file_ids.rs",
            // The change journal: a drive's root opened to list it and read its attributes only,
            // sharing everything; the journal is asked and read, never made or changed.
            "platform/src/change_journal.rs",
        ],
    );
}

#[test]
fn starting_with_windows_changes_only_by_its_switch() {
    fence(
        "S5: what starts with Windows changes only by the user's switch, and when uninstalling.",
        &[
            "shortcut::turn_on",
            "shortcut::turn_off",
            "platform::start_with_windows",
        ],
        // The second only names the errors.
        &[
            "app/src/start_with_windows.rs",
            "app/src/strings/start_with_windows.rs",
        ],
    );
}

#[test]
fn programs_start_only_where_the_user_asked() {
    fence(
        "S5: the app never runs files the user didn't open.",
        &[
            "ShellExecute",
            "CreateProcess",
            "Command::new",
            "WinExec",
            "InvokeCommand",
        ],
        &[
            // Opening the item the user opened.
            "platform/src/shell_open.rs",
            // Open in Terminal, when chosen.
            "platform/src/terminal.rs",
            // Starts Shile itself as the right-click menu's helper.
            "platform/src/shell_menu/client.rs",
            // Starts Shile itself as the thumbnail helper.
            "platform/src/thumbnails/client.rs",
            // Starts Shile itself as the helper that searches PDFs.
            "platform/src/pdf_helper/client.rs",
            // Starts Shile itself as the preview helper.
            "platform/src/preview_handlers/client.rs",
            // Starts a newer Shile's installer when the user clicks, only if it's exactly the file
            // that was published.
            "platform/src/update_file.rs",
            // Runs the menu entry the user picked, inside the helper.
            "platform/src/shell_menu/menu.rs",
        ],
    );
}

#[test]
fn the_registry_is_written_only_to_open_folders_with_shile() {
    fence(
        "S6: registry writes only for opt-in features, put back when turned off.",
        &[
            "RegSetValue",
            "RegSetKeyValue",
            "RegCreateKey",
            "RegDeleteKey",
            "RegDeleteValue",
            "RegDeleteTree",
            "RegCopyTree",
            "RegRestoreKey",
            "RegLoadKey",
            "RegReplaceKey",
            "RegRenameKey",
            "SHSetValue",
            "SHDeleteKey",
            "SHDeleteValue",
            "SHRegSet",
            "SHRegDelete",
            "SHRegCreate",
            "SHRegWrite",
        ],
        // The current user's registry only (its one root is `HKEY_CURRENT_USER`).
        &["platform/src/registry.rs"],
    );
    fence(
        "S6: the registry's writer is used only by the setting that opens folders with Shile.",
        &["CurrentUser::default", "platform::registry"],
        &["app/src/replace_explorer.rs"],
    );
}

#[test]
fn the_network_is_used_only_to_look_for_updates() {
    fence(
        "S7: no network traffic unless the user browses a network location or checks for \
         updates (no telemetry).",
        &[
            "TcpStream",
            "TcpListener",
            "UdpSocket",
            "WinHttp",
            "WinInet",
            "WinSock",
            "Networking::",
            "URLDownload",
            "http_client",
            "http://",
            "https://",
        ],
        &[
            // Fetches one address, sending nothing about the user or the PC.
            "platform/src/web.rs",
            // Shile's own page, where versions are published.
            "core/src/update.rs",
        ],
    );
    fence(
        "S7: only the update check goes online.",
        &["web::fetch", "platform::web"],
        // The last only names the errors.
        &["app/src/updates.rs", "app/src/strings/updates.rs"],
    );
    fence(
        "S7: each step of an update happens only on a click in Settings, under About.",
        &[
            "updates::check",
            "updates::download",
            "updates::install",
            "updates::open_page",
        ],
        &["app/src/settings_page/about.rs"],
    );
    let manifests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let workspace = std::fs::read_to_string(manifests).expect("workspace Cargo.toml");
    // Windows' web client, for the update check; nothing else that reaches the network.
    let workspace = workspace.replace("\"Win32_Networking_WinHttp\"", "");
    for word in [
        "Win32_Networking",
        "reqwest",
        "ureq",
        "hyper",
        "isahc",
        "curl",
        "sentry",
    ] {
        assert!(
            !workspace.contains(word),
            "S7: the workspace now depends on {word}; review it against the rule"
        );
    }
}

#[test]
fn shared_folders_are_connected_in_one_place() {
    fence(
        "S7: shared folders are connected only when opened, and Shile never handles a password.",
        &[
            "WNetAddConnection",
            "WNetUseConnection",
            "WNetCancelConnection",
            "WNetConnectionDialog",
            "CredUI",
            "CredRead",
            "CredWrite",
        ],
        &["platform/src/connections.rs"],
    );
    fence(
        "S7: drives are connected only by listing a folder, and the sign-in window opens only from          its button.",
        &["connect_if_needed", "connections::sign_in"],
        &[
            "platform/src/connections.rs",
            "platform/src/listing.rs",
            "app/src/explorer/signing_in.rs",
        ],
    );
}

#[test]
fn windows_menu_add_ons_load_only_in_the_helper() {
    fence(
        "S8: third-party shell extensions never run inside the main app process.",
        &[
            "IContextMenu",
            "SHCreateDefaultContextMenu",
            "CDefFolderMenu",
            "IShellExtInit",
        ],
        &[
            "platform/src/shell_menu/host.rs",
            "platform/src/shell_menu/menu.rs",
        ],
    );
    fence(
        "S8: the menu code is used only by the helper's entry point.",
        &["super::menu", "shell_menu::menu"],
        &["platform/src/shell_menu/host.rs"],
    );
}

#[test]
fn windows_thumbnail_add_ons_load_only_in_the_helper() {
    fence(
        "S8: third-party thumbnail makers never run inside the main app process.",
        &[
            "IShellItemImageFactory",
            "IThumbnailProvider",
            "IThumbnailCache",
            "IExtractImage",
        ],
        &["platform/src/thumbnails/extract.rs"],
    );
    fence(
        "S8: the thumbnail reader is used only by the helper's entry point.",
        &[
            "super::extract",
            "thumbnails::extract",
            "extract::thumbnail",
        ],
        &["platform/src/thumbnails/host.rs"],
    );
}

#[test]
fn windows_previewers_load_only_in_the_helper() {
    fence(
        "S8: third-party previewers (preview handlers) never run inside the main app process.",
        &[
            "IPreviewHandler",
            "DoPreview",
            "IInitializeWithStream",
            "IInitializeWithFile",
            "IInitializeWithItem",
        ],
        &["platform/src/preview_handlers/hosted.rs"],
    );
    fence(
        "S8: the previewer code is used only by the helper's entry point.",
        &["hosted::", "Hosted::open"],
        &["platform/src/preview_handlers/host.rs"],
    );
}

#[test]
fn pdfs_are_taken_apart_only_in_the_helper() {
    fence(
        "PLAN.md §5.5: the PDF library never runs inside the main app process.",
        &["lopdf", "pdf::read", "content::pdf"],
        &[
            "formats/src/content/pdf.rs",
            "formats/src/content/pdf/fonts.rs",
            "app/src/inside_files.rs",
        ],
    );
    fence(
        "PLAN.md §5.5: the app's PDF reader is handed only to the helper's entry point.",
        &["look_in_pdf"],
        &["app/src/main.rs", "app/src/inside_files.rs"],
    );
}

#[test]
fn app_data_lives_only_in_its_documented_folder() {
    fence(
        "S10: settings and app data live in %APPDATA%\\Shile (a portable Shile: beside it).",
        &[
            "\"APPDATA\"",
            "\"LOCALAPPDATA\"",
            "\"PROGRAMDATA\"",
            "FOLDERID_RoamingAppData",
            "FOLDERID_LocalAppData",
            "FOLDERID_ProgramData",
            "CSIDL_APPDATA",
            "CSIDL_LOCAL_APPDATA",
        ],
        &["core/src/data_folder.rs"],
    );
}

#[test]
fn markdown_previews_never_go_online_by_themselves() {
    // S7: a Markdown file can name web pictures and links. Every place that shows Markdown must
    // choose where its pictures come from and what a click on a link does (by default, GPUI's
    // Markdown view fetches web pictures and opens links in the browser).
    for (name, code) in sources() {
        let shows_markdown = code.contains("TextView::markdown") || code.contains("::markdown(");
        if shows_markdown {
            assert!(
                code.contains(".image_source(") && code.contains(".on_link_click("),
                "S7: {name} shows Markdown without choosing its pictures' source and what links do"
            );
        }
    }
    // And the one place that does it today is still found, so this check isn't silently empty.
    assert!(
        sources()
            .iter()
            .any(|(name, code)| name == "app/src/explorer/preview_content.rs"
                && code.contains("TextView::markdown"))
    );
}

#[test]
fn the_reader_drops_test_code_and_comments() {
    let text = [
        "use a;",
        "// fs::write",
        "fn f() {}",
        "#[cfg(test)]",
        "#[path = \"x_tests.rs\"]",
        "mod x;",
        "fn g() {}",
        "#[cfg(test)]",
        "mod tests {",
        "    fs::write",
        "    fn h() {",
        "    }",
        "}",
        "fn after() {}",
        "mod inner {",
        "    #[cfg(test)]",
        "    mod tests {",
        "        x",
        "    }",
        "    y",
        "}",
    ]
    .join("\n");
    assert_eq!(
        code_only(&text),
        "use a;\nfn f() {}\nfn g() {}\nfn after() {}\nmod inner {\n    y\n}"
    );
}
