//! Left panel: the contents list and search.

use eframe::egui::{self, FontId, Margin, RichText, ScrollArea, Sense, Ui, text::LayoutJob, vec2};
use egui_phosphor::regular as icon;

use super::{Out, View, style};
use crate::{
    action::{Action, Cmd},
    data::Theme,
    state::{State, Tab},
};

pub fn draw(ui: &mut Ui, s: &State, v: &mut View, t: &Theme, out: &mut Out) {
    let frame = egui::Frame::new().fill(t.panel.0).inner_margin(Margin::same(10));
    let mut open = s.settings.sidebar_open;
    egui::Panel::left("sidebar").frame(frame).default_size(260.0).size_range(200.0..=420.0).show_collapsible(
        ui,
        &mut open,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (tab, label) in [(Tab::Contents, "Contents"), (Tab::Search, "Search")] {
                    let text = RichText::new(label).size(13.0);
                    let text = if s.tab == tab { text } else { text.color(t.muted.0) };
                    let fill = if s.tab == tab { t.raised.0 } else { egui::Color32::TRANSPARENT };
                    if ui.add(egui::Button::new(text).fill(fill)).clicked() {
                        out.push(Action::ShowTab(tab));
                    }
                }
            });
            match s.tab {
                Tab::Contents => contents(ui, s, t, out),
                Tab::Search => search(ui, s, v, t, out),
            }
        },
    );
    if open != s.settings.sidebar_open {
        out.push(Action::Cmd(Cmd::ToggleSidebar));
    }
}

fn contents(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    let Some(b) = &s.book else { return };
    if b.info.outline.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new("This file has no table of contents.").color(t.muted.0));
        return;
    }
    let here = b.info.outline.iter().rposition(|o| o.page <= b.page);
    ui.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical().auto_shrink(false).show_rows(ui, 30.0, b.info.outline.len(), |ui, rows| {
        for i in rows {
            let o = &b.info.outline[i];
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &o.title));
            let on = Some(i) == here;
            if on || r.hovered() {
                ui.painter().rect_filled(rect, 7.0, ui.visuals().widgets.hovered.bg_fill);
            }
            let x = rect.left() + 8.0 + o.depth.min(5) as f32 * 14.0;
            let color = if on || o.depth == 0 { t.text.0 } else { t.muted.0 };
            let title = style::one_line(ui, &o.title, FontId::proportional(13.0), color, rect.right() - x - 8.0);
            ui.painter().galley(egui::pos2(x, rect.center().y - title.size().y / 2.0), title, color);
            if r.clicked() {
                out.push(Action::GoTo(o.page));
            }
        }
    });
}

fn search(ui: &mut Ui, s: &State, v: &mut View, t: &Theme, out: &mut Out) {
    let mut query = s.query.clone();
    let edit = egui::TextEdit::singleline(&mut query)
        .hint_text(format!("{}  Find in this book", icon::MAGNIFYING_GLASS))
        .margin(Margin::symmetric(10, 7))
        .desired_width(f32::INFINITY);
    let r = ui.add(edit);
    if std::mem::take(&mut v.focus_search) {
        r.request_focus();
    }
    if r.changed() {
        out.push(Action::Search(query.clone()));
    }
    let Some(b) = &s.book else { return };
    if query.trim().chars().count() < 2 {
        return;
    }
    let unread = b.texts.iter().filter(|x| x.is_none()).count();
    let mut line = match s.hits.len() {
        0 => "Nothing found".to_owned(),
        1 => "1 match".to_owned(),
        500.. => "First 500 matches".to_owned(),
        n => format!("{n} matches"),
    };
    if unread > 0 {
        line += &format!(", still reading {unread} pages");
    }
    ui.label(RichText::new(line).size(12.0).color(t.muted.0));
    ui.spacing_mut().item_spacing.y = 2.0;
    ScrollArea::vertical().auto_shrink(false).show_rows(ui, 58.0, s.hits.len(), |ui, rows| {
        for h in &s.hits[rows] {
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Page {}", h.page + 1)));
            if r.hovered() {
                ui.painter().rect_filled(rect, 8.0, ui.visuals().widgets.hovered.bg_fill);
            }
            let mut job = LayoutJob::default();
            let plain = |c| egui::TextFormat::simple(FontId::proportional(12.5), c);
            job.append(&format!("{}\n", h.page + 1), 0.0, egui::TextFormat::simple(FontId::proportional(11.0), t.muted.0));
            job.append(&h.before, 0.0, plain(t.muted.0));
            job.append(&h.hit, 0.0, egui::TextFormat::simple(style::strong(12.5), t.accent.0));
            job.append(&h.after, 0.0, plain(t.muted.0));
            job.wrap.max_width = rect.width() - 16.0;
            job.wrap.max_rows = 3;
            let g = ui.painter().layout_job(job);
            ui.painter().galley(rect.min + vec2(8.0, 5.0), g, t.text.0);
            if r.clicked() {
                out.push(Action::GoTo(h.page));
            }
        }
    });
}
