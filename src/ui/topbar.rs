//! The strip along the top: where you are, how it looks, which panels show.

use eframe::egui::{self, Align, Layout, Margin, RichText, Ui};
use egui_phosphor::regular as icon;

use super::{Out, style};
use crate::{
    action::{Action, Cmd},
    data::Theme,
    doc::Kind,
    light::Source,
    state::{Face, State},
};

pub fn draw(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    let frame = egui::Frame::new().fill(t.panel.0).inner_margin(Margin::symmetric(10, 8));
    egui::Panel::top("top").frame(frame).exact_size(46.0).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            left(ui, s, t, out);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| right(ui, s, t, out));
        });
    });
}

fn button(ui: &mut Ui, icon: &str, hint: &str, on: bool, cmd: Cmd, out: &mut Out) {
    if style::icon_toggle(ui, icon, hint, on).clicked() {
        out.push(Action::Cmd(cmd));
    }
}

fn left(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    let Some(b) = &s.book else {
        ui.add_space(6.0);
        ui.label(RichText::new("txtPromto").font(style::strong(15.0)));
        return;
    };
    button(ui, icon::SIDEBAR_SIMPLE, "Contents and search (Ctrl+B)", s.settings.sidebar_open, Cmd::ToggleSidebar, out);
    button(ui, icon::FOLDER_OPEN, "Open a file (Ctrl+O)", false, Cmd::Open, out);
    button(ui, icon::HOUSE, "Close this book (Ctrl+W)", false, Cmd::CloseBook, out);
    ui.add_space(6.0);
    let width = (ui.available_width() - 470.0).max(60.0);
    let title = style::one_line(ui, &b.info.title, style::strong(14.0), t.text.0, width);
    ui.label(title).on_hover_text(b.info.path.display().to_string());
}

fn right(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    let open = s.settings.assistant_open;
    button(ui, icon::SPARKLE, "Assistant (Ctrl+J)", open, Cmd::ToggleAssistant, out);
    light_menu(ui, s, t, out);
    let Some(b) = &s.book else { return };
    button(ui, icon::CORNERS_OUT, "Focus mode (F11)", false, Cmd::FocusMode, out);
    ui.add_space(8.0);

    // Laid out right to left, so the last control comes first.
    button(ui, icon::PLUS, "Larger (Ctrl +)", false, Cmd::ZoomIn, out);
    let size = if b.is_flowing() {
        format!("{:.0} pt", s.settings.font_size)
    } else {
        // 96 dots to the inch counts as actual size.
        format!("{:.0}%", b.scale * 75.0)
    };
    let zoom = ui.add(egui::Button::new(RichText::new(size).size(12.5).color(t.muted.0)).frame(false));
    if !b.is_flowing() {
        egui::Popup::menu(&zoom).show(|ui| {
            for (label, cmd) in [("Fit width", Cmd::FitWidth), ("Fit whole page", Cmd::FitPage)] {
                if ui.button(label).clicked() {
                    out.push(Action::Cmd(cmd));
                }
            }
        });
    }
    button(ui, icon::MINUS, "Smaller (Ctrl -)", false, Cmd::ZoomOut, out);
    ui.add_space(8.0);

    button(ui, icon::CARET_RIGHT, "Next page", false, Cmd::NextPage, out);
    page_box(ui, b.page, b.info.len(), t, out);
    button(ui, icon::CARET_LEFT, "Previous page", false, Cmd::PrevPage, out);

    if b.info.kind == Kind::Paged {
        ui.add_space(8.0);
        for (face, symbol, hint) in [
            (Face::Text, icon::TEXT_ALIGN_LEFT, "Read as clean text (Ctrl+T)"),
            (Face::Pages, icon::FILE, "Read the original pages (Ctrl+T)"),
        ] {
            if style::icon_toggle(ui, symbol, hint, b.face == face).clicked() && b.face != face {
                out.push(Action::Cmd(Cmd::ToggleText));
            }
        }
    }
}

