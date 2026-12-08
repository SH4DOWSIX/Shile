//! Every fixed size in the design (docs/DESIGN.md, "Layout" and "Type"): heights, widths, radii and
//! font sizes. Screens use these names instead of writing numbers, so the look changes in one place.
//!
//! **UI scale** (Phase 2 task 13c): sizes are written in *design pixels* with [`dp`], the pixels of
//! DESIGN.md at 100 %. They become rems (one rem is the base text size, [`BASE_TEXT_PX`] design
//! pixels), and the theme sets the window's rem size to the base text size times the UI scale, so
//! everything grows and shrinks together, gpui-component's own controls included. Where a size
//! must be a number of real pixels (sums, comparisons with the mouse), convert it with
//! [`to_px`] or [`Scaled`]. Hairlines (1 px borders and dividers) stay real pixels.

use gpui::{App, Pixels, Rems, Window, px};
use shile_core::row_density::RowDensity;

/// The base text size in design pixels: one rem at 100 % UI scale.
pub const BASE_TEXT_PX: f32 = 13.;

/// A size in design pixels (DESIGN.md's numbers), as rems so it follows the UI scale.
pub const fn dp(design_px: f32) -> Rems {
    Rems(design_px / BASE_TEXT_PX)
}

/// A design size in real pixels at the window's current UI scale.
pub fn to_px(size: Rems, window: &Window) -> Pixels {
    size.to_pixels(window.rem_size())
}

/// Turns design sizes into real pixels for a given rem size, for code that has no window at hand
/// (or works out many sizes at once).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scaled {
    /// Real pixels per rem.
    pub rem: Pixels,
}

impl Scaled {
    /// The scale the window is drawn at.
    pub fn of(window: &Window) -> Self {
        Self {
            rem: window.rem_size(),
        }
    }

    /// The scale every window is drawn at, from the theme (the same as [`Scaled::of`] for any
    /// window, without needing one).
    pub fn current(cx: &App) -> Self {
        Self::at(crate::theme::scale(cx).factor())
    }

    /// The scale for a UI scale factor (1.0 is 100 %).
    pub fn at(factor: f32) -> Self {
        Self {
            rem: px(BASE_TEXT_PX * factor),
        }
    }

    /// A design size in real pixels.
    pub fn px(self, size: Rems) -> Pixels {
        size.to_pixels(self.rem)
    }

    /// A number of design pixels in real pixels (for sizes kept as numbers, like column widths).
    pub fn design(self, design_px: f32) -> Pixels {
        self.rem * (design_px / BASE_TEXT_PX)
    }

    /// Real pixels back in design pixels (a dragged width, to be saved).
    pub fn to_design(self, real: Pixels) -> f32 {
        real / self.rem * BASE_TEXT_PX
    }
}

// ─── Title bar and tabs
/// Height of the title bar.
pub const TITLE_BAR_HEIGHT: Rems = dp(42.);
/// Height of a tab.
pub const TAB_HEIGHT: Rems = dp(34.);
/// Width of a tab when there is room (tabs shrink when crowded).
pub const TAB_WIDTH: Rems = dp(190.);
/// Radius of a tab's top corners.
pub const TAB_RADIUS: Rems = dp(8.);
/// Thickness of the accent bar on top of the active tab.
pub const TAB_ACCENT_BAR: Rems = dp(2.);
/// Space between tabs.
pub const TAB_GAP: Rems = dp(2.);
/// Extra space after the last pinned tab, setting the pinned group apart.
pub const TAB_PINNED_GAP: Rems = dp(4.);
/// Space before a tab's icon.
pub const TAB_PADDING_LEFT: Rems = dp(12.);
/// Space after a tab's ✕.
pub const TAB_PADDING_RIGHT: Rems = dp(6.);
/// Height of a tab that doesn't touch the toolbar (styles Floating, Tinted, Outline and Solid).
pub const TAB_FLOATING_HEIGHT: Rems = dp(30.);
/// Space between such tabs.
pub const TAB_FLOATING_GAP: Rems = dp(4.);
/// How opaque an inactive tab's background is at the setting's 100 % (at its usual 15 %: 1.2 %).
/// Any more and names wouldn't be readable enough under the mouse.
pub const TAB_INACTIVE_MOST: f32 = 0.08;
/// How much more opaque it is under the mouse.
pub const TAB_INACTIVE_HOVER: f32 = 0.018;
/// Style Underline: how far in from the tab's sides its line starts.
pub const TAB_UNDERLINE_INSET: Rems = dp(10.);
/// Style Tinted: how strong the fill is.
pub const TAB_TINT: f32 = 0.20;
/// Style Tinted: how strong the outline is.
pub const TAB_TINT_OUTLINE: f32 = 0.45;
/// Style Strip: height of the box around the tabs.
pub const TAB_STRIP_HEIGHT: Rems = dp(34.);
/// Its corners.
pub const TAB_STRIP_RADIUS: Rems = dp(9.);
/// Space between its outline and the first and last tab.
pub const TAB_STRIP_PADDING_X: Rems = dp(2.);
/// Height of a tab in it.
pub const TAB_STRIP_TAB_HEIGHT: Rems = dp(28.);
/// Corners of a tab in it.
pub const TAB_STRIP_TAB_RADIUS: Rems = dp(6.);
/// Style Slanted: how far a tab's sides lean.
pub const TAB_SLANT: Rems = dp(10.);
/// Space before a slanted tab's icon (its middle, when narrow).
pub const TAB_SLANTED_PADDING_LEFT: Rems = dp(16.);
/// Space after a slanted tab's ✕, clear of the next tab.
pub const TAB_SLANTED_PADDING_RIGHT: Rems = dp(14.);
/// The narrowest a tab gets when many are open (they shrink from `TAB_WIDTH`): its folder icon.
pub const TAB_MIN_WIDTH: Rems = dp(40.);
/// A pinned tab: its icon, then a small pin.
pub const PINNED_TAB_WIDTH: Rems = dp(52.);
/// The pin on a pinned tab.
pub const PIN_ICON_SIZE: Rems = dp(12.);
/// The title bar's `+` (new tab) button.
pub const NEW_TAB_BUTTON_SIZE: Rems = dp(28.);
/// The least empty title bar kept beside the tabs, so the window can always be dragged.
pub const TITLE_BAR_DRAG_MIN: Rems = dp(48.);
/// Width of a minimise / maximise / close button.
pub const WINDOW_BUTTON_WIDTH: Rems = dp(40.);
/// Height of a minimise / maximise / close button.
pub const WINDOW_BUTTON_HEIGHT: Rems = dp(30.);

