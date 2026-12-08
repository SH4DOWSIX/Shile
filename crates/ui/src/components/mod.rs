//! Shared interface controls in Shile's style. Screens build from these instead of making their
//! own copies (CLAUDE.md, "Shared things live in one place").

mod accent_swatches;
mod big_icon;
mod colour_picker;
mod drag_chip;
mod file_icon;
mod icon_button;
mod key_chip;
mod label_button;
mod menu;
mod menu_aware_tooltip;
mod section;
mod segmented;
mod tab_shape;
mod tag_dots;
mod varied_list;

pub use accent_swatches::AccentSwatches;
pub use big_icon::{BigIcon, BigIconKind};
pub use colour_picker::ColourPicker;
pub use drag_chip::DragChip;
pub use file_icon::FileIcon;
pub use icon_button::IconButton;
pub use key_chip::{key_button, key_chip};
pub use label_button::LabelButton;
pub use menu::{MenuItem, menu_heading};
pub use menu_aware_tooltip::{no_tooltip, note_menu_opened, text_tooltip};
pub use section::{section_heading, usage_bar};
pub use segmented::Segmented;
pub use tab_shape::{tab_background, tab_divider, tab_frame, tab_shape};
pub use tag_dots::{tag_dot, tag_dots};
pub use varied_list::{VariedList, varied_list};
