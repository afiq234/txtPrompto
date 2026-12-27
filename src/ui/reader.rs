//! The page itself: drawn pages or flowing text, selection, and the tools
//! that appear beside a selection.

use std::{collections::HashMap, sync::Arc};

use eframe::egui::{
    self, Align2, Color32, ColorImage, FontId, Galley, Id, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    TextFormat, TextureHandle, TextureOptions, Ui, pos2, scroll_area::ScrollSource,
    text::LayoutJob,
    vec2,
};
use egui_phosphor::regular as icon;

use super::{Out, style};
use crate::{
    action::{Action, Cmd, Scope},
    data::{Place, Theme},
    doc::{
        self, FlowPage, Kind, PageText,
        engine::{Engine, Shot, Tint, ToEngine},
        flow::Style,
    },
    state::{OpenBook, Selection, Spot, State, Zoom},
};

const GAP: f32 = 14.0;
const MARGIN: f32 = 20.0;
/// No picture wider than this, whatever the zoom, to bound memory.
const MAX_PIXELS: u32 = 4096;
const COLUMN: f32 = 700.0;

struct Laid {
    galley: Arc<Galley>,
    pos: egui::Vec2,
    /// First character of the page in this block, or `None` for decoration.
    start: Option<usize>,
}

struct FlowLayout {
    page: Arc<FlowPage>,
    look: (u32, u32, String),
    blocks: Vec<Laid>,
    height: f32,
}

#[derive(Default)]
pub struct ReaderView {
    book: String,
    textures: HashMap<usize, (Shot, TextureHandle)>,
    asked: Vec<Shot>,
    /// Page at the top of the window and how far down it, to hold the place
    /// when the zoom or window changes.
    anchor: (usize, f32),
    scale: f32,
    flow: Option<FlowLayout>,
    flow_page: Option<usize>,
}

impl ReaderView {
    pub fn receive(&mut self, ctx: &egui::Context, key: &str, shot: Shot, image: ColorImage) {
        if key == self.book {
            let name = format!("page-{}", shot.page);
            let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
            self.textures.insert(shot.page, (shot, texture));
        }
    }

    fn follow(&mut self, book: &OpenBook) {
        if self.book != book.info.key {
            *self = Self { book: book.info.key.clone(), ..Self::default() };
        }
    }
}

pub fn draw(ui: &mut Ui, s: &mut State, v: &mut ReaderView, engine: &Engine, t: &Theme, out: &mut Out) {
    let query = s.query.clone();
    let font = s.settings.font_size;
    let Some(b) = s.book.as_mut() else { return };
    v.follow(b);
    let shown = if b.is_flowing() {
        let page = b.page;
        let flow = b.flow_page(page);
        flowing(ui, s, v, flow, &query, font, t, out)
    } else {
        pages(ui, b, v, engine, &query, t, out)
    };
    if let Some(rect) = shown {
        selection_tools(ui, s, t, rect, out);
    }
}

// Pages drawn by the engine

