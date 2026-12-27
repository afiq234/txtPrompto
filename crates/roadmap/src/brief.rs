//! What to ask for: which text goes to the model, in how many parts, and with
//! what words. The model itself is a function given to [`draw`].

use std::ops::Range;

use crate::mermaid;

const SYSTEM: &str = include_str!("../prompts/system.md");
const NOTES: &str = include_str!("../prompts/notes.md");

/// One question to the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub system: String,
    pub text: String,
}

/// Sends a prompt and passes on the answer in pieces.
pub type Ask<'a> = dyn FnMut(&Prompt, &mut dyn FnMut(&str)) -> Result<(), String> + 'a;

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// Counted from 1.
    pub number: usize,
    /// Empty if nothing is known of it, as with a scan.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub depth: usize,
    /// Counted from 0.
    pub pages: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    pub title: String,
    /// All of them, in order.
    pub pages: Vec<Page>,
    pub chapters: Vec<Chapter>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Book,
    /// Index into the chapters.
    Chapter(usize),
    /// In the reader's own words.
    Question(String),
}

/// How far [`draw`] is.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Reading { part: usize, of: usize },
    /// The whole answer up to now.
    Drawing(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub mermaid: String,
    /// Small print: how much of the book it rests on.
    pub note: String,
}

/// The chapters from a table of contents of (title, depth, page from 0).
/// Without one, stretches of pages stand in for chapters.
pub fn chapters(outline: &[(String, usize, usize)], pages: usize) -> Vec<Chapter> {
    const STRETCH: usize = 20;
    // A damaged file can point past its own end.
    let outline: Vec<_> = outline.iter().filter(|o| o.2 < pages).collect();
    let Some(top) = outline.iter().map(|o| o.1).min() else {
        return (0..pages)
            .step_by(STRETCH)
            .map(|from| {
                let to = (from + STRETCH).min(pages);
                Chapter { title: format!("Pages {}–{to}", from + 1), depth: 0, pages: from..to }
            })
            .collect();
    };
    outline
        .iter()
        .enumerate()
        .filter(|(_, o)| o.1 <= top + 1)
        .map(|(i, (title, depth, from))| {
            let next = outline[i + 1..].iter().find(|o| o.1 <= *depth).map_or(pages, |o| o.2);
            // The next one may start on the same page.
            Chapter { title: title.clone(), depth: depth - top, pages: *from..next.clamp(from + 1, pages) }
        })
        .collect()
}

/// Draws a map of `scope`, sending at most about `budget` characters of the
/// book at a time.
pub fn draw(
    source: &Source,
    scope: &Scope,
    budget: usize,
    ask: &mut Ask,
    tell: &mut dyn FnMut(Progress),
) -> Result<Drawn, String> {
    let budget = budget.max(2000);
    let of = source.pages.len();
    let about = |pages: &[&Page]| {
        let read = pages.iter().filter(|p| !p.text.trim().is_empty()).count();
        let missing = pages.len() - read;
        let missing = match missing {
            0 => String::new(),
            1 => " · 1 page has no text yet".into(),
            n => format!(" · {n} pages have no text yet"),
        };
        (read, missing)
    };
    let (what, pages) = match scope {
        Scope::Book => ("Draw a roadmap of the whole book.".to_owned(), source.pages.iter().collect::<Vec<_>>()),
        Scope::Chapter(i) => {
            let chapter = source.chapters.get(*i).ok_or("That chapter is not in this book")?;
            let what = format!("Draw a roadmap of the chapter \"{}\" only.", chapter.title);
            (what, source.pages.get(chapter.pages.clone()).unwrap_or(&[]).iter().collect())
        }
        Scope::Question(q) => {
            let pages = relevant(&source.pages, q, budget);
            (format!("Draw the roadmap the reader asks for: {q}"), pages)
        }
    };
    let (read, missing) = about(&pages);
    if read == 0 {
        return Err("There is no text to draw from yet. Transcribe some pages first.".into());
    }
    let mut parts = parts(pages.iter().copied(), budget);
    let mut tag = "document";
    // Too much for one question: take notes of each part, and draw from those.
    while parts.len() > 1 {
        tag = "notes";
        let limit = (budget / parts.len()).clamp(400, budget / 4);
        let count = parts.len();
        let mut notes = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            tell(Progress::Reading { part: i + 1, of: count });
            let prompt = Prompt {
                system: NOTES.replace("{limit}", &limit.to_string()),
                text: format!("<document title=\"{}\">\n{part}\n</document>\n\nWrite the notes.", quoted(&source.title)),
            };
            let mut note = String::new();
            ask(&prompt, &mut |t| note += t)?;
            // Some overshoot is fine, but the next round has to be smaller.
            notes.push(note.trim().chars().take(budget / 3).collect::<String>());
        }
        parts = gather(notes, budget);
    }
    let body = parts.pop().unwrap_or_default();
    let contents: String = source
        .chapters
        .iter()
        .map(|c| format!("{}{} (p. {})\n", "  ".repeat(c.depth), c.title, c.pages.start + 1))
        .collect();
    let contents: String = contents.chars().take(budget / 5).collect();
    let prompt = Prompt {
        system: SYSTEM.to_owned(),
        text: format!(
            "<contents>\n{contents}</contents>\n\n<{tag} title=\"{}\">\n{body}\n</{tag}>\n\n{what}",
            quoted(&source.title)
        ),
    };
    let mut answer = String::new();
    tell(Progress::Drawing(String::new()));
    ask(&prompt, &mut |t| {
        answer += t;
        tell(Progress::Drawing(answer.clone()));
    })?;
    mermaid::parse(&answer).map_err(|why| {
        let said: String = answer.trim().chars().take(200).collect();
        if said.is_empty() { "The model sent an empty answer".into() } else { format!("{why}. It said: {said}") }
    })?;
    let mermaid = mermaid::extract(&answer).expect("it was just read");
    Ok(Drawn { mermaid, note: format!("From {read} of {of} pages{missing}") })
}

