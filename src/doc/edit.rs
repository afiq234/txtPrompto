//! Changing a PDF. An `Edit` is plain data; `apply` carries one out on an open
//! document. The file the reader opened is never written to.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    ops::Range,
};

use pdfium_render::prelude::*;

use super::{PageMap, fonts, order::page_chars};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Whatever the text is set in already.
    Own,
    Sans,
    Serif,
    Mono,
    /// One of the fonts on this computer, from `fonts::families`.
    Named(&'static str),
}

/// Fonts already stored in the open document, so none goes in twice.
pub type Stored = HashMap<(Family, bool, bool), PdfFontToken>;

/// How a piece of text is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub family: Family,
    pub bold: bool,
    pub italic: bool,
    pub size: f32,
    pub color: [u8; 3],
}

impl Default for Look {
    fn default() -> Self {
        Self { family: Family::Sans, bold: false, italic: false, size: 12.0, color: [0; 3] }
    }
}

/// The parts of a look to change. `None` leaves the original alone, which
/// also keeps the original font.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Restyle {
    pub family: Option<Family>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub size: Option<f32>,
    pub color: Option<[u8; 3]>,
}

impl Restyle {
    pub fn between(from: &Look, to: &Look) -> Self {
        fn changed<T: PartialEq>(a: T, b: T) -> Option<T> {
            (a != b).then_some(b)
        }
        Self {
            family: changed(from.family, to.family),
            bold: changed(from.bold, to.bold),
            italic: changed(from.italic, to.italic),
            size: ((from.size - to.size).abs() > 0.05).then_some(to.size),
            color: changed(from.color, to.color),
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn needs_font(&self) -> bool {
        self.family.is_some() || self.bold.is_some() || self.italic.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Highlight,
    Underline,
    Strikeout,
}

/// Boxes on one page, in points from the top left as the page is shown.
pub type Patch = (usize, Vec<[f32; 4]>);

#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Put `text` in place of some characters of the page.
    Retype { page: usize, range: Range<usize>, text: String, style: Restyle },
    /// New text with its top left corner at `at`.
    Write { page: usize, at: [f32; 2], text: String, look: Look },
    /// A comment is a highlight with a `note`.
    Mark { kind: Mark, color: [u8; 3], on: Vec<Patch>, note: String },
    /// Take away the marks touching these boxes.
    Unmark { on: Vec<Patch> },
    Rotate { page: usize, clockwise: bool },
}

impl Edit {
    pub fn pages(&self) -> Vec<usize> {
        match self {
            Edit::Retype { page, .. } | Edit::Write { page, .. } | Edit::Rotate { page, .. } => vec![*page],
            Edit::Mark { on, .. } | Edit::Unmark { on } => on.iter().map(|p| p.0).collect(),
        }
    }
}

/// Carry out one edit. Gives back a remark when the result needs a look.
pub fn apply(doc: &mut PdfDocument, stored: &mut Stored, edit: &Edit) -> Result<Option<String>, String> {
    let allowed = match edit {
        Edit::Mark { .. } | Edit::Unmark { .. } => doc.permissions().can_add_or_modify_text_annotations(),
        _ => doc.permissions().can_modify_document_content(),
    };
    if matches!(allowed, Ok(false)) {
        return Err("The author of this PDF does not allow this kind of change".into());
    }
    match edit {
        Edit::Retype { page, range, text, style } => retype(doc, stored, *page, range.clone(), text, style),
        Edit::Write { page, at, text, look } => write(doc, stored, *page, *at, text, look),
        Edit::Mark { kind, color, on, note } => {
            for (page, boxes) in on {
                mark(doc, *page, *kind, *color, boxes, note).map_err(why)?;
            }
            Ok(None)
        }
        Edit::Unmark { on } => {
            let mut any = false;
            for (page, boxes) in on {
                any |= unmark(doc, *page, boxes).map_err(why)?;
            }
            if any { Ok(None) } else { Err("There are no marks on the selected text".into()) }
        }
        Edit::Rotate { page, clockwise } => {
            use PdfPageRenderRotation::*;
            let mut page = open(doc, *page)?;
            let turns = [None, Degrees90, Degrees180, Degrees270];
            let now = page.rotation().map_err(why)?;
            let at = turns.iter().position(|t| *t == now).unwrap_or(0);
            page.set_rotation(turns[(at + if *clockwise { 1 } else { 3 }) % 4]);
            Ok(Option::None)
        }
    }
}

/// How the character at `index` of a page is set.
pub fn look_at(doc: &PdfDocument, page: usize, index: usize) -> Option<Look> {
    let page = open(doc, page).ok()?;
    let text = page.text().ok()?;
    let all = text.chars();
    let chars = page_chars(&text);
    let (_, from) = chars.iter().skip(index).find(|(c, from)| !c.is_whitespace() && from.is_some())?;
    let ch = all.get((*from)?).ok()?;
    let object = ch.text_object().ok()?;
    let (_, bold, italic) = describe(&object.font());
    let color = object.fill_color().map_or([0; 3], |c| [c.red(), c.green(), c.blue()]);
    Some(Look { family: Family::Own, bold, italic, size: (em_of(&object) * 10.0).round() / 10.0, color })
}

fn why(e: PdfiumError) -> String {
    format!("The PDF engine refused this change ({e})")
}

fn open<'a>(doc: &PdfDocument<'a>, page: usize) -> Result<PdfPage<'a>, String> {
    doc.pages().get(page as PdfPageIndex).map_err(|_| format!("Could not open page {}", page + 1))
}

fn pt(v: f32) -> PdfPoints {
    PdfPoints::new(v)
}

/// Size of the text as it appears, whatever mix of size and scale made it.
fn em_of(object: &PdfPageTextObject) -> f32 {
    let scale = object.matrix().map_or(1.0, |m| m.c().hypot(m.d()));
    object.unscaled_font_size().value * scale
}

fn kind_of(name: &str) -> Option<Family> {
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    Some(if has(&["courier", "mono", "consol", "typewriter", "cmtt"]) {
        Family::Mono
    } else if has(&["sans", "arial", "helvet", "inter", "calibri", "verdana", "gothic", "roboto"]) {
        Family::Sans
    } else if has(&["times", "serif", "roman", "georgia", "garamond", "minion", "palatino", "cmr", "cmbx", "cmti"]) {
        Family::Serif
    } else {
        return None;
    })
}

fn describe(font: &PdfFont) -> (Family, bool, bool) {
    let name = font.name().to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let family = kind_of(&name).unwrap_or(match () {
        () if font.is_serif() => Family::Serif,
        () if font.is_fixed_pitch() => Family::Mono,
        () => Family::Sans,
    });
    let family = fonts::like(&font.name()).map_or(family, Family::Named);
    let bold = has(&["bold", "black", "heavy", "cmbx"]) || font.is_bold_reenforced();
    let italic = has(&["italic", "oblique", "cmti"]) || font.is_italic();
    (family, bold, italic)
}

