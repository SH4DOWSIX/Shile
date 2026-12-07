//! The command palette (Phase 2 task 11, Ctrl+Shift+P): a box near the top of the window with a
//! search field over a list of every command, the favorites and the recent folders. Typing narrows
//! the list with the same fuzzy matching as the filter box, closest matches first; ↑ / ↓ (and
//! Page Up / Page Down) move the highlight, Enter or a click chooses, Escape or a click outside
//! closes it.
//!
//! - [`commands`]: the commands and how switches are worded.
//! - [`entries`]: what is offered, gathered as it opens (with each command's shortcut).
//! - [`rows`]: what is listed for what's typed.
//!
//! The palette only reports what was chosen ([`PaletteEvent`]); the window ([`crate::shell`])
//! puts the keyboard back where it was and runs the command there, so a command does exactly
//! what its shortcut does, or goes to the folder in the side in use.

pub mod commands;
mod entries;
mod rows;

use shile_ui::metrics::dp;
use std::ops::Range;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, FocusHandle, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, Subscription, Window,
    div, prelude::FluentBuilder as _, relative,
};
use gpui_component::input::{self, Input, InputEvent, InputState};
use gpui_component::{ThemeStyled as _, h_flex, v_flex};
use shile_core::Location;
use shile_core::ranking::Candidate;
use shile_ui::icons::Icon;
use shile_ui::{ActiveColors as _, Colors, components::section_heading, metrics};

use crate::keymap::{COMMAND_PALETTE, CloseCommandPalette};
use crate::strings::palette as text;
pub use commands::Facts;
use entries::Entry;
pub use entries::Target;
use rows::{Row, Section};

/// What the palette reports.
pub enum PaletteEvent {
    /// An entry was chosen.
    Chose(Target),
    /// Closed without choosing (Escape, or a click outside).
    Dismissed,
}

/// The open palette.
pub struct CommandPalette {
    input: Entity<InputState>,
    entries: Vec<Entry>,
    /// What's listed for the text typed.
    rows: Vec<Row>,
    /// The highlighted row (always an item, when there is one).
    highlighted: Option<usize>,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<PaletteEvent> for CommandPalette {}

impl CommandPalette {
    /// A palette offering what can be done where `focus` is (the keyboard, before it opened).
    /// `shown` is the folder the side in use shows; `here` is the window's workspace.
    pub fn new(
        focus: &FocusHandle,
        shown: Option<&Location>,
        facts: &Facts,
        here: shile_core::session::WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let entries = entries::gather(focus, shown, facts, here, window, cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(text::PLACEHOLDER));
        let subscription =
            cx.subscribe_in(&input, window, |palette, input, event, _, cx| match event {
                InputEvent::Change => {
                    let query = input.read(cx).value().to_string();
                    palette.requery(&query, cx);
                }
                InputEvent::PressEnter { .. } => palette.choose_highlighted(cx),
                InputEvent::Focus | InputEvent::Blur => {}
            });
        input.update(cx, |input, cx| input.focus(window, cx));
        let mut palette = Self {
            input,
            entries,
            rows: Vec::new(),
            highlighted: None,
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        };
        palette.requery("", cx);
        palette
    }

    /// Lists what matches `query` and highlights the first match.
    fn requery(&mut self, query: &str, cx: &mut Context<Self>) {
        let searched: Vec<(Section, Candidate<'_>)> = self
            .entries
            .iter()
            .map(|entry| {
                let candidate = Candidate {
                    name: &entry.label,
                    extra: &entry.keywords,
                };
                (entry.section, candidate)
            })
            .collect();
        self.rows = rows::arrange(query, &searched);
        let first = self.item_rows().next();
        self.highlighted = first;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    /// The rows that are entries (not headings), in order.
    fn item_rows(&self) -> impl Iterator<Item = usize> + '_ {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| matches!(row, Row::Item { .. }))
            .map(|(index, _)| index)
    }

    /// Moves the highlight `by` entries (stopping at either end).
    fn move_highlight(&mut self, by: isize, cx: &mut Context<Self>) {
        let items: Vec<usize> = self.item_rows().collect();
        let Some(last) = items.len().checked_sub(1) else {
            return;
        };
        let at = self
            .highlighted
            .and_then(|row| items.iter().position(|&r| r == row))
            .unwrap_or(0);
        let to = at.saturating_add_signed(by).min(last);
        self.highlighted = items.get(to).copied();
        if let Some(row) = self.highlighted {
            // Keep a section's heading in view above its first entry.
            let first_of_section = row > 0 && matches!(self.rows[row - 1], Row::Heading(_));
            self.scroll
                .scroll_to_item(if first_of_section { row - 1 } else { row });
        }
        cx.notify();
    }

    /// How many entries fit in the list at once (for Page Up / Page Down).
    fn page(&self) -> isize {
        // A ratio of two sizes: the same at every UI scale.
        let rows = metrics::PALETTE_LIST_MAX_HEIGHT.0 / metrics::PALETTE_ROW_HEIGHT.0;
        (rows as isize - 1).max(1)
    }

    fn choose_highlighted(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.highlighted {
            self.choose_row(row, cx);
        }
    }

    fn choose_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(Row::Item { entry, .. }) = self.rows.get(row)
            && let Some(entry) = self.entries.get(*entry)
        {
            cx.emit(PaletteEvent::Chose(entry.target.clone()));
        }
    }

