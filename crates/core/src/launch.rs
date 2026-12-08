//! Starting Shile with folders to open (Phase 7 task 1): what the command line asks for, how a
//! second Shile passes that on to the one already running, and where such folders open.
//!
//! Only one Shile runs at a time for a user: a second one hands its [`Request`] over and ends
//! (`platform::single_instance` does the handing over, `app::launch` the opening). The request
//! only ever names places to show; nothing in it can change or run a file.

use serde::{Deserialize, Serialize};

/// On the command line when Windows starts Shile for a folder (`core::replace_explorer`): another app
/// may be waiting to say which item in it to select.
pub const FROM_WINDOWS: &str = "--from-windows";

/// On the command line: open a new window, whatever the setting says (the taskbar button's menu).
pub const NEW_WINDOW: &str = "--new-window";

/// On the command line when Windows starts Shile as the user signs in
/// (`platform::start_with_windows`): no window, only the icon in the system tray.
pub const IN_BACKGROUND: &str = "--in-background";

/// On the command line: take back what Shile put into Windows, then end (`app::uninstall`). Only the
/// uninstaller (`installer/shile.iss`) uses it.
pub const BEFORE_UNINSTALL: &str = "--before-uninstall";

/// Before the first path in the text of a request to select ([`How::Select`]); no path starts
/// with it.
const SELECT: u16 = b'*' as u16;

/// The same for a request for a new window ([`How::NewWindow`]).
const IN_NEW_WINDOW: u16 = b'+' as u16;

/// The same for a request for nothing at all ([`How::InBackground`]).
const NOTHING: u16 = b'-' as u16;

/// The most text a request may hold, in UTF-16 units: more is not from Shile.
const MAX_UNITS: usize = 256 * 1024;

/// Where a folder opened from outside Shile appears when Shile is already running. Stored as
/// `"new_tab"` or `"new_window"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenOutside {
    /// In a new tab of the window used last, which comes to the front.
    #[default]
    NewTab,
    /// In a window of its own.
    NewWindow,
}

impl OpenOutside {
    /// Every choice, in the order the UI offers them.
    pub const ALL: [Self; 2] = [Self::NewTab, Self::NewWindow];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::NewTab => "New tab",
            Self::NewWindow => "New window",
        }
    }
}

/// What a [`Request`] wants done with its paths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    /// Opened where the setting says ([`OpenOutside`]).
    #[default]
    Open,
    /// Opened in a new window; without paths, just a new window.
    NewWindow,
    /// Selected, in the folders they're in, which were just opened.
    Select,
    /// Nothing is shown: Shile only runs. Never with paths.
    InBackground,
}

/// What Shile was started to show: full paths of folders or files. Empty: just Shile itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub paths: Vec<String>,
    pub how: How,
}

impl Request {
    /// Reads the command line (without the program's own name). `absolute` makes a path full,
    /// from the folder Shile was started in. Options (`--something`) aren't places: left out.
    pub fn from_args(
        args: impl IntoIterator<Item = String>,
        absolute: &dyn Fn(&str) -> String,
    ) -> Self {
        let mut how = How::Open;
        let paths: Vec<_> = args
            .into_iter()
            .inspect(|arg| {
                if arg == NEW_WINDOW {
                    how = How::NewWindow;
                } else if arg == IN_BACKGROUND {
                    how = How::InBackground;
                }
            })
            .filter(|arg| !arg.trim().is_empty() && !arg.starts_with("--"))
            .map(|arg| absolute(&unquote_drive(&arg)))
            .collect();
        if how == How::InBackground && !paths.is_empty() {
            how = How::Open;
        }
        Self { paths, how }
    }

    /// Asks for `item` to be selected in its folder, which was just opened.
    pub fn select(item: String) -> Self {
        Self {
            paths: vec![item],
            how: How::Select,
        }
    }

    /// The request as text to hand over: each path followed by a zero.
    pub fn encode(&self) -> Vec<u16> {
        let paths = self
            .paths
            .iter()
            .flat_map(|path| path.encode_utf16().filter(|&unit| unit != 0).chain([0]));
        let mark = match self.how {
            How::Open => None,
            How::NewWindow => Some(IN_NEW_WINDOW),
            How::Select => Some(SELECT),
            How::InBackground => Some(NOTHING),
        };
        mark.into_iter().chain(paths).collect()
    }

    /// Reads [`Request::encode`]'s text. `None` if it isn't a request.
    pub fn decode(units: &[u16]) -> Option<Self> {
        if units.len() > MAX_UNITS {
            return None;
        }
        let (how, units) = match units {
            [SELECT, rest @ ..] => (How::Select, rest),
            [IN_NEW_WINDOW, rest @ ..] => (How::NewWindow, rest),
            [NOTHING] => (How::InBackground, &[][..]),
            [NOTHING, ..] => return None,
            _ => (How::Open, units),
        };
        if units.is_empty() && how != How::Select {
            return Some(Self {
                paths: Vec::new(),
                how,
            });
        }
        let paths = units
            .strip_suffix(&[0])?
            .split(|&unit| unit == 0)
            .map(|path| String::from_utf16(path).ok().filter(|p| !p.is_empty()))
            .collect::<Option<_>>()?;
        Some(Self { paths, how })
    }
}