/// Scripts whose letters join or reorder need a shaping engine.
fn needs_shaping(c: char) -> bool {
    matches!(u32::from(c), 0x0590..=0x0eff | 0x0f00..=0x109f | 0x1780..=0x17ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}

fn check_script(text: &str) -> Result<(), String> {
    match text.chars().find(|c| needs_shaping(*c)) {
        Some(c) => Err(format!("txtPromto cannot write this script into a PDF yet: {c}")),
        None => Ok(()),
    }
}

// Fonts

/// A font, and how far each character moves the pen, in ems.
type Advances = HashMap<char, f32>;

/// Set the characters on the page for a moment to see which ones the font
/// has and how wide they are.
fn probe<'a>(
    doc: &PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    font: PdfFontToken,
    chars: &BTreeSet<char>,
) -> Result<Advances, String> {
    const SIZE: f32 = 10.0;
    let list: String = chars.iter().filter(|c| !c.is_whitespace()).chain(&[' ', 'n']).collect();
    let mut object = PdfPageTextObject::new(doc, &list, font, pt(SIZE)).map_err(why)?;
    // Away from other text, which could otherwise be read as one line with it.
    object.translate(pt(-5000.0), pt(-5000.0)).map_err(why)?;
    let at = page.objects().len();
    page.objects_mut().add_text_object(object).map_err(why)?;

    let mut found = Advances::new();
    {
        let placed = page.objects().get(at).map_err(why)?;
        let text = page.text().map_err(why)?;
        let set = placed.as_text_object().map(|o| text.chars_for_object(o)).transpose().map_err(why)?;
        let read: Vec<(char, f32, f32)> = set
            .iter()
            .flat_map(|s| s.iter())
            .filter_map(|c| {
                let x = c.origin().ok()?.0.value;
                Some((c.unicode_char()?, x, c.loose_bounds().ok()?.right().value))
            })
            .collect();
        for (i, (c, x, right)) in read.iter().enumerate() {
            // The next character starts where this one's advance ends.
            let end = read.get(i + 1).map_or(*right, |n| n.1);
            if end > *x {
                found.entry(*c).or_insert((end - x) / SIZE);
            }
        }
    }
    page.objects_mut().remove_object_at_index(at).map_err(why)?;
    Ok(found)
}

fn built_in(family: Family, bold: bool, italic: bool) -> PdfFontBuiltin {
    use PdfFontBuiltin::*;
    match (family, bold, italic) {
        (Family::Serif, false, false) => TimesRoman,
        (Family::Serif, true, false) => TimesBold,
        (Family::Serif, false, true) => TimesItalic,
        (Family::Serif, true, true) => TimesBoldItalic,
        (Family::Mono, false, false) => Courier,
        (Family::Mono, true, false) => CourierBold,
        (Family::Mono, false, true) => CourierOblique,
        (Family::Mono, true, true) => CourierBoldOblique,
        (_, false, false) => Helvetica,
        (_, true, false) => HelveticaBold,
        (_, false, true) => HelveticaOblique,
        (_, true, true) => HelveticaBoldOblique,
    }
}

/// A font that can draw all of `chars`: the one asked for, else one every PDF
/// reader has, else one of ours. Any but the second is stored in the file.
fn stand_in<'a>(
    doc: &mut PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    stored: &mut Stored,
    (family, bold, italic): (Family, bool, bool),
    chars: &BTreeSet<char>,
) -> Result<(PdfFontToken, Advances), String> {
    let missing = |found: &Advances| chars.iter().copied().find(|c| !c.is_whitespace() && !found.contains_key(c));
    let mut store = |doc: &mut PdfDocument<'a>, page: &mut PdfPage<'a>, key, bytes: &dyn Fn() -> Option<Vec<u8>>| {
        let font = match stored.get(&key) {
            Some(font) => *font,
            None => {
                let bytes = bytes().ok_or("This font is no longer on the computer")?;
                let font = doc.fonts_mut().load_true_type_from_bytes(&bytes, true).map_err(why)?;
                stored.insert(key, font);
                font
            }
        };
        Ok::<_, String>((font, probe(doc, page, font, chars)?))
    };
    if let Family::Named(name) = family
        && let Ok((font, found)) = store(doc, page, (family, bold, italic), &|| fonts::read(name, bold, italic))
        && missing(&found).is_none()
    {
        return Ok((font, found));
    }
    let family = match family {
        Family::Named(name) => kind_of(&name.to_lowercase()).unwrap_or(Family::Sans),
        f => f,
    };
    let font = doc.fonts_mut().new_built_in(built_in(family, bold, italic));
    let found = probe(doc, page, font, chars)?;
    if missing(&found).is_none() {
        return Ok((font, found));
    }
    let bytes: &[u8] = match (family, bold) {
        (Family::Serif, _) => include_bytes!("../../assets/fonts/Literata.ttf"),
        (_, false) => include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
        (_, true) => include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    };
    let (font, found) = store(doc, page, (family, bold, false), &|| Some(bytes.to_vec()))?;
    match missing(&found) {
        None => Ok((font, found)),
        Some(c) => Err(format!("txtPromto has no font to write \u{201c}{c}\u{201d} with")),
    }
}

/// Someone who picked a font by name should hear when it lacks a letter.
fn check_font<'a>(
    doc: &mut PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    stored: &mut Stored,
    look: (Family, bool, bool),
    chars: &BTreeSet<char>,
) -> Result<Option<String>, String> {
    let Family::Named(name) = look.0 else { return Ok(None) };
    let used = stand_in(doc, page, stored, look, chars)?.0;
    Ok((stored.get(&look) != Some(&used))
        .then(|| format!("{name} does not have all of these letters, so a similar font was used.")))
}

// Changing text that is there

/// One character, measured along the line (`u`) and across it (`v`, growing
/// towards the next line), so slanted and rotated text needs no special care.
struct Glyph {
    ch: char,
    u: f32,
    v: f32,
    end: f32,
    em: f32,
    /// A hyphen that only splits a word over two lines.
    soft: bool,
    /// Drawn by a glyph of its own, not part of a ligature.
    own: bool,
}

struct Frame {
    along: [f32; 2],
}

impl Frame {
    fn to_line(&self, x: f32, y: f32) -> [f32; 2] {
        let [a, b] = self.along;
        [x * a + y * b, x * b - y * a]
    }

    fn to_page(&self, u: f32, v: f32) -> [f32; 2] {
        let [a, b] = self.along;
        [u * a + v * b, u * b - v * a]
    }
}

struct Line {
    /// Where the line sits in the page's characters, without its line break.
    range: Range<usize>,
    words: Range<usize>,
    start: f32,
    end: f32,
    v: f32,
    em: f32,
    /// Runs to a page number with a row of dots.
    leader: bool,
}

/// A word as it was on the page.
struct Old {
    glyphs: Range<usize>,
    line: usize,
    text: String,
    u: f32,
    end: f32,
}

/// A word as it will be.
#[derive(Clone)]
struct Word {
    text: String,
    /// This word is unchanged and only moves.
    kept: Option<usize>,
    /// The old word whose place it takes.
    place: Option<usize>,
    pen: usize,
    width: f32,
}

struct Target {
    line: Option<usize>,
    start: f32,
    v: f32,
    words: Vec<Word>,
}

struct Pen {
    font: PdfFontToken,
    size: f32,
    matrix: [f32; 4],
    fill: Option<PdfColor>,
    stroke: Option<PdfColor>,
    mode: PdfPageTextRenderMode,
    advances: Advances,
}

impl Pen {
    fn like(
        source: &PdfPageTextObject,
        change: &Restyle,
        font: PdfFontToken,
        advances: Advances,
    ) -> Result<Self, String> {
        let m = source.matrix().map_err(why)?;
        let ratio = change.size.map_or(1.0, |s| s / em_of(source).max(0.1));
        let fill = match change.color {
            Some([r, g, b]) => Some(PdfColor::new(r, g, b, source.fill_color().map_or(255, |c| c.alpha()))),
            None => source.fill_color().ok(),
        };
        Ok(Self {
            font,
            size: source.unscaled_font_size().value * ratio,
            matrix: [m.a(), m.b(), m.c(), m.d()],
            fill,
            stroke: source.stroke_color().ok(),
            mode: source.render_mode(),
            advances,
        })
    }

