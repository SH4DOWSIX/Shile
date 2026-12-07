//! Paints Windows' right-click menu in Shile's style (Phase 3 task 10c; owner's choice, PLAN.md
//! §10): Shile's colours, font and spacing on Windows' real menu, so every entry keeps working
//! exactly as in Explorer.
//!
//! Each time a menu or submenu is about to open (`WM_INITMENUPOPUP`, after Windows and its
//! add-ons have filled it), [`prepare`] turns its entries into ones the helper draws itself
//! ("owner-drawn"), noting each one's text, icon and kind here; their text stays in the menu too,
//! for screen readers. Windows then asks the helper to measure and draw them ([`message`]).
//! What stays Windows': the menu's outer frame and shadow, and entries an add-on already draws
//! itself (left as they are; their messages still go to the add-on).
//!
//! Self-drawn entries lose Windows' own handling of their underlined letters (Alt-style
//! "&Open"), so [`message`] answers `WM_MENUCHAR` for them.
//!
//! Self-drawn entries also make Windows 11 drop its rounded, dark frame for an old square one;
//! `frame` gives it back.
//!
//! - `draw`: drawing one entry.
//! - `frame`: the menu windows' corners and border.
//! - `gdi`: fonts and brushes, and loading the bundled fonts.

mod draw;
mod frame;
mod gdi;

use std::cell::RefCell;

use shile_core::shell_menu::MenuLook;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::Graphics::Gdi::{
    DT_CALCRECT, DT_NOPREFIX, DT_SINGLELINE, DrawTextW, HGDIOBJ, MONITOR_DEFAULTTONEAREST,
    MonitorFromPoint,
};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODT_MENU};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMenuInfo, GetMenuItemCount, GetMenuItemInfoW, GetMenuState, HMENU, MENUINFO, MENUITEMINFOW,
    MF_BYPOSITION, MF_DISABLED, MF_GRAYED, MF_HILITE, MFS_DEFAULT, MFT_BITMAP, MFT_OWNERDRAW,
    MFT_RADIOCHECK, MFT_SEPARATOR, MIIM_BITMAP, MIIM_CHECKMARKS, MIIM_DATA, MIIM_FTYPE, MIIM_ID,
    MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, MIM_BACKGROUND, MIM_STYLE, MNS_NOCHECK, SetMenuInfo,
    SetMenuItemInfoW, WM_DRAWITEM, WM_MEASUREITEM, WM_MENUCHAR,
};
use windows::core::PWSTR;

pub(in crate::shell_menu) use gdi::load_fonts;
use gdi::{Brush, Font, MemoryDc};

/// Marks an entry's data as one of the painter's: this plus its place in the painter's list.
/// (An add-on's own data is a pointer, so it's never this high.)
#[cfg(target_pointer_width = "64")]
const TAG: usize = 0x5348_494C_0000_0000;
#[cfg(not(target_pointer_width = "64"))]
const TAG: usize = 0x5348_0000;

/// A menu's "pass on" for messages that belong to the shell menu (an icon an add-on draws).
pub(in crate::shell_menu) type Forward<'a> = &'a dyn Fn(u32, WPARAM, LPARAM) -> Option<LRESULT>;

thread_local! {
    /// The painter for the menu on screen (the helper shows one menu, on its only UI thread).
    static PAINTER: RefCell<Option<Painter>> = const { RefCell::new(None) };
}

/// Starts painting menus as `look` says, at the scaling of the screen at `x`, `y`.
pub(in crate::shell_menu) fn start(look: &MenuLook, x: i32, y: i32) {
    frame::start(look.background, look.line);
    let painter = Painter::new(look.clone(), screen_scale(x, y));
    PAINTER.with(|p| *p.borrow_mut() = Some(painter));
}

/// Stops painting (the menu closed) and frees the fonts and brushes.
pub(in crate::shell_menu) fn stop() {
    frame::stop();
    PAINTER.with(|p| p.borrow_mut().take());
}