// ─── Toolbar
/// Height of the toolbar under the tabs.
pub const TOOLBAR_HEIGHT: Rems = dp(46.);
/// Height of the strip above the list inside an archive.
pub const ARCHIVE_STRIP_HEIGHT: Rems = dp(44.);
/// Height of the strip above both lists while comparing two folders, and of its buttons.
pub const COMPARE_STRIP_HEIGHT: Rems = dp(47.);
pub const COMPARE_BUTTON_HEIGHT: Rems = dp(30.);
/// With less room than this the strip's buttons say less; with less than this its heading goes.
pub const COMPARE_ROOM_FOR_WORDS: Rems = dp(1050.);
pub const COMPARE_ROOM_FOR_HEADING: Rems = dp(680.);
/// The labels saying how an item compares, and how strong the colour behind them is.
pub const COMPARE_LABEL_HEIGHT: Rems = dp(20.);
pub const COMPARE_LABEL_TEXT: Rems = dp(11.);
pub const COMPARE_LABEL_WASH: f32 = 0.15;
/// Size of the square back / forward / up buttons.
pub const NAV_BUTTON_SIZE: Rems = dp(30.);
/// Radius of the breadcrumb and search fields.
pub const FIELD_RADIUS: Rems = dp(7.);
/// Width of the search field.
pub const SEARCH_WIDTH: Rems = dp(240.);
/// The search field while the window is split (each side has half the room).
pub const SEARCH_WIDTH_SPLIT: Rems = dp(140.);
/// The narrowest the search field gets when the toolbar is short of room.
pub const SEARCH_MIN_WIDTH: Rems = dp(96.);
/// The path field never gets narrower than this; the search field gives way first.
pub const ADDRESS_MIN_WIDTH: Rems = dp(150.);

// ─── Sidebar
/// Height of a sidebar item.
pub const SIDEBAR_ITEM_HEIGHT: Rems = dp(30.);
/// Space between the rows of the sidebar.
pub const SIDEBAR_ROW_GAP: Rems = dp(1.);
/// Height of a sidebar section's heading (it's clickable: it collapses the section).
pub const SIDEBAR_HEADING_HEIGHT: Rems = dp(24.);
/// Radius of a sidebar item's highlight.
pub const SIDEBAR_ITEM_RADIUS: Rems = dp(6.);
/// Space between a sidebar item's icon and its name.
pub const SIDEBAR_ITEM_GAP: Rems = dp(10.);
/// The column at the left of every sidebar item where a folder tree's arrow sits; items without
/// an arrow leave it empty, so all icons line up.
pub const SIDEBAR_ARROW_COLUMN: Rems = dp(16.);
/// Size of a folder tree arrow.
pub const SIDEBAR_ARROW_SIZE: Rems = dp(12.);
/// How far each level of the folder tree is indented.
pub const SIDEBAR_TREE_INDENT: Rems = dp(16.);
/// Height of a drive's usage bar.
pub const USAGE_BAR_HEIGHT: Rems = dp(4.);

// ─── File list
/// Height of the column header row.
pub const LIST_HEADER_HEIGHT: Rems = dp(32.);
/// Height of the Recycle Bin's strip above its list (Restore, Empty Recycle Bin).
pub const BIN_STRIP_HEIGHT: Rems = dp(38.);
/// Height of the buttons in that strip.
pub const BIN_STRIP_BUTTON_HEIGHT: Rems = dp(26.);
/// Height of a file row (the Standard row density; the Home page's recent files use it too).
pub const ROW_HEIGHT: Rems = dp(32.);
/// Height of a file row at Compact row density.
pub const ROW_HEIGHT_COMPACT: Rems = dp(26.);
/// Height of a file row at Comfortable row density.
pub const ROW_HEIGHT_COMFORTABLE: Rems = dp(40.);