fn pages(
    ui: &mut Ui,
    b: &mut OpenBook,
    v: &mut ReaderView,
    engine: &Engine,
    query: &str,
    t: &Theme,
    out: &mut Out,
) -> Option<Rect> {
    let view = ui.available_size();
    let widest = b.info.sizes.iter().map(|z| z[0]).fold(1.0, f32::max);
    let scale = match b.zoom {
        Zoom::Width => ((view.x - 2.0 * MARGIN) / widest).clamp(0.2, 2.2),
        Zoom::Page => {
            let [w, h] = b.info.sizes[b.page];
            ((view.x - 2.0 * MARGIN) / w).min((view.y - 2.0 * GAP) / h).clamp(0.1, 6.0)
        }
        Zoom::Fixed(f) => f,
    };
    if (scale - b.scale).abs() > 0.0005 {
        out.push(Action::ScaleSeen(scale));
    }

    let mut tops = Vec::with_capacity(b.info.sizes.len() + 1);
    let mut y = GAP;
    for z in &b.info.sizes {
        tops.push(y);
        y += z[1] * scale + GAP;
    }
    tops.push(y);
    let content = vec2((widest * scale + 2.0 * MARGIN).max(view.x), y);

    let mut area = ScrollArea::both()
        .id_salt(("pages", &b.info.key))
        .auto_shrink(false)
        .scroll_source(ScrollSource::SCROLL_BAR | ScrollSource::MOUSE_WHEEL);
    if let Some(page) = b.jump.take() {
        area = area.vertical_scroll_offset(tops[page] - GAP);
    } else if v.scale != 0.0 && (v.scale - scale).abs() > 0.0005 {
        let (page, part) = v.anchor;
        area = area.vertical_scroll_offset(tops[page] + part * b.info.sizes[page][1] * scale);
    }
    v.scale = scale;

    let ppp = ui.ctx().pixels_per_point();
    let tint = Tint { paper: t.paper.0, ink: t.ink.0 };
    let mut tools = None;
    area.show_viewport(ui, |ui, seen| {
        ui.set_min_size(content);
        let origin = ui.max_rect().min;
        let first = tops.partition_point(|y| *y <= seen.top()).saturating_sub(1).min(b.info.sizes.len() - 1);
        let last = tops.partition_point(|y| *y < seen.bottom()).saturating_sub(1).min(b.info.sizes.len() - 1);
        v.anchor = (first, (seen.top() - tops[first]) / (b.info.sizes[first][1] * scale));

        // The page under the upper middle of the window is the one being read.
        let eye = seen.top() + seen.height() * 0.35;
        let current = if seen.bottom() >= content.y - 1.0 && last > first {
            b.page.clamp(first, last)
        } else {
            tops.partition_point(|y| *y <= eye).saturating_sub(1).clamp(first, last)
        };
        if current != b.page {
            out.push(Action::PageSeen(current));
        }

        let place = |page: usize| {
            let [w, h] = b.info.sizes[page];
            let x = (content.x - w * scale) / 2.0;
            Rect::from_min_size(origin + vec2(x, tops[page]), vec2(w, h) * scale)
        };
        let shot = |page: usize| {
            let width = (b.info.sizes[page][0] * scale * ppp).round() as u32;
            Shot { page, width: width.clamp(1, MAX_PIXELS), tint }
        };

        let r = ui.interact(ui.clip_rect(), ui.scope_id().with("select"), Sense::click_and_drag());
        let spot_at = |p: Pos2, near: bool| -> Option<Spot> {
            let page = (first..=last).min_by(|a, b| {
                let d = |i: usize| place(i).distance_sq_to_pos(p);
                d(*a).total_cmp(&d(*b))
            })?;
            let at = (p - place(page).min) / scale;
            nearest(b.texts[page].as_ref()?, at.x, at.y, near).map(|i| (page, i))
        };
        select(ui, &r, b, spot_at, |page| b.texts[page].as_ref().map(|x| x.chars.as_slice()), out);

        for page in first..=last {
            let rect = place(page);
            let p = ui.painter();
            p.rect_filled(rect, 3.0, t.paper.0);
            if let Some((_, tex)) = v.textures.get(&page) {
                p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            }
            p.rect_stroke(rect, 3.0, Stroke::new(1.0, t.border.0), egui::StrokeKind::Outside);
            let Some(text) = &b.texts[page] else { continue };
            let to_screen = |z: [f32; 4]| {
                Rect::from_min_max(rect.min + vec2(z[0], z[1]) * scale, rect.min + vec2(z[2], z[3]) * scale)
            };
            for hit in search_hits(&text.chars, query) {
                for z in bands(&text.boxes[hit]) {
                    p.rect_filled(to_screen(z).expand(1.0), 2.0, marker(t));
                }
            }
            if let Some(range) = b.selection.and_then(|s| s.on_page(page, text.chars.len())) {
                for z in bands(&text.boxes[range]) {
                    let z = to_screen(z);
                    p.rect_filled(z, 2.0, t.accent.0.gamma_multiply(0.32));
                    tools = Some(tools.map_or(z, |r: Rect| r.union(z)));
                }
            }
        }

        // Ask for what is on screen, then its neighbours, then drop the rest.
        let near = (first.saturating_sub(2)..=(last + 3).min(b.info.sizes.len() - 1)).collect::<Vec<_>>();
        let mut want: Vec<Shot> = near.iter().map(|p| shot(*p)).collect();
        want.sort_by_key(|z| (z.page < first || z.page > last, z.page < first, z.page));
        v.textures.retain(|p, _| near.contains(p));
        want.retain(|z| v.textures.get(&z.page).is_none_or(|(have, _)| have != z));
        if want != v.asked {
            engine.send(ToEngine::Want(want.clone()));
            v.asked = want;
        }
    });

    let zoom = ui.input(|i| i.zoom_delta());
    if (zoom - 1.0).abs() > 0.001 && ui.rect_contains_pointer(ui.max_rect()) {
        out.push(Action::SetZoom(Zoom::Fixed(scale * zoom)));
    }
    tools
}

