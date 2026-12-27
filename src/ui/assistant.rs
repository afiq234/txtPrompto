//! Right panel: the conversation, and the box you type in.

use eframe::egui::{self, Align, Key, Layout, Margin, RichText, ScrollArea, Stroke, Ui, vec2};
use egui_commonmark::CommonMarkViewer;
use egui_phosphor::regular as icon;

use super::{Out, View, style};
use crate::{
    action::{Action, Cmd},
    data::{Place, Theme},
    state::{Message, Role, State, session_title},
};

pub fn draw(ui: &mut Ui, s: &State, v: &mut View, t: &Theme, out: &mut Out) {
    let frame = egui::Frame::new().fill(t.panel.0).inner_margin(Margin::same(12));
    let mut open = s.settings.assistant_open;
    let room = ui.available_width();
    // Two panels, so the wide one does not overwrite the width you dragged.
    let panel = if s.assistant_wide {
        egui::Panel::right("assistant-wide").exact_size((room * 0.55).max(320.0)).resizable(false)
    } else {
        egui::Panel::right("assistant").default_size(390.0).size_range(300.0..=(room * 0.6).max(320.0))
    };
    panel.frame(frame).show_collapsible(ui, &mut open, |ui| {
        header(ui, s, v, t, out);
        let composer = ui.scope_id().with("composer-height");
        let below = ui.data(|d| d.get_temp::<f32>(composer)).unwrap_or(120.0);
        let height = (ui.available_height() - below - 10.0).max(60.0);
        ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
            ui.set_min_height(height);
            if s.chat.messages.is_empty() { welcome(ui, s, t, out) } else { messages(ui, s, v, t) }
        });
        let before = ui.cursor().top();
        compose(ui, s, v, t, out);
        let used = ui.cursor().top() - before;
        if (used - below).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(composer, used));
            ui.ctx().request_repaint();
        }
    });
    if open != s.settings.assistant_open {
        out.push(Action::Cmd(Cmd::ToggleAssistant));
    }
}

fn header(ui: &mut Ui, s: &State, v: &mut View, t: &Theme, out: &mut Out) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.label(RichText::new("Assistant").font(style::strong(14.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if style::icon_button(ui, icon::CARET_LINE_RIGHT, "Hide the assistant (Ctrl+J)").clicked() {
                out.push(Action::Cmd(Cmd::ToggleAssistant));
            }
            let (symbol, hint) = if s.assistant_wide {
                (icon::ARROWS_IN_LINE_HORIZONTAL, "Narrower (Ctrl+Shift+J)")
            } else {
                (icon::ARROWS_OUT_LINE_HORIZONTAL, "Wider (Ctrl+Shift+J)")
            };
            if style::icon_button(ui, symbol, hint).clicked() {
                out.push(Action::Cmd(Cmd::WidenAssistant));
            }
            if !s.chat.messages.is_empty()
                && style::icon_button(ui, icon::NOTE_PENCIL, "New session (Ctrl+N)").clicked()
            {
                out.push(Action::Cmd(Cmd::NewChat));
            }
            if !s.chat.messages.is_empty() {
                let (symbol, hint) = if s.chat.locked {
                    (icon::LOCK_SIMPLE, "Unlock this session")
                } else {
                    (icon::LOCK_SIMPLE_OPEN, "Lock this session so it stays as it is")
                };
                if style::icon_toggle(ui, symbol, hint, s.chat.locked).clicked() {
                    out.push(Action::LockSession(!s.chat.locked));
                }
            }
            if !s.chat.past.is_empty() {
                history_menu(ui, s, v, t, out);
            }
        });
    });
}