/// Height of a file row at a row density.
pub fn row_height(density: RowDensity) -> Rems {
    match density {
        RowDensity::Compact => ROW_HEIGHT_COMPACT,
        RowDensity::Standard => ROW_HEIGHT,
        RowDensity::Comfortable => ROW_HEIGHT_COMFORTABLE,
    }
}
/// Space at the left and right of each row.
pub const ROW_PADDING_X: Rems = dp(16.);
/// Empty space right of the file list's last column, belonging to no row, so the folder's own
/// right-click menu can always be reached (owner, 2026-12-04).
pub const LIST_SPARE_RIGHT: Rems = dp(64.);
/// With "Expand folders in the list" on (Phase 4 task 9): the column before every row's icon
/// where a folder's arrow sits (empty for files, so all icons line up), as in the sidebar's tree.
pub const LIST_ARROW_COLUMN: Rems = dp(16.);
/// Size of a folder's arrow in the list.
pub const LIST_ARROW_SIZE: Rems = dp(12.);
/// How far each level inside an opened folder is indented in the list.
pub const LIST_TREE_INDENT: Rems = dp(16.);
/// Empty rows' worth of space after the file list's last item, seen once scrolled to the end, so
/// a full folder still has empty space to right-click (owner, 2026-12-04).
pub const LIST_SPARE_ROWS: usize = 3;
// ─── Settings page (Phase 6 task 5, owner's pick N2)
/// Width of the category list.
pub const SETTINGS_NAV_WIDTH: Rems = dp(212.);
/// The category list as icons only, on a narrow page.
pub const SETTINGS_NAV_NARROW_WIDTH: Rems = dp(52.);
/// Padding beside the category list, and beside a category.
pub const SETTINGS_NAV_PADDING: Rems = dp(10.);
/// Height of a category.
pub const SETTINGS_CATEGORY_HEIGHT: Rems = dp(32.);
/// Height of the search box.
pub const SETTINGS_SEARCH_HEIGHT: Rems = dp(32.);
/// The dot on a category with something changed.
pub const SETTINGS_CHANGED_DOT: Rems = dp(6.);
/// A page narrower than this shows its categories as icons only.
pub const SETTINGS_NARROW: Rems = dp(620.);
/// A page narrower than this leaves the picture out.
pub const SETTINGS_PICTURE_FROM: Rems = dp(900.);
/// The widest the cards get, the padding around them included.
pub const SETTINGS_COLUMN_MAX_WIDTH: Rems = dp(760.);
/// Padding around the cards.
pub const SETTINGS_PAGE_PADDING: Rems = dp(20.);
/// Height of the title line.
pub const SETTINGS_TITLE_HEIGHT: Rems = dp(30.);
/// The title.
pub const SETTINGS_TITLE_TEXT: Rems = dp(20.);
/// Space between cards, and under the title.
pub const SETTINGS_GROUP_GAP: Rems = dp(18.);
/// Height of a card's heading.
pub const SETTINGS_HEADING_HEIGHT: Rems = dp(18.);
/// Space at a heading's sides.
pub const SETTINGS_HEADING_PADDING_X: Rems = dp(2.);
/// Space between a heading and its card.
pub const SETTINGS_HEADING_GAP: Rems = dp(8.);
/// A card's corners.
pub const SETTINGS_CARD_RADIUS: Rems = dp(10.);
/// Padding at the sides of a row.
pub const SETTINGS_ROW_PADDING_X: Rems = dp(14.);
/// Padding above and below a row.
pub const SETTINGS_ROW_PADDING_Y: Rems = dp(10.);
/// The least height of a row's contents.
pub const SETTINGS_ROW_MIN_HEIGHT: Rems = dp(30.);
/// Space between a row's name and its control.
pub const SETTINGS_ROW_GAP: Rems = dp(16.);
/// Space between a row's lines, when its control is under its name.
pub const SETTINGS_ROW_INNER_GAP: Rems = dp(8.);
/// A name never gets narrower than this: its control drops below first.
pub const SETTINGS_NAME_MIN_WIDTH: Rems = dp(170.);
/// Space between small things side by side: a name and its key, buttons.
pub const SETTINGS_KEY_GAP: Rems = dp(8.);
/// Padding at the sides of a button in a row.
pub const SETTINGS_BUTTON_PADDING_X: Rems = dp(12.);
/// Space above the line about a setting.
pub const SETTINGS_ABOUT_GAP: Rems = dp(2.);
/// Line height of that line.
pub const SETTINGS_ABOUT_LINE: Rems = dp(17.);
/// The buttons of the reset and move arrows.
pub const SETTINGS_RESET_SIZE: Rems = dp(26.);
/// The reset arrow itself.
pub const SETTINGS_RESET_ICON: Rems = dp(14.);
/// Space between theme tiles.
pub const SETTINGS_TILE_GAP: Rems = dp(10.);
/// A tile's corners.
pub const SETTINGS_TILE_RADIUS: Rems = dp(9.);
/// The corners of a tile's picture, inside its outline.
pub const SETTINGS_TILE_INNER_RADIUS: Rems = dp(7.);
/// Height of a tile's picture.
pub const SETTINGS_TILE_PICTURE_HEIGHT: Rems = dp(66.);
/// Padding in a tile's picture.
pub const SETTINGS_TILE_PADDING: Rems = dp(10.);
/// Thickness of the lines in it.
pub const SETTINGS_TILE_LINE: Rems = dp(4.);
/// Space between them.
pub const SETTINGS_TILE_LINE_GAP: Rems = dp(6.);
/// Padding at the sides of a tile's name.
pub const SETTINGS_TILE_NAME_PADDING_X: Rems = dp(10.);
/// Padding above and below a tile's name.
pub const SETTINGS_TILE_NAME_PADDING_Y: Rems = dp(6.);
/// Width of a tab style's tile; the tiles wrap.
pub const SETTINGS_TAB_TILE_WIDTH: Rems = dp(130.);
/// Height of the title bar in it.
pub const SETTINGS_TAB_TILE_BAR_HEIGHT: Rems = dp(32.);
/// Height of the strip of toolbar under that.
pub const SETTINGS_TAB_TILE_TOOLBAR_HEIGHT: Rems = dp(10.);
/// Width of each tab in it.
pub const SETTINGS_TAB_TILE_TAB_WIDTH: Rems = dp(50.);
/// Length of a slider in a row.
pub const SETTINGS_SLIDER_WIDTH: Rems = dp(160.);
/// Width of its value after it, so the slider stays put.
pub const SETTINGS_SLIDER_VALUE_WIDTH: Rems = dp(44.);
/// Width of the panel with the picture.
pub const SETTINGS_PICTURE_WIDTH: Rems = dp(296.);
/// Its padding at the sides.
pub const SETTINGS_PICTURE_PADDING_X: Rems = dp(16.);
/// The picture's corners.
pub const SETTINGS_PICTURE_RADIUS: Rems = dp(9.);
/// Height of the picture's title bar.
pub const SETTINGS_PICTURE_BAR_HEIGHT: Rems = dp(26.);
/// Width of each of its tabs.
pub const SETTINGS_PICTURE_TAB_WIDTH: Rems = dp(96.);
/// Padding at the sides of the picture's rows.
pub const SETTINGS_PICTURE_ROW_PADDING_X: Rems = dp(12.);
/// Space between a section's rows in the picture.
pub const SETTINGS_PICTURE_SECTION_GAP: Rems = dp(4.);
/// Height of a section's row in the picture.
pub const SETTINGS_PICTURE_PLACE_HEIGHT: Rems = dp(24.);
// ─── The column view (Phase 4 task 10)
/// Width of each column, the folder shown's included.
pub const COLUMN_WIDTH: Rems = dp(260.);
/// Space at the left and right of a column's rows.
pub const COLUMN_ROW_PADDING_X: Rems = dp(10.);
/// Gap between a row's icon and its name, and before a folder's arrow.
pub const COLUMN_ROW_GAP: Rems = dp(8.);
/// Size of the arrow at the right of a folder's row.
pub const COLUMN_ARROW_SIZE: Rems = dp(12.);
// ─── The icons view's cards (Phase 4 task 2, owner's mockup G3). Plain numbers (pixels at
// 100 %), since the grid's arithmetic needs them as numbers too; `dp()` them to draw.
/// Space inside a card around its picture and text (the bottom gets one more).
pub const CARD_PADDING: f32 = 8.;
/// Space between cards, across and down; also above the first line.
pub const CARD_GAP: f32 = 12.;
/// Space between the grid's left edge and the first card (the rows' own side padding).
pub const GRID_INSET: f32 = 16.;
/// A group heading's line in the icons view (Phase 4 task 8b): the gap above, as above a line of
/// cards, then the heading itself, the details list's row height.
pub const GRID_HEADING_HEIGHT: f32 = CARD_GAP + GRID_HEADING_ROW;
/// The heading itself, inside its line.
pub const GRID_HEADING_ROW: f32 = 32.;
/// The picture area's height as a share of its width.
pub const CARD_PICTURE_RATIO: f32 = 0.75;
/// How much of the picture area's height a big icon (folder, file type) takes.
pub const CARD_ICON_SHARE: f32 = 0.8;
/// Space above the name, its line, space above the details line, and that line.
pub const CARD_NAME_TOP: f32 = 5.;
pub const CARD_NAME_LINE: f32 = 16.;
pub const CARD_DETAIL_TOP: f32 = 3.;
pub const CARD_DETAIL_LINE: f32 = 14.;
/// A card's corners, and its picture area's.
pub const CARD_RADIUS: Rems = dp(8.);
pub const CARD_PICTURE_RADIUS: Rems = dp(5.);
/// The name under a card's picture.
pub const CARD_NAME_TEXT: Rems = dp(12.5);
/// The status bar's picture-size slider.
pub const SIZE_SLIDER_WIDTH: Rems = dp(120.);
/// The size's name beside it ("Medium").
pub const SIZE_NAME_WIDTH: Rems = dp(76.);
/// How opaque a hidden item's row is (faded, as in Explorer).
pub const HIDDEN_OPACITY: f32 = 0.6;
/// How opaque a row is while its item is cut to the clipboard (fainter than hidden items).
pub const CUT_OPACITY: f32 = 0.45;
/// How opaque a search result under "Similar results" is (DESIGN.md "Search").
pub const SIMILAR_OPACITY: f32 = 0.86;
/// The search box's reach tag (DESIGN.md "Search"): its text and padding.
pub const REACH_TAG_TEXT: Rems = dp(11.);
pub const REACH_TAG_PADDING_X: Rems = dp(6.);
pub const REACH_TAG_PADDING_Y: Rems = dp(2.);
pub const REACH_TAG_RADIUS: Rems = dp(4.);
/// The height of every row while a search inside files shows its results: room for the line found
/// under the name.
pub const SNIPPET_ROW_HEIGHT: Rems = dp(48.);
/// The line found under a result's name.
pub const SNIPPET_TEXT: Rems = dp(11.);
/// How far the line found starts from the icon's left edge: under the name.
pub const SNIPPET_INDENT: Rems = dp(26.);
/// The panel under the search box (DESIGN.md "Search"): its width, its gap under the toolbar's
/// field (4 px under the toolbar), and its reach rows' text (name, and the line under it).
pub const SEARCH_PANEL_WIDTH: Rems = dp(400.);
pub const SEARCH_PANEL_GAP: Rems = dp(12.); // the field sits 8 px above the toolbar's edge, +4
pub const SEARCH_PANEL_LINE_TEXT: Rems = dp(11.5);
/// The panel's filter buttons (pills): height, side padding and text, and the 40 px column
/// naming each row.
pub const SEARCH_PILL_HEIGHT: Rems = dp(24.);
pub const SEARCH_PILL_PADDING_X: Rems = dp(10.);
pub const SEARCH_PILL_TEXT: Rems = dp(12.);
pub const SEARCH_FILTER_LABEL_WIDTH: Rems = dp(40.);
/// Size of a file or folder icon.
pub const ICON_SIZE: Rems = dp(16.);
/// Size of the eject icon beside a drive in the sidebar (a little smaller than the drive's own).
pub const EJECT_ICON_SIZE: Rems = dp(14.);
/// How far text beside an icon moves down so the two look centred. Inter's letters sit about
/// 1 px above the middle of their line (measured on screen), so without this the text looks
/// higher than the icon next to it.
pub const TEXT_BESIDE_ICON_NUDGE: Rems = dp(1.);
/// The same for the sidebar, whose line icons fill more of their box than file icons do, so its
/// text needs a little more to look centred (measured on screen). Text lands on whole pixels, so
/// half-pixel values have no effect.
pub const SIDEBAR_TEXT_NUDGE: Rems = dp(2.);

