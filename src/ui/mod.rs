//! Drawing. Views read the state and return actions; they never change it,
//! apart from taking a pending scroll and filling the text-page cache.

pub mod assistant;
pub mod reader;
pub mod sidebar;
pub mod style;
pub mod topbar;

use eframe::egui::{self, Align2, Color32, Id, LayerId, Order, RichText, vec2};
use egui_phosphor::regular as icon;

use crate::{
    action::{Action, Cmd},
    doc::engine::Engine,
    state::{Settings, State},
};

/// Things only the screen cares about: textures, laid-out text, focus.
#[derive(Default)]
pub struct View {
    pub reader: reader::ReaderView,
    pub markdown: egui_commonmark::CommonMarkCache,
    pub focus_composer: bool,
    pub focus_search: bool,
    styled: Option<String>,
    probed_at: f64,
    /// The past session whose delete button was pressed once.
    deleting: Option<usize>,
}

pub type Out = Vec<Action>;

pub fn draw(ui: &mut egui::Ui, s: &mut State, v: &mut View, engine: &Engine, out: &mut Out) {
    let ctx = ui.ctx().clone();
    if v.styled.as_ref() != Some(&s.settings.theme) {
        style::apply(&ctx, s.theme());
        v.styled = Some(s.settings.theme.clone());
        // This frame's Ui was made with the old look.
        *ui.style_mut() = (*ctx.global_style()).clone();
    }
    let theme = s.theme().clone();
    ui.painter().rect_filled(ui.max_rect(), 0.0, theme.bg.0);

    if !s.focus {
        topbar::draw(ui, s, &theme, out);
        if s.book.is_some() {
            sidebar::draw(ui, s, v, &theme, out);
        }
        assistant::draw(ui, s, v, &theme, out);
    }
    egui::CentralPanel::no_frame().show(ui, |ui| {
        if s.book.is_some() {
            reader::draw(ui, s, &mut v.reader, engine, &theme, out);
        } else {
            home(ui, s, &theme, out);
        }
    });

    notice(&ctx, s, &theme, out);
    veil(&ctx, &s.settings, theme.dark);
    if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("drop")));
        let rect = ctx.content_rect();
        painter.rect_filled(rect, 0.0, theme.bg.0.gamma_multiply(0.85));
        painter.text(rect.center(), Align2::CENTER_CENTER, "Drop to open", style::strong(22.0), theme.text.0);
    }
}

/// Warmth and dimming over everything, below what the hardware can do.
fn veil(ctx: &egui::Context, set: &Settings, dark: bool) {
    let painter = ctx.layer_painter(LayerId::new(Order::Debug, Id::unique("veil")));
    let rect = ctx.content_rect();
    if set.warmth > 0.0 {
        // Amber takes out blue. On dark pages it would add light, so go easy.
        let strength = set.warmth * if dark { 0.05 } else { 0.16 };
        painter.rect_filled(rect, 0.0, Color32::from_rgb(255, 140, 20).gamma_multiply(strength));
    }
    if set.dim > 0.0 {
        painter.rect_filled(rect, 0.0, Color32::BLACK.gamma_multiply(set.dim));
    }
}

fn notice(ctx: &egui::Context, s: &State, t: &crate::data::Theme, out: &mut Out) {
    let Some(text) = &s.notice else { return };
    egui::Area::new(Id::unique("notice")).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0)).show(
        ctx,
        |ui| {
            style::card(t).inner_margin(12.0).shadow(ui.visuals().popup_shadow).show(ui, |ui| {
                ui.set_max_width(460.0);
                ui.horizontal_top(|ui| {
                    ui.add(egui::Label::new(text).wrap());
                    if style::icon_button(ui, icon::X, "Dismiss").clicked() {
                        out.push(Action::DismissNotice);
                    }
                });
            });
        },
    );
}

fn home(ui: &mut egui::Ui, s: &State, t: &crate::data::Theme, out: &mut Out) {
    let width = 460.0_f32.min(ui.available_width() - 32.0);
    let rows = s.settings.recent.len().min(6) as f32;
    let top = ((ui.available_height() - 170.0 - rows * 42.0) * 0.42).max(24.0);
    ui.vertical_centered(|ui| {
        ui.add_space(top);
        ui.label(RichText::new("What are you reading?").font(style::strong(26.0)));
        ui.add_space(4.0);
        ui.label(RichText::new("PDF, EPUB, Markdown, text, HTML, or a photo of a page").color(t.muted.0));
        ui.add_space(18.0);
        if let Some(path) = &s.loading {
            ui.spinner();
            ui.label(RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).color(t.muted.0));
            return;
        }
        if style::primary(ui, t, &format!("{}  Open a file", icon::FOLDER_OPEN)).clicked() {
            out.push(Action::Cmd(Cmd::Open));
        }
        ui.add_space(26.0);
        ui.allocate_ui(vec2(width, 0.0), |ui| {
            for r in s.settings.recent.iter().take(6) {
                let progress = format!("Page {} of {}", r.page + 1, r.pages);
                if style::row(ui, t, icon::BOOK_OPEN, &r.title, &progress, false).clicked() {
                    out.push(Action::OpenPath(r.path.clone()));
                }
            }
        });
    });
}