/// Turns `menu`'s entries into ones the helper draws (Windows and add-ons have filled it).
pub(in crate::shell_menu) fn prepare(menu: HMENU) {
    PAINTER.with(|p| {
        if let Ok(mut painter) = p.try_borrow_mut()
            && let Some(painter) = painter.as_mut()
        {
            painter.prepare(menu);
        }
    });
}

/// Answers a menu message for an entry the helper draws; `None` for anything else (an add-on's
/// own entry), which then goes on to the shell menu as before.
pub(in crate::shell_menu) fn message(
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    forward: Forward<'_>,
) -> Option<LRESULT> {
    PAINTER.with(|p| {
        let painter = p.try_borrow().ok()?;
        let painter = painter.as_ref()?;
        match message {
            WM_MEASUREITEM => {
                // SAFETY: Windows passes a live MEASUREITEMSTRUCT with this message.
                let measure = unsafe { (lparam.0 as *mut MEASUREITEMSTRUCT).as_mut() }?;
                painter.measure(measure, forward).then_some(LRESULT(1))
            }
            WM_DRAWITEM => {
                // SAFETY: Windows passes a live DRAWITEMSTRUCT with this message.
                let item = unsafe { (lparam.0 as *const DRAWITEMSTRUCT).as_ref() }?;
                painter.draw(item, forward).then_some(LRESULT(1))
            }
            WM_MENUCHAR => painter.menu_char(wparam, lparam),
            _ => None,
        }
    })
}

/// One entry the helper draws.
struct Entry {
    menu: HMENU,
    /// Its place in `menu` when it was prepared.
    place: u32,
    kind: Kind,
}

enum Kind {
    Line,
    Text(TextEntry),
}

struct TextEntry {
    /// Its text, "&" marks included (drawn underlined when the keyboard is in use).
    label: Vec<u16>,
    /// The shortcut written after a tab ("Ctrl+Shift+C"), if any.
    shortcut: Vec<u16>,
    /// The key that picks it ("&Open" → 'o').
    letter: Option<char>,
    /// Shown in bold: the entry a double-click would run ("Open").
    bold: bool,
    /// Its tick is a dot (one choice of several).
    radio: bool,
    /// Opens a submenu.
    submenu: bool,
    /// Some entry in its menu opens a submenu, so every entry keeps room for the arrow.
    arrow_column: bool,
    /// Its icon, as Windows or the add-on gave it.
    icon: Icon,
    /// The data the entry had before (an add-on drawing its icon gets it back).
    data: usize,
}

#[derive(Clone, Copy)]
enum Icon {
    None,
    /// A picture (most add-ons' icons; 32-bit ones with see-through parts).
    Bitmap(HBITMAP),
    /// The add-on draws the icon itself when asked.
    AddOnDraws,
}

/// The menu's sizes in real pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sizes {
    text: i32,
    symbol: i32,
    row: i32,
    padding: i32,
    inset: i32,
    radius: i32,
    icon: i32,
    gap: i32,
    line: i32,
    min_width: i32,
}

impl Sizes {
    /// `look`'s sizes at `scale` (the interface size times the screen's scaling).
    fn new(look: &MenuLook, scale: f32) -> Self {
        let px = |design: u32| {
            // Design sizes are small whole numbers; rounded, so the cast can't wrap.
            let real = (design as f32 * scale).round() as i32;
            if design > 0 { real.max(1) } else { 0 }
        };
        Self {
            text: px(look.text_size),
            // Ticks and arrows are drawn a size smaller than the text, as Shile's icons are.
            symbol: px(look.text_size.saturating_sub(1)),
            row: px(look.row_height),
            padding: px(look.row_padding),
            inset: px(look.inset),
            radius: px(look.radius),
            icon: px(look.icon),
            gap: px(look.gap),
            line: px(look.line_height),
            min_width: px(look.min_width),
        }
    }

    /// How wide an entry is with `label` and `shortcut` this wide.
    fn width(&self, label: i32, shortcut: i32, arrow_column: bool) -> i32 {
        let mut width = self.inset * 2 + self.padding * 2 + self.icon + self.gap + label;
        if shortcut > 0 {
            width += self.gap * 3 + shortcut;
        }
        if arrow_column {
            width += self.gap + self.icon;
        }
        width.max(self.min_width)
    }
}