// ─── Preview pane and status bar
/// Padding inside the preview pane.
pub const PREVIEW_PADDING: Rems = dp(18.);
/// Radius of the preview box.
pub const PREVIEW_BOX_RADIUS: Rems = dp(8.);
/// Height of the preview box.
pub const PREVIEW_BOX_HEIGHT: Rems = dp(150.);
/// Size of the big icon in the preview box.
pub const PREVIEW_ICON_SIZE: Rems = dp(56.);
/// Width of the labels beside the preview pane's details.
pub const PREVIEW_LABEL_WIDTH: Rems = dp(82.);
/// Width of what the preview box shows (the pane less its padding), in design pixels.
pub const PREVIEW_INNER_WIDTH_DP: f32 = 290. - 2. * 18.;
/// The tallest a picture in the preview box is drawn (it fits its width up to this).
pub const PREVIEW_PICTURE_MAX_HEIGHT: Rems = dp(340.);
/// Padding around a picture in the preview box.
pub const PREVIEW_PICTURE_PADDING: Rems = dp(8.);
/// The shortest a text or Markdown preview box gets (it otherwise fills the pane's free height).
pub const PREVIEW_TEXT_MIN_HEIGHT: Rems = dp(220.);
/// Padding inside a text or Markdown preview box.
pub const PREVIEW_TEXT_PADDING: Rems = dp(10.);
/// Height of one line of a text preview.
pub const PREVIEW_CODE_LINE_HEIGHT: Rems = dp(17.);
/// An archive's contents in the preview box: a line's height, the space between its parts, and how far
/// each folder moves its items in.
pub const PREVIEW_ARCHIVE_LINE_HEIGHT: Rems = dp(22.);
pub const PREVIEW_ARCHIVE_GAP: Rems = dp(8.);
pub const PREVIEW_ARCHIVE_INDENT: Rems = dp(14.);
/// Height of the status bar.
pub const STATUS_BAR_HEIGHT: Rems = dp(28.);
/// Buttons in the status bar's corner (split view, settings).
pub const STATUS_BUTTON_HEIGHT: Rems = dp(22.);