fn history_menu(ui: &mut Ui, s: &State, v: &mut View, t: &Theme, out: &mut Out) {
    let r = style::icon_button(ui, icon::CLOCK_COUNTER_CLOCKWISE, "Past sessions");
    if r.clicked() {
        v.deleting = None;
    }
    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(330.0);
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        ui.label(RichText::new("Sessions").size(12.0).color(t.muted.0));
        ScrollArea::vertical().id_salt("sessions").max_height(360.0).show(ui, |ui| {
            if !s.chat.messages.is_empty() {
                let symbol = if s.chat.locked { icon::LOCK_SIMPLE } else { icon::CHAT_CIRCLE };
                if style::row(ui, t, symbol, &session_title(&s.chat.messages), "Open now", true).clicked() {
                    ui.close();
                }
            }
            let mut order: Vec<usize> = (0..s.chat.past.len()).collect();
            order.sort_by_key(|&i| std::cmp::Reverse((s.chat.past[i].updated, i)));
            for i in order {
                let p = &s.chat.past[i];
                let title = session_title(&p.messages);
                ui.push_id(i, |ui| {
                    let size = vec2(ui.available_width(), style::ROW);
                    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                        if p.locked {
                            // Same width as the button, so the rows line up.
                            ui.allocate_space(vec2(30.0, 30.0));
                        } else if v.deleting == Some(i) {
                            if ui.button(RichText::new("Delete").color(ui.visuals().error_fg_color)).clicked() {
                                out.push(Action::DeleteSession(i));
                                v.deleting = None;
                            }
                        } else if style::icon_button(ui, icon::TRASH, "Delete this session").clicked() {
                            v.deleting = Some(i);
                        }
                        let symbol = if p.locked { icon::LOCK_SIMPLE } else { icon::CHAT_CIRCLE };
                        if style::row(ui, t, symbol, &title, &ago(s.now, p.updated), false).clicked() {
                            out.push(Action::OpenSession(i));
                            ui.close();
                        }
                    });
                });
            }
        });
    });
}

fn ago(now: u64, then: u64) -> String {
    if then == 0 {
        return String::new();
    }
    let minutes = now.saturating_sub(then) / 60;
    match minutes {
        0 => "Just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        1440..2880 => "1 day ago".into(),
        _ => format!("{} days ago", minutes / 1440),
    }
}

fn welcome(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    ui.add_space(ui.available_height() * 0.25);
    ui.vertical_centered(|ui| {
        let text = if s.book.is_some() {
            "Select anything you don't understand, or ask about the page."
        } else {
            "Open something to read, and ask about it here."
        };
        ui.set_max_width(300.0);
        ui.add(egui::Label::new(RichText::new(text).color(t.muted.0)).wrap());
        ui.add_space(12.0);
        if s.book.is_none() {
            return;
        }
        for a in s.tables.assists.row.iter().filter(|a| a.on.contains(&Place::Page)) {
            if style::chip(ui, t, &format!("{}  {}", style::named_icon(&a.icon), a.label)).clicked() {
                out.push(Action::Assist(a.id.clone()));
            }
        }
    });
}

fn messages(ui: &mut Ui, s: &State, v: &mut View, t: &Theme) {
    ScrollArea::vertical().id_salt("messages").auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let last = s.chat.messages.len() - 1;
        for (i, m) in s.chat.messages.iter().enumerate() {
            ui.push_id(i, |ui| match m.role {
                Role::Reader => reader_says(ui, m, t),
                Role::Assistant => answer(ui, m, v, t, i == last && s.chat.job.is_some()),
            });
        }
        ui.add_space(6.0);
    });
}

fn reader_says(ui: &mut Ui, m: &Message, t: &Theme) {
    ui.add_space(8.0);
    style::card(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !m.quote.is_empty() {
            let short: String = m.quote.chars().take(280).collect();
            let dots = if short.len() < m.quote.len() { "…" } else { "" };
            let quote = RichText::new(format!("{short}{dots}")).font(style::serif(13.0)).color(t.muted.0);
            let r = egui::Frame::new()
                .inner_margin(Margin { left: 10, ..Margin::ZERO })
                .show(ui, |ui| ui.add(egui::Label::new(quote).wrap()))
                .response;
            let line = Stroke::new(2.0, t.accent.0);
            ui.painter().vline(r.rect.left() + 1.0, r.rect.y_range(), line);
        }
        ui.add(egui::Label::new(&m.text).wrap());
    });
    if !m.note.is_empty() {
        ui.label(RichText::new(&m.note).size(11.5).color(t.muted.0));
    }
}

fn answer(ui: &mut Ui, m: &Message, v: &mut View, t: &Theme, live: bool) {
    if !m.text.is_empty() {
        CommonMarkViewer::new().max_image_width(Some(0)).show(ui, &mut v.markdown, &m.text);
    }
    if live && m.text.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(format!("Asking {}", m.note)).color(t.muted.0));
        });
    }
    if !m.error.is_empty() {
        let color = if m.error == "Stopped" { t.muted.0 } else { ui.visuals().error_fg_color };
        ui.add(egui::Label::new(RichText::new(&m.error).color(color)).wrap());
    }
    if !live && !m.text.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&m.note).size(11.5).color(t.muted.0));
            if style::icon_button(ui, icon::COPY, "Copy answer").clicked() {
                ui.ctx().copy_text(m.text.clone());
            }
        });
    }
}