fn quoted(title: &str) -> String {
    title.replace('"', "'")
}

fn tagged(number: usize, text: &str) -> String {
    format!("<page number=\"{number}\">\n{}\n</page>\n", text.trim())
}

/// The pages in as few pieces of at most `budget` characters as they go into.
fn parts<'a>(pages: impl Iterator<Item = &'a Page>, budget: usize) -> Vec<String> {
    let mut pieces = Vec::new();
    for page in pages.filter(|p| !p.text.trim().is_empty()) {
        let chars: Vec<char> = page.text.chars().collect();
        // A chapter of an EPUB is one page, and can be long.
        pieces.extend(chars.chunks(budget).map(|c| tagged(page.number, &c.iter().collect::<String>())));
    }
    gather(pieces, budget)
}

fn gather(pieces: Vec<String>, budget: usize) -> Vec<String> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for piece in pieces {
        let count = piece.chars().count();
        match out.last_mut() {
            Some((all, size)) if *size + count <= budget => {
                *all += "\n";
                *all += &piece;
                *size += count;
            }
            _ => out.push((piece, count)),
        }
    }
    out.into_iter().map(|(all, _)| all).collect()
}

/// The pages that say most about what was asked, in reading order. They fit
/// one question, so asking stays quick in a long book.
fn relevant<'a>(pages: &'a [Page], question: &str, budget: usize) -> Vec<&'a Page> {
    // Words of the request rather than of its subject.
    const COMMON: [&str; 40] = [
        "about", "all", "and", "are", "book", "can", "chapter", "create", "draw", "explain", "for", "from",
        "generate", "give", "help", "how", "into", "learn", "make", "map", "page", "path", "please", "plan",
        "roadmap", "show", "steps", "study", "that", "the", "their", "them", "this", "what", "when", "where",
        "which", "with", "you", "your",
    ];
    let words: Vec<String> = question
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| (w.chars().count() > 2 || !w.is_ascii()) && !w.is_empty() && !COMMON.contains(w))
        .map(str::to_owned)
        .collect();
    let full: Vec<(&Page, usize)> =
        pages.iter().filter(|p| !p.text.trim().is_empty()).map(|p| (p, p.text.chars().count() + 40)).collect();
    if full.iter().map(|(_, n)| n).sum::<usize>() <= budget {
        return full.into_iter().map(|(p, _)| p).collect();
    }
    let counts: Vec<Vec<f32>> = full
        .iter()
        .map(|(p, _)| {
            let text = p.text.to_lowercase();
            words.iter().map(|w| text.matches(w.as_str()).take(6).count() as f32).collect()
        })
        .collect();
    // A word on every page says little about any of them.
    let rare: Vec<f32> = (0..words.len())
        .map(|w| (1.0 + full.len() as f32 / (1.0 + counts.iter().filter(|c| c[w] > 0.0).count() as f32)).ln())
        .collect();
    let mut order: Vec<(usize, f32)> =
        counts.iter().map(|c| c.iter().zip(&rare).map(|(n, r)| n.sqrt() * r).sum()).enumerate().collect();
    if order.iter().all(|(_, score)| *score == 0.0) {
        // Nothing to go by, as with "a study plan". Take pages from all over.
        let mean = full.iter().map(|(_, n)| n).sum::<usize>() / full.len();
        let step = full.len().div_ceil((budget / mean.max(1)).max(1));
        order.retain(|(i, _)| i % step == 0);
    } else {
        order.retain(|(_, score)| *score > 0.0);
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    let (mut left, mut chosen) = (budget, Vec::new());
    for (i, _) in order {
        if full[i].1 <= left {
            left -= full[i].1;
            chosen.push(i);
        } else if chosen.is_empty() {
            // Too long for one question, so it will be read in parts.
            return vec![full[i].0];
        }
    }
    chosen.sort_unstable();
    chosen.into_iter().map(|i| full[i].0).collect()
}