// ─── Split view (Phase 2 task 5)

/// The row of tabs above the bottom side of a top / bottom split (the tabs sit on its lower edge,
/// like the title bar's).
pub const SIDE_TAB_ROW_HEIGHT: Rems = dp(38.);
/// The narrowest a side can be dragged in a left | right split.
pub const SPLIT_MIN_SIDE_WIDTH: Rems = dp(400.);
/// The shortest a side can be dragged in a top / bottom split.
pub const SPLIT_MIN_SIDE_HEIGHT: Rems = dp(180.);
/// How far either side of the 1 px divider line the mouse can grab it.
pub const DIVIDER_GRAB: Rems = dp(3.);
/// The grip drawn on the divider's middle: its length and thickness.
pub const DIVIDER_GRIP_LENGTH: Rems = dp(36.);
pub const DIVIDER_GRIP_THICKNESS: Rems = dp(5.);
/// How visible the side not in use is (the other one is fully visible).
pub const SIDE_NOT_IN_USE_OPACITY: f32 = 0.62;

// ─── Home page (Phase 2 task 8)

/// Space around the Home page's content.
pub const HOME_PADDING_X: Rems = dp(28.);
pub const HOME_PADDING_Y: Rems = dp(22.);
/// Space between the Home page's sections.
pub const HOME_SECTION_GAP: Rems = dp(26.);
/// Space between a section's heading and what's under it.
pub const HOME_HEADING_GAP: Rems = dp(10.);
/// A favorite's tile: two lines (name, path) beside its icon.
pub const HOME_TILE_WIDTH: Rems = dp(210.);
pub const HOME_TILE_HEIGHT: Rems = dp(54.);
/// A drive's tile: its name and free space over a usage bar.
pub const HOME_DRIVE_TILE_WIDTH: Rems = dp(250.);
/// Space between tiles.
pub const HOME_TILE_GAP: Rems = dp(8.);
/// The icon on a tile.
pub const HOME_TILE_ICON: Rems = dp(20.);
/// The widest the list of recent files grows (wider screens leave space on the right).
pub const HOME_RECENT_MAX_WIDTH: Rems = dp(1100.);
/// The recent files' columns: the name (the folder takes the rest) and when it was opened.
pub const HOME_RECENT_NAME_WIDTH: Rems = dp(300.);
pub const HOME_RECENT_TIME_WIDTH: Rems = dp(140.);