    fn render_row(
        &self,
        index: usize,
        row: &Row,
        c: &Colors,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (entry_index, positions) = match row {
            Row::Heading(section) => {
                let name = match section {
                    Section::Commands => text::SECTION_COMMANDS,
                    Section::Workspaces => crate::strings::workspaces::SECTION,
                    Section::Favorites => text::SECTION_FAVORITES,
                    Section::Recent => text::SECTION_RECENT,
                };
                return section_heading(name, c)
                    .h(metrics::PALETTE_HEADING_HEIGHT)
                    .flex()
                    .items_end()
                    .pb(dp(6.))
                    .px(dp(10.))
                    .into_any_element();
            }
            Row::Item { entry, positions } => (*entry, positions),
        };
        let Some(entry) = self.entries.get(entry_index) else {
            return div().into_any_element();
        };
        let highlighted = self.highlighted == Some(index);
        let label_color = if highlighted { c.selected_text } else { c.text };
        let icon_color = match (entry.section, highlighted) {
            (Section::Commands, false) => c.faint,
            (Section::Commands, true) => c.muted,
            _ => c.accent,
        };
        // A command's detail is its shortcut (mono); the others' is plain text (a path, a count).
        let is_folder = entry.section != Section::Commands;
        h_flex()
            .id(("palette-row", index))
            .h(metrics::PALETTE_ROW_HEIGHT)
            .flex_none()
            .px(dp(10.))
            .gap(dp(10.))
            .rounded(metrics::RADIUS)
            .cursor_pointer()
            .when(highlighted, |row| row.bg(c.selection))
            .when(!highlighted, |row| row.hover(|s| s.bg(c.hover)))
            .on_click(cx.listener(move |palette, _, _, cx| palette.choose_row(index, cx)))
            .child(entry.icon.render(metrics::ICON_SIZE, icon_color))
            .child(
                div()
                    .flex_none()
                    .max_w(relative(0.6))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(label_color)
                    .child(highlight(&entry.label, positions)),
            )
            .child(div().flex_1().min_w_0().flex().justify_end().when_some(
                entry.detail.clone(),
                |this, detail| {
                    this.child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .when(is_folder, |d| {
                                d.text_size(metrics::TEXT_SMALL).text_color(c.muted)
                            })
                            .when(!is_folder, |d| {
                                d.font_family(shile_ui::fonts::MONO_FAMILY)
                                    .text_size(metrics::TEXT_MONO_SMALL)
                                    .text_color(c.muted)
                            })
                            .child(detail),
                    )
                },
            ))
            .into_any_element()
    }
}

/// `label` with the matched characters (`positions`, counted in characters) in semibold.
fn highlight(label: &SharedString, positions: &[usize]) -> StyledText {
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let ranges: Vec<(Range<usize>, HighlightStyle)> = label
        .char_indices()
        .enumerate()
        .filter(|(n, _)| positions.binary_search(n).is_ok())
        .map(|(_, (byte, ch))| (byte..byte + ch.len_utf8(), bold))
        .collect();
    StyledText::new(label.clone()).with_highlights(ranges)
}

impl Render for CommandPalette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let rows: Vec<gpui::AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| self.render_row(index, row, &c, cx))
            .collect();
        let empty = rows.is_empty();
        let palette = v_flex()
            .id("command-palette")
            .key_context(COMMAND_PALETTE)
            .w(metrics::PALETTE_WIDTH)
            .max_w(relative(0.92))
            .popover_style(cx)
            .bg(c.panel)
            .rounded(metrics::RADIUS_LARGE)
            .overflow_hidden()
            .text_size(metrics::TEXT_BASE)
            // Clicks inside don't reach the backdrop (which closes the palette).
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            // The field would take these keys for itself; here they move the highlight.
            .capture_action(cx.listener(|palette, _: &input::MoveUp, _, cx| {
                palette.move_highlight(-1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|palette, _: &input::MoveDown, _, cx| {
                palette.move_highlight(1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|palette, _: &input::MovePageUp, _, cx| {
                palette.move_highlight(-palette.page(), cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|palette, _: &input::MovePageDown, _, cx| {
                palette.move_highlight(palette.page(), cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|_, _: &CloseCommandPalette, _, cx| {
                cx.emit(PaletteEvent::Dismissed);
            }))
            .child(
                h_flex()
                    .h(metrics::PALETTE_FIELD_HEIGHT)
                    .flex_none()
                    .px(dp(14.))
                    .gap(dp(10.))
                    .border_b_1()
                    .border_color(c.border)
                    .child(Icon::Search.render(dp(14.), c.muted))
                    .child(Input::new(&self.input).appearance(false).h_full()),
            )
            .child(
                div()
                    .id("command-palette-list")
                    .max_h(metrics::PALETTE_LIST_MAX_HEIGHT)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p(metrics::PALETTE_PADDING)
                    .flex()
                    .flex_col()
                    .when(empty, |list| {
                        list.child(
                            div()
                                .h(metrics::PALETTE_ROW_HEIGHT)
                                .px(dp(10.))
                                .flex()
                                .items_center()
                                .text_color(c.muted)
                                .child(text::NOTHING_FOUND),
                        )
                    })
                    .children(rows),
            );
        // The backdrop: a click anywhere outside the palette closes it.
        div()
            .id("command-palette-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(PaletteEvent::Dismissed)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|_, _, _, cx| cx.emit(PaletteEvent::Dismissed)),
            )
            .child(
                v_flex()
                    .absolute()
                    .top(metrics::TITLE_BAR_HEIGHT + metrics::PALETTE_TOP_GAP)
                    .left_0()
                    .right_0()
                    .items_center()
                    .child(palette),
            )
    }
}