    fn stretch(&self) -> f32 {
        self.matrix[0].hypot(self.matrix[1])
    }

    fn width(&self, text: &str) -> f32 {
        let ems: f32 = text.chars().map(|c| self.advances.get(&c).copied().unwrap_or(0.5)).sum();
        ems * self.size * self.stretch()
    }

    /// `text` with its origin at a point of the page. `steps` are the
    /// distances of the second and later characters from the first.
    fn draw<'a>(
        &self,
        doc: &PdfDocument<'a>,
        text: &str,
        at: [f32; 2],
        steps: Option<&[f32]>,
    ) -> Result<PdfPageObject<'a>, PdfiumError> {
        let mut object = PdfPageTextObject::new(doc, text, self.font, pt(self.size))?;
        if let Some(steps) = steps.filter(|s| !s.is_empty()) {
            let steps: Vec<f32> = steps.iter().map(|s| s / self.stretch().max(1e-6)).collect();
            object.set_positions(&steps)?;
        }
        let [a, b, c, d] = self.matrix;
        object.apply_matrix(PdfMatrix::new(a, b, c, d, at[0], at[1]))?;
        if let Some(c) = self.fill {
            object.set_fill_color(c)?;
        }
        if let Some(c) = self.stroke {
            object.set_stroke_color(c)?;
        }
        if !matches!(self.mode, PdfPageTextRenderMode::Unknown | PdfPageTextRenderMode::FilledUnstroked) {
            object.set_render_mode(self.mode)?;
        }
        Ok(object.into())
    }
}