// ─── Command palette (Ctrl+Shift+P)
/// Its width (never wider than the window allows).
pub const PALETTE_WIDTH: Rems = dp(580.);
/// Its gap below the title bar.
pub const PALETTE_TOP_GAP: Rems = dp(8.);
/// Height of its search field.
pub const PALETTE_FIELD_HEIGHT: Rems = dp(42.);
/// Height of a command or folder row.
pub const PALETTE_ROW_HEIGHT: Rems = dp(32.);
/// Height of a section heading's row.
pub const PALETTE_HEADING_HEIGHT: Rems = dp(28.);
/// The list's tallest; past that it scrolls.
pub const PALETTE_LIST_MAX_HEIGHT: Rems = dp(420.);
/// Space around the list's rows.
pub const PALETTE_PADDING: Rems = dp(6.);

// ─── Focus
/// Thickness of a focus ring.
pub const FOCUS_RING_WIDTH: Rems = dp(2.);
/// Gap between a control and its focus ring.
pub const FOCUS_RING_OFFSET: Rems = dp(2.);

// ─── Type
/// Base UI text size.
pub const TEXT_BASE: Rems = dp(13.);
/// Uppercase section headings and column headers.
pub const TEXT_HEADING: Rems = dp(11.);
/// Title in the preview pane.
pub const TEXT_PREVIEW_TITLE: Rems = dp(15.);
/// Small notes, such as the sidebar's "Looking for computers…".
pub const TEXT_SMALL: Rems = dp(12.);
/// Sizes and numbers in the file list.
pub const TEXT_MONO: Rems = dp(12.);
/// Small mono text (free space in the status bar and sidebar).
pub const TEXT_MONO_SMALL: Rems = dp(11.);
/// Letter spacing of uppercase headings, as a fraction of the font size (0.08em).
pub const HEADING_LETTER_SPACING_EM: f32 = 0.08;

// ─── General
/// Radius of ordinary controls (buttons, menu items).
pub const RADIUS: Rems = dp(6.);

// ─── Names typed in place (rename fields)
/// Height of the box around a name being typed in the file list: slim and the same at every row
/// density (it fits inside a Compact row), so only the text moves into edit mode.
pub const NAME_FIELD_HEIGHT: Rems = dp(22.);
/// Space between a name field's border and its text. In the file list the field is pulled left
/// by this (plus the 1 px border) so the text stays exactly where the name was.
pub const NAME_FIELD_INSET: Rems = dp(4.);
/// Radius of large surfaces (dialogs, popovers).
pub const RADIUS_LARGE: Rems = dp(8.);

// ─── Motion
/// Duration of hover, tab, popover and theme transitions, in milliseconds (120–180 ms ease-out).
pub const MOTION_MS: u64 = 150;

// ─── Dialogs (the "delete for good?" question, DESIGN.md)
/// A question's width.
pub const DIALOG_WIDTH: Rems = dp(480.);
/// Space inside a question's box, and above its buttons.
pub const DIALOG_PADDING: Rems = dp(20.);
/// Space between the title and the list, and above the warning sentence.
pub const DIALOG_SECTION_GAP: Rems = dp(12.);
/// Space between the warning sign and the title.
pub const DIALOG_ICON_GAP: Rems = dp(12.);
/// Space between buttons, and above the line under the list.
pub const DIALOG_GAP: Rems = dp(8.);
/// Space at the left and right of the list's rows, and between a row's icon and name.
pub const DIALOG_LIST_PADDING_X: Rems = dp(10.);
/// Space above and below the list's rows.
pub const DIALOG_LIST_PADDING_Y: Rems = dp(4.);
/// The line under the list sits this far in, to line up with the box's rounded corner.
pub const DIALOG_SUMMARY_INSET: Rems = dp(2.);
/// The warning sign beside the title.
pub const DIALOG_ICON_SIZE: Rems = dp(20.);
/// A row of the item list.
pub const DIALOG_LIST_ROW_HEIGHT: Rems = dp(28.);
/// The most items the list shows before "and N more".
pub const DIALOG_LIST_MAX_ROWS: usize = 5;
/// A button's height.
pub const DIALOG_BUTTON_HEIGHT: Rems = dp(32.);
/// The "name already exists" question's width (it holds a table of clashes).
pub const DIALOG_WIDE_WIDTH: Rems = dp(720.);

// Custom accent colour card (DESIGN.md "Custom accent colour").
/// The card's width.
pub const COLOUR_CARD_WIDTH: Rems = dp(340.);
/// The saturation / brightness square's height (it spans the card's width).
pub const COLOUR_SQUARE_HEIGHT: Rems = dp(190.);
/// The hue bar's height.
pub const COLOUR_HUE_HEIGHT: Rems = dp(14.);
/// The round markers on the square and the bar.
pub const COLOUR_MARKER: Rems = dp(16.);
/// The hex field's width.
pub const COLOUR_HEX_WIDTH: Rems = dp(110.);
/// The before / after preview's height.
pub const COLOUR_PREVIEW_HEIGHT: Rems = dp(30.);
/// That question's list scrolls past this height.
pub const CLASH_LIST_MAX_HEIGHT: Rems = dp(300.);
/// A clash's row (two lines of details).
pub const CLASH_ROW_HEIGHT: Rems = dp(44.);
/// The list's heading row.
pub const CLASH_HEADING_HEIGHT: Rems = dp(30.);
/// The "Already there" and "Pasting" columns.
pub const CLASH_SIDE_WIDTH: Rems = dp(150.);
/// The choice column (the segmented switch, right-aligned).
pub const CLASH_CHOICE_WIDTH: Rems = dp(220.);
/// A row's note starts under the name (row padding, icon and gap).
pub const CLASH_NOTE_INSET: Rems = dp(36.);
/// A small tag beside a size or date ("Newer").
pub const TAG_PADDING_X: Rems = dp(5.);
pub const TAG_RADIUS: Rems = dp(4.);

