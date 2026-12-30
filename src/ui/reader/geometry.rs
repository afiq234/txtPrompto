//! Where things are on a page. Plain arithmetic, with no toolkit in sight.

use crate::{doc::PageText, state::Zoom};

/// Space above, below and between pages.
pub const GAP: f32 = 14.0;
/// Space at the sides.
pub const MARGIN: f32 = 20.0;
/// A page narrower than this is hard to read, so two are not put side by side.
const LEAST: f32 = 300.0;

/// Is a view this wide enough for two pages side by side?
pub fn room_for_two(width: f32) -> bool {
    width >= 2.0 * (LEAST + MARGIN) + GAP
}

/// Pages one under another, alone or in pairs that meet in the middle like an
/// open book. In screen points from the top left of them all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stack {
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    /// Pages side by side: one or two.
    pub across: usize,
    /// From the middle to the outer edge of the widest pages.
    pub half: f32,
    sizes: Vec<[f32; 2]>,
    /// The same for both pages of a pair.
    tops: Vec<f32>,
}

impl Stack {
    /// `view` is the size of the window onto the pages.
    pub fn new(sizes: &[[f32; 2]], page: usize, zoom: Zoom, view: [f32; 2], across: usize) -> Self {
        // Both halves are as wide as the wider page, so the middle stays put.
        let largest = |row: &[[f32; 2]]| row.iter().fold([1.0, 1.0], |a: [f32; 2], z| [a[0].max(z[0]), a[1].max(z[1])]);
        let columns = across as f32;
        let around = 2.0 * MARGIN + (columns - 1.0) * GAP;
        let widest = largest(sizes)[0] * columns;
        let scale = match zoom {
            Zoom::Width => ((view[0] - around) / widest).clamp(0.2, 2.2),
            Zoom::Page => {
                let first = page - page % across;
                let [w, h] = largest(&sizes[first..(first + across).min(sizes.len())]);
                ((view[0] - around) / (w * columns)).min((view[1] - 2.0 * GAP) / h).clamp(0.1, 6.0)
            }
            Zoom::Fixed(f) => f,
        };
        let mut tops = Vec::with_capacity(sizes.len());
        let mut y = GAP;
        for row in sizes.chunks(across) {
            tops.extend(row.iter().map(|_| y));
            y += largest(row)[1] * scale + GAP;
        }
        Self {
            scale,
            width: (widest * scale + around).max(view[0]),
            height: y,
            across,
            half: (widest * scale + around) / 2.0 - MARGIN,
            sizes: sizes.to_vec(),
            tops,
        }
    }

    pub fn top(&self, page: usize) -> f32 {
        self.tops[page]
    }

    /// Left, top, width and height of a page.
    pub fn place(&self, page: usize) -> [f32; 4] {
        let [w, h] = self.sizes[page].map(|v| v * self.scale);
        let middle = self.width / 2.0;
        let left = match (self.across, page % self.across) {
            (1, _) => middle - w / 2.0,
            (_, 0) => middle - GAP / 2.0 - w,
            _ => middle + GAP / 2.0,
        };
        [left, self.tops[page], w, h]
    }

    /// The page at a height, or the left one of a pair.
    fn at(&self, y: f32) -> usize {
        self.first_of_row(self.tops.partition_point(|t| *t <= y).saturating_sub(1))
    }

    pub fn first_of_row(&self, page: usize) -> usize {
        page - page % self.across
    }