fn compose(ui: &mut Ui, s: &State, v: &mut View, t: &Theme, out: &mut Out) {
    style::card(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if let Some(text) = s.book.as_ref().and_then(|b| b.selected_text()) {
            ui.horizontal(|ui| {
                let label = format!("{}  {text}", icon::QUOTES);
                let width = ui.available_width() - 40.0;
                let g = style::one_line(ui, &label, egui::FontId::proportional(12.5), t.muted.0, width);
                ui.label(g);
                if style::icon_button(ui, icon::X, "Don't include this passage").clicked() {
                    out.push(Action::Select(None));
                }
            });
        }
        let mut draft = s.chat.draft.clone();
        let hint = match (&s.book, s.chat.messages.is_empty()) {
            (None, _) => "Ask anything",
            _ if s.chat.locked => "This session is locked. Asking starts a new one",
            (Some(_), true) => "Ask about this page",
            (Some(_), false) => "Ask a follow-up",
        };
        // Enter sends; Shift+Enter starts a new line.
        let id = ui.scope_id().with("draft");
        let send_key = ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        ScrollArea::vertical().id_salt("draft-scroll").max_height(160.0).show(ui, |ui| {
            let r = ui.add(
                egui::TextEdit::multiline(&mut draft)
                    .id(id)
                    .hint_text(hint)
                    .frame(egui::Frame::NONE)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut v.focus_composer) {
                r.request_focus();
            }
            if r.changed() {
                out.push(Action::Draft(draft.clone()));
            }
        });
        if send_key {
            out.push(Action::Ask);
        }
        ui.horizontal(|ui| {
            model_menu(ui, s, v, t, out);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let busy = s.chat.job.is_some();
                let (symbol, hint) = if busy { (icon::STOP, "Stop") } else { (icon::ARROW_UP, "Send (Enter)") };
                let ready = busy || !draft.trim().is_empty();
                let ink = if t.dark { t.bg.0 } else { egui::Color32::WHITE };
                let button = egui::Button::new(RichText::new(symbol).size(16.0).color(ink))
                    .fill(t.accent.0)
                    .corner_radius(15)
                    .min_size(vec2(30.0, 30.0));
                if ui.add_enabled(ready, button).on_hover_text(hint).clicked() {
                    out.push(if busy { Action::StopAi } else { Action::Ask });
                }
            });
        });
    });
}

fn model_menu(ui: &mut Ui, s: &State, v: &mut View, t: &Theme, out: &mut Out) {
    let p = s.provider();
    let model = s.model();
    let name = if model.is_empty() { p.name.clone() } else { format!("{} · {model}", p.name) };
    let name: String = name.chars().take(38).collect();
    let button = egui::Button::new(RichText::new(format!("{name}  {}", icon::CARET_DOWN)).size(12.5).color(t.muted.0));
    let r = ui.add(button.fill(t.raised.0));
    if r.clicked() && ui.input(|i| i.time) - v.probed_at > 10.0 {
        v.probed_at = ui.input(|i| i.time);
        out.push(Action::ProbeProviders);
    }
    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(330.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for row in &s.tables.providers {
            let status = s.status.get(&row.id);
            let note = match status {
                None => "Checking",
                Some(st) if !st.ready => "Set up",
                Some(_) if row.local => "On this computer",
                Some(_) => "Ready",
            };
            let on = row.id == p.id;
            let symbol = if on { icon::CHECK } else { icon::CIRCLE };
            let r = style::row(ui, t, symbol, &row.name, note, on);
            let r = match status {
                Some(st) if !st.ready => r.on_hover_text(&st.detail),
                _ => r,
            };
            if r.clicked() {
                out.push(Action::SetProvider(row.id.clone()));
            }
        }
        ui.separator();
        match s.status.get(&p.id) {
            Some(st) if !st.ready => {
                ui.add(egui::Label::new(RichText::new(&st.detail).size(12.5).color(t.muted.0)).wrap());
            }
            _ => {
                ui.label(RichText::new(format!("{} model", p.name)).size(12.0).color(t.muted.0));
                ScrollArea::vertical().id_salt("models").max_height(210.0).show(ui, |ui| {
                    let chosen = s.settings.models.get(&p.id).map_or("", String::as_str);
                    if style::row(ui, t, "", "Default", "", chosen.is_empty()).clicked() {
                        out.push(Action::SetModel(String::new()));
                    }
                    for m in s.models() {
                        if style::row(ui, t, "", &m, "", chosen == m).clicked() {
                            out.push(Action::SetModel(m));
                        }
                    }
                });
            }
        }
    });
}