// ─── Segmented switch (`components::Segmented`)
/// One choice's height.
pub const SEGMENT_HEIGHT: Rems = dp(24.);
/// Space at the left and right of a choice's label.
pub const SEGMENT_PADDING_X: Rems = dp(9.);
/// A choice's corners.
pub const SEGMENT_RADIUS: Rems = dp(5.);
/// Space between choices, and around them inside the box.
pub const SEGMENT_GAP: Rems = dp(2.);
/// The box's corners.
pub const SEGMENTED_RADIUS: Rems = dp(7.);

// ─── Menus opened at a spot (the right-drag menu)
/// The least space kept between such a menu and the window's edges.
pub const MENU_EDGE_MARGIN: Rems = dp(8.);

// ─── Operations panel (cards in the window's corner, design O2)
/// A card's width.
pub const OPS_CARD_WIDTH: Rems = dp(370.);
/// Space between the cards and the window's right edge, and above the status bar.
pub const OPS_MARGIN: Rems = dp(14.);
/// Space between cards.
pub const OPS_CARD_GAP: Rems = dp(8.);
/// Space between the parts of a card.
pub const OPS_CARD_GAP_INSIDE: Rems = dp(10.);
/// A card's corner radius.
pub const OPS_CARD_RADIUS: Rems = dp(10.);
/// Space inside a card, left and right.
pub const OPS_CARD_PADDING_X: Rems = dp(14.);
/// Space inside a card, top and bottom.
pub const OPS_CARD_PADDING_Y: Rems = dp(12.);
/// The icon beside an operation's title.
pub const OPS_ICON_SIZE: Rems = dp(14.);
/// Space between that icon and the title.
pub const OPS_ICON_GAP: Rems = dp(8.);
/// Lines under a title start under its text (icon and gap).
pub const OPS_TEXT_INSET: Rems = dp(22.);
/// The small progress bar in the status bar's button.
pub const OPS_SUMMARY_BAR_WIDTH: Rems = dp(60.);

// ─── Quick Look (a card over the window, design Q1)
/// The card's share of the window's width and height.
pub const QUICK_LOOK_WIDTH_SHARE: f32 = 0.8;
pub const QUICK_LOOK_HEIGHT_SHARE: f32 = 0.84;
/// The card's smallest and largest size (a small window: it shrinks to fit inside the window).
pub const QUICK_LOOK_MIN_WIDTH: Rems = dp(480.);
pub const QUICK_LOOK_MAX_WIDTH: Rems = dp(1600.);
pub const QUICK_LOOK_MIN_HEIGHT: Rems = dp(340.);
/// Space kept between the card and the window's edges.
pub const QUICK_LOOK_EDGE: Rems = dp(16.);
/// The strip at the top (name, position, Open, close) and at the bottom (facts, keys).
pub const QUICK_LOOK_HEADER_HEIGHT: Rems = dp(48.);
pub const QUICK_LOOK_FOOTER_HEIGHT: Rems = dp(40.);
/// Space at the strips' left and right.
pub const QUICK_LOOK_STRIP_PADDING: Rems = dp(16.);
/// The space at each side of the item, where the arrows sit (never over the item, so a live
/// previewer is never covered).
pub const QUICK_LOOK_GUTTER: Rems = dp(64.);
/// Space above and below the item.
pub const QUICK_LOOK_STAGE_PADDING_Y: Rems = dp(16.);
/// The round arrow buttons.
pub const QUICK_LOOK_ARROW_SIZE: Rems = dp(40.);
pub const QUICK_LOOK_ARROW_ICON: Rems = dp(18.);
/// The big icon of items without a picture.
pub const QUICK_LOOK_ICON_SIZE: Rems = dp(112.);
/// The card's corners.
pub const QUICK_LOOK_RADIUS: Rems = dp(12.);

// ─── Properties (a card over the window, design P1)
/// The card's width and largest height (a small window: it shrinks to fit inside the window,
/// keeping [`QUICK_LOOK_EDGE`] clear).
pub const PROPERTIES_WIDTH: Rems = dp(740.);
pub const PROPERTIES_HEIGHT: Rems = dp(570.);
/// The strip at the top (title, close) and at the bottom (Windows' Properties, keys, Close).
pub const PROPERTIES_HEADER_HEIGHT: Rems = dp(44.);
pub const PROPERTIES_FOOTER_HEIGHT: Rems = dp(52.);
/// Space inside the two columns and at the strips' sides.
pub const PROPERTIES_PADDING: Rems = dp(18.);
/// The right-hand column (where the space goes, the fingerprint).
pub const PROPERTIES_SIDE_WIDTH: Rems = dp(300.);
/// The facts' labels ("Size on disk").
pub const PROPERTIES_LABEL_WIDTH: Rems = dp(104.);
/// The item's icon beside its name.
pub const PROPERTIES_ICON_SIZE: Rems = dp(40.);
/// Space above and below a fact's line.
pub const PROPERTIES_ROW_PADDING_Y: Rems = dp(3.);
/// The lines between groups of facts: the space above and below them.
pub const PROPERTIES_DIVIDER_GAP: Rems = dp(12.);
/// Space between the rows of "where the space goes".
pub const PROPERTIES_SPACE_ROW_GAP: Rems = dp(8.);
/// How many of the biggest folders inside get a row of their own (the rest share one).
pub const PROPERTIES_SPACE_ROWS: usize = 6;
/// The small buttons (Work it out, Unblock).
pub const PROPERTIES_SMALL_BUTTON_HEIGHT: Rems = dp(26.);
/// The "downloaded from the internet" box under the item's name: space above it, inside it
/// (sides, top and bottom), between its icon and words, and between its words and Unblock.
pub const PROPERTIES_NOTE_MARGIN_TOP: Rems = dp(14.);
pub const PROPERTIES_NOTE_PADDING_X: Rems = dp(12.);
pub const PROPERTIES_NOTE_PADDING_Y: Rems = dp(10.);
pub const PROPERTIES_NOTE_GAP: Rems = dp(10.);
pub const PROPERTIES_NOTE_INNER_GAP: Rems = dp(8.);
/// The "Unblocked" line's tick.
pub const PROPERTIES_TICK_ICON_SIZE: Rems = dp(14.);
/// Space between the Read-only and Hidden ticks (and the other attributes after them).
pub const PROPERTIES_TICK_GAP: Rems = dp(14.);
/// The Attributes row's height (the ticks need a little more than a fact's line).
pub const PROPERTIES_TICK_ROW_HEIGHT: Rems = dp(26.);

