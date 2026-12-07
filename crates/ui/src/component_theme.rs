//! Dresses gpui-component's ready-made controls (tables, inputs, menus, scrollbars, buttons) in
//! Shile's colours, fonts and radii, so borrowed controls match our own drawing.
//!
//! The only code that knows gpui-component's colour names. It maps our design tokens onto them.

use gpui::{App, Hsla};
use gpui_component::{Theme as ComponentTheme, ThemeMode};
use shile_core::Brightness;

use crate::{fonts, metrics, theme::Colors};

/// Re-themes gpui-component for a brightness, set of colours and UI scale factor (1.0 is 100 %),
/// then redraws every window. The base text size becomes every window's rem size, so the scale
/// reaches every size written in rems (ours and gpui-component's).
pub(crate) fn apply(brightness: Brightness, c: &Colors, scale: f32, cx: &mut App) {
    let mode = if brightness.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    // Switching mode loads gpui-component's own palette for it; ours goes on top in a second step,
    // as gpui-component asks.
    ComponentTheme::change(mode, None, cx);
    let c = *c;
    ComponentTheme::update(cx, move |t| {
        t.font_family = fonts::UI_FAMILY.into();
        let sized = metrics::Scaled::at(scale);
        t.font_size = sized.px(metrics::TEXT_BASE);
        t.mono_font_family = fonts::MONO_FAMILY.into();
        t.mono_font_size = sized.px(metrics::TEXT_MONO);
        t.radius = sized.px(metrics::RADIUS);
        t.radius_lg = sized.px(metrics::RADIUS_LARGE);

        let clear = transparent(c.bg);
        let hover_on_surface = c.hover;

        // Base surfaces and text
        // Painted under the whole window: nothing over the Mica backdrop.
        t.background = c.window_base;
        t.foreground = c.text;
        t.border = c.border;
        // The outline of controls: stronger than a divider, or an empty tick box can't be seen.
        t.input = c.chip;
        t.caret = c.text;
        t.ring = c.accent;
        t.selection = with_alpha(c.accent, 0.30);
        t.muted = c.panel;
        t.muted_foreground = c.muted;
        t.popover = c.panel;
        t.popover_foreground = c.text;
        t.accent = hover_on_surface;
        t.accent_foreground = c.text;
        t.overlay = with_alpha(c.chrome, 0.5);
        t.drag_border = c.accent;
        t.drop_target = c.accent_fill;
        t.link = c.accent;
        t.link_hover = c.accent;
        t.link_active = c.accent;
        t.skeleton = c.panel;
        t.window_border = c.frame;

        // Buttons: primary is the solid accent; secondary sits on `panel`.
        t.primary = c.accent;
        t.primary_hover = c.accent;
        t.primary_active = c.accent;
        t.primary_foreground = c.on_accent;
        t.button_primary = c.accent;
        t.button_primary_hover = c.accent;
        t.button_primary_active = c.accent;
        t.button_primary_foreground = c.on_accent;
        // Danger: "Delete permanently".
        t.danger = c.danger;
        t.danger_hover = c.danger_hover;
        t.danger_active = c.danger_hover;
        t.danger_foreground = c.on_danger;
        t.button_danger = c.danger;
        t.button_danger_hover = c.danger_hover;
        t.button_danger_active = c.danger_hover;
        t.button_danger_foreground = c.on_danger;
        t.secondary = c.panel;
        t.secondary_hover = c.raised;
        t.secondary_active = c.raised;
        t.secondary_foreground = c.text;
        t.button = c.panel;
        t.button_hover = c.raised;
        t.button_active = c.raised;
        t.button_foreground = c.text;
        t.button_secondary = c.panel;
        t.button_secondary_hover = c.raised;
        t.button_secondary_active = c.raised;
        t.button_secondary_foreground = c.text;

        // Lists and tables (the file list): selection is an accent tint, no row borders.
        // (`t.colors.list` because `t.list` names gpui-component's list settings.)
        let k = &mut t.colors;
        for (bg, even, head, hover, active, active_border) in [
            (
                &mut k.list,
                &mut k.list_even,
                &mut k.list_head,
                &mut k.list_hover,
                &mut k.list_active,
                &mut k.list_active_border,
            ),
            (
                &mut k.table,
                &mut k.table_even,
                &mut k.table_head,
                &mut k.table_hover,
                &mut k.table_active,
                &mut k.table_active_border,
            ),
        ] {
            *bg = c.bg;
            *even = c.bg;
            *head = c.bg;
            *hover = c.hover;
            *active = c.selection;
            *active_border = clear;
        }
        t.list_highlight_foreground = c.accent;
        t.table_head_foreground = c.faint;
        t.table_foot = c.surface;
        t.table_foot_foreground = c.muted;
        t.table_row_border = clear;

        // Scrollbars: quiet, on top of the content.
        t.scrollbar = clear;
        t.scrollbar_thumb = c.chip;
        t.scrollbar_thumb_hover = c.faint;

        // Tabs, title bar, status bar, sidebar
        t.tab_bar = c.chrome;
        t.tab = clear;
        t.tab_foreground = c.muted;
        t.tab_active = c.surface;
        t.tab_active_foreground = c.text;
        t.tab_bar_segmented = c.panel;
        t.title_bar = c.chrome;
        t.title_bar_border = c.border;
        t.status_bar = c.surface;
        t.status_bar_border = c.border;
        t.sidebar = c.bg;
        t.sidebar_foreground = c.text;
        t.sidebar_border = c.border;
        t.sidebar_accent = c.panel;
        t.sidebar_accent_foreground = c.text;
        t.sidebar_primary = c.accent;
        t.sidebar_primary_foreground = c.on_accent;

        // Small controls
        t.progress_bar = c.accent;
        t.slider_bar = c.accent;
        t.slider_thumb = c.text;
        t.switch = c.chip;
        // A light knob in both modes (white in light mode; the dark `text` looked heavy there).
        t.switch_thumb = if brightness.is_dark() {
            c.text
        } else {
            c.raised
        };
        t.description_list_label = c.surface;
        t.description_list_label_foreground = c.muted;
        t.group_box = c.surface;
        t.group_box_foreground = c.text;
        t.accordion = c.surface;
    });
}

/// A colour with a different opacity.
fn with_alpha(mut c: Hsla, alpha: f32) -> Hsla {
    c.a = alpha;
    c
}

/// Fully transparent (keeping the hue avoids dark fringes when blending).
fn transparent(c: Hsla) -> Hsla {
    with_alpha(c, 0.)
}
