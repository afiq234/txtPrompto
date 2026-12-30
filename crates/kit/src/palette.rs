//! The colours and type every component draws with.

use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// The window behind everything.
    pub bg: Hsla,
    /// Bars and side panels.
    pub panel: Hsla,
    /// Cards, menus and buttons.
    pub raised: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    /// Text and icons on `accent`.
    pub on_accent: Hsla,
    pub danger: Hsla,
    /// An installed font family. See [`crate::font::resolve`].
    pub font: SharedString,
    pub font_size: Pixels,
}

impl Global for Palette {}

pub trait ActivePalette {
    fn palette(&self) -> &Palette;
}

impl ActivePalette for App {
    fn palette(&self) -> &Palette {
        self.global::<Palette>()
    }
}

impl Palette {
    /// The background of something the pointer is on, or that is chosen.
    pub fn hover(&self) -> Hsla {
        self.raised.blend(self.text.opacity(if self.dark { 0.09 } else { 0.07 }))
    }

    /// Small print, in step with the chosen size.
    pub fn small(&self) -> Pixels {
        self.font_size * 0.86
    }

    /// Make this the look of the kit and of every stock component under it.
    pub fn apply(self, cx: &mut App) {
        if cx.try_global::<Self>() == Some(&self) {
            return;
        }
        let mode = if self.dark { ThemeMode::Dark } else { ThemeMode::Light };
        // Changing the mode loads a stock theme, so colours go in after it.
        Theme::change(mode, None, cx);
        let p = self.clone();
        Theme::update(cx, |t| {
            t.font_family = p.font.clone();
            t.font_size = p.font_size;
            t.radius = px(7.0);
            t.radius_lg = px(11.0);
            let hover = p.hover();
            let c = &mut t.colors;
            (c.background, c.foreground, c.border) = (p.raised, p.text, p.border);
            (c.muted, c.muted_foreground) = (hover, p.muted);
            (c.accent, c.accent_foreground) = (hover, p.text);
            (c.popover, c.popover_foreground) = (p.raised, p.text);
            (c.primary, c.primary_foreground) = (p.accent, p.on_accent);
            c.primary_hover = p.accent.opacity(0.9);
            c.primary_active = p.accent.opacity(0.8);
            (c.button_primary, c.button_primary_foreground) = (p.accent, p.on_accent);
            (c.button_primary_hover, c.button_primary_active) = (c.primary_hover, c.primary_active);
            (c.button, c.button_foreground, c.button_hover, c.button_active) = (p.raised, p.text, hover, hover);
            (c.secondary, c.secondary_foreground) = (hover, p.text);
            (c.secondary_hover, c.secondary_active) = (hover, hover);
            (c.button_secondary, c.button_secondary_foreground) = (hover, p.text);
            (c.button_secondary_hover, c.button_secondary_active) = (hover, hover);
            (c.input, c.caret, c.ring) = (p.border, p.accent, p.accent);
            c.selection = p.accent.opacity(0.32);
            (c.link, c.link_hover, c.link_active) = (p.accent, p.accent, p.accent);
            (c.danger, c.danger_foreground) = (p.danger, p.raised);
            (c.list, c.list_hover, c.list_active) = (p.raised, hover, hover);
            c.list_active_border = p.accent;
            c.list_highlight_foreground = p.accent;
            (c.sidebar, c.sidebar_foreground, c.sidebar_border) = (p.panel, p.text, p.border);
            (c.sidebar_accent, c.sidebar_accent_foreground) = (hover, p.text);
            (c.sidebar_primary, c.sidebar_primary_foreground) = (p.accent, p.on_accent);
            (c.group_box, c.group_box_foreground) = (p.panel, p.text);
            (c.slider_bar, c.slider_thumb) = (p.accent, p.raised);
            (c.switch, c.switch_thumb) = (p.border, p.raised);
            (c.title_bar, c.title_bar_border) = (p.panel, p.border);
            (c.table, c.table_head, c.table_head_foreground) = (p.panel, hover, p.text);
            (c.table_row_border, c.window_border) = (p.border, p.border);
            c.progress_bar = p.accent;
        });
        cx.set_global(self);
        cx.refresh_windows();
    }
}