/// Which old word each new word is, matching as many as possible in order.
fn align(old: &[&str], new: &[&str]) -> Vec<Option<usize>> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (o, n) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let mut out: Vec<Option<usize>> = (0..head).map(Some).collect();
    if o.len() * n.len() > 4_000_000 {
        out.resize(head + n.len(), None);
    } else {
        // Longest common subsequence.
        let w = n.len() + 1;
        let mut best = vec![0_u32; (o.len() + 1) * w];
        for i in (0..o.len()).rev() {
            for j in (0..n.len()).rev() {
                best[i * w + j] = if o[i] == n[j] {
                    best[(i + 1) * w + j + 1] + 1
                } else {
                    best[(i + 1) * w + j].max(best[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while j < n.len() {
            if i < o.len() && o[i] == n[j] {
                out.push(Some(head + i));
                (i, j) = (i + 1, j + 1);
            } else if i < o.len() && best[(i + 1) * w + j] >= best[i * w + j + 1] {
                i += 1;
            } else {
                out.push(None);
                j += 1;
            }
        }
    }
    out.extend((old.len() - tail..old.len()).map(Some));
    out
}

/// Words of a line with where each starts, counted in characters.
fn split_words(line: &[char]) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut fresh = true;
    for (i, c) in line.iter().enumerate() {
        if c.is_whitespace() {
            fresh = true;
        } else if std::mem::take(&mut fresh) {
            out.push((i, c.to_string()));
        } else if let Some(w) = out.last_mut() {
            w.1.push(*c);
        }
    }
    out
}

/// Does `b` carry on the paragraph or column that `a` is in?
fn stacked(a: &Line, b: &Line) -> bool {
    let step = b.v - a.v;
    let em = a.em;
    !a.leader && !b.leader && (b.start - a.start).abs() < 3.0 * em && step > 0.5 * em && step < 2.2 * em && (b.em / em - 1.0).abs() < 0.1
}

fn is_bullet(word: &str) -> bool {
    matches!(word, "•" | "◦" | "▪" | "–" | "-" | "*" | "‣" | "●" | "○")
        || (word.len() < 5 && word.ends_with(['.', ')']) && word.starts_with(|c: char| c.is_ascii_digit() || c == '('))
}

fn retype(
    doc: &mut PdfDocument,
    stored: &mut Stored,
    page_no: usize,
    range: Range<usize>,
    text: &str,
    style: &Restyle,
) -> Result<Option<String>, String> {
    check_script(text)?;
    let page = open(doc, page_no)?;
    let before = picture(&page)?;
    let (mut page, range) = steady(doc, page_no, page, range)?;
    let map = PageMap::of(&page).map_err(why)?;

    // Read the page: characters, then lines, then words.
    let (frame, glyphs) = {
        let text = page.text().map_err(why)?;
        let all = text.chars();
        let chars = page_chars(&text);
        let picked = chars.get(range.clone()).ok_or("The page changed. Select the text again")?;
        let first = picked.iter().find(|(c, from)| !c.is_whitespace() && from.is_some());
        let matrix = first
            .and_then(|(_, from)| all.get((*from)?).ok())
            .and_then(|c| c.text_object().ok()?.matrix().ok())
            .ok_or("There is no text here to change")?;
        let length = matrix.a().hypot(matrix.b()).max(1e-6);
        let frame = Frame { along: [matrix.a() / length, matrix.b() / length] };
        let mut glyphs: Vec<Glyph> = Vec::with_capacity(chars.len());
        for (ch, from) in &chars {
            let read = from.and_then(|i| all.get(i).ok());
            let origin = read.as_ref().and_then(|c| c.origin().ok());
            let bounds = read.as_ref().and_then(|c| c.loose_bounds().ok());
            let (u, v, end) = match (origin, bounds) {
                (Some((x, y)), Some(b)) => {
                    let [u, v] = frame.to_line(x.value, y.value);
                    let end = [(b.left(), b.bottom()), (b.right(), b.bottom()), (b.left(), b.top()), (b.right(), b.top())]
                        .iter()
                        .map(|(x, y)| frame.to_line(x.value, y.value)[0])
                        .fold(u, f32::max);
                    (u, v, end)
                }
                _ => (0.0, 0.0, 0.0),
            };
            // A space that pdfium adds has the place of its neighbour.
            let same = !ch.is_whitespace()
                && glyphs.last().is_some_and(|g| !g.ch.is_whitespace() && (g.u - u).abs() < 0.001 && (g.v - v).abs() < 0.001);
            if same && let Some(g) = glyphs.last_mut() {
                g.own = false;
            }
            glyphs.push(Glyph {
                ch: *ch,
                u,
                v,
                end,
                em: read.as_ref().map_or(0.0, |c| c.scaled_font_size().value.abs()),
                soft: *ch == '-' && read.as_ref().is_some_and(|c| c.unicode_char() != Some('-')),
                own: !same && end > u,
            });
        }
        (frame, glyphs)
    };

    let mut olds: Vec<Old> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    for span in split_lines(&glyphs) {
        let chars: Vec<char> = glyphs[span.clone()].iter().map(|g| g.ch).collect();
        let first_word = olds.len();
        for (at, word) in split_words(&chars) {
            let at = span.start + at;
            let set = at..at + word.chars().count();
            let end = glyphs[set.clone()].iter().map(|g| g.end).fold(f32::MIN, f32::max);
            olds.push(Old { u: glyphs[at].u, end, glyphs: set, line: lines.len(), text: word });
        }
        let words = first_word..olds.len();
        let mut vs: Vec<f32> = glyphs[span.clone()].iter().filter(|g| !g.ch.is_whitespace()).map(|g| g.v).collect();
        let mut ems: Vec<f32> = glyphs[span.clone()].iter().filter(|g| !g.ch.is_whitespace()).map(|g| g.em).collect();
        vs.sort_by(f32::total_cmp);
        ems.sort_by(f32::total_cmp);
        let middle = |v: &[f32]| v.get(v.len() / 2).copied().unwrap_or(0.0);
        // Four single dots in a row lead the eye to a page number.
        let leader = olds[words.clone()].windows(4).any(|w| w.iter().all(|w| w.text == "."));
        lines.push(Line {
            range: span,
            start: olds.get(words.start).map_or(0.0, |w| w.u),
            end: olds[words.clone()].iter().map(|w| w.end).fold(0.0, f32::max),
            words,
            v: middle(&vs),
            em: middle(&ems).max(1.0),
            leader,
        });
    }
    let line_of = |i: usize| lines.iter().position(|l| i >= l.range.start && i <= l.range.end);
    let (Some(first), Some(last)) = (line_of(range.start), line_of(range.end.saturating_sub(1).max(range.start)))
    else {
        return Err("The page changed. Select the text again".into());
    };
    let em = lines[first].em;
    let big = 2.5 * em;

    // The new lines, with the untouched beginnings and ends of the old ones.
    let clean = text.replace("\r\n", "\n").replace('\t', " ");
    let typed: Vec<&str> = clean.split('\n').collect();
    let mut fresh: Vec<(Vec<char>, Range<usize>)> = Vec::new();
    for (i, t) in typed.iter().enumerate() {
        let mut line: Vec<char> = Vec::new();
        if i == 0 {
            line.extend(glyphs[lines[first].range.start..range.start].iter().map(|g| g.ch));
        }
        let from = line.len();
        line.extend(t.chars());
        let touched = from..line.len();
        if i + 1 == typed.len() {
            let rest = range.end.min(lines[last].range.end)..lines[last].range.end;
            line.extend(glyphs[rest].iter().map(|g| g.ch));
        }
        fresh.push((line, touched));
    }

    // Match them with the old words, so whatever stays the same keeps its
    // font, spacing and style.
    let here = lines[first].words.start..lines[last].words.end;
    let rows: Vec<Vec<(usize, String)>> = fresh.iter().map(|(l, _)| split_words(l)).collect();
    let old_text: Vec<&str> = olds[here.clone()].iter().map(|w| w.text.as_str()).collect();
    let new_text: Vec<&str> = rows.iter().flatten().map(|w| w.1.as_str()).collect();
    let matched: Vec<Option<usize>> =
        align(&old_text, &new_text).into_iter().map(|m| m.map(|i| i + here.start)).collect();
    if olds[here.clone()].is_empty() {
        return Err("There is no text here to change".into());
    }

    struct Draft {
        text: String,
        kept: Option<usize>,
        place: Option<usize>,
        /// Old word whose style it takes.
        like: usize,
        restyled: bool,
    }
    let mut drafts: Vec<Vec<Draft>> = Vec::new();
    let mut n = 0;
    let mut next_place = here.start;
    for (row, (_, touched)) in rows.iter().zip(&fresh) {
        let mut out = Vec::new();
        for (at, word) in row {
            let hit = matched[n];
            let coming = matched[n..].iter().flatten().next().copied().unwrap_or(here.end);
            let place = hit.or((next_place < coming).then_some(next_place));
            if let Some(p) = place {
                next_place = p + 1;
            }
            let inside = *at < touched.end && at + word.chars().count() > touched.start;
            let restyled = inside && !style.is_empty();
            out.push(Draft {
                text: word.clone(),
                kept: hit.filter(|_| !restyled),
                place,
                like: place.unwrap_or(next_place.saturating_sub(1).clamp(here.start, here.end - 1)),
                restyled,
            });
            n += 1;
        }
        drafts.push(out);
    }

    // Everything from the change to the end of its paragraph may move, so
    // find what draws those characters.
    let mut reach = last;
    while reach + 1 < lines.len() && stacked(&lines[reach], &lines[reach + 1]) {
        reach += 1;
    }
    let span = lines[first].range.start..lines[reach].range.end;
    let mut objects: Vec<PdfPageObject> = Vec::new();
    let mut drawn_by: Vec<Option<usize>> = vec![None; glyphs.len()];
    let mut tokens: Vec<PdfFontToken> = Vec::new();
    // Characters each font is known to have, from this page and its
    // neighbours. Embedded fonts usually hold only the letters in use.
    let mut seen: HashMap<PdfFontToken, HashSet<char>> = HashMap::new();
    let near: Vec<PdfPage> = (page_no.saturating_sub(4)..page_no + 5)
        .filter(|p| *p != page_no)
        .filter_map(|p| open(doc, p).ok())
        .collect();
    let everything = objects_of(&mut page);
    {
        let read = page.text().map_err(why)?;
        let chars = page_chars(&read);
        let slot: HashMap<usize, usize> = chars.iter().enumerate().filter_map(|(i, c)| Some((c.1?, i))).collect();
        let (mut top, mut bottom) = (f32::MAX, f32::MIN);
        for g in glyphs[span.clone()].iter().filter(|g| !g.ch.is_whitespace()) {
            top = top.min(g.v - em);
            bottom = bottom.max(g.v + em);
        }
        for object in everything {
            let vs = object.bounds().map(|b| {
                [(b.x1(), b.y1()), (b.x2(), b.y2()), (b.x3(), b.y3()), (b.x4(), b.y4())]
                    .map(|(x, y)| frame.to_line(x.value, y.value)[1])
            });
            let near = vs.is_ok_and(|vs| vs.iter().any(|v| *v >= top) && vs.iter().any(|v| *v <= bottom));
            let Some(t) = object.as_text_object().filter(|_| near) else {
                continue;
            };
            let set = read.chars_for_object(t).map_err(why)?;
            for c in set.iter() {
                if let Some(at) = slot.get(&c.index()) {
                    drawn_by[*at] = Some(objects.len());
                }
            }
            tokens.push(t.font().token());
            objects.push(object);
        }
        let mut note = |chars: &[(char, Option<usize>)], all: &PdfPageTextChars, own: &dyn Fn(usize) -> bool| {
            for (i, (ch, from)) in chars.iter().enumerate() {
                if let Some(c) = from.and_then(|f| all.get(f).ok())
                    && own(i)
                    && let Ok(o) = c.text_object()
                {
                    seen.entry(o.font().token()).or_default().insert(*ch);
                }
            }
        };
        note(&chars, &read.chars(), &|i| glyphs[i].own);
        for p in &near {
            let Ok(t) = p.text() else { continue };
            let chars = page_chars(&t);
            let all = t.chars();
            let x = |i: Option<usize>| i.and_then(|i| all.get(i).ok()?.origin().ok());
            // Ligatures give several characters one origin.
            let places: Vec<_> = chars.iter().map(|c| x(c.1).filter(|_| !c.0.is_whitespace())).collect();
            note(&chars, &all, &|i| {
                (i == 0 || places[i] != places[i - 1]) && places.get(i + 1).is_none_or(|n| *n != places[i])
            });
        }
    }

    let object_of = |word: usize| {
        olds[word].glyphs.clone().find_map(|g| drawn_by[g]).ok_or(
            "This text belongs to a drawing or form inside the PDF, which cannot be edited yet",
        )
    };

    // A pen for every style new words take.
    let mut wanted: HashMap<(usize, bool), BTreeSet<char>> = HashMap::new();
    for d in drafts.iter().flatten().filter(|d| d.kept.is_none()) {
        wanted.entry((object_of(d.like)?, d.restyled)).or_default().extend(d.text.chars());
    }
    // Halves of a split word may meet and be written as one.
    for w in 1..olds.len() {
        let near = (first..=reach).contains(&olds[w - 1].line) && olds[w].line == olds[w - 1].line + 1;
        if near
            && glyphs[olds[w - 1].glyphs.end - 1].soft
            && let Ok(o) = object_of(w - 1)
        {
            wanted.entry((o, false)).or_default().extend(olds[w - 1].text.chars().chain(olds[w].text.chars()));
        }
    }
    let knows = |font: PdfFontToken, c: char| seen.get(&font).is_some_and(|k| k.contains(&c));
    let mut keys: Vec<_> = wanted.into_iter().collect();
    keys.sort();
    // One look at each original font for all the characters asked of it.
    let mut asked: HashMap<PdfFontToken, BTreeSet<char>> = HashMap::new();
    for ((object, restyled), chars) in &keys {
        if !(*restyled && style.needs_font()) {
            asked.entry(tokens[*object]).or_default().extend(chars);
        }
    }
    let mut probes: HashMap<PdfFontToken, Advances> = HashMap::new();
    for (font, chars) in asked {
        probes.insert(font, probe(doc, &mut page, font, &chars)?);
    }
    let mut pens: Vec<Pen> = Vec::new();
    let mut lacking = None;
    let mut pen_for: HashMap<(usize, bool), usize> = HashMap::new();
    for ((object, restyled), chars) in keys {
        let source = objects[object].as_text_object().ok_or("There is no text here to change")?;
        let change = if restyled { *style } else { Restyle::default() };
        let original = tokens[object];
        let font = source.font();
        // A font that is whole, or not stored at all, has more than we saw.
        let whole = !font.is_embedded().unwrap_or(true) || !is_subset(&font.name());
        let known = probes.get(&original).filter(|found| {
            !change.needs_font() && chars.iter().all(|c| found.contains_key(c) && (whole || knows(original, *c)))
        });
        let (font, advances) = match known {
            Some(found) => (original, found.clone()),
            None => {
                let (family, bold, italic) = describe(&font);
                let kind =
                    (change.family.unwrap_or(family), change.bold.unwrap_or(bold), change.italic.unwrap_or(italic));
                if change.family.is_some() {
                    lacking = lacking.or(check_font(doc, &mut page, stored, kind, &chars)?);
                }
                stand_in(doc, &mut page, stored, kind, &chars)?
            }
        };
        pen_for.insert((object, restyled), pens.len());
        pens.push(Pen::like(source, &change, font, advances)?);
    }

    let pen_of = |word: usize, restyled: bool| -> Result<usize, String> {
        pen_for.get(&(object_of(word)?, restyled)).copied().ok_or("There is no font for this text".into())
    };
    let keep = |i: usize| -> Word {
        let w = &olds[i];
        Word { text: w.text.clone(), kept: Some(i), place: Some(i), pen: 0, width: w.end - w.u }
    };
    let mut rows: VecDeque<Target> = VecDeque::new();
    let step = |l: usize| match lines.get(l + 1) {
        Some(next) if stacked(&lines[l], next) => next.v - lines[l].v,
        _ if l > 0 && stacked(&lines[l - 1], &lines[l]) => lines[l].v - lines[l - 1].v,
        _ => lines[l].em * 1.3,
    };
    let mut remark = lacking;
    for (i, row) in drafts.into_iter().enumerate() {
        let mut words = Vec::new();
        for d in row {
            words.push(match d.kept {
                Some(k) => keep(k),
                None => {
                    let pen = pen_of(d.like, d.restyled)?;
                    Word { width: pens[pen].width(&d.text), text: d.text, kept: None, place: d.place, pen }
                }
            });
        }
        let line = Some(first + i).filter(|l| *l <= last);
        let below = (first + i).saturating_sub(last) as f32;
        rows.push_back(Target {
            line,
            start: lines[line.unwrap_or(last)].start,
            v: lines[line.unwrap_or(last)].v + below * step(last),
            words,
        });
    }
    // Lines that the new text no longer reaches become empty.
    let used = first + rows.len();
    for (l, old) in lines.iter().enumerate().take(last + 1).skip(used) {
        rows.push_back(Target { line: Some(l), start: old.start, v: old.v, words: Vec::new() });
    }

    // How far a line may run: to the edge of its paragraph, or for a line on
    // its own to a margin like the one on the left, short of anything beside it.
    let corners = [[0.0, 0.0], [map.size[0], 0.0], [0.0, map.size[1]], map.size].map(|c| {
        let [x, y] = map.to_page(c);
        frame.to_line(x, y)[0]
    });
    let edges = corners.iter().fold((f32::MAX, f32::MIN), |e, c| (e.0.min(*c), e.1.max(*c)));
    let mut block = first..reach + 1;
    while block.start > 0 && stacked(&lines[block.start - 1], &lines[block.start]) {
        block.start -= 1;
    }
    let left = lines[block.clone()].iter().map(|l| l.start).fold(f32::MAX, f32::min);
    let right = lines[block.clone()].iter().map(|l| l.end).fold(f32::MIN, f32::max);
    let margin = edges.1 - (left - edges.0).max(em);
    let limit = |line: usize, v: f32| {
        let own = lines[line].end;
        // Short lines under each other say little about how wide they may be.
        let wide = if block.len() > 1 && right - left > 12.0 * em { right } else { right.max(margin) };
        let beside = glyphs
            .iter()
            .enumerate()
            .filter(|(i, g)| {
                !g.ch.is_whitespace() && !lines[line].range.contains(i) && (g.v - v).abs() < 0.6 * em && g.u >= own
            })
            .map(|(_, g)| g.u - em)
            .fold(f32::MAX, f32::min);
        wide.min(beside).max(own.min(wide))
    };
    let flows_on = |l: usize| {
        let Some(next) = lines.get(l + 1).filter(|n| stacked(&lines[l], n)) else { return false };
        lines[l].end > right - 0.3 * (right - left)
            && next.start < lines[l].start + 0.5 * em
            && !olds.get(next.words.start).is_some_and(|w| is_bullet(&w.text))
    };
    let is_free = |v: f32| {
        !glyphs.iter().any(|g| {
            !g.ch.is_whitespace() && (g.v - v).abs() < 0.75 * em && g.end > left && g.u < right.max(left + em)
        }) && {
            let [x, y] = frame.to_page(left, v + 0.3 * em);
            let [_, y] = map.to_view(x, y);
            y > 0.0 && y < map.size[1]
        }
    };

    let mut placed: Vec<(Word, f32, f32)> = Vec::new();
    let mut touched: HashSet<usize> = HashSet::new();
    let mut carry: Vec<Word> = Vec::new();
    let mut guard = 0;
    while let Some(mut row) = rows.pop_front() {
        guard += 1;
        if guard > 5000 {
            return Err("This text is too long to fit on the page".into());
        }
        touched.extend(row.line);
        // A word split by a hyphen is whole again once both halves meet.
        if let (Some(a), Some(b)) = (carry.last(), row.words.first())
            && let (Some(ka), Some(kb)) = (a.kept, b.kept)
            && kb == ka + 1
            && glyphs[olds[ka].glyphs.end - 1].soft
        {
            let text = format!("{}{}", a.text.trim_end_matches('-'), b.text);
            let pen = pen_of(ka, false)?;
            let width = pens[pen].width(&text);
            row.words[0] = Word { text, kept: None, place: None, pen, width };
            carry.pop();
        }
        let mut words = std::mem::take(&mut carry);
        words.append(&mut row.words);

        let gap_before = |i: usize| {
            let joined = i > 0 && olds[i - 1].line == olds[i].line;
            joined.then(|| olds[i].u - olds[i - 1].end)
        };
        let gaps: Vec<f32> = {
            let mut g: Vec<f32> = lines[row.line.unwrap_or(first)]
                .words
                .clone()
                .filter_map(gap_before)
                .filter(|g| *g > 0.0 && *g < 0.8 * em)
                .collect();
            g.sort_by(f32::total_cmp);
            g
        };
        let space = gaps.get(gaps.len() / 2).copied().unwrap_or(0.26 * em).clamp(0.12 * em, 0.6 * em);
        let mut us = Vec::with_capacity(words.len());
        let mut pen = row.start;
        let leader = row.line.is_some_and(|l| lines[l].leader);
        let mut dots = false;
        for w in std::mem::take(&mut words) {
            let i = words.len();
            let place = w.place.filter(|p| Some(olds[*p].line) == row.line);
            // Longer text covers dots; the rest of them stay where they are.
            if let Some(k) = w.kept.filter(|_| leader && i > 0 && (dots || w.text == ".")) {
                dots = true;
                if w.text == "." && olds[k].u < pen + 0.12 * em {
                    continue;
                }
                us.push(olds[k].u.max(pen + 0.12 * em));
                pen = us[i] + w.width;
                words.push(w);
                continue;
            }
            let gap = place.and_then(gap_before);
            let follows = i > 0 && place.is_some_and(|p| p > 0 && words[i - 1].place == Some(p - 1));
            let u = match (place, gap) {
                // Cells of a table stay in their columns.
                (Some(p), Some(g)) if g > big => olds[p].u.max(if i > 0 { pen + space } else { row.start }),
                _ if i == 0 => row.start,
                (Some(_), Some(g)) if follows => pen + g,
                _ => pen + space,
            };
            us.push(u);
            pen = u + w.width;
            words.push(w);
        }

        let near_line = row.line.unwrap_or(last);
        let edge = limit(near_line, row.v) + 0.02 * em;
        let table = leader || row.line.is_some_and(|l| lines[l].words.clone().filter_map(gap_before).any(|g| g > big));
        let end = |us: &[f32], words: &[Word]| us.last().map_or(0.0, |u| u + words[us.len() - 1].width);
        if end(&us, &words) > edge {
            let next = row.line.filter(|l| flows_on(*l)).map(|l| l + 1);
            let below = row.v + step(near_line);
            let ready = rows.front().is_some_and(|r| r.line.is_some() && r.line == next);
            let room = words.len() > 1 && !table;
            let goes = room && (next.is_some() || is_free(below) && rows.front().is_none_or(|r| r.v > below + 0.5 * em));
            if goes {
                while us.len() > 1 && end(&us, &words) > edge {
                    us.pop();
                }
                carry = words.split_off(us.len());
                if !ready {
                    rows.push_front(match next {
                        Some(l) => Target {
                            line: Some(l),
                            start: lines[l].start,
                            v: lines[l].v,
                            words: lines[l].words.clone().map(keep).collect(),
                        },
                        None => Target { line: None, start: left, v: below, words: Vec::new() },
                    });
                }
            } else if end(&us, &words) > edges.1 {
                remark = Some("The new text is longer than the page is wide. Shorten it, or split it over lines.".into());
            } else {
                remark = Some("The new text runs past the end of its line. Check that it looks right.".into());
            }
        }
        if row.line.is_none() && !words.is_empty() && !is_free(row.v) {
            remark = Some("The new lines lie over the text below them.".into());
        }
        placed.extend(words.into_iter().zip(us).map(|(w, u)| (w, u, row.v)));
    }

    // Work out what each old object has to do: stay, move, or be redrawn.
    let mut moves: HashMap<usize, (f32, f32)> = HashMap::new();
    let mut gone: HashSet<usize> = touched
        .iter()
        .flat_map(|l| lines[*l].words.clone())
        .flat_map(|w| olds[w].glyphs.clone())
        .collect();
    for (w, u, v) in &placed {
        if let Some(k) = w.kept {
            let shift = (u - olds[k].u, v - lines[olds[k].line].v);
            for g in olds[k].glyphs.clone() {
                gone.remove(&g);
                moves.insert(g, shift);
            }
        }
    }
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); objects.len()];
    for (g, by) in drawn_by.iter().enumerate() {
        if let Some(by) = by.filter(|_| !glyphs[g].ch.is_whitespace()) {
            members[by].push(g);
        }
    }
    let shift_of = |g: usize| moves.get(&g).copied().unwrap_or((0.0, 0.0));
    let still = |s: (f32, f32)| s.0.abs() < 0.01 && s.1.abs() < 0.01;
    if gone.iter().chain(moves.iter().filter(|m| !still(*m.1)).map(|m| m.0)).any(|g| drawn_by[*g].is_none()) {
        return Err("This text belongs to a drawing or form inside the PDF, which cannot be edited yet".into());
    }

    // Which line something ends up on, to add things in reading order.
    let mut row_of: HashMap<usize, f32> = HashMap::new();
    for (w, _, v) in &placed {
        for g in w.kept.into_iter().flat_map(|k| olds[k].glyphs.clone()) {
            row_of.insert(g, *v);
        }
    }
    let spot_of = |g: usize| -> (f32, f32) {
        let v = row_of.get(&g).copied().or_else(|| Some(lines[line_of(g)?].v)).unwrap_or(glyphs[g].v);
        (v, glyphs[g].u + shift_of(g).0)
    };
    let mut drop_list = Vec::new();
    let mut slides = Vec::new();
    // Pen, text, place, steps between letters, and place in reading order.
    type Redraw = (usize, String, [f32; 2], Vec<f32>, (f32, f32));
    let mut redraw: Vec<Redraw> = Vec::new();
    for (o, set) in members.iter().enumerate() {
        let Some(head) = set.first() else { continue };
        let shift = shift_of(*head);
        if set.iter().all(|g| !gone.contains(g) && shift_of(*g) == shift) {
            if !still(shift) {
                slides.push((o, shift));
            }
            continue;
        }
        drop_list.push(o);
        let left_over: Vec<usize> = set.iter().copied().filter(|g| !gone.contains(g)).collect();
        let source = objects[o].as_text_object().ok_or("There is no text here to change")?;
        let same = Restyle::default();
        for run in left_over.chunk_by(|a, b| *b == a + 1 && shift_of(*a) == shift_of(*b)) {
            let (du, dv) = shift_of(run[0]);
            let start = &glyphs[run[0]];
            let text: String = run.iter().map(|g| glyphs[*g].ch).collect();
            let at = frame.to_page(start.u + du, start.v + dv);
            if run.iter().all(|g| glyphs[*g].own && knows(tokens[o], glyphs[*g].ch)) {
                let steps = run[1..].iter().map(|g| glyphs[*g].u - start.u).collect();
                redraw.push((pens.len(), text, at, steps, spot_of(run[0])));
                pens.push(Pen::like(source, &same, tokens[o], Advances::new())?);
            } else {
                // Ligatures and the like cannot be asked for by letter.
                let (font, advances) = stand_in(doc, &mut page, stored, describe(&source.font()), &text.chars().collect())?;
                redraw.push((pens.len(), text, at, Vec::new(), spot_of(run[0])));
                pens.push(Pen::like(source, &same, font, advances)?);
            }
        }
    }
    for (w, u, v) in placed.iter().filter(|(w, _, _)| w.kept.is_none()) {
        redraw.push((w.pen, w.text.clone(), frame.to_page(*u, *v), Vec::new(), (*v, *u)));
    }

    if redraw.is_empty() && drop_list.is_empty() && slides.is_empty() {
        return Ok(remark);
    }
    // Lone spaces in the changed lines would end up inside words.
    for (o, set) in members.iter().enumerate() {
        let mut spaces = drawn_by.iter().enumerate().filter(|(_, by)| **by == Some(o)).map(|(g, _)| g);
        if set.is_empty() && spaces.any(|g| line_of(g).is_some_and(|l| touched.contains(&l))) {
            drop_list.push(o);
        }
    }

    // Draw first and delete after: the old objects keep their fonts alive.
    let mut set: Vec<((f32, f32), PdfPageObject)> = Vec::new();
    for (pen, text, at, steps, spot) in &redraw {
        set.push((*spot, pens[*pen].draw(doc, text, *at, Some(steps)).map_err(why)?));
    }
    for (o, (du, dv)) in slides {
        let [x, y] = frame.to_page(du, dv);
        objects[o].translate(pt(x), pt(y)).map_err(why)?;
    }
    let mut removed = Vec::new();
    for (o, object) in objects.into_iter().enumerate() {
        if drop_list.contains(&o) {
            removed.push(page.objects_mut().remove_object(object).map_err(why)?);
        }
    }
    // pdfium writes new objects last. `order` finds their place again when
    // reading, and is helped by having them in order among themselves.
    set.sort_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));
    for (_, object) in set {
        page.objects_mut().add_object(object).map_err(why)?;
    }
    page.regenerate_content().map_err(why)?;
    drop(removed);
    drop(page);

    // Lines that were or are now part of the change may look different.
    let mut rows: Vec<[f32; 2]> = touched.iter().map(|l| [lines[*l].v, lines[*l].em]).collect();
    rows.extend(placed.iter().map(|(_, _, v)| [*v, em]));
    let after = picture(&open(doc, page_no)?)?;
    let bad = damage(&before, &after, &map, |[x, y]| {
        let v = frame.to_line(x, y)[1];
        rows.iter().any(|[at, em]| v > at - 1.6 * em && v < at + 0.9 * em)
    });
    if bad > 0.002 {
        return Err(SPOILT.into());
    }
    Ok(remark)
}

