//! Laying out text that reflows.

use std::sync::Arc;

use gpui_kit::{component::ActiveTheme, *};
use promto_kit::TextBlock;

use crate::{
    color::Rgb,
    doc::{FlowPage, flow::Style},
    ui::style::hsla,
};

/// Everything the layout depends on besides the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub width: f32,
    pub font: SharedString,
    pub size: f32,
    pub line_height: f32,
    pub ink: Rgb,
    pub paper: Rgb,
    pub muted: Rgb,
}

pub struct Laid {
    pub block: TextBlock,
    pub at: Point<Pixels>,
    /// First character of the page in this block, or `None` for decoration.
    pub start: Option<usize>,
}

pub struct FlowLayout {
    pub page: Arc<FlowPage>,
    pub look: Look,
    pub blocks: Vec<Laid>,
    pub height: f32,
}

impl FlowLayout {
    /// Draw what is near `view`.
    pub fn paint(&self, origin: Point<Pixels>, view: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        for l in &self.blocks {
            let at = origin + l.at;
            if Bounds::new(at, l.block.size()).dilate(px(20.0)).intersects(&view) {
                l.block.paint(at, window, cx);
            }
        }
    }

    pub fn new(page: Arc<FlowPage>, look: Look, window: &Window, cx: &App) -> Self {
        let size = look.size;
        let mono = cx.theme().mono_font_family.clone();
        let mut y = 34.0;
        let mut blocks = Vec::new();
        let run = |len: usize, family: &SharedString, color: Hsla| TextRun {
            len,
            font: font(family.clone()),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let muted = hsla(look.muted);
        for b in &page.blocks {
            let heading = matches!(b.style, Style::Heading(_));
            // Font size, space before, and how far in from the left.
            let (points, before, indent) = match &b.style {
                Style::Heading(n) => {
                    let k = [1.75, 1.45, 1.22, 1.1, 1.0, 1.0][usize::from(n.saturating_sub(1)).min(5)];
                    (size * k, size * 1.3, 0.0)
                }
                Style::Code => (size * 0.82, size * 0.8, 14.0),
                Style::Row => (size * 0.86, size * 0.35, 0.0),
                Style::Quote => (size, size * 0.8, 22.0),
                Style::Item { depth, .. } => (size, size * 0.4, 26.0 * (*depth as f32 + 1.0)),
                Style::Body | Style::Rule => (size, size * 0.8, 0.0),
            };
            if !blocks.is_empty() {
                y += before;
            }
            let line = px(points * if heading { look.line_height.min(1.25) } else { look.line_height });
            let decoration = |text: &str, points: f32| {
                TextBlock::shape(text, px(points), line, &[run(text.len(), &look.font, muted)], None, window)
            };
            if b.style == Style::Rule {
                let block = decoration("•   •   •", size * 0.7);
                let x = (px(look.width) - block.size().width) / 2.0;
                blocks.push(Laid { block, at: point(x, px(y)), start: None });
                y += f32::from(line);
                continue;
            }
            if let Style::Item { marker, .. } = &b.style {
                let block = decoration(marker, points);
                let x = px(indent - 8.0) - block.size().width;
                blocks.push(Laid { block, at: point(x, px(y)), start: None });
            }
            let ink = if b.style == Style::Quote { look.ink.mix(look.paper, 0.25) } else { look.ink };
            let mut text = String::new();
            let mut runs = Vec::new();
            for (range, em) in &b.spans {
                let from = text.len();
                text.extend(&page.chars[range.clone()]);
                let family = if em.code || b.style == Style::Code { &mono } else { &look.font };
                let mut run = run(text.len() - from, family, hsla(ink));
                if em.bold || heading {
                    run.font.weight = FontWeight::BOLD;
                }
                if em.italic {
                    run.font.style = FontStyle::Italic;
                }
                if run.len > 0 {
                    runs.push(run);
                }
            }
            let block = TextBlock::shape(&text, px(points), line, &runs, Some(px(look.width - indent)), window);
            let height = f32::from(block.size().height);
            blocks.push(Laid { block, at: point(px(indent), px(y)), start: Some(b.range.start) });
            y += height;
        }
        Self { page, look, blocks, height: y }
    }

    /// The character nearest to a point. Unless `near`, the point has to be
    /// on or beside the text.
    pub fn index_at(&self, at: Point<Pixels>, near: bool) -> Option<usize> {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        if !near && (x < -20.0 || x > self.look.width + 20.0 || y < 0.0 || y > self.height) {
            return None;
        }
        let away = |l: &Laid| (l.at.y - at.y).max(at.y - l.at.y - l.block.size().height).max(px(0.0));
        let block = self
            .blocks
            .iter()
            .filter(|l| l.start.is_some())
            .min_by(|a, b| f32::from(away(a)).total_cmp(&f32::from(away(b))))?;
        Some(block.start? + block.block.index_at(at - block.at))
    }

    /// The boxes covering a range of the page's characters.
    pub fn bands(&self, range: &std::ops::Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut out = Vec::new();
        for l in &self.blocks {
            let Some(start) = l.start else { continue };
            let end = start + l.block.len();
            if range.start < end && range.end > start {
                let inside = range.start.max(start) - start..range.end.min(end) - start;
                out.extend(l.block.bands(inside).into_iter().map(|b| b + l.at));
            }
        }
        out
    }
}
