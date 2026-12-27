//! How big a node has to be for its words. Estimated from the letters, so a
//! layout needs no window. Generous, as fonts differ.

use crate::graph::{Group, Node, Roadmap};

pub const TITLE: f32 = 13.5;
pub const DETAIL: f32 = 11.5;
/// Height of a line, as a share of the size of its letters.
pub const LINE: f32 = 1.35;
pub const PAD: f32 = 10.0;
pub const GROUP_TITLE: f32 = 14.0;
const WIDTH: f32 = 216.0;

fn width(text: &str) -> f32 {
    text.chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | 't' | 'f' | 'r' | ' ' | '.' | ',' | '\'' | '|' | '!' | ':' | '(' | ')' => 0.36,
            'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.95,
            // Chinese, Japanese, Korean and other wide letters.
            c if c as u32 >= 0x1100 => 1.05,
            c if c.is_uppercase() => 0.74,
            _ => 0.6,
        })
        .sum()
}

/// Lines needed when words move to the next line whole.
fn lines(text: &str, room: f32) -> usize {
    let (mut lines, mut used) = (1, 0.0);
    for word in text.split_inclusive(' ') {
        let w = width(word);
        if used > 0.0 && used + w > room {
            lines += 1;
            used = 0.0;
        }
        used += w;
        // A word longer than a line, or writing without spaces.
        while used > room {
            lines += 1;
            used -= room;
        }
    }
    lines
}

pub fn node(n: &Node) -> [f32; 2] {
    let room = WIDTH - 2.0 * PAD - 4.0;
    let mut h = 2.0 * PAD + 2.0 + lines(&n.title, room / TITLE) as f32 * TITLE * LINE;
    if !n.detail.is_empty() {
        h += 3.0 + lines(&n.detail, room / DETAIL) as f32 * DETAIL * LINE;
    }
    if n.page.is_some() {
        h += 3.0 + DETAIL * LINE;
    }
    [WIDTH, h.ceil()]
}

fn title(g: &Group) -> [f32; 2] {
    [width(&g.title) * GROUP_TITLE + 8.0, GROUP_TITLE * LINE + 10.0]
}

pub fn all(map: &Roadmap) -> crate::layout::Layout {
    let nodes: Vec<_> = map.nodes.iter().map(node).collect();
    let titles: Vec<_> = map.groups.iter().map(title).collect();
    crate::layout::layout(map, &nodes, &titles)
}