fn picture(page: &PdfPage) -> Result<image::RgbImage, String> {
    let config = PdfRenderConfig::new().set_target_width(500);
    page.render_with_config(&config).and_then(|b| b.as_image()).map(|i| i.to_rgb8()).map_err(why)
}

/// How much of the page changed outside the lines that were meant to.
fn damage(
    before: &image::RgbImage,
    after: &image::RgbImage,
    map: &PageMap,
    meant: impl Fn([f32; 2]) -> bool,
) -> f32 {
    if before.dimensions() != after.dimensions() {
        return 1.0;
    }
    let scale = map.size[0] / before.width() as f32;
    let changed = before
        .enumerate_pixels()
        .zip(after.pixels())
        .filter(|((x, y, a), b)| {
            let far = a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 40);
            far && !meant(map.to_page([*x as f32 * scale, *y as f32 * scale]))
        })
        .count();
    changed as f32 / (before.width() * before.height()) as f32
}

/// Distances of an object's second and later characters from its first, in
/// the units of its font size.
type Steps = Vec<f32>;

fn steps(page: &PdfPage, objects: &[PdfPageObject]) -> Result<Vec<Steps>, String> {
    let text = page.text().map_err(why)?;
    // Matching characters to objects takes time for each pair of them.
    if objects.len() * text.len() as usize > 20_000_000 {
        return Ok(vec![Vec::new(); objects.len()]);
    }
    let of = |object: &PdfPageObject| -> Option<Steps> {
        let t = object.as_text_object()?;
        let m = t.matrix().ok()?;
        let square = (m.a() * m.a() + m.b() * m.b()).max(1e-9);
        let set = text.chars_for_object(t).ok()?;
        let mut at: Vec<f32> = set
            .iter()
            // Spaces that pdfium only infers from a gap have no glyph.
            .filter(|c| !c.is_generated().unwrap_or(false))
            .filter_map(|c| c.origin().ok())
            .map(|(x, y)| (x.value * m.a() + y.value * m.b()) / square)
            .collect();
        // The letters of a ligature share one glyph.
        at.dedup_by(|b, a| (*b - *a).abs() < 1e-4);
        let first = *at.first()?;
        Some(at[1..].iter().map(|x| x - first).collect())
    };
    Ok(objects.iter().map(|o| of(o).unwrap_or_default()).collect())
}

