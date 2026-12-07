//! Text about shared folders: network drives that aren't connected, and signing in.

/// The button under "it needs a user name and password".
pub const SIGN_IN: &str = "Sign in…";
/// The same button while Windows' sign-in window is open.
pub const SIGNING_IN: &str = "Signing in…";

/// The title of every notice saying signing in didn't work.
pub const NOT_SIGNED_IN_TITLE: &str = "Not signed in";
/// Windows refused (`why`: the reason).
pub fn not_signed_in(place: &str, why: &str) -> String {
    format!("Windows couldn't sign in to {place}: {why}.")
}
/// The reason when the name or password was wrong.
pub const NOT_ACCEPTED: &str = "the user name or password wasn't accepted";
/// This PC already uses that computer with another account.
pub fn other_account(place: &str) -> String {
    format!(
        "Windows is already signed in to the computer behind {place} with another account, and \
         allows only one at a time. Sign out of Windows and in again, then try once more."
    )
}

/// On a network drive's tile while it isn't connected.
pub const NOT_CONNECTED: &str = "Not connected";
/// Hovering a network drive: where it leads, and its space or that it isn't connected.
pub fn drive_tooltip(share: &str, connected: bool, space: Option<&str>) -> String {
    match (connected, space) {
        (false, _) => format!("{share} (not connected; open it to connect)"),
        (true, Some(space)) => format!("{share}, {space}"),
        (true, None) => share.to_owned(),
    }
}
