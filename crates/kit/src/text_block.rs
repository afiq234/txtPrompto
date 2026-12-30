//! A laid-out piece of text that can say which character is where, for views
//! that let people select or highlight parts of it.

use std::ops::Range;

use gpui_kit::*;

struct Line {
    /// Byte in the block where this line starts.
    start: usize,
    /// Byte in the line where each wrapped row starts.
    rows: Vec<usize>,
    /// First row of this line, counted from the top of the block.
    row: usize,
    shaped: WrappedLine,
}

/// All positions are in characters, not bytes.
pub struct TextBlock {
    lines: Vec<Line>,
    /// The byte where each character starts, and the end.
    bytes: Vec<usize>,
    rows: usize,
    line_height: Pixels,
    width: Pixels,
    /// What it was shaped from.
    text: String,
    size: Pixels,
    runs: Vec<TextRun>,
}

impl TextBlock {
    pub fn shape(
        text: &str,
        size: Pixels,
        line_height: Pixels,
        runs: &[TextRun],
        width: Option<Pixels>,
        window: &Window,
    ) -> Self {
        let bytes = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
        let shaped = window
            .text_system()
            .shape_text(SharedString::from(text.to_owned()), size, runs, width, None)
            .unwrap_or_default();
        let (mut start, mut row, mut widest) = (0, 0, px(0.0));
        let mut lines = Vec::new();
        for shaped in shaped {
            let breaks = shaped.wrap_boundaries().iter().map(|b| shaped.runs()[b.run_ix].glyphs[b.glyph_ix].index);
            let rows: Vec<usize> = [0].into_iter().chain(breaks).collect();
            let (first, len) = (row, shaped.len());
            row += rows.len();
            widest = widest.max(shaped.width());
            lines.push(Line { start, rows, row: first, shaped });
            start += len + 1;
        }
        let (text, runs) = (text.to_owned(), runs.to_vec());
        Self { lines, bytes, rows: row.max(1), line_height, width: widest, text, size, runs }
    }

    /// The same text at another size and strength, broken into the same rows,
    /// so that everything is where it was, only `scale` times as far.
    pub fn redrawn(&self, scale: f32, opacity: f32, window: &Window) -> Self {
        let mut lines = Vec::new();
        for line in &self.lines {
            for (i, from) in line.rows.iter().enumerate() {
                let to = line.rows.get(i + 1).copied().unwrap_or(line.shaped.len());
                let part = line.start + from..line.start + to;
                let runs = runs_within(&self.runs, &part, opacity);
                let text = SharedString::from(self.text[part.clone()].to_owned());
                let shaped = window.text_system().shape_text(text, self.size * scale, &runs, None, None);
                if let Some(shaped) = shaped.ok().and_then(|s| s.into_iter().next()) {
                    lines.push(Line { start: part.start, rows: vec![0], row: line.row + i, shaped });
                }
            }
        }
        Self {
            lines,
            bytes: self.bytes.clone(),
            rows: self.rows,
            line_height: self.line_height * scale,
            width: self.width * scale,
            text: self.text.clone(),
            size: self.size * scale,
            runs: runs_within(&self.runs, &(0..self.text.len()), opacity),
        }
    }

    /// Characters in the block.
    pub fn len(&self) -> usize {
        self.bytes.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn size(&self) -> Size<Pixels> {
        size(self.width, self.line_height * self.rows as f32)
    }

    /// The gap between characters closest to a point in the block.
    pub fn index_at(&self, at: Point<Pixels>) -> usize {
        let row = ((at.y / self.line_height).max(0.0) as usize).min(self.rows - 1);
        let Some(line) = self.lines.iter().rfind(|l| l.row <= row) else { return 0 };
        let y = self.line_height * ((row - line.row) as f32 + 0.5);
        let found = line.shaped.closest_index_for_position(point(at.x.max(px(0.0)), y), self.line_height);
        let byte = line.start + found.unwrap_or_else(|i| i);
        self.bytes.partition_point(|b| *b < byte).min(self.len())
    }

    /// One box per row covering a range of characters.
    pub fn bands(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let last = self.len();
        let (from, to) = (self.bytes[range.start.min(last)], self.bytes[range.end.min(last)]);
        let mut out = Vec::new();
        for line in &self.lines {
            for (i, row_start) in line.rows.iter().enumerate() {
                let row_end = line.rows.get(i + 1).copied().unwrap_or(line.shaped.len());
                let a = from.max(line.start + row_start);
                let b = to.min(line.start + row_end);
                if a >= b {
                    continue;
                }
                let x = |byte: usize| line.shaped.unwrapped_layout.x_for_index(byte - line.start);
                let left = x(line.start + row_start);
                let top = self.line_height * (line.row + i) as f32;
                out.push(Bounds::from_corners(
                    point(x(a) - left, top),
                    point(x(b) - left, top + self.line_height),
                ));
            }
        }
        out
    }

    pub fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let seen = window.content_mask().bounds;
        for line in &self.lines {
            let at = origin + point(px(0.0), self.line_height * line.row as f32);
            // Letters may reach a little over their line.
            let bottom = at.y + self.line_height * line.rows.len() as f32;
            if bottom + self.line_height < seen.top() || at.y - self.line_height > seen.bottom() {
                continue;
            }
            // GPUI skips letters by how tall the font is, measured from the top
            // of the line. Without the space around a row, that is where they are.
            let layout = &line.shaped.unwrapped_layout;
            let tight = (layout.ascent + layout.descent).min(self.line_height);
            let (at, height) = if line.rows.len() == 1 {
                (at + point(px(0.0), (self.line_height - tight) / 2.0), tight)
            } else {
                (at, self.line_height)
            };
            line.shaped.paint(at, height, TextAlign::Left, None, window, cx).ok();
        }
    }
}

/// The styles of a part of the text, which is counted in bytes.
fn runs_within(runs: &[TextRun], part: &Range<usize>, opacity: f32) -> Vec<TextRun> {
    let mut start = 0;
    let mut out = Vec::new();
    for run in runs {
        let end = start + run.len;
        let len = end.min(part.end).saturating_sub(start.max(part.start));
        if len > 0 {
            out.push(TextRun { len, color: run.color.opacity(opacity), ..run.clone() });
        }
        start = end;
    }
    out
}