fn objects_of<'a>(page: &mut PdfPage<'a>) -> Vec<PdfPageObject<'a>> {
    // Handles from the mutable collection do not keep the page borrowed.
    (0..page.objects().len()).filter_map(|i| page.objects_mut().get(i).ok()).collect()
}

/// Get a page through pdfium's rewriting unharmed, before changing anything.
/// pdfium writes colours other than plain RGB as black, and leaves out extra
/// space between letters and words, which is how text is justified. So say
/// every colour in RGB, have the page written once, and put back what moved.
///
/// Returns the page as it is now, and where `range` of its text is in it.
fn steady<'a>(
    doc: &PdfDocument<'a>,
    page_no: usize,
    mut page: PdfPage<'a>,
    mut range: Range<usize>,
) -> Result<(PdfPage<'a>, Range<usize>), String> {
    let manual = PdfPageContentRegenerationStrategy::Manual;
    page.set_content_regeneration_strategy(manual);
    let chars = |page: &PdfPage| -> Result<Vec<char>, String> {
        Ok(page_chars(&page.text().map_err(why)?).into_iter().map(|c| c.0).collect())
    };
    let text = chars(&page)?;
    let mut objects = objects_of(&mut page);
    let was = steps(&page, &objects)?;
    for object in &mut objects {
        if !matches!(object.object_type(), PdfPageObjectType::Text | PdfPageObjectType::Path) {
            continue;
        }
        if let Ok(c) = object.fill_color() {
            let _ = object.set_fill_color(c);
        }
        if let Ok(c) = object.stroke_color() {
            let _ = object.set_stroke_color(c);
        }
    }
    drop(objects);
    page.regenerate_content().map_err(why)?;
    drop(page);

    let mut page = open(doc, page_no)?;
    page.set_content_regeneration_strategy(manual);
    let mut objects = objects_of(&mut page);
    let now = steps(&page, &objects)?;
    let mut moved = false;
    if objects.len() == was.len() {
        for ((object, was), now) in objects.iter_mut().zip(was).zip(now) {
            let Some(t) = object.as_text_object_mut() else { continue };
            let slack = 0.004 * t.unscaled_font_size().value.abs();
            if was.len() == now.len() && was.iter().zip(&now).all(|(a, b)| (a - b).abs() < slack) {
                continue;
            }
            // Refused when characters and glyphs do not pair up. Mostly that
            // is a space at the end, which pdfium does not report.
            let mut was = was;
            if t.set_positions(&was).is_err()
                && let Some(end) = was.last().copied()
            {
                was.push(end + t.unscaled_font_size().value * 0.5);
                let _ = t.set_positions(&was);
            }
            moved = true;
        }
    }
    drop(objects);
    if moved {
        page.regenerate_content().map_err(why)?;
        drop(page);
        page = open(doc, page_no)?;
        page.set_content_regeneration_strategy(manual);
    }
    // Whether a gap reads as a space may change, so count without spaces.
    let bare = |t: &[char]| t.iter().filter(|c| !c.is_whitespace()).count();
    let after = chars(&page)?;
    if !after.iter().filter(|c| !c.is_whitespace()).eq(text.iter().filter(|c| !c.is_whitespace())) {
        return Err(SPOILT.into());
    }
    if after != text {
        let (Some(head), Some(picked)) = (text.get(..range.start), text.get(range.clone())) else {
            return Err("The page changed. Select the text again".into());
        };
        let mut seen = after.iter().enumerate().filter(|(_, c)| !c.is_whitespace()).map(|(i, _)| i);
        let start = seen.nth(bare(head)).unwrap_or(after.len());
        range = match bare(picked) {
            0 => start..start,
            1 => start..start + 1,
            n => start..seen.nth(n - 2).map_or(after.len(), |i| i + 1),
        };
    }
    Ok((page, range))
}