fn marker(t: &Theme) -> Color32 {
    Color32::from_rgb(255, 196, 0).gamma_multiply(if t.dark { 0.35 } else { 0.45 })
}

fn search_hits(chars: &[char], query: &str) -> Vec<std::ops::Range<usize>> {
    if query.trim().chars().count() < 2 { Vec::new() } else { doc::find(chars, query) }
}

/// Merge character boxes into one band per line.
fn bands(boxes: &[[f32; 4]]) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    for b in boxes.iter().filter(|b| b[2] > b[0] && b[3] > b[1]) {
        match out.last_mut() {
            Some(l) if (b[1] + b[3]) / 2.0 > l[1] && (b[1] + b[3]) / 2.0 < l[3] && b[0] < l[2] + 40.0 && b[2] > l[0] => {
                *l = [l[0].min(b[0]), l[1].min(b[1]), l[2].max(b[2]), l[3].max(b[3])];
            }
            _ => out.push(*b),
        }
    }
    out
}

/// The gap between characters closest to a point. Unless `near`, the point
/// has to be on or beside some text.
fn nearest(text: &PageText, x: f32, y: f32, near: bool) -> Option<usize> {
    let mut best = (f32::MAX, 0);
    for (i, b) in text.boxes.iter().enumerate().filter(|(_, b)| b[2] > b[0]) {
        let dx = (b[0] - x).max(x - b[2]).max(0.0);
        let dy = (b[1] - y).max(y - b[3]).max(0.0);
        // Being on the right line matters more than being close sideways.
        let d = dx + dy * 12.0;
        if d < best.0 {
            best = (d, if x > (b[0] + b[2]) / 2.0 { i + 1 } else { i });
        }
    }
    (best.0 < if near { f32::MAX } else { 30.0 }).then_some(best.1)
}

/// Drag to select, double-click for a word, click to clear.
fn select<'a>(
    ui: &Ui,
    r: &egui::Response,
    b: &OpenBook,
    spot_at: impl Fn(Pos2, bool) -> Option<Spot>,
    chars: impl Fn(usize) -> Option<&'a [char]>,
    out: &mut Out,
) {
    let Some(pointer) = r.interact_pointer_pos().or(r.hover_pos()) else { return };
    if r.hovered() && spot_at(pointer, false).is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    if r.double_clicked() {
        if let Some((page, at)) = spot_at(pointer, false)
            && let Some(chars) = chars(page)
        {
            let word = |c: &char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-');
            let at = at.min(chars.len());
            let from = at - chars[..at].iter().rev().take_while(|c| word(c)).count();
            let to = at + chars[at..].iter().take_while(|c| word(c)).count();
            if to > from {
                out.push(Action::Select(Some(Selection { from: (page, from), to: (page, to), done: true })));
            }
        }
    } else if r.drag_started_by(egui::PointerButton::Primary) {
        // Start from where the button went down, not where the drag was noticed.
        let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
        let sel = spot_at(from, false).map(|s| Selection { from: s, to: s, done: false });
        out.push(Action::Select(sel));
    } else if r.dragged_by(egui::PointerButton::Primary) || r.drag_stopped() {
        if let Some(sel) = b.selection
            && let Some(to) = spot_at(pointer, true)
        {
            let next = Selection { to, done: r.drag_stopped(), ..sel };
            if next != sel {
                out.push(Action::Select(Some(next)));
            }
        }
        // Keep going past the edge of the window.
        let clip = ui.clip_rect();
        let past = (pointer.y - clip.bottom() + 24.0).max(0.0) - (clip.top() + 24.0 - pointer.y).max(0.0);
        if past != 0.0 && r.dragged() {
            ui.scroll_with_delta_animation(vec2(0.0, -past * 0.4), egui::style::ScrollAnimation::none());
            ui.ctx().request_repaint();
        }
    } else if r.clicked() && b.selection.is_some() {
        out.push(Action::Select(None));
    }
}