/// Everything needed to paint, for the menu on screen.
struct Painter {
    look: MenuLook,
    sizes: Sizes,
    text: Font,
    bold: Font,
    symbols: Font,
    background: Brush,
    highlight: Brush,
    line: Brush,
    entries: Vec<Entry>,
}

impl Painter {
    fn new(look: MenuLook, scale: f32) -> Self {
        let sizes = Sizes::new(&look, scale * look.scale_percent as f32 / 100.);
        Self {
            text: Font::text(&look.font, sizes.text, false),
            bold: Font::text(&look.font, sizes.text, true),
            symbols: Font::symbols(sizes.symbol),
            background: Brush::new(look.background),
            highlight: Brush::new(look.highlight),
            line: Brush::new(look.line),
            sizes,
            look,
            entries: Vec::new(),
        }
    }

    fn prepare(&mut self, menu: HMENU) {
        self.paint_background(menu);
        // SAFETY: `menu` is the live menu Windows is about to open.
        let count = u32::try_from(unsafe { GetMenuItemCount(Some(menu)) }).unwrap_or(0);
        let mut taken = Vec::new();
        for place in 0..count {
            let Some((info, text)) = read_entry(menu, place) else {
                continue;
            };
            // An add-on's own drawing (or one prepared already) and old picture-only entries
            // stay as they are.
            if info.fType.0 & (MFT_OWNERDRAW.0 | MFT_BITMAP.0) != 0 {
                continue;
            }
            taken.push((place, info, text));
        }
        let arrow_column = taken.iter().any(|(_, info, _)| !info.hSubMenu.is_invalid());
        for (place, info, text) in taken {
            let kind = if info.fType.0 & MFT_SEPARATOR.0 != 0 {
                Kind::Line
            } else {
                let (label, shortcut) = split_shortcut(&text);
                Kind::Text(TextEntry {
                    letter: letter(&String::from_utf16_lossy(&label)),
                    label,
                    shortcut,
                    bold: info.fState.0 & MFS_DEFAULT.0 != 0,
                    radio: info.fType.0 & MFT_RADIOCHECK.0 != 0,
                    submenu: !info.hSubMenu.is_invalid(),
                    arrow_column,
                    // Some entries (Windows' Share) keep their icon as the old "not ticked"
                    // picture instead.
                    icon: match icon_of(info.hbmpItem) {
                        Icon::None => icon_of(info.hbmpUnchecked),
                        icon => icon,
                    },
                    data: info.dwItemData,
                })
            };
            let index = self.entries.len();
            self.entries.push(Entry { menu, place, kind });
            let drawn = MENUITEMINFOW {
                cbSize: info.cbSize,
                fMask: MIIM_FTYPE | MIIM_DATA | MIIM_BITMAP,
                fType: info.fType | MFT_OWNERDRAW,
                dwItemData: TAG + index,
                // The icon is drawn by the painter now; Windows would leave room for it.
                hbmpItem: HBITMAP::default(),
                ..Default::default()
            };
            // SAFETY: `menu` is live; `drawn` is a local sized for the call.
            if let Err(e) = unsafe { SetMenuItemInfoW(menu, place, true, &raw const drawn) } {
                log::debug!("couldn't paint a menu entry: {e}");
            }
        }
    }

    /// Gives `menu` Shile's background (around the entries, inside Windows' frame) and no
    /// room for Windows' own ticks.
    fn paint_background(&self, menu: HMENU) {
        let mut info = MENUINFO {
            cbSize: u32::try_from(std::mem::size_of::<MENUINFO>()).unwrap_or(0),
            fMask: MIM_STYLE,
            ..Default::default()
        };
        // SAFETY: `menu` is live; `info` is a local sized for the calls. The brush outlives the
        // menu's time on screen (it's freed by `stop`, after the menu closed).
        unsafe {
            if GetMenuInfo(menu, &raw mut info).is_err() {
                return;
            }
            info.fMask = MIM_STYLE | MIM_BACKGROUND;
            info.dwStyle |= MNS_NOCHECK;
            info.hbrBack = self.background.0;
            if let Err(e) = SetMenuInfo(menu, &raw const info) {
                log::debug!("couldn't colour the menu: {e}");
            }
        }
    }

