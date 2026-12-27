//! Reading order. pdfium lists text in the order the file draws it, and text
//! that was changed in an editor (ours or another) is drawn last. This puts
//! such strays back into the line or paragraph they belong to.

use pdfium_render::prelude::*;

/// A character with its number in pdfium, or `None` if it was added here.
pub(super) type Char = (char, Option<usize>);

#[derive(Clone, Debug)]
struct Mark {
    at: Char,
    /// From and to, along the line. Empty for blanks.
    span: Option<[f32; 2]>,
}

#[derive(Clone, Debug)]
struct Run {
    marks: Vec<Mark>,
    along: [f32; 2],
    from: f32,
    to: f32,
    /// Position across the line, growing towards the next one.
    v: f32,
    em: f32,
}

impl Run {
    fn kin(&self, other: &Self) -> bool {
        let turned = (self.along[0] - other.along[0]).abs() + (self.along[1] - other.along[1]).abs();
        turned < 0.02 && (0.55..1.8).contains(&(self.em / other.em)) && self.em > 0.0 && other.em > 0.0
    }

    /// `below` is the next line of the same column.
    fn above(&self, below: &Self) -> bool {
        let em = self.em.max(below.em);
        let step = below.v - self.v;
        self.kin(below)
            && step > 0.4 * em
            && step < 3.2 * em
            && (self.from - below.from).abs() < 3.0 * em
            && self.from < below.to
            && below.from < self.to
    }

    /// A heading right over `below`, which is set smaller.
    fn heads(&self, below: &Self) -> bool {
        let step = below.v - self.v;
        let turned = (self.along[0] - below.along[0]).abs() + (self.along[1] - below.along[1]).abs();
        turned < 0.02
            && below.em > 0.0
            && self.em > 1.15 * below.em
            && step > 0.4 * self.em
            && step < 3.0 * self.em
            && (self.from - below.from).abs() < 3.0 * self.em
            && self.from < below.to
            && below.from < self.to
    }

    /// Where `other` fits between the characters of this line, if it does.
    fn room_for(&self, other: &Self) -> Option<usize> {
        if !self.kin(other) || (self.v - other.v).abs() > 0.15 * self.em {
            return None;
        }
        let slack = 0.1 * self.em;
        let mut near = f32::MAX;
        let mut at = 0;
        for (i, [a, b]) in self.marks.iter().enumerate().filter_map(|(i, m)| Some((i, m.span?))) {
            if b > other.from + slack && a < other.to - slack {
                return None;
            }
            near = near.min((a - other.to).max(other.from - b));
            if a < other.from {
                at = i + 1;
            }
        }
        (near < 1.5 * self.em).then_some(at)
    }

    fn take_in(&mut self, at: usize, other: Self) {
        let blank = || Mark { at: (' ', None), span: None };
        let mut after = self.marks.split_off(at);
        while after.first().is_some_and(|m| m.at.0.is_whitespace()) {
            after.remove(0);
        }
        while self.marks.last().is_some_and(|m| m.at.0.is_whitespace()) {
            self.marks.pop();
        }
        // Halves of one word may have been drawn apart.
        let gap = 0.08 * self.em;
        let end = |marks: &[Mark]| marks.iter().rev().find_map(|m| m.span).map(|s| s[1]);
        if end(&self.marks).is_some_and(|e| other.from - e > gap) {
            self.marks.push(blank());
        }
        let edge = other.to;
        self.marks.extend(other.marks);
        while self.marks.last().is_some_and(|m| m.at.0.is_whitespace()) {
            self.marks.pop();
        }
        if after.iter().find_map(|m| m.span).is_some_and(|s| s[0] - edge > gap) {
            self.marks.push(blank());
        }
        self.marks.append(&mut after);
        self.from = self.from.min(other.from);
        self.to = self.to.max(other.to);
    }
}

pub(super) fn page_chars(text: &PdfPageText) -> Vec<Char> {
    let all = text.chars();
    let mut lines: Vec<Vec<Char>> = vec![Vec::new()];
    for (i, ch) in all.iter().enumerate() {
        let line = lines.last_mut().expect("never empty");
        match ch.unicode_char() {
            Some('\r') | None => {}
            Some('\n') => lines.push(Vec::new()),
            // pdfium marks a hyphen that splits a word over two lines, and
            // leaves out the line break that follows it.
            Some('\u{2}' | '\u{fffe}') => {
                line.push(('-', Some(i)));
                lines.push(Vec::new());
            }
            Some(c) => line.push((c, Some(i))),
        }
    }
    let runs = lines.into_iter().map(|l| measure(&all, l)).collect();
    let mut out: Vec<Char> = Vec::new();
    for (i, run) in arrange(runs).into_iter().enumerate() {
        if i > 0 {
            out.push(('\n', None));
        }
        out.extend(run.marks.iter().map(|m| m.at));
    }
    out
}