// ─── Batch rename (its strips, corners and edge are the Properties card's)
/// The card's size (smaller in a small window, keeping [`QUICK_LOOK_EDGE`] clear).
pub const BATCH_RENAME_WIDTH: Rems = dp(900.);
pub const BATCH_RENAME_HEIGHT: Rems = dp(560.);
/// The choices' column.
pub const BATCH_RENAME_SIDE_WIDTH: Rems = dp(290.);
pub const BATCH_RENAME_LABEL_WIDTH: Rems = dp(62.);
pub const BATCH_RENAME_START_WIDTH: Rems = dp(52.);
pub const BATCH_RENAME_DIGITS_WIDTH: Rems = dp(44.);
pub const BATCH_RENAME_ARROW_SIZE: Rems = dp(12.);

// ─── Making an archive (the same)
/// The card's size, and its choices' column.
pub const COMPRESS_WIDTH: Rems = dp(760.);
pub const COMPRESS_HEIGHT: Rems = dp(440.);
pub const COMPRESS_SIDE_WIDTH: Rems = dp(310.);

// ─── Cards with choices at the left and a list at the right (the two above)
/// The choices' padding above and below, and the gaps between and inside sections.
pub const CARD_SIDE_PADDING_Y: Rems = dp(16.);
pub const CARD_SECTION_GAP: Rems = dp(15.);
pub const CARD_INNER_GAP: Rems = dp(7.);
/// Fields and drop-downs.
pub const CARD_FIELD_HEIGHT: Rems = dp(28.);
pub const CARD_FIELD_RADIUS: Rems = dp(6.);
/// Beside a field (to its label) and inside it.
pub const CARD_FIELD_GAP: Rems = dp(8.);
/// A row of the list (and its headings).
pub const CARD_ROW_HEIGHT: Rems = dp(32.);
pub const CARD_ROW_PADDING_X: Rems = dp(16.);
pub const CARD_ROW_GAP: Rems = dp(10.);

// Cloud folders
/// The sign at the end of a name, and the gap before it.
pub const CLOUD_SIGN_SIZE: Rems = dp(14.);
pub const CLOUD_SIGN_GAP: Rems = dp(8.);

// Colour tags
/// A tag's dot after a name, and between two of them.
pub const TAG_DOT_SIZE: Rems = dp(9.);
pub const TAG_DOT_GAP: Rems = dp(6.);
/// A tag's dot in a list of tags (the sidebar, menus).
pub const TAG_LIST_DOT_SIZE: Rems = dp(11.);

// The collection tray
/// The mark after a gathered item's name.
pub const TRAY_MARK_SIZE: Rems = dp(14.);
/// The shelf's padding (the second also between its heading and its items).
pub const TRAY_PADDING_X: Rems = dp(16.);
pub const TRAY_PADDING_Y: Rems = dp(10.);
/// Its heading's room before the buttons go on a line of their own.
pub const TRAY_HEADING_MIN_WIDTH: Rems = dp(130.);
pub const TRAY_BUTTON_HEIGHT: Rems = dp(30.);
/// A gathered item, and between two of them.
pub const TRAY_CHIP_HEIGHT: Rems = dp(30.);
pub const TRAY_CHIP_MAX_WIDTH: Rems = dp(240.);
pub const TRAY_CHIP_GAP: Rems = dp(6.);
/// Its X.
pub const TRAY_TAKE_OUT_SIZE: Rems = dp(24.);
/// Two lines of items; more scroll.
pub const TRAY_ITEMS_MAX_HEIGHT: Rems = dp(66.);
/// The whole shelf with two lines of items (its heading on one line).
pub const TRAY_MAX_HEIGHT: Rems = dp(127.);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn design_sizes_follow_the_scale() {
        let close = |a: Pixels, b: f32| (f32::from(a) - b).abs() < 1e-3;
        let normal = Scaled::at(1.0);
        let big = Scaled::at(1.5);
        assert!(close(normal.px(TITLE_BAR_HEIGHT), 42.));
        assert!(close(big.px(TITLE_BAR_HEIGHT), 63.));
        assert!(close(normal.px(TEXT_BASE), 13.));
        assert!(close(big.design(200.), 300.));
        assert!((big.to_design(px(300.)) - 200.).abs() < 1e-3);
    }
}