    /// The painter's entry with this data, if it's one.
    fn entry(&self, data: usize) -> Option<&Entry> {
        self.entries.get(data.checked_sub(TAG)?)
    }

    fn measure(&self, measure: &mut MEASUREITEMSTRUCT, forward: Forward<'_>) -> bool {
        if measure.CtlType != ODT_MENU {
            return false;
        }
        let Some(entry) = self.entry(measure.itemData) else {
            return false;
        };
        let (width, height) = match &entry.kind {
            Kind::Line => (self.sizes.min_width, self.sizes.line),
            Kind::Text(text) => {
                if matches!(text.icon, Icon::AddOnDraws) {
                    // The add-on expects to be asked its icon's size before drawing it.
                    let mut asked = MEASUREITEMSTRUCT {
                        CtlType: ODT_MENU,
                        itemID: measure.itemID,
                        itemData: text.data,
                        ..Default::default()
                    };
                    let _answered = forward(
                        WM_MEASUREITEM,
                        WPARAM(0),
                        LPARAM(std::ptr::from_mut(&mut asked) as isize),
                    );
                }
                let font = if text.bold { &self.bold } else { &self.text };
                let label = text_width(font, &text.label, false);
                let shortcut = text_width(&self.text, &text.shortcut, true);
                (
                    self.sizes.width(label, shortcut, text.arrow_column),
                    self.sizes.row,
                )
            }
        };
        measure.itemWidth = u32::try_from(width).unwrap_or(0);
        measure.itemHeight = u32::try_from(height).unwrap_or(0);
        true
    }

    fn draw(&self, item: &DRAWITEMSTRUCT, forward: Forward<'_>) -> bool {
        if item.CtlType != ODT_MENU {
            return false;
        }
        let Some(entry) = self.entry(item.itemData) else {
            return false;
        };
        draw::entry(self, entry, item, forward);
        true
    }

    /// Picks the entry whose underlined letter was typed, as Windows does for its own entries:
    /// the only one runs; with several, each press moves to the next.
    fn menu_char(&self, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let typed = char::from_u32(u32::try_from(wparam.0 & 0xffff).ok()?)?;
        let menu = HMENU(lparam.0 as *mut _);
        let mut letters = Vec::new();
        let mut current = None;
        for (index, entry) in self.entries.iter().enumerate() {
            // An add-on that refilled its submenu leaves older entries behind in the list.
            if entry.menu != menu || data_at(menu, entry.place) != Some(TAG + index) {
                continue;
            }
            // SAFETY: `menu` is the live menu Windows is asking about.
            let state = unsafe { GetMenuState(menu, entry.place, MF_BYPOSITION) };
            if state & MF_HILITE.0 != 0 {
                current = Some(entry.place);
            }
            if let Kind::Text(text) = &entry.kind
                && let Some(letter) = text.letter
                && state & (MF_GRAYED.0 | MF_DISABLED.0) == 0
            {
                letters.push((entry.place, letter));
            }
        }
        let (action, place) = choose_by_letter(&letters, typed, current)?;
        Some(LRESULT(((action as isize) << 16) | place as isize))
    }
}

/// What `WM_MENUCHAR` tells Windows to do with the entry it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(isize)]
enum LetterAction {
    /// Run it (`MNC_EXECUTE`).
    Run = 2,
    /// Move to it (`MNC_SELECT`).
    Select = 3,
}

/// The entry (by place) whose letter is `typed`: run if it's the only one, else select the next
/// after `current`, round to the first.
fn choose_by_letter(
    letters: &[(u32, char)],
    typed: char,
    current: Option<u32>,
) -> Option<(LetterAction, u32)> {
    let typed = typed.to_lowercase().next()?;
    let matching: Vec<u32> = letters
        .iter()
        .filter(|(_, letter)| *letter == typed)
        .map(|(place, _)| *place)
        .collect();
    match matching.as_slice() {
        [] => None,
        [only] => Some((LetterAction::Run, *only)),
        [first, ..] => {
            let next = matching
                .iter()
                .find(|&&place| current.is_some_and(|c| place > c))
                .unwrap_or(first);
            Some((LetterAction::Select, *next))
        }
    }
}