    /// Of the pages in a row, `now` if it is one of them, or else the first.
    fn keep(&self, now: usize, first: usize) -> usize {
        if self.first_of_row(now) == first { now } else { first }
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
            self.keep(now, self.at(top + (bottom - top) * 0.35)).clamp(first, last)
        }
    }

    /// A height as how far down a page it is, or above it if negative. That
    /// holds at any zoom, and for one page across or two.
    pub fn anchor(&self, page: usize, y: f32) -> (usize, f32) {
        (page, (y - self.tops[page]) / (self.sizes[page][1] * self.scale).max(1.0))
    }

    pub fn from_anchor(&self, (page, part): (usize, f32)) -> f32 {
        let page = page.min(self.tops.len() - 1);
        self.tops[page] + part * self.sizes[page][1] * self.scale
    }

    /// The page nearest to a point, and the point on it in page units.
    pub fn nearest_page(&self, x: f32, y: f32) -> (usize, [f32; 2]) {
        let count = self.tops.len();
        let above = self.at(y);
        let below = if above + self.across < count { above + self.across } else { above };
        let row = |first: usize| first..(first + self.across).min(count);
        let from_row = |first: usize| {
            let end = row(first).map(|p| self.place(p)).map(|[_, top, _, h]| top + h).fold(0.0, f32::max);
            (self.tops[first] - y).max(y - end).max(0.0)
        };
        let first = if from_row(below) < from_row(above) { below } else { above };
        let aside = |p: usize| {
            let [left, _, w, _] = self.place(p);
            (left - x).max(x - left - w).max(0.0)
        };
        let page = row(first).min_by(|a, b| aside(*a).total_cmp(&aside(*b))).unwrap_or(first);
        let [left, top, ..] = self.place(page);
        (page, [(x - left) / self.scale, (y - top) / self.scale])
    }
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
        let small = Stack::new(&SIZES, 0, Zoom::Fixed(1.0), [800.0, 500.0], 1);
        let large = Stack::new(&SIZES, 0, Zoom::Fixed(2.0), [800.0, 500.0], 1);
        let anchor = small.anchor(1, small.top(1) + 300.0);
        assert_eq!(anchor, (1, 0.5));
        assert_eq!(large.from_anchor(anchor), large.top(1) + 600.0);
    }

    #[test]
    fn finds_the_page_being_read() {
        let s = Stack::new(&SIZES, 0, Zoom::Fixed(1.0), [800.0, 500.0], 1);
        assert_eq!(s.reading(0, 0.0, 500.0), 0);
        assert_eq!(s.reading(0, 500.0, 1000.0), 1, "the next page fills the middle");
        assert_eq!(s.showing(500.0, 1000.0), (0, 1));
        assert_eq!(s.nearest_page(400.0, s.top(2) + 1.0).0, 2);
    }

    #[test]
    fn two_pages_meet_in_the_middle() {
        let s = Stack::new(&SIZES, 0, Zoom::Width, [1000.0, 500.0], 2);
        let [left, right, last] = [0, 1, 2].map(|p| s.place(p));
        assert!((left[0] - MARGIN).abs() < 0.01, "the pair fills the width: {left:?}");
        assert!((right[0] - left[0] - left[2] - GAP).abs() < 0.01);
        assert!((right[0] + right[2] - 1000.0 + MARGIN).abs() < 0.01);
        assert_eq!(left[1], right[1]);
        assert_eq!([last[0], last[2]], [left[0], left[2]], "a page left over stays on the left");
        assert_eq!(s.height, last[1] + last[3] + GAP);

        let whole = Stack::new(&SIZES, 1, Zoom::Page, [2000.0, 500.0], 2);
        assert!((whole.place(1)[3] + 2.0 * GAP - 500.0).abs() < 0.01, "the whole pair fits");
    }

    #[test]
    fn a_point_finds_its_page_of_a_pair() {
        let sizes = [[400.0, 600.0], [300.0, 200.0], [400.0, 600.0]];
        let s = Stack::new(&sizes, 0, Zoom::Fixed(1.0), [1000.0, 500.0], 2);
        let at = |x: f32, y: f32| s.nearest_page(x, y).0;
        assert_eq!((at(480.0, 100.0), at(520.0, 100.0)), (0, 1));
        assert_eq!(at(520.0, 500.0), 1, "below a short page is still beside the long one");
        assert_eq!(at(900.0, s.top(2) + 5.0), 2, "nothing is on the right of the last page");
        let [left, top, ..] = s.place(1);
        assert_eq!(s.nearest_page(left + 7.0, top + 9.0), (1, [7.0, 9.0]));
    }

    #[test]
    fn the_right_page_can_be_the_one_being_read() {
        let two = Stack::new(&SIZES, 1, Zoom::Fixed(1.0), [1000.0, 500.0], 2);
        assert_eq!((two.reading(0, 0.0, 500.0), two.reading(1, 0.0, 500.0)), (0, 1));
        assert_eq!(two.showing(0.0, 500.0), (0, 1));
        let one = Stack::new(&SIZES, 1, Zoom::Fixed(1.0), [500.0, 500.0], 1);
        let anchor = two.anchor(1, two.top(1) + 60.0);
        assert_eq!(anchor, (1, 0.1));
        assert_eq!(one.from_anchor(anchor), one.top(1) + 60.0, "it stays when there is room for one only");
    }

    #[test]
    fn a_word_ends_at_its_edges() {
        let chars: Vec<char> = "the phe-nomenon, then".chars().collect();
        assert_eq!(word_at(&chars, 6), Some(4..15));
        assert_eq!(word_at(&chars, 15), Some(4..15));
        assert_eq!(word_at(&[' ', ' '], 1), None);
    }
}
