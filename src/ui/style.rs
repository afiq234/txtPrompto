//! Fonts, colours and the few widgets everything else is made of.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Response,
    RichText, Sense, Shadow, Stroke, TextStyle, Ui, Visuals, style::Widgets, vec2,
};

use crate::data::Theme;

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("serif".into()))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("inter", include_bytes!("../../assets/fonts/Inter-Regular.ttf"));
    add("inter-strong", include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"));
    add("literata", include_bytes!("../../assets/fonts/Literata.ttf"));
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    // Books come in every script. Borrow what the system has for the rest.
    let mut extra = Vec::new();
    for (name, paths) in SYSTEM_FALLBACKS {
        if let Some(bytes) = paths.iter().find_map(|p| std::fs::read(p).ok()) {
            fonts.font_data.insert((*name).into(), Arc::new(FontData::from_owned(bytes)));
            extra.push((*name).to_owned());
        }
    }

    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let chain = |first: &str| -> Vec<String> {
        // Icons come first: Inter has glyphs of its own at the same codes.
        ["phosphor", first].into_iter().map(str::to_owned).chain(fallback.clone()).chain(extra.clone()).collect()
    };
    fonts.families.insert(FontFamily::Name("strong".into()), chain("inter-strong"));
    fonts.families.insert(FontFamily::Name("serif".into()), chain("literata"));
    fonts.families.insert(FontFamily::Proportional, chain("inter"));
    fonts.families.entry(FontFamily::Monospace).or_default().extend(extra);
    ctx.set_fonts(fonts);
}

const SYSTEM_FALLBACKS: &[(&str, &[&str])] = &[
    (
        "cjk",
        &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "C:\\Windows\\Fonts\\msyh.ttc"],
    ),
    (
        "arabic",
        &["/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf", "C:\\Windows\\Fonts\\segoeui.ttf"],
    ),
    (
        "math",
        &["/usr/share/fonts/truetype/noto/NotoSansMath-Regular.ttf", "C:\\Windows\\Fonts\\seguisym.ttf"],
    ),
];

pub fn apply(ctx: &egui::Context, t: &Theme) {
    let mut v = if t.dark { Visuals::dark() } else { Visuals::light() };
    let line = Stroke::new(1.0, t.border.0);
    let hover = mix(t.raised.0, t.text.0, 0.06);
    let press = mix(t.raised.0, t.text.0, 0.12);
    let mut w: Widgets = v.widgets.clone();
    for (state, fill, stroke) in [
        (&mut w.noninteractive, t.panel.0, line),
        (&mut w.inactive, t.raised.0, Stroke::NONE),
        (&mut w.hovered, hover, Stroke::NONE),
        (&mut w.active, press, Stroke::NONE),
        (&mut w.open, hover, Stroke::NONE),
    ] {
        // Checkboxes and slider tracks have no outline, so they need contrast.
        state.bg_fill = if fill == t.raised.0 { mix(t.raised.0, t.text.0, 0.16) } else { fill };
        state.weak_bg_fill = fill;
        state.bg_stroke = stroke;
        state.fg_stroke = Stroke::new(1.0, t.text.0);
        state.corner_radius = CornerRadius::same(8);
        state.expansion = 0.0;
    }
    // Bold text in answers is shown by colour as well as weight.
    w.active.fg_stroke.color = if t.dark { Color32::WHITE } else { Color32::BLACK };
    v.widgets = w;
    v.weak_text_color = Some(t.muted.0);
    v.panel_fill = t.panel.0;
    v.window_fill = t.panel.0;
    v.window_stroke = line;
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = t.raised.0;
    v.faint_bg_color = mix(t.panel.0, t.text.0, 0.04);
    v.code.bg_color = mix(t.panel.0, t.text.0, 0.08);
    v.hyperlink_color = t.accent.0;
    v.selection.bg_fill = t.accent.0.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, t.text.0);
    v.slider_trailing_fill = true;
    let shadow = Shadow {
        offset: [0, 6],
        blur: 22,
        spread: 0,
        color: Color32::BLACK.gamma_multiply(if t.dark { 0.45 } else { 0.14 }),
    };
    v.popup_shadow = shadow;
    v.window_shadow = shadow;

    ctx.set_theme(if t.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(10.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Heading, strong(18.0));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.0));
    });
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let c = |i: usize| (f32::from(a[i]) * (1.0 - t) + f32::from(b[i]) * t).round() as u8;
    Color32::from_rgb(c(0), c(1), c(2))
}

pub fn card(t: &Theme) -> Frame {
    Frame::new().fill(t.raised.0).stroke(Stroke::new(1.0, t.border.0)).corner_radius(12).inner_margin(10.0)
}

/// A quiet square button holding one icon.
pub fn icon_button(ui: &mut Ui, icon: &str, hint: &str) -> Response {
    icon_toggle(ui, icon, hint, false)
}

pub fn icon_toggle(ui: &mut Ui, icon: &str, hint: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, hint));
    let v = ui.visuals();
    if on || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 8.0, v.widgets.hovered.bg_fill);
    }
    let color = if on || r.hovered() { v.text_color() } else { v.weak_text_color() };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), color);
    r.on_hover_text(hint)
}

pub fn primary(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    let on_accent = if t.dark { t.bg.0 } else { Color32::WHITE };
    ui.add(
        egui::Button::new(RichText::new(text).font(strong(14.0)).color(on_accent))
            .fill(t.accent.0)
            .corner_radius(9)
            .min_size(vec2(0.0, 34.0)),
    )
}

pub fn chip(ui: &mut Ui, t: &Theme, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(13.0))
            .fill(t.raised.0)
            .stroke(Stroke::new(1.0, t.border.0))
            .corner_radius(9),
    )
}

pub const ROW: f32 = 34.0;

/// A full-width line with an icon, a title and small print on the right.
pub fn row(ui: &mut Ui, t: &Theme, icon: &str, title: &str, note: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, title));
    if !ui.is_rect_visible(rect) {
        return r;
    }
    if on || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 9.0, ui.visuals().widgets.hovered.bg_fill);
    }
    let p = ui.painter();
    let mid = rect.center().y;
    let mut x = rect.left() + 12.0;
    if !icon.is_empty() {
        p.text(egui::pos2(x, mid), Align2::LEFT_CENTER, icon, FontId::proportional(16.0), t.muted.0);
        x += 26.0;
    }
    let note = p.layout_no_wrap(note.to_owned(), FontId::proportional(12.0), t.muted.0);
    let note_x = rect.right() - 12.0 - note.size().x;
    p.galley(egui::pos2(note_x, mid - note.size().y / 2.0), note, t.muted.0);
    let title = one_line(ui, title, FontId::proportional(14.0), t.text.0, note_x - x - 12.0);
    ui.painter().galley(egui::pos2(x, mid - title.size().y / 2.0), title, t.text.0);
    r
}

pub fn one_line(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.painter().layout_job(job)
}

/// The icon named in a table, in the way Phosphor names it.
pub fn named_icon(name: &str) -> &'static str {
    use egui_phosphor::regular as i;
    match name {
        "lightbulb" => i::LIGHTBULB,
        "text-aa" => i::TEXT_AA,
        "book-open" => i::BOOK_OPEN,
        "translate" => i::TRANSLATE,
        "list-bullets" => i::LIST_BULLETS,
        "question" => i::QUESTION,
        "quotes" => i::QUOTES,
        "pencil" => i::PENCIL_SIMPLE,
        "graduation-cap" => i::GRADUATION_CAP,
        "scales" => i::SCALES,
        _ => i::SPARKLE,
    }
}