const SPOILT: &str = "This page is built in a way that changing its text would spoil. \
                      You can still mark it, comment on it and add text";

fn split_lines(glyphs: &[Glyph]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, g) in glyphs.iter().enumerate() {
        if g.ch == '\n' {
            out.push(start..i);
            start = i + 1;
        }
    }
    out.push(start..glyphs.len());
    out
}

/// Fonts cut down to the letters a file uses are named like ABCDEF+Name.
fn is_subset(name: &str) -> bool {
    name.split_once('+').is_some_and(|(tag, _)| tag.len() == 6 && tag.chars().all(|c| c.is_ascii_uppercase()))
}

// New text

fn write(
    doc: &mut PdfDocument,
    stored: &mut Stored,
    page_no: usize,
    at: [f32; 2],
    text: &str,
    look: &Look,
) -> Result<Option<String>, String> {
    check_script(text)?;
    let mut page = open(doc, page_no)?;
    page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
    let map = PageMap::of(&page).map_err(why)?;
    let chars: BTreeSet<char> = text.chars().filter(|c| !c.is_control()).collect();
    let (font, advances) = stand_in(doc, &mut page, stored, (look.family, look.bold, look.italic), &chars)?;
    // Upright as the page is shown, even when the page itself is turned.
    let (o, x) = (map.to_page([0.0, 0.0]), map.to_page([1.0, 0.0]));
    let (a, b) = (x[0] - o[0], x[1] - o[1]);
    let pen = Pen {
        font,
        size: look.size,
        matrix: [a, b, -b, a],
        fill: Some(PdfColor::new(look.color[0], look.color[1], look.color[2], 255)),
        stroke: None,
        mode: PdfPageTextRenderMode::FilledUnstroked,
        advances,
    };
    let mut remark = check_font(doc, &mut page, stored, (look.family, look.bold, look.italic), &chars)?;
    for (i, line) in text.lines().enumerate() {
        let line = line.replace('\t', "    ");
        if line.trim().is_empty() {
            continue;
        }
        let base = at[1] + look.size * (0.8 + 1.25 * i as f32);
        if at[0] + pen.width(&line) > map.size[0] || base > map.size[1] {
            remark = Some("Some of the new text is outside the page.".into());
        }
        let object = pen.draw(doc, &line, map.to_page([at[0], base]), None).map_err(why)?;
        page.objects_mut().add_object(object).map_err(why)?;
    }
    page.regenerate_content().map_err(why)?;
    Ok(remark)
}