fn measure(all: &PdfPageTextChars, line: Vec<Char>) -> Run {
    let get = |c: &Char| all.get(c.1.filter(|_| !c.0.is_whitespace())?).ok();
    let first = line.iter().find_map(get);
    let along = first.as_ref().and_then(|c| c.matrix().ok()).map_or([1.0, 0.0], |m| {
        let length = m.a().hypot(m.b()).max(1e-6);
        [m.a() / length, m.b() / length]
    });
    let [a, b] = along;
    let mut run = Run { marks: Vec::new(), along, from: f32::MAX, to: f32::MIN, v: 0.0, em: 0.0 };
    run.em = first.as_ref().map_or(0.0, |c| c.scaled_font_size().value.abs());
    let mut vs = Vec::new();
    for at in line {
        let span = get(&at).and_then(|c| {
            let (x, y) = c.origin().ok()?;
            let z = c.loose_bounds().ok()?;
            vs.push(x.value * b - y.value * a);
            let from = x.value * a + y.value * b;
            let to = [(z.left(), z.bottom()), (z.right(), z.bottom()), (z.left(), z.top()), (z.right(), z.top())]
                .iter()
                .map(|(x, y)| x.value * a + y.value * b)
                .fold(from, f32::max);
            Some([from, to])
        });
        if let Some([from, to]) = span {
            run.from = run.from.min(from);
            run.to = run.to.max(to);
        }
        run.marks.push(Mark { at, span });
    }
    vs.sort_by(f32::total_cmp);
    run.v = vs.get(vs.len() / 2).copied().unwrap_or(0.0);
    run
}

fn arrange(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::with_capacity(runs.len());
    for run in runs {
        let settled = run.em == 0.0 || out.last().is_none_or(|l| l.above(&run));
        if settled {
            out.push(run);
        } else if let Some((i, at)) = out.iter().enumerate().rev().find_map(|(i, l)| Some((i, l.room_for(&run)?))) {
            out[i].take_in(at, run);
        } else {
            // Right under a line whose follower is further down, or right
            // over a line that has nothing in between.
            let under = (0..out.len()).rev().find(|i| {
                out[*i].above(&run) && out.get(i + 1).is_none_or(|n| n.v > run.v || !out[*i].above(n))
            });
            let over = (0..out.len()).find(|i| run.above(&out[*i]) && (*i == 0 || !out[i - 1].above(&out[*i])));
            // Or a heading over its text, unless something is in between.
            let heads = || {
                let i = (0..out.len()).find(|i| run.heads(&out[*i]) && (*i == 0 || !out[i - 1].above(&out[*i])))?;
                let between = |l: &Run| l.v > run.v && l.v < out[i].v && l.from < run.to && run.from < l.to;
                (!out.iter().any(between)).then_some(i)
            };
            match under.map(|i| i + 1).or(over).or_else(heads) {
                Some(i) => out.insert(i, run),
                None => out.push(run),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text set in 10 point letters, each 5 wide.
    fn run(text: &str, from: f32, v: f32) -> Run {
        let marks = text.chars().enumerate().map(|(i, c)| {
            let a = from + i as f32 * 5.0;
            Mark { at: (c, None), span: (c != ' ').then_some([a, a + 5.0]) }
        });
        Run { marks: marks.collect(), along: [1.0, 0.0], from, to: from + text.len() as f32 * 5.0, v, em: 10.0 }
    }

    fn read(runs: Vec<Run>) -> Vec<String> {
        arrange(runs).iter().map(|r| r.marks.iter().map(|m| m.at.0).collect()).collect()
    }

    #[test]
    fn strays_go_back_where_they_belong() {
        let a = || run("one two", 0.0, 0.0);
        let c = || run("five six", 0.0, 24.0);
        assert_eq!(read(vec![a(), c(), run("three four", 0.0, 12.0)]), ["one two", "three four", "five six"]);
        assert_eq!(read(vec![run("five six", 0.0, 60.0), a()]), ["five six", "one two"], "too far apart to be sure");
        // A word drawn last, in a gap left for it.
        let gap = run("one         two", 0.0, 0.0);
        assert_eq!(read(vec![gap, c(), run("and a", 20.0, 0.0)]), ["one and a two", "five six"]);
    }

    #[test]
    fn a_heading_goes_back_over_its_text() {
        let head = Run { em: 20.0, ..run("Head", 0.0, 0.0) };
        let text = || run("some text", 0.0, 40.0);
        assert_eq!(read(vec![text(), head.clone()]), ["Head", "some text"]);
        assert_eq!(read(vec![run("other", 0.0, 0.0), run("far", 0.0, 90.0), head]), ["other", "far", "Head"]);
    }

    #[test]
    fn columns_are_left_alone() {
        let page = vec![
            run("left one", 0.0, 0.0),
            run("left two", 0.0, 12.0),
            run("right one", 100.0, 0.0),
            run("right two", 100.0, 12.0),
        ];
        assert_eq!(read(page), ["left one", "left two", "right one", "right two"]);
    }
}
