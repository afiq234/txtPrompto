//! From the app's plain colours and names to the toolkit's.

use std::borrow::Cow;

use gpui_kit::*;
use promto_kit::{Motion, Palette, font};

use crate::{
    color::Rgb,
    data::Theme,
    state::{Loading, State},
};

pub fn hsla(c: Rgb) -> Hsla {
    let [r, g, b] = c.channels().map(|v| f32::from(v) / 255.0);
    Rgba { r, g, b, a: 1.0 }.into()
}

pub fn rgb(c: Hsla) -> Rgb {
    let c = c.to_rgb();
    let v = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb(v(c.r), v(c.g), v(c.b))
}

/// Fonts on this computer, and the ones the app brings.
pub struct Fonts {
    pub installed: Vec<String>,
}

impl Global for Fonts {}

const LAST_RESORT: &str = "Inter";

pub fn load_fonts(cx: &mut App) {
    let own: [&'static [u8]; 3] = [
        include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
        include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
        include_bytes!("../../assets/fonts/Literata.ttf"),
    ];
    if let Err(e) = cx.text_system().add_fonts(own.into_iter().map(Cow::Borrowed).collect()) {
        eprintln!("txtpromto: could not load the built-in fonts: {e}");
    }
    let mut installed = cx.text_system().all_font_names();
    // Names starting with a dot are for the system's own use.
    installed.retain(|n| !n.starts_with('.'));
    cx.set_global(Fonts { installed });
}

/// The family to draw with when `wanted` is asked for.
pub fn font_named(wanted: &str, cx: &App) -> SharedString {
    font::resolve(wanted, &cx.global::<Fonts>().installed, LAST_RESORT).into()
}

pub fn palette(s: &State, cx: &App) -> Palette {
    let t = s.theme();
    Palette {
        dark: t.dark,
        bg: hsla(t.bg),
        panel: hsla(t.panel),
        raised: hsla(t.raised),
        border: hsla(t.border),
        text: hsla(t.text),
        muted: hsla(t.muted),
        accent: hsla(t.accent),
        on_accent: hsla(t.accent.readable()),
        danger: hsla(t.danger),
        font: font_named(&s.settings.ui_font, cx),
        font_size: px(s.settings.ui_font_size),
    }
}

/// The colour laid over found text. It has to show on this theme's paper.
pub fn marker(t: &Theme) -> Hsla {
    let dark = t.paper.contrast(Rgb::WHITE) > 4.5;
    hsla(Rgb(255, 196, 0)).opacity(if dark { 0.35 } else { 0.45 })
}

/// The icon named in a table. Names from the set used before still work.
pub fn icon_name(name: &str) -> &str {
    match name {
        "" => "sparkles",
        "text-aa" => "a-large-small",
        "translate" => "languages",
        "list-bullets" => "list",
        "question" => "circle-question-mark",
        "quotes" => "quote",
        "scales" => "scale",
        name => name,
    }
}

pub fn motion(loading: Loading) -> Motion {
    match loading {
        Loading::Butterflies => Motion::Butterflies,
        Loading::Spinner => Motion::Spinner,
        Loading::Still => Motion::Still,
        Loading::Reading => Motion::Reading,
        Loading::Sleeping => Motion::Sleeping,
    }
}
