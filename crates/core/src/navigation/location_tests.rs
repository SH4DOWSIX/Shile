//! Tests for [`super::Location`]: what people type into an address bar.

use super::*;

/// A pretend environment. Like Windows, variable names ignore case.
fn env(name: &str) -> Option<String> {
    match name.to_uppercase().as_str() {
        "USERPROFILE" => Some(r"C:\Users\me".to_owned()),
        "APPDATA" => Some(r"C:\Users\me\AppData\Roaming".to_owned()),
        "SUB" => Some("Projects".to_owned()),
        _ => None,
    }
}

fn parse(text: &str) -> Result<String, ParseError> {
    Location::parse_with(text, None, &env).map(|l| l.to_string())
}

fn parse_from(text: &str, current: &str) -> Result<String, ParseError> {
    let current = Location::parse_with(current, None, &env).expect("current");
    Location::parse_with(text, Some(&current), &env).map(|l| l.to_string())
}

#[test]
fn drive_paths_are_cleaned_up() {
    assert_eq!(parse("C:").as_deref(), Ok(r"C:\"));
    assert_eq!(parse("c:").as_deref(), Ok(r"C:\"));
    assert_eq!(parse(r"c:\").as_deref(), Ok(r"C:\"));
    assert_eq!(parse(r"C:\Users\me\").as_deref(), Ok(r"C:\Users\me"));
    assert_eq!(parse("C:/Users//me/").as_deref(), Ok(r"C:\Users\me"));
    assert_eq!(parse(r"C:Windows").as_deref(), Ok(r"C:\Windows"));
    assert_eq!(parse(r"  C:\Temp  ").as_deref(), Ok(r"C:\Temp"));
}

#[test]
fn pasted_quotes_are_removed() {
    assert_eq!(
        parse(r#""C:\Program Files""#).as_deref(),
        Ok(r"C:\Program Files")
    );
    assert_eq!(parse(r#"  " D:\x "  "#).as_deref(), Ok(r"D:\x"));
}

#[test]
fn dots_are_resolved_without_going_above_the_root() {
    assert_eq!(parse(r"C:\a\.\b\..\c").as_deref(), Ok(r"C:\a\c"));
    assert_eq!(parse(r"C:\..\..\x").as_deref(), Ok(r"C:\x"));
    // Above a share is its computer, and nothing is above a computer.
    assert_eq!(parse(r"\\srv\share\..").as_deref(), Ok(r"\\srv"));
    assert_eq!(parse(r"\\srv\share\..\..\..").as_deref(), Ok(r"\\srv"));
    assert_eq!(parse(r"\\srv\a\..\b\c").as_deref(), Ok(r"\\srv\b\c"));
}

#[test]
fn network_paths() {
    assert_eq!(parse(r"\\server\share").as_deref(), Ok(r"\\server\share"));
    assert_eq!(parse(r"\\server\share\").as_deref(), Ok(r"\\server\share"));
    assert_eq!(
        parse("//server/share/a/b").as_deref(),
        Ok(r"\\server\share\a\b")
    );
    assert_eq!(parse(r"\\server").as_deref(), Ok(r"\\server"));
    assert_eq!(parse(r"\\server\").as_deref(), Ok(r"\\server"));
    assert_eq!(parse(r"\\"), Err(ParseError::IncompleteNetworkPath));
    assert_eq!(parse(r"\\\"), Err(ParseError::IncompleteNetworkPath));
    assert_eq!(parse(r"\\ser?ver"), Err(ParseError::InvalidCharacter('?')));
}

#[test]
fn computers_hold_shares() {
    let nas = Location::parse_with(r"\\NAS", None, &env).expect("parse");
    assert!(nas.is_server());
    assert!(nas.is_root());
    assert_eq!(nas.parent(), None);
    assert_eq!(nas.name(), r"\\NAS");
    assert_eq!(nas.name_in_parent(), None);
    let media = nas.child("Media").expect("share");
    assert_eq!(media.to_string(), r"\\NAS\Media");
    assert!(!media.is_server());
    assert!(!media.is_root());
    assert_eq!(media.name_in_parent().as_deref(), Some("Media"));
    assert_eq!(media.parent(), Some(nas.clone()));
    assert_eq!(
        media.child("Films").map(|c| c.to_string()).as_deref(),
        Some(r"\\NAS\Media\Films")
    );
    // Typing a share's name while looking at the computer opens it.
    assert_eq!(
        parse_from(r"Media\Films", r"\\NAS").as_deref(),
        Ok(r"\\NAS\Media\Films")
    );
    assert_eq!(parse_from(r"\x", r"\\NAS").as_deref(), Ok(r"\\NAS\x"));

    assert_eq!(Location::server("NAS"), Some(nas.clone()));
    assert_eq!(Location::server(r"\\NAS"), Some(nas));
    assert_eq!(Location::server(""), None);
    assert_eq!(Location::server(r"\\"), None);
    assert_eq!(Location::server(r"NAS\Media"), None);
    assert_eq!(Location::server("N?S"), None);
}

#[test]
fn long_path_forms_are_accepted() {
    assert_eq!(parse(r"\\?\C:\very\long").as_deref(), Ok(r"C:\very\long"));
    assert_eq!(
        parse(r"\\?\UNC\srv\share\x").as_deref(),
        Ok(r"\\srv\share\x")
    );
}

#[test]
fn environment_variables_expand() {
    assert_eq!(
        parse(r"%USERPROFILE%\Downloads").as_deref(),
        Ok(r"C:\Users\me\Downloads")
    );
    assert_eq!(
        parse(r"%appdata%\Shile").as_deref(),
        Ok(r"C:\Users\me\AppData\Roaming\Shile")
    );
    // Unknown variables and lone percent signs are left as typed.
    assert_eq!(parse(r"C:\100% done").as_deref(), Ok(r"C:\100% done"));
    assert_eq!(parse(r"C:\%NOPE%\x").as_deref(), Ok(r"C:\%NOPE%\x"));
    // A stray percent sign doesn't stop a later variable from expanding.
    assert_eq!(parse(r"C:\5%\%SUB%").as_deref(), Ok(r"C:\5%\Projects"));
}

#[test]
fn relative_paths_start_from_the_current_folder() {
    assert_eq!(
        parse_from("Pictures", r"C:\Users\me").as_deref(),
        Ok(r"C:\Users\me\Pictures")
    );
    assert_eq!(
        parse_from(r"..\you", r"C:\Users\me").as_deref(),
        Ok(r"C:\Users\you")
    );
    assert_eq!(
        parse_from(r"\Windows", r"C:\Users\me").as_deref(),
        Ok(r"C:\Windows")
    );
    assert_eq!(
        parse_from(r"\x", r"\\srv\share\a").as_deref(),
        Ok(r"\\srv\share\x")
    );
    assert_eq!(parse("Pictures"), Err(ParseError::Relative));
}

#[test]
fn bad_input_is_explained() {
    assert_eq!(parse(""), Err(ParseError::Empty));
    assert_eq!(parse("   "), Err(ParseError::Empty));
    assert_eq!(parse(r#""""#), Err(ParseError::Empty));
    assert_eq!(parse(r"C:\a*b"), Err(ParseError::InvalidCharacter('*')));
    assert_eq!(parse(r"C:\what?"), Err(ParseError::InvalidCharacter('?')));
    assert_eq!(parse(r"C:\a|b"), Err(ParseError::InvalidCharacter('|')));
    assert_eq!(
        parse("C:\\tab\there"),
        Err(ParseError::InvalidCharacter('\t'))
    );
}

#[test]
fn unicode_names_are_kept() {
    assert_eq!(
        parse(r"D:\Fotos\Été 2024\日本").as_deref(),
        Ok(r"D:\Fotos\Été 2024\日本")
    );
}

#[test]
fn parent_child_and_name() {
    let loc = Location::parse_with(r"C:\Users\me", None, &env).expect("parse");
    assert_eq!(loc.name(), "me");
    assert_eq!(
        loc.parent().map(|p| p.to_string()).as_deref(),
        Some(r"C:\Users")
    );
    let root = Location::drive('c').expect("drive");
    assert_eq!(root.to_string(), r"C:\");
    assert_eq!(root.name(), "C:");
    assert!(root.is_root());
    assert_eq!(root.parent(), None);
    assert_eq!(
        root.child("Windows").map(|c| c.to_string()).as_deref(),
        Some(r"C:\Windows")
    );
    assert_eq!(root.child(".."), None);
    assert_eq!(root.child(r"a\b"), None);
    assert_eq!(root.child("a?"), None);
    assert_eq!(Location::drive('1'), None);

    let share = Location::parse_with(r"\\srv\docs\x", None, &env).expect("parse");
    assert_eq!(
        share.parent().map(|p| p.name()).as_deref(),
        Some(r"\\srv\docs")
    );
    assert_eq!(share.path(), std::path::PathBuf::from(r"\\srv\docs\x"));
    assert_eq!(share.name_in_parent().as_deref(), Some("x"));
    assert_eq!(root.name_in_parent(), None);
}

#[test]
fn breadcrumb_segments() {
    let loc = Location::parse_with(r"C:\Users\me\Documents", None, &env).expect("parse");
    let segments = loc.segments();
    let labels: Vec<&str> = segments.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(labels, ["C:", "Users", "me", "Documents"]);
    let targets: Vec<String> = segments.iter().map(|s| s.location.to_string()).collect();
    assert_eq!(
        targets,
        [
            r"C:\",
            r"C:\Users",
            r"C:\Users\me",
            r"C:\Users\me\Documents"
        ]
    );
    let share = Location::parse_with(r"\\srv\docs\x", None, &env).expect("parse");
    let labels: Vec<String> = share.segments().into_iter().map(|s| s.label).collect();
    assert_eq!(labels, [r"\\srv", "docs", "x"]);
    let targets: Vec<String> = share
        .segments()
        .into_iter()
        .map(|s| s.location.to_string())
        .collect();
    assert_eq!(targets, [r"\\srv", r"\\srv\docs", r"\\srv\docs\x"]);
    let computer = Location::parse_with(r"\\srv", None, &env).expect("parse");
    let labels: Vec<String> = computer.segments().into_iter().map(|s| s.label).collect();
    assert_eq!(labels, [r"\\srv"]);
}

#[test]
fn same_folder_ignores_case() {
    let a = Location::parse_with(r"C:\Users\ME", None, &env).expect("a");
    let b = Location::parse_with(r"c:\users\me\", None, &env).expect("b");
    let c = Location::parse_with(r"C:\Users\you", None, &env).expect("c");
    assert!(a.same_folder(&b));
    assert!(!a.same_folder(&c));
}
