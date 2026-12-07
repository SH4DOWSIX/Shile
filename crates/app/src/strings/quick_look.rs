//! Text for Quick Look's card (Phase 4 task 5; design Q1).

/// Where the item shown is in the list: "4 of 15".
pub fn position(index: usize, count: usize) -> String {
    format!(
        "{} of {}",
        shile_core::format::count(index + 1),
        shile_core::format::count(count)
    )
}

/// The button that opens the item shown with its program (a folder opens in place).
pub const OPEN: &str = "Open";
/// The close button's tooltip.
pub fn close(key: Option<&str>) -> String {
    match key {
        Some(key) => format!("Close ({key} or Esc)"),
        None => "Close (Esc)".to_owned(),
    }
}
/// The arrows' tooltips.
pub const PREVIOUS: &str = "Previous item (←)";
pub const NEXT: &str = "Next item (→)";
/// The key hints at the bottom right: each key and what it does.
/// `close` is the key that opened it, if there is one.
pub fn key_hints(close: Option<String>) -> [(String, &'static str); 3] {
    [
        ("← →".to_owned(), "next item"),
        ("Enter".to_owned(), "open"),
        (close.unwrap_or_else(|| "Esc".to_owned()), "close"),
    ]
}
/// Joins the facts at the bottom left ("PNG file · 6.0 MB · 15 Aug 2026, 14:32").
pub const FACT_SEPARATOR: &str = " · ";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_from_one() {
        assert_eq!(position(0, 1), "1 of 1");
        assert_eq!(position(1199, 1200), "1,200 of 1,200");
    }
}