// Text that reflows

#[allow(clippy::too_many_arguments)]
fn flowing(
    ui: &mut Ui,
    s: &State,
    v: &mut ReaderView,
    page: Option<Arc<FlowPage>>,
    query: &str,
    font: f32,
    t: &Theme,
    out: &mut Out,
) -> Option<Rect> {
    let b = s.book.as_ref()?;
    let here = b.page;
    ui.painter().rect_filled(ui.max_rect(), 0.0, t.paper.0);
    if b.info.kind == Kind::Paged {
        text_bar(ui, s, t, out);
    }
    let Some(page) = page else {
        no_text(ui, s, t, out);
        return None;
    };

    let width = (ui.available_width() - 2.0 * MARGIN).min(COLUMN * (font / 18.0).max(0.8));
    let look = (width.round() as u32, (font * 10.0) as u32, t.id.clone());
    if v.flow.as_ref().is_none_or(|f| !Arc::ptr_eq(&f.page, &page) || f.look != look) {
        v.flow = Some(lay_out(ui, page, look, t));
    }
    let laid = v.flow.as_ref()?;

    let mut area = ScrollArea::vertical()
        .id_salt(("flow", &b.info.key))
        .auto_shrink(false)
        .scroll_source(ScrollSource::SCROLL_BAR | ScrollSource::MOUSE_WHEEL);
    if v.flow_page.replace(here) != Some(here) {
        area = area.vertical_scroll_offset(0.0);
    }
    let mut tools = None;
    area.show(ui, |ui| {
        let full = ui.available_width();
        let (rect, r) = ui.allocate_exact_size(vec2(full, laid.height + 70.0), Sense::click_and_drag());
        let origin = rect.min + vec2((full - width) / 2.0, 0.0);
        let clip = ui.clip_rect();
        let spot_at = |p: Pos2, near: bool| -> Option<Spot> {
            let at = p - origin;
            let block = laid.blocks.iter().filter(|l| l.start.is_some()).min_by(|a, b| {
                let d = |l: &Laid| (l.pos.y - at.y).max(at.y - l.pos.y - l.galley.size().y).max(0.0);
                d(a).total_cmp(&d(b))
            })?;
            if !near && (at.x < -20.0 || at.x > width + 20.0 || at.y < 0.0 || at.y > laid.height) {
                return None;
            }
            let i = block.galley.cursor_from_pos(at - block.pos).index;
            Some((here, block.start? + usize::from(i)))
        };
        select(ui, &r, b, spot_at, |_| Some(laid.page.chars.as_slice()), out);

        let chosen = b.selection.and_then(|x| x.on_page(here, laid.page.chars.len()));
        let hits = search_hits(&laid.page.chars, query);
        for l in &laid.blocks {
            let at = origin + l.pos;
            let area = Rect::from_min_size(at, l.galley.size());
            if !area.expand(20.0).intersects(clip) {
                continue;
            }
            if let Some(start) = l.start {
                let len = l.galley.text().chars().count();
                let paint = |range: &std::ops::Range<usize>, color: Color32| -> Option<Rect> {
                    let from = range.start.max(start) - start;
                    let to = range.end.min(start + len).checked_sub(start)?;
                    let mut all: Option<Rect> = None;
                    if from < to {
                        for z in galley_bands(&l.galley, from, to) {
                            let z = z.translate(at.to_vec2());
                            ui.painter().rect_filled(z, 2.0, color);
                            all = Some(all.map_or(z, |a| a.union(z)));
                        }
                    }
                    all
                };
                for h in &hits {
                    paint(h, marker(t));
                }
                if let Some(c) = &chosen
                    && let Some(z) = paint(c, t.accent.0.gamma_multiply(0.32))
                {
                    tools = Some(tools.map_or(z, |a: Rect| a.union(z)));
                }
            }
            ui.painter().galley(at, l.galley.clone(), t.ink.0);
        }

        let foot = Rect::from_min_size(origin + vec2(0.0, laid.height + 14.0), vec2(width, 36.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(foot), |ui| {
            ui.horizontal(|ui| {
                if here > 0 && style::chip(ui, t, &format!("{}  Previous", icon::ARROW_LEFT)).clicked() {
                    out.push(Action::Cmd(Cmd::PrevPage));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let more = here + 1 < b.info.len();
                    if more && style::chip(ui, t, &format!("Next  {}", icon::ARROW_RIGHT)).clicked() {
                        out.push(Action::Cmd(Cmd::NextPage));
                    }
                });
            });
        });
    });
    tools
}

