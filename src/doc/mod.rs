//! Books. Whatever the file format, the rest of the app sees a `Book` with
//! numbered pages and text per page.

pub mod engine;
pub mod epub;
pub mod flow;

use std::{path::PathBuf, sync::Arc};

pub use flow::FlowPage;

pub const EXTENSIONS: &[&str] =
    &["pdf", "epub", "md", "markdown", "txt", "text", "html", "htm", "xhtml", "png", "jpg", "jpeg", "webp"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Fixed pages drawn as pictures: PDF and scans.
    Paged,
    /// Text that reflows to the window: EPUB, Markdown, plain text, HTML.
    Flow,
}

#[derive(Clone, Debug)]
pub struct OutlineItem {
    pub title: String,
    pub depth: usize,
    pub page: usize,
}

#[derive(Clone, Debug)]
pub struct Book {
    pub path: PathBuf,
    /// Fingerprint of the content, so notes follow a file that moves.
    pub key: String,
    pub title: String,
    pub kind: Kind,
    /// Width and height of each page in points. Zero for flowing books.
    pub sizes: Vec<[f32; 2]>,
    pub flow: Vec<Arc<FlowPage>>,
    pub outline: Vec<OutlineItem>,
}

impl Book {
    pub fn len(&self) -> usize {
        self.sizes.len().max(self.flow.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The text of one page. `boxes` holds one [left, top, right, bottom] per
/// character, in points from the top left, and is empty for flowing books.
#[derive(Clone, Debug, Default)]
pub struct PageText {
    pub chars: Vec<char>,
    pub boxes: Vec<[f32; 4]>,
}

struct Line {
    text: String,
    left: f32,
    right: f32,
    top: f32,
    height: f32,
}

impl PageText {
    /// Too little text to be a real text layer, so this is a picture of a page.
    pub fn is_scan(&self) -> bool {
        self.chars.iter().filter(|c| !c.is_whitespace()).take(20).count() < 20
    }

    fn lines(&self) -> Vec<Line> {
        let mut out = Vec::new();
        let mut start = 0;
        for end in 0..=self.chars.len() {
            if end < self.chars.len() && self.chars[end] != '\n' {
                continue;
            }
            let text: String = self.chars[start..end].iter().collect();
            let boxes = self.boxes.get(start..end).unwrap_or(&[]);
            let mut line =
                Line { text: text.trim().to_owned(), left: f32::MAX, right: 0.0, top: f32::MAX, height: 0.0 };
            for b in boxes.iter().filter(|b| b[2] > b[0]) {
                line.left = line.left.min(b[0]);
                line.right = line.right.max(b[2]);
                line.top = line.top.min(b[1]);
                line.height = line.height.max(b[3] - b[1]);
            }
            if !line.text.is_empty() {
                out.push(line);
            }
            start = end + 1;
        }
        out
    }

    /// Rebuild paragraphs and headings from where the lines sit on the page.
    pub fn to_markdown(&self) -> String {
        if self.boxes.is_empty() {
            return self.chars.iter().collect();
        }
        let lines = self.lines();
        let height = rank(lines.iter().map(|l| l.height).collect(), 0.5);
        // Below the middle, so short pages with many gaps still show the
        // spacing inside a paragraph.
        let pitch = rank(lines.windows(2).map(|w| w[1].top - w[0].top).filter(|d| *d > 1.0).collect(), 0.35);
        let right = lines.iter().map(|l| l.right).fold(0.0, f32::max);
        let heading = |l: &Line| l.height > height * 1.25 && l.text.chars().count() < 120;

        let mut out = String::new();
        for (i, line) in lines.iter().enumerate() {
            let text = escape(&line.text);
            if i == 0 {
                out += if heading(line) { "## " } else { "" };
                out += &text;
                continue;
            }
            let prev = &lines[i - 1];
            let step = line.top - prev.top;
            let ended = prev.text.ends_with(['.', '!', '?', ':', '"', '”', '’', ')']);
            let breaks = heading(line) != heading(prev)
                || step > pitch * 1.4
                || (ended && prev.right < right - 60.0 && step > 1.0)
                || (step > 1.0 && line.left > prev.left + height * 0.8 && ended);
            if breaks {
                out += "\n\n";
                out += if heading(line) { "## " } else { "" };
            } else {
                out.push('\n');
            }
            out += &text;
        }
        unwrap_lines(&out)
    }
}

/// The value a given share of the way through the sorted list.
fn rank(mut v: Vec<f32>, share: f32) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get((v.len() as f32 * share) as usize).copied().unwrap_or(0.0)
}

/// Keep characters that Markdown would otherwise take as formatting.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '*' | '_' | '`' | '<' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    if out.starts_with(['#', '>', '+', '-', '=']) {
        out.insert(0, '\\');
    }
    out
}

/// Join wrapped lines, rejoining words split by a hyphen. Blank lines stay.
pub fn unwrap_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for line in s.split('\n') {
        let line = line.trim();
        if line.is_empty() {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out += "\n\n";
            }
            continue;
        }
        if out.is_empty() || out.ends_with('\n') {
        } else if line.starts_with(|c: char| c.is_lowercase())
            && out.ends_with('-')
            && out.chars().rev().nth(1).is_some_and(char::is_alphabetic)
        {
            out.pop();
        } else {
            out.push(' ');
        }
        out += line;
    }
    out.trim_end().to_owned()
}

/// Every place `query` occurs, ignoring case.
pub fn find(chars: &[char], query: &str) -> Vec<std::ops::Range<usize>> {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    // A phrase may be split over a line break on the page.
    let same = |a: char, b: char| lower(a) == b || (b == ' ' && a.is_whitespace());
    let q: Vec<char> = query.trim().chars().map(lower).collect();
    if q.is_empty() || chars.len() < q.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= chars.len() {
        if q.iter().enumerate().all(|(k, c)| same(chars[i + k], *c)) {
            out.push(i..i + q.len());
            i += q.len();
        } else {
            i += 1;
        }
    }
    out
}

/// FNV-1a, which gives the same key on every machine and version.
pub fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}-{}", bytes.len())
}