fn page_box(ui: &mut Ui, page: usize, count: usize, t: &Theme, out: &mut Out) {
    ui.label(RichText::new(format!("/ {count}")).size(12.5).color(t.muted.0));
    let id = ui.scope_id().with("page-box");
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| (page + 1).to_string());
    let edit = egui::TextEdit::singleline(&mut text)
        .id(id.with("edit"))
        .desired_width(34.0)
        .align(egui::Align2::CENTER_CENTER)
        .font(egui::FontId::proportional(12.5));
    let r = ui.add(edit).on_hover_text("Go to page");
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    } else {
        if r.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && let Ok(n) = text.trim().parse::<usize>()
        {
            out.push(Action::GoTo(n.saturating_sub(1)));
        }
        ui.data_mut(|d| d.remove::<String>(id));
    }
}

fn light_menu(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    let symbol = if t.dark { icon::MOON } else { icon::SUN };
    let r = style::icon_button(ui, symbol, "Light and look");
    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(270.0);
        let mut auto = s.settings.auto_light;
        if ui.checkbox(&mut auto, "Match the light around me").changed() {
            out.push(Action::SetAutoLight(auto));
        }
        let now = s.light.reading.map(|r| {
            let level = s.tables.light.row.iter().find(|l| Some(&l.id) == s.light.level.as_ref());
            let name = level.map_or("", |l| l.name.as_str());
            match r.source {
                Source::Sensor => format!("{name}, {:.0} lux from the light sensor", s.light.lux),
                Source::Clock => format!("{name}, judged from the time of day. This computer has no light sensor."),
            }
        });
        if let Some(now) = now {
            ui.add(egui::Label::new(RichText::new(now).size(12.0).color(t.muted.0)).wrap());
        }
        let mut backlight = s.settings.backlight;
        if ui.checkbox(&mut backlight, "Also change screen brightness").changed() {
            out.push(Action::SetBacklight(backlight));
        }
        ui.separator();
        ui.horizontal(|ui| {
            for theme in &s.tables.themes {
                let on = theme.id == s.settings.theme;
                if swatch(ui, theme, t, on).clicked() {
                    out.push(Action::SetTheme(theme.id.clone()));
                }
            }
        });
        ui.add_space(4.0);
        let mut slide = |ui: &mut Ui, label: &str, mut value: f32, max: f32, make: fn(f32) -> Action| {
            ui.horizontal(|ui| {
                ui.allocate_ui(egui::vec2(70.0, 20.0), |ui| ui.label(label));
                ui.spacing_mut().slider_width = 170.0;
                if ui.add(egui::Slider::new(&mut value, 0.0..=max).show_value(false)).changed() {
                    out.push(make(value));
                }
            });
        };
        slide(ui, "Warmth", s.settings.warmth, 1.0, Action::SetWarmth);
        slide(ui, "Dimming", s.settings.dim, 0.7, Action::SetDim);
    });
}

fn swatch(ui: &mut Ui, theme: &Theme, t: &Theme, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(60.0, 58.0), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &theme.name));
    let page = egui::Rect::from_min_size(rect.min, egui::vec2(60.0, 38.0));
    let p = ui.painter();
    p.rect_filled(page, 8.0, theme.paper.0);
    let ring = if on { egui::Stroke::new(2.0, t.accent.0) } else { egui::Stroke::new(1.0, t.border.0) };
    p.rect_stroke(page, 8.0, ring, egui::StrokeKind::Inside);
    p.text(page.center(), egui::Align2::CENTER_CENTER, "Aa", style::serif(16.0), theme.ink.0);
    let color = if on { t.text.0 } else { t.muted.0 };
    let below = egui::pos2(rect.center().x, rect.bottom());
    p.text(below, egui::Align2::CENTER_BOTTOM, &theme.name, egui::FontId::proportional(11.5), color);
    r
}