/// Windows reads `"C:\"` on a command line as `C:"` (the backslash escapes the quote): put back.
fn unquote_drive(arg: &str) -> String {
    match arg.strip_suffix('"') {
        Some(path) => format!("{path}\\"),
        None => arg.to_owned(),
    }
}

/// The name the running Shile is found by: one for each data folder (`data_folder`), so a Shile
/// tried out with a folder of its own never joins the real one; and one for a Shile run as
/// administrator, which must not hand its folders to an ordinary one.
pub fn instance_name(data_folder: &str, elevated: bool) -> String {
    // FNV-1a: the same in every build of Shile, unlike the standard library's hash.
    let hash = data_folder
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let kind = if elevated { "-admin" } else { "" };
    format!("Shile-{hash:016x}{kind}")
}

/// The name that shows `program` (its full path) is running, for the installer and uninstaller:
/// they don't replace or remove a Shile that's open. `installer/shile.iss` makes the same name
/// (`RunningName`), so the two change together.
pub fn running_name(program: &str) -> String {
    // A backslash has a meaning in such names, and the installer takes a comma as the end of one.
    let path = program.to_ascii_lowercase().replace('\\', "/");
    let path = path.replace(',', ";");
    format!("ShileRunning-{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(args: &[&str]) -> Vec<String> {
        let args = args.iter().map(|a| (*a).to_owned());
        Request::from_args(args, &|path| {
            if path.contains(':') || path.starts_with('\\') {
                path.to_owned()
            } else {
                format!(r"C:\here\{path}")
            }
        })
        .paths
    }

    #[test]
    fn the_command_line_names_places() {
        assert!(from(&[]).is_empty());
        assert_eq!(
            from(&[r"D:\Work", "sub", "", FROM_WINDOWS]),
            [r"D:\Work", r"C:\here\sub"]
        );
    }

    #[test]
    fn a_new_window_can_be_asked_for() {
        let how = |args: &[&str]| {
            let args = args.iter().map(|a| (*a).to_owned());
            Request::from_args(args, &str::to_owned).how
        };
        assert_eq!(how(&[NEW_WINDOW]), How::NewWindow);
        assert_eq!(how(&[NEW_WINDOW, r"D:\Work"]), How::NewWindow);
        assert_eq!(how(&[r"D:\Work"]), How::Open);
        assert!(from(&[NEW_WINDOW]).is_empty());
    }

    #[test]
    fn started_with_windows_nothing_is_shown() {
        let read = |args: &[&str]| {
            let args = args.iter().map(|a| (*a).to_owned());
            Request::from_args(args, &str::to_owned)
        };
        let request = read(&[IN_BACKGROUND]);
        assert_eq!(request.how, How::InBackground);
        assert_eq!(Request::decode(&request.encode()), Some(request));
        // Something to show is shown.
        assert_eq!(read(&[IN_BACKGROUND, r"D:\Work"]).how, How::Open);
        assert_eq!(Request::decode(&[NOTHING, 67, 0]), None);
    }

    #[test]
    fn a_quoted_drive_keeps_its_backslash() {
        assert_eq!(from(&["C:\""]), [r"C:\"]);
        assert_eq!(from(&["D:\\My Files\""]), [r"D:\My Files\"]);
    }

    #[test]
    fn a_request_survives_being_handed_over() {
        for paths in [
            vec![],
            vec![r"C:\".to_owned()],
            vec![r"D:\Фото 🦊".to_owned(), r"\\nas\media".to_owned()],
        ] {
            for how in [How::Open, How::NewWindow] {
                let request = Request {
                    paths: paths.clone(),
                    how,
                };
                assert_eq!(Request::decode(&request.encode()), Some(request));
            }
        }
        let request = Request::select(r"D:\Work\a.txt".to_owned());
        assert_eq!(Request::decode(&request.encode()), Some(request));
    }

    #[test]
    fn text_that_is_no_request_is_refused() {
        // No ending, an empty path, broken text, far too much of it.
        assert_eq!(Request::decode(&[67, 58]), None);
        assert_eq!(Request::decode(&[67, 0, 0]), None);
        assert_eq!(Request::decode(&[SELECT]), None);
        assert_eq!(Request::decode(&[0xD800, 0]), None);
        assert_eq!(Request::decode(&vec![0; MAX_UNITS + 1]), None);
    }

    #[test]
    fn the_installer_finds_a_running_shile_by_its_path() {
        assert_eq!(
            running_name(r"C:\Users\Zoë\Programs\Shile\shile.EXE"),
            "ShileRunning-c:/users/zoë/programs/shile/shile.exe"
        );
        assert_eq!(
            running_name(r"D:\Apps, tools\shile.exe"),
            "ShileRunning-d:/apps; tools/shile.exe"
        );
    }

    #[test]
    fn each_data_folder_has_its_own_shile() {
        let name = instance_name(r"C:\Users\me\AppData\Roaming\Shile", false);
        assert_eq!(
            name,
            instance_name(r"c:\users\ME\appdata\roaming\shile", false)
        );
        assert_ne!(name, instance_name(r"D:\try\Shile", false));
        assert_ne!(
            name,
            instance_name(r"C:\Users\me\AppData\Roaming\Shile", true)
        );
        assert!(!name.contains('\\'));
    }
}
