//! Flowing text: Markdown in, blocks with styled spans out.

use std::ops::Range;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Debug, PartialEq)]
pub enum Style {
    Body,
    Heading(u8),
    Quote,
    Code,
    Item { depth: usize, marker: String },
    Row,
    Rule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Emphasis {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub style: Style,
    /// Characters of the page this block covers.
    pub range: Range<usize>,
    pub spans: Vec<(Range<usize>, Emphasis)>,
}

#[derive(Clone, Debug, Default)]
pub struct FlowPage {
    pub chars: Vec<char>,
    pub blocks: Vec<Block>,
}

struct Builder {
    page: FlowPage,
    start: Option<usize>,
    spans: Vec<(Range<usize>, Emphasis)>,
    style: Style,
}

impl Builder {
    fn begin(&mut self, style: Style) {
        self.end();
        if !self.page.chars.is_empty() {
            self.page.chars.extend(['\n', '\n']);
        }
        self.start = Some(self.page.chars.len());
        self.style = style;
    }

    fn push(&mut self, text: &str, em: Emphasis) {
        if self.start.is_none() {
            self.begin(Style::Body);
        }
        let from = self.page.chars.len();
        self.page.chars.extend(text.chars());
        self.spans.push((from..self.page.chars.len(), em));
    }

    fn end(&mut self) {
        let Some(start) = self.start.take() else { return };
        let end = self.page.chars.len();
        let spans = std::mem::take(&mut self.spans);
        if end > start || self.style == Style::Rule {
            self.page.blocks.push(Block { style: self.style.clone(), range: start..end, spans });
        }
    }
}

pub fn from_markdown(md: &str) -> FlowPage {
    let mut b = Builder { page: FlowPage::default(), start: None, spans: Vec::new(), style: Style::Body };
    let mut em = Emphasis::default();
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut quote = 0;
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES;

    for event in Parser::new_ext(md, options) {
        match event {
            Event::Start(tag) => match tag {
                // A paragraph inside a list item continues that item's block.
                Tag::Paragraph if b.start.is_none() || lists.is_empty() => {
                    b.begin(if quote > 0 { Style::Quote } else { Style::Body });
                }
                Tag::Heading { level, .. } => b.begin(Style::Heading(level_number(level))),
                Tag::BlockQuote(_) => quote += 1,
                Tag::CodeBlock(_) => b.begin(Style::Code),
                Tag::List(first) => lists.push(first),
                Tag::Item => {
                    let depth = lists.len().saturating_sub(1);
                    let marker = match lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}.", *n - 1)
                        }
                        _ => "•".into(),
                    };
                    b.begin(Style::Item { depth, marker });
                }
                Tag::TableHead | Tag::TableRow => b.begin(Style::Row),
                Tag::Strong => em.bold = true,
                Tag::Emphasis => em.italic = true,
                Tag::Image { .. } => b.push("[image: ", em),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph if !lists.is_empty() => {}
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::Item => b.end(),
                TagEnd::TableHead | TagEnd::TableRow => b.end(),
                TagEnd::TableCell => b.push("    ", em),
                TagEnd::BlockQuote(_) => quote -= 1,
                TagEnd::List(_) => drop(lists.pop()),
                TagEnd::Strong => em.bold = false,
                TagEnd::Emphasis => em.italic = false,
                TagEnd::Image => b.push("]", em),
                _ => {}
            },
            Event::Text(t) => {
                let code = b.style == Style::Code && b.start.is_some();
                b.push(if code { t.trim_end_matches('\n') } else { &t }, em);
            }
            Event::Code(t) => b.push(&t, Emphasis { code: true, ..em }),
            Event::InlineMath(t) | Event::DisplayMath(t) => b.push(&t, Emphasis { code: true, ..em }),
            Event::SoftBreak => b.push(" ", em),
            Event::HardBreak => b.push("\n", em),
            Event::FootnoteReference(t) => b.push(&format!("[{t}]"), em),
            Event::Rule => {
                b.begin(Style::Rule);
                b.end();
            }
            Event::Html(_) | Event::InlineHtml(_) | Event::TaskListMarker(_) => {}
        }
    }
    b.end();
    b.page
}

fn level_number(level: HeadingLevel) -> u8 {
    level as u8
}

/// Plain text keeps its own line breaks only where they look deliberate.
pub fn from_plain(text: &str) -> FlowPage {
    let mut b = Builder { page: FlowPage::default(), start: None, spans: Vec::new(), style: Style::Body };
    let lines: Vec<&str> = text.lines().collect();
    let wrapped = lines.iter().any(|l| l.len() > 50) && lines.iter().all(|l| l.chars().count() <= 100);
    let normal = text.replace("\r\n", "\n");
    let paragraphs: Vec<String> = if wrapped {
        normal.split("\n\n").map(super::unwrap_lines).collect()
    } else {
        normal.split("\n\n").map(|p| p.trim_matches('\n').to_owned()).collect()
    };
    for p in paragraphs.iter().filter(|p| !p.trim().is_empty()) {
        b.begin(Style::Body);
        b.push(p, Emphasis::default());
        b.end();
    }
    b.page
}

/// Cut a long text into pages at headings, or at paragraph ends when there
/// are none. Returns each page's Markdown with its title.
pub fn split_markdown(md: &str) -> Vec<(String, String)> {
    const LONG: usize = 12_000;
    let mut pages: Vec<(String, String)> = Vec::new();
    let mut current = String::new();
    let mut title = String::new();
    let mut fenced = false;
    for line in md.lines() {
        if line.starts_with("```") || line.starts_with("~~~") {
            fenced = !fenced;
        }
        let heading = (!fenced)
            .then(|| line.strip_prefix("# ").or_else(|| line.strip_prefix("## ")))
            .flatten();
        let full = !fenced && line.is_empty() && current.len() > LONG;
        if (heading.is_some() && current.len() > 1500) || full {
            pages.push((std::mem::take(&mut title), std::mem::take(&mut current)));
        }
        if let Some(h) = heading
            && title.is_empty()
        {
            title = h.trim().trim_matches(['*', '_', '#', ' ']).to_owned();
        }
        current.push_str(line);
        current.push('\n');
    }
    if !current.trim().is_empty() || pages.is_empty() {
        pages.push((title, current));
    }
    pages
}