// Marks

fn mark(
    doc: &PdfDocument,
    page: usize,
    kind: Mark,
    [r, g, b]: [u8; 3],
    boxes: &[[f32; 4]],
    note: &str,
) -> Result<(), PdfiumError> {
    let mut page = doc.pages().get(page as PdfPageIndex)?;
    let map = PageMap::of(&page)?;
    let quads: Vec<PdfRect> = boxes.iter().map(|z| map.rect(*z)).collect();
    let Some(all) = quads.iter().copied().reduce(|a, b| {
        PdfRect::new(a.bottom().min(b.bottom()), a.left().min(b.left()), a.top().max(b.top()), a.right().max(b.right()))
    }) else {
        return Ok(());
    };
    // Every kind has the same methods, but no trait covers all of them.
    macro_rules! place {
        ($make:ident) => {{
            let mut mark = page.annotations_mut().$make()?;
            mark.set_bounds(all)?;
            mark.set_stroke_color(PdfColor::new(r, g, b, 255))?;
            mark.set_is_printed(true)?;
            if !note.is_empty() {
                mark.set_contents(note)?;
            }
            for q in &quads {
                let (l, t, r, b) = (q.left(), q.top(), q.right(), q.bottom());
                // The order PDF readers expect: along the top, then the bottom.
                let corners = PdfQuadPoints::new(l, t, r, t, l, b, r, b);
                mark.attachment_points_mut().create_attachment_point_at_end(corners)?;
            }
        }};
    }
    match kind {
        Mark::Highlight => place!(create_highlight_annotation),
        Mark::Underline => place!(create_underline_annotation),
        Mark::Strikeout => place!(create_strikeout_annotation),
    }
    Ok(())
}

pub(super) fn is_mark(kind: PdfPageAnnotationType) -> bool {
    use PdfPageAnnotationType::*;
    matches!(kind, Highlight | Underline | Strikeout | Squiggly)
}

fn unmark(doc: &PdfDocument, page: usize, boxes: &[[f32; 4]]) -> Result<bool, PdfiumError> {
    let mut page = doc.pages().get(page as PdfPageIndex)?;
    let map = PageMap::of(&page)?;
    let mut any = false;
    for i in (0..page.annotations().len()).rev() {
        let mark = page.annotations_mut().get(i)?;
        if !is_mark(mark.annotation_type()) {
            continue;
        }
        let Ok(b) = mark.bounds() else { continue };
        let area = map.view_rect(&b);
        let hit = boxes.iter().any(|z| {
            let (w, h) = (area[2].min(z[2]) - area[0].max(z[0]), area[3].min(z[3]) - area[1].max(z[1]));
            w > 0.5 && h > 0.35 * (z[3] - z[1])
        });
        if hit {
            page.annotations_mut().delete_annotation(mark)?;
            any = true;
        }
    }
    Ok(any)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_stay_are_matched_in_order() {
        let a = |old: &str, new: &str| {
            let (o, n): (Vec<_>, Vec<_>) = (old.split(' ').collect(), new.split(' ').collect());
            align(&o, &n)
        };
        assert_eq!(a("a b c", "a x c"), [Some(0), None, Some(2)]);
        assert_eq!(a("a b c", "a b new c"), [Some(0), Some(1), None, Some(2)]);
        assert_eq!(a("the sea the moon", "the moon"), [Some(0), Some(3)]);
        assert_eq!(a("a a", "a a a"), [Some(0), Some(1), None]);
    }

    #[test]
    fn bullets_start_a_new_paragraph() {
        assert!(is_bullet("•") && is_bullet("12.") && is_bullet("(3)"));
        assert!(!is_bullet("tide.") && !is_bullet("1998"));
    }
}