/// The letter marked with "&" ("&&" is a written "&"), in lower case.
fn letter(label: &str) -> Option<char> {
    let mut chars = label.chars();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.next() {
                Some('&') | None => {}
                Some(marked) => return marked.to_lowercase().next(),
            }
        }
    }
    None
}

/// An entry's text split at its first tab: the label, then the shortcut.
fn split_shortcut(text: &[u16]) -> (Vec<u16>, Vec<u16>) {
    let tab = u16::from(b'\t');
    match text.iter().position(|&u| u == tab) {
        Some(at) => (
            text.get(..at).unwrap_or_default().to_vec(),
            text.get(at + 1..).unwrap_or_default().to_vec(),
        ),
        None => (text.to_vec(), Vec::new()),
    }
}

/// What kind of icon `bitmap` is. Windows' small numbers stand for its own pictures (window
/// buttons, never in a right-click menu) or, -1, "the add-on draws it".
fn icon_of(bitmap: HBITMAP) -> Icon {
    match bitmap.0 as isize {
        0 => Icon::None,
        -1 => Icon::AddOnDraws,
        1..=11 => Icon::None,
        _ => Icon::Bitmap(bitmap),
    }
}

/// Reads the entry at `place`: its description and its text (empty for lines and entries
/// without one).
fn read_entry(menu: HMENU, place: u32) -> Option<(MENUITEMINFOW, Vec<u16>)> {
    let mut info = MENUITEMINFOW {
        cbSize: u32::try_from(std::mem::size_of::<MENUITEMINFOW>()).unwrap_or(0),
        fMask: MIIM_FTYPE
            | MIIM_STATE
            | MIIM_ID
            | MIIM_SUBMENU
            | MIIM_DATA
            | MIIM_BITMAP
            | MIIM_CHECKMARKS
            | MIIM_STRING,
        dwTypeData: PWSTR::null(),
        cch: 0,
        ..Default::default()
    };
    // SAFETY: `menu` is live; asked first with no buffer, Windows only says the text's length.
    unsafe { GetMenuItemInfoW(menu, place, true, &raw mut info) }.ok()?;
    if info.fType.0 & (MFT_OWNERDRAW.0 | MFT_BITMAP.0 | MFT_SEPARATOR.0) != 0 || info.cch == 0 {
        return Some((info, Vec::new()));
    }
    let mut text = vec![0u16; info.cch as usize + 1];
    info.cch += 1;
    info.dwTypeData = PWSTR(text.as_mut_ptr());
    // SAFETY: the buffer holds `cch` characters, as the length field says.
    unsafe { GetMenuItemInfoW(menu, place, true, &raw mut info) }.ok()?;
    let end = text.iter().position(|&u| u == 0).unwrap_or(text.len());
    text.truncate(end);
    // The buffer is gone once this returns; nothing reads the pointer after.
    info.dwTypeData = PWSTR::null();
    Some((info, text))
}

/// The data of the entry at `place` in `menu`.
fn data_at(menu: HMENU, place: u32) -> Option<usize> {
    let mut info = MENUITEMINFOW {
        cbSize: u32::try_from(std::mem::size_of::<MENUITEMINFOW>()).unwrap_or(0),
        fMask: MIIM_DATA,
        ..Default::default()
    };
    // SAFETY: `menu` is live; `info` is a local sized for the call.
    unsafe { GetMenuItemInfoW(menu, place, true, &raw mut info) }.ok()?;
    Some(info.dwItemData)
}