fn galley_bands(g: &Galley, from: usize, to: usize) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut at = 0;
    for row in &g.rows {
        let len = usize::from(row.char_count_excluding_newline());
        let (a, b) = (from.max(at), to.min(at + len));
        if a < b {
            let x = |i: usize| row.pos.x + row.x_offset((i - at).into());
            out.push(Rect::from_min_max(pos2(x(a), row.min_y()), pos2(x(b), row.max_y())));
        }
        at += usize::from(row.char_count_including_newline());
    }
    out
}

fn lay_out(ui: &Ui, page: Arc<FlowPage>, look: (u32, u32, String), t: &Theme) -> FlowLayout {
    let width = look.0 as f32;
    let size = look.1 as f32 / 10.0;
    let mut y = 34.0;
    let mut blocks = Vec::new();
    for b in &page.blocks {
        let (font, before, indent) = match &b.style {
            Style::Heading(n) => {
                let k = [1.75, 1.45, 1.22, 1.1, 1.0, 1.0][usize::from(n.saturating_sub(1)).min(5)];
                (style::strong(size * k), size * 1.3, 0.0)
            }
            Style::Code => (FontId::monospace(size * 0.82), size * 0.8, 14.0),
            Style::Row => (FontId::proportional(size * 0.86), size * 0.35, 0.0),
            Style::Quote => (style::serif(size), size * 0.8, 22.0),
            Style::Item { depth, .. } => (style::serif(size), size * 0.4, 26.0 * (*depth as f32 + 1.0)),
            Style::Body | Style::Rule => (style::serif(size), size * 0.8, 0.0),
        };
        if !blocks.is_empty() {
            y += before;
        }
        if b.style == Style::Rule {
            let g = ui.painter().layout_no_wrap("•   •   •".into(), FontId::proportional(size * 0.7), t.muted.0);
            blocks.push(Laid { pos: vec2((width - g.size().x) / 2.0, y), galley: g, start: None });
            y += size;
            continue;
        }
        if let Style::Item { marker, .. } = &b.style {
            let g = ui.painter().layout_no_wrap(marker.clone(), font.clone(), t.muted.0);
            blocks.push(Laid { pos: vec2(indent - 8.0 - g.size().x, y), galley: g, start: None });
        }
        let quiet = b.style == Style::Quote;
        let base = if quiet { style::mix(t.ink.0, t.paper.0, 0.25) } else { t.ink.0 };
        let mut job = LayoutJob::default();
        job.wrap.max_width = width - indent;
        for (range, em) in &b.spans {
            let text: String = page.chars[range.clone()].iter().collect();
            let mut format = TextFormat::simple(font.clone(), base);
            format.line_height = Some(font.size * if matches!(b.style, Style::Heading(_)) { 1.25 } else { 1.6 });
            format.italics = em.italic;
            if em.bold && font.family == style::serif(1.0).family {
                format.coords.push("wght", 700.0);
            }
            if em.code {
                format.font_id = FontId::monospace(font.size * 0.85);
            }
            job.append(&text, 0.0, format);
        }
        let g = ui.painter().layout_job(job);
        let height = g.size().y;
        blocks.push(Laid { galley: g, pos: vec2(indent, y), start: Some(b.range.start) });
        y += height;
    }
    FlowLayout { page, look, blocks, height: y }
}

