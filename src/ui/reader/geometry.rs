//! Where things are on a page. Plain arithmetic, with no toolkit in sight.

use crate::{doc::PageText, state::Zoom};

/// Space above, below and between pages.
pub const GAP: f32 = 14.0;
/// Space at the sides.
pub const MARGIN: f32 = 20.0;

/// Pages one under another, in screen points from the top left of them all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stack {
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    sizes: Vec<[f32; 2]>,
    tops: Vec<f32>,
}

impl Stack {
    /// `view` is the size of the window onto the pages.
    pub fn new(sizes: &[[f32; 2]], page: usize, zoom: Zoom, view: [f32; 2]) -> Self {
        let widest = sizes.iter().map(|z| z[0]).fold(1.0, f32::max);
        let scale = match zoom {
            Zoom::Width => ((view[0] - 2.0 * MARGIN) / widest).clamp(0.2, 2.2),
            Zoom::Page => {
                let [w, h] = sizes[page];
                ((view[0] - 2.0 * MARGIN) / w).min((view[1] - 2.0 * GAP) / h).clamp(0.1, 6.0)
            }
            Zoom::Fixed(f) => f,
        };
        let mut tops = Vec::with_capacity(sizes.len());
        let mut y = GAP;
        for z in sizes {
            tops.push(y);
            y += z[1] * scale + GAP;
        }
        Self { scale, width: (widest * scale + 2.0 * MARGIN).max(view[0]), height: y, sizes: sizes.to_vec(), tops }
    }

    pub fn top(&self, page: usize) -> f32 {
        self.tops[page]
    }

    /// Left, top, width and height of a page.
    pub fn place(&self, page: usize) -> [f32; 4] {
        let [w, h] = self.sizes[page].map(|v| v * self.scale);
        [(self.width - w) / 2.0, self.tops[page], w, h]
    }

    fn at(&self, y: f32) -> usize {
        self.tops.partition_point(|t| *t <= y).saturating_sub(1)
    }

    /// The first and last page showing between two heights.
    pub fn showing(&self, top: f32, bottom: f32) -> (usize, usize) {
        (self.at(top), self.tops.partition_point(|t| *t < bottom).saturating_sub(1))
    }

    /// The page being read: the one under the upper middle of the window.
    pub fn reading(&self, now: usize, top: f32, bottom: f32) -> usize {
        let (first, last) = self.showing(top, bottom);
        if bottom >= self.height - 1.0 && last > first {
            // The last pages may never reach the middle, so any showing will do.
            now.clamp(first, last)
        } else {
            self.at(top + (bottom - top) * 0.35).clamp(first, last)
        }
    }

    /// A height as a page and how far down it, which holds at any zoom.
    pub fn anchor(&self, y: f32) -> (usize, f32) {
        let page = self.at(y);
        (page, (y - self.tops[page]) / (self.sizes[page][1] * self.scale).max(1.0))
    }

    pub fn from_anchor(&self, (page, part): (usize, f32)) -> f32 {
        let page = page.min(self.tops.len() - 1);
        self.tops[page] + part * self.sizes[page][1] * self.scale
    }

    /// The page nearest to a point, and the point on it in page units.
    pub fn nearest_page(&self, x: f32, y: f32) -> (usize, [f32; 2]) {
        let above = self.at(y);
        let below = (above + 1).min(self.tops.len() - 1);
        let away = |p: usize| {
            let [_, top, _, h] = self.place(p);
            (top - y).max(y - top - h).max(0.0)
        };
        let page = if away(below) < away(above) { below } else { above };
        let [left, top, ..] = self.place(page);
        (page, [(x - left) / self.scale, (y - top) / self.scale])
    }
}

/// Merge character boxes into one band per line.
pub fn bands(boxes: &[[f32; 4]]) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    for b in boxes.iter().filter(|b| b[2] > b[0] && b[3] > b[1]) {
        let mid = (b[1] + b[3]) / 2.0;
        match out.last_mut() {
            Some(l) if mid > l[1] && mid < l[3] && b[0] < l[2] + 40.0 && b[2] > l[0] => {
                *l = [l[0].min(b[0]), l[1].min(b[1]), l[2].max(b[2]), l[3].max(b[3])];
            }
            _ => out.push(*b),
        }
    }
    out
}

/// The gap between characters closest to a point. Unless `near`, the point
/// has to be on or beside some text.
pub fn nearest(text: &PageText, x: f32, y: f32, near: bool) -> Option<usize> {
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

/// The word around a place in the text.
pub fn word_at(chars: &[char], at: usize) -> Option<std::ops::Range<usize>> {
    let word = |c: &char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-');
    let at = at.min(chars.len());
    let from = at - chars[..at].iter().rev().take_while(|c| word(c)).count();
    let to = at + chars[at..].iter().take_while(|c| word(c)).count();
    (to > from).then_some(from..to)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [[f32; 2]; 3] = [[400.0, 600.0]; 3];

    #[test]
    fn the_place_holds_when_the_zoom_changes() {
        let small = Stack::new(&SIZES, 0, Zoom::Fixed(1.0), [800.0, 500.0]);
        let large = Stack::new(&SIZES, 0, Zoom::Fixed(2.0), [800.0, 500.0]);
        let anchor = small.anchor(small.top(1) + 300.0);
        assert_eq!(anchor, (1, 0.5));
        assert_eq!(large.from_anchor(anchor), large.top(1) + 600.0);
    }

    #[test]
    fn finds_the_page_being_read() {
        let s = Stack::new(&SIZES, 0, Zoom::Fixed(1.0), [800.0, 500.0]);
        assert_eq!(s.reading(0, 0.0, 500.0), 0);
        assert_eq!(s.reading(0, 500.0, 1000.0), 1, "the next page fills the middle");
        assert_eq!(s.showing(500.0, 1000.0), (0, 1));
        assert_eq!(s.nearest_page(400.0, s.top(2) + 1.0).0, 2);
    }

    #[test]
    fn a_word_ends_at_its_edges() {
        let chars: Vec<char> = "the phe-nomenon, then".chars().collect();
        assert_eq!(word_at(&chars, 6), Some(4..15));
        assert_eq!(word_at(&chars, 15), Some(4..15));
        assert_eq!(word_at(&[' ', ' '], 1), None);
    }
}