/// How wide `text` is in `font` (with "&" marks read as underlines unless `plain`).
fn text_width(font: &Font, text: &[u16], plain: bool) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let Some(dc) = MemoryDc::new() else {
        return 0;
    };
    let _font = dc.select(HGDIOBJ(font.0.0));
    let mut copy = text.to_vec();
    let mut rect = Default::default();
    let mut format = DT_CALCRECT | DT_SINGLELINE;
    if plain {
        format |= DT_NOPREFIX;
    }
    // SAFETY: the surface is live with the font selected; `copy` and `rect` are locals.
    unsafe { DrawTextW(dc.0, &mut copy, &raw mut rect, format) };
    rect.right - rect.left
}

/// The screen's scaling (1 = 96 dpi) where the menu opens.
fn screen_scale(x: i32, y: i32) -> f32 {
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: plain calls; the outputs are locals.
    unsafe {
        let screen = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y).is_err() {
            dpi_x = 96;
        }
    }
    dpi_x as f32 / 96.
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn the_marked_letter_is_found() {
        assert_eq!(letter("&Open"), Some('o'));
        assert_eq!(letter("Copy &path"), Some('p'));
        assert_eq!(letter("Tom && Jerry"), None);
        assert_eq!(letter("Tom && &Jerry"), Some('j'));
        assert_eq!(letter("Trailing &"), None);
        assert_eq!(letter("No mark"), None);
    }

    #[test]
    fn a_shortcut_is_split_off_at_the_tab() {
        assert_eq!(
            split_shortcut(&wide("Copy &path\tCtrl+Shift+C")),
            (wide("Copy &path"), wide("Ctrl+Shift+C"))
        );
        assert_eq!(split_shortcut(&wide("Open")), (wide("Open"), Vec::new()));
        assert_eq!(split_shortcut(&wide("A\tB\tC")), (wide("A"), wide("B\tC")));
    }

    #[test]
    fn a_letter_runs_the_only_entry_or_steps_through_several() {
        let letters = [(0, 'o'), (2, 'c'), (4, 'p'), (6, 'c')];
        assert_eq!(
            choose_by_letter(&letters, 'O', None),
            Some((LetterAction::Run, 0))
        );
        assert_eq!(
            choose_by_letter(&letters, 'c', None),
            Some((LetterAction::Select, 2))
        );
        assert_eq!(
            choose_by_letter(&letters, 'c', Some(2)),
            Some((LetterAction::Select, 6))
        );
        assert_eq!(
            choose_by_letter(&letters, 'c', Some(6)),
            Some((LetterAction::Select, 2))
        );
        assert_eq!(choose_by_letter(&letters, 'x', None), None);
    }

    #[test]
    fn icons_are_told_apart() {
        assert!(matches!(icon_of(HBITMAP(std::ptr::null_mut())), Icon::None));
        assert!(matches!(
            icon_of(HBITMAP(-1isize as *mut _)),
            Icon::AddOnDraws
        ));
        assert!(matches!(icon_of(HBITMAP(5 as *mut _)), Icon::None));
        assert!(matches!(
            icon_of(HBITMAP(0x1234_5678 as *mut _)),
            Icon::Bitmap(_)
        ));
    }

    #[test]
    fn sizes_follow_the_scale_and_entries_their_content() {
        let look = MenuLook {
            text_size: 13,
            row_height: 28,
            row_padding: 8,
            inset: 4,
            radius: 6,
            icon: 16,
            gap: 8,
            line_height: 9,
            min_width: 180,
            ..MenuLook::default()
        };
        let normal = Sizes::new(&look, 1.);
        assert_eq!(normal.row, 28);
        assert_eq!(normal.symbol, 12);
        let big = Sizes::new(&look, 1.5);
        assert_eq!(big.row, 42);
        assert_eq!(big.line, 14);
        // Short entries keep the narrowest width; long ones grow with their text, shortcut and
        // the arrow column.
        assert_eq!(normal.width(20, 0, false), 180);
        assert_eq!(normal.width(200, 0, false), 4 * 2 + 8 * 2 + 16 + 8 + 200);
        assert_eq!(
            normal.width(200, 60, true),
            4 * 2 + 8 * 2 + 16 + 8 + 200 + 8 * 3 + 60 + 8 + 16
        );
    }
}