/// Where the clean text came from, and what can be done about it.
fn text_bar(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    let Some(b) = &s.book else { return };
    egui::Frame::new().fill(t.panel.0).inner_margin(egui::Margin::symmetric(14, 7)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if style::chip(ui, t, &format!("{}  Export", icon::EXPORT)).clicked() {
                    out.push(Action::ExportText);
                }
                if s.queue.job.is_some() {
                    if style::chip(ui, t, "Stop").clicked() {
                        out.push(Action::StopTranscribing);
                    }
                    ui.label(RichText::new(format!("{} of {}", s.queue.done + 1, s.queue.total)).color(t.muted.0));
                    ui.spinner();
                } else {
                    transcribe_menu(ui, s, t, out);
                }
                let from = match b.transcripts.get(&b.page) {
                    Some(tr) => format!("Page {} · transcribed by {}", b.page + 1, tr.by),
                    None if b.best_text(b.page).is_none() => format!("Page {} · no text yet", b.page + 1),
                    None => format!("Page {} · text from the file", b.page + 1),
                };
                let g = style::one_line(ui, &from, FontId::proportional(12.5), t.muted.0, ui.available_width() - 8.0);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.label(g));
            });
        });
    });
}

fn transcribe_menu(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    let Some(b) = &s.book else { return };
    let r = style::chip(ui, t, &format!("{}  Transcribe  {}", icon::SCAN, icon::CARET_DOWN));
    egui::Popup::menu(&r).show(|ui| {
        ui.set_width(270.0);
        let left = b.info.len() - b.transcripts.len();
        if ui.button("This page").clicked() {
            out.push(Action::Transcribe(Scope::Page));
        }
        let all = ui.add_enabled(left > 0, egui::Button::new(format!("All {left} remaining pages")));
        if all.clicked() {
            out.push(Action::Transcribe(Scope::Book));
        }
        let p = s.provider();
        let place = if p.local { "It runs on this computer." } else { "Each page is sent as a picture." };
        let text = format!("{} reads the page, including scans, tables and formulas. {place}", p.name);
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(t.muted.0)).wrap());
    });
}

fn no_text(ui: &mut Ui, s: &State, t: &Theme, out: &mut Out) {
    let Some(b) = &s.book else { return };
    let reading = b.texts.get(b.page).is_some_and(Option::is_none);
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.3);
        if reading || s.queue.job.is_some() {
            ui.spinner();
            return;
        }
        ui.label(RichText::new("This page is a picture").font(style::strong(18.0)));
        ui.label(RichText::new("It has no text to select or search until it is transcribed.").color(t.muted.0));
        ui.add_space(8.0);
        if style::primary(ui, t, "Transcribe this page").clicked() {
            out.push(Action::Transcribe(Scope::Page));
        }
    });
}

// Tools beside a selection

fn selection_tools(ui: &Ui, s: &State, t: &Theme, around: Rect, out: &mut Out) {
    let done = s.book.as_ref().and_then(|b| b.selection).is_some_and(|x| x.done);
    let window = ui.max_rect();
    if !done || !around.intersects(window) {
        return;
    }
    let below = around.bottom() + 54.0 < window.bottom();
    let (anchor, at) = if below {
        (Align2::CENTER_TOP, pos2(around.center().x, around.bottom() + 8.0))
    } else {
        let top = (around.top() - 8.0).clamp(window.top() + 54.0, window.bottom() - 8.0);
        (Align2::CENTER_BOTTOM, pos2(around.center().x, top))
    };
    egui::Area::new(Id::unique("selection-tools"))
        .order(Order::Foreground)
        .pivot(anchor)
        .fixed_pos(at)
        .constrain_to(window)
        .show(ui.ctx(), |ui| {
            style::card(t).inner_margin(4.0).shadow(ui.visuals().popup_shadow).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let flat = |ui: &mut Ui, text: String| {
                        ui.add(egui::Button::new(RichText::new(text).size(13.0)).fill(t.raised.0))
                    };
                    for a in s.tables.assists.row.iter().filter(|a| a.on.contains(&Place::Selection)) {
                        let text = format!("{}  {}", style::named_icon(&a.icon), a.label);
                        if flat(ui, text).clicked() {
                            out.push(Action::Assist(a.id.clone()));
                        }
                    }
                    if flat(ui, format!("{}  Copy", icon::COPY)).clicked() {
                        out.push(Action::Cmd(Cmd::Copy));
                    }
                });
            });
        });
}
