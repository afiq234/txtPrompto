//! Where everything goes. Plain numbers in, plain numbers out.
//!
//! Nodes are placed in rows so that links point one way (the method is known
//! by the name of Sugiyama): break circles, give each node a row, order the
//! rows so that few links cross, then line nodes up with their neighbours.
//! Each group is laid out by itself first and then takes part as one big node,
//! so groups never overlap.

use crate::graph::{Direction, End, Roadmap};

/// Between rows, where links bend.
const ROW_GAP: f32 = 54.0;
/// Between neighbours in a row.
const GAP: f32 = 28.0;
const GROUP_GAP: f32 = 48.0;
/// Around the nodes in a group.
const PAD: f32 = 22.0;
/// A longer row is split, or the map gets too wide to read.
const MAX_ROW: usize = 4;
const MAX_GROUP_ROW: usize = 3;
/// The width kept free for a link passing a row.
const THREAD: f32 = 6.0;
const SWEEPS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn center(&self) -> [f32; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }
}

/// How a link runs: where it starts, then curves of two handles and an end.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// Index into [`Roadmap::edges`].
    pub edge: usize,
    pub start: [f32; 2],
    pub curves: Vec<[[f32; 2]; 3]>,
    pub label: [f32; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub size: [f32; 2],
    pub nodes: Vec<Rect>,
    /// `None` for a group with nothing in it.
    pub groups: Vec<Option<Rect>>,
    pub routes: Vec<Route>,
}

/// `nodes` and `titles` are the sizes of the nodes and of the group titles.
pub fn layout(map: &Roadmap, nodes: &[[f32; 2]], titles: &[[f32; 2]]) -> Layout {
    let across = map.direction == Direction::Right;
    let mut out = Layout { nodes: vec![Rect::default(); nodes.len()], ..Default::default() };

    // Inside each group.
    let members: Vec<Vec<usize>> = (0..map.groups.len())
        .map(|g| (0..map.nodes.len()).filter(|n| map.nodes[*n].group == Some(g)).collect())
        .collect();
    let mut inside: Vec<Rows> = Vec::new();
    for all in &members {
        let sizes: Vec<_> = all.iter().map(|n| nodes[*n]).collect();
        let place = |e: End| match e {
            End::Node(n) => all.iter().position(|m| *m == n),
            End::Group(_) => None,
        };
        let links: Vec<_> = map.edges.iter().map(|e| Some((place(e.from)?, place(e.to)?))).collect();
        inside.push(rows(&sizes, &links, across, GAP, MAX_ROW));
    }

    // The groups and the nodes outside them, as one more set of rows.
    let filled: Vec<usize> = (0..members.len()).filter(|g| !members[*g].is_empty()).collect();
    let loose: Vec<usize> = (0..map.nodes.len()).filter(|n| map.nodes[*n].group.is_none()).collect();
    let sizes: Vec<[f32; 2]> = filled
        .iter()
        .map(|g| {
            let ([w, h], [title, tall]) = (inside[*g].size, titles[*g]);
            [w.max(title) + 2.0 * PAD, h + tall + 2.0 * PAD]
        })
        .chain(loose.iter().map(|n| nodes[*n]))
        .collect();
    let item = |e: End| match e {
        End::Group(g) => filled.iter().position(|f| *f == g),
        End::Node(n) => match map.nodes[n].group {
            Some(g) => filled.iter().position(|f| *f == g),
            None => loose.iter().position(|l| *l == n).map(|i| i + filled.len()),
        },
    };
    let mut links: Vec<_> = map
        .edges
        .iter()
        .map(|e| Some((item(e.from)?, item(e.to)?)).filter(|(a, b)| a != b))
        .collect();
    // Groups are written in reading order. One that nothing links to keeps
    // its place after the one before it.
    for g in 1..filled.len() {
        if !links.iter().flatten().any(|(a, b)| *a == g || *b == g) {
            links.push(Some((g - 1, g)));
        }
    }
    let outside = rows(&sizes, &links, across, GROUP_GAP, MAX_GROUP_ROW);

    out.size = outside.size;
    out.groups = vec![None; map.groups.len()];
    for (i, g) in filled.iter().enumerate() {
        let area = outside.rects[i];
        out.groups[*g] = Some(area);
        let left = area.x + (area.w - inside[*g].size[0]) / 2.0;
        let top = area.y + PAD + titles[*g][1];
        for (n, r) in members[*g].iter().zip(&inside[*g].rects) {
            out.nodes[*n] = Rect { x: left + r.x, y: top + r.y, ..*r };
        }
    }
    for (i, n) in loose.iter().enumerate() {
        out.nodes[*n] = outside.rects[filled.len() + i];
    }

    for (i, e) in map.edges.iter().enumerate() {
        let rect = |e: End| match e {
            End::Node(n) => Some(out.nodes[n]),
            End::Group(g) => out.groups[g],
        };
        let (Some(from), Some(to)) = (rect(e.from), rect(e.to)) else { continue };
        let between = if links[i].is_some() {
            outside.ways[i].clone()
        } else if let (End::Node(a), End::Node(_)) = (e.from, e.to) {
            // Both in one group.
            let g = map.nodes[a].group.expect("a link inside a group");
            let first = members[g][0];
            let shift = [out.nodes[first].x - inside[g].rects[0].x, out.nodes[first].y - inside[g].rects[0].y];
            inside[g].ways[i].iter().map(|p| [p[0] + shift[0], p[1] + shift[1]]).collect()
        } else {
            // From a group to something in it. The box says that already.
            continue;
        };
        out.routes.push(route(i, from, to, &between, across));
    }
    out
}

fn route(edge: usize, from: Rect, to: Rect, between: &[[f32; 2]], across: bool) -> Route {
    let main = usize::from(!across);
    let onward = from.center()[main] <= to.center()[main];
    // Leave through the side that faces the other end, and arrive likewise.
    let side = |r: Rect, far: bool| {
        let mut p = r.center();
        p[main] = if across { r.x } else { r.y } + if far { [r.w, r.h][main] } else { 0.0 };
        p
    };
    let start = side(from, onward);
    let mut curves = Vec::new();
    let mut at = start;
    for next in between.iter().copied().chain([side(to, !onward)]) {
        let half = (at[main] + next[main]) / 2.0;
        let (mut a, mut b) = (at, next);
        (a[main], b[main]) = (half, half);
        curves.push([a, b, next]);
        at = next;
    }
    let middle = curves.len() / 2;
    let before = if middle == 0 { start } else { curves[middle - 1][2] };
    let after = curves[middle][2];
    let label = [(before[0] + after[0]) / 2.0, (before[1] + after[1]) / 2.0];
    Route { edge, start, curves, label }
}

#[derive(Default)]
struct Rows {
    size: [f32; 2],
    rects: Vec<Rect>,
    /// Points each link passes between its ends, in the order it runs.
    ways: Vec<Vec<[f32; 2]>>,
}

/// One set of nodes. In here "row" and "wide" are as for a map that runs
/// down; `across` turns it on its side at both ends.
fn rows(sizes: &[[f32; 2]], links: &[Option<(usize, usize)>], across: bool, gap: f32, longest: usize) -> Rows {
    let n = sizes.len();
    if n == 0 {
        return Rows { ways: vec![Vec::new(); links.len()], ..Default::default() };
    }
    let turn = |[a, b]: [f32; 2]| if across { [b, a] } else { [a, b] };

    let mut next = vec![Vec::new(); n];
    for (a, b) in links.iter().flatten() {
        if a != b && !next[*a].contains(b) {
            next[*a].push(*b);
        }
    }
    let order = without_circles(&mut next);
    let mut row = vec![0usize; n];
    for a in &order {
        for b in &next[*a] {
            row[*b] = row[*b].max(row[*a] + 1);
        }
    }
    // Split rows that are too long. What follows moves down with them, so
    // links still point onward.
    let mut table: Vec<Vec<usize>> = Vec::new();
    for r in 0..=row.iter().max().copied().unwrap_or(0) {
        let all: Vec<usize> = (0..n).filter(|i| row[*i] == r).collect();
        // Evenly: 5 become 3 and 2, not 4 and 1.
        let count = all.len().div_ceil(longest).max(1);
        table.extend(all.chunks(all.len().div_ceil(count).max(1)).map(<[usize]>::to_vec));
    }
    for (r, all) in table.iter().enumerate() {
        for i in all {
            row[*i] = r;
        }
    }

    // A link over several rows gets a stand-in in each, to keep its way free.
    let mut wide: Vec<f32> = sizes.iter().map(|s| turn(*s)[0]).collect();
    let mut up: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut down: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut stand_ins = std::collections::HashMap::new();
    for a in 0..n {
        for b in next[a].clone() {
            let (mut last, mut way) = (a, Vec::new());
            for line in &mut table[row[a] + 1..row[b]] {
                let new = wide.len();
                wide.push(THREAD);
                up.push(vec![last]);
                down.push(Vec::new());
                down[last].push(new);
                // Down the middle, or split rows would hang ever further to one side.
                line.insert(line.len() / 2, new);
                way.push(new);
                last = new;
            }
            down[last].push(b);
            up[b].push(last);
            stand_ins.insert((a, b), way);
        }
    }

    untangle(&mut table, &up, &down);
    let x = line_up(&table, &wide, &up, &down, gap);

    let tall: Vec<f32> = table
        .iter()
        .map(|r| r.iter().filter(|i| **i < n).map(|i| turn(sizes[*i])[1]).fold(0.0, f32::max))
        .collect();
    let mut tops = vec![0.0; table.len()];
    for r in 1..table.len() {
        tops[r] = tops[r - 1] + tall[r - 1] + ROW_GAP;
    }
    let rects: Vec<Rect> = (0..n)
        .map(|i| {
            let [w, h] = turn(sizes[i]);
            let [x, y] = turn([x[i] - w / 2.0, tops[row[i]] + (tall[row[i]] - h) / 2.0]);
            Rect { x, y, w: sizes[i][0], h: sizes[i][1] }
        })
        .collect();
    let rank_of: std::collections::HashMap<usize, usize> =
        table.iter().enumerate().flat_map(|(r, all)| all.iter().map(move |i| (*i, r))).collect();
    let ways = links
        .iter()
        .map(|link| {
            let Some((a, b)) = *link else { return Vec::new() };
            let (found, back) = match (stand_ins.get(&(a, b)), stand_ins.get(&(b, a))) {
                (Some(way), _) => (way, false),
                (_, Some(way)) => (way, true),
                _ => return Vec::new(),
            };
            let mut way: Vec<[f32; 2]> = found
                .iter()
                .flat_map(|i| {
                    let r = rank_of[i];
                    [turn([x[*i], tops[r]]), turn([x[*i], tops[r] + tall[r]])]
                })
                .collect();
            if back {
                way.reverse();
            }
            way
        })
        .collect();
    let far = x.iter().zip(&wide).map(|(x, w)| x + w / 2.0).fold(0.0, f32::max);
    let last = table.len() - 1;
    Rows { size: turn([far, tops[last] + tall[last]]), rects, ways }
}

/// Turns round the links that close a circle. Returns the nodes so that every
/// link points onward.
fn without_circles(next: &mut [Vec<usize>]) -> Vec<usize> {
    fn visit(i: usize, next: &[Vec<usize>], seen: &mut [u8], done: &mut Vec<usize>, back: &mut Vec<(usize, usize)>) {
        seen[i] = 1;
        for j in &next[i] {
            match seen[*j] {
                0 => visit(*j, next, seen, done, back),
                1 => back.push((i, *j)),
                _ => {}
            }
        }
        seen[i] = 2;
        done.push(i);
    }
    let (mut seen, mut done, mut back) = (vec![0; next.len()], Vec::new(), Vec::new());
    for i in 0..next.len() {
        if seen[i] == 0 {
            visit(i, next, &mut seen, &mut done, &mut back);
        }
    }
    for (a, b) in back {
        next[a].retain(|x| *x != b);
        if !next[b].contains(&a) {
            next[b].push(a);
        }
    }
    done.reverse();
    done
}

fn middle(of: &[usize], at: impl Fn(usize) -> f32) -> Option<f32> {
    (!of.is_empty()).then(|| of.iter().map(|i| at(*i)).sum::<f32>() / of.len() as f32)
}

/// Order each row by where its neighbours are, and keep the best order seen.
fn untangle(table: &mut Vec<Vec<usize>>, up: &[Vec<usize>], down: &[Vec<usize>]) {
    let mut spot = vec![0.0; up.len()];
    let note = |row: &[usize], spot: &mut [f32]| {
        for (k, i) in row.iter().enumerate() {
            spot[*i] = k as f32;
        }
    };
    for row in table.iter() {
        note(row, &mut spot);
    }
    let mut best = (crossings(table, down, &spot), table.clone());
    for sweep in 0..SWEEPS {
        let onward = sweep % 2 == 0;
        let near = if onward { up } else { down };
        for k in 0..table.len() {
            let row = if onward { k } else { table.len() - 1 - k };
            let keys: Vec<(usize, f32)> =
                table[row].iter().map(|i| (*i, middle(&near[*i], |j| spot[j]).unwrap_or(spot[*i]))).collect();
            let mut keys = keys;
            keys.sort_by(|a, b| a.1.total_cmp(&b.1));
            table[row] = keys.into_iter().map(|(i, _)| i).collect();
            note(&table[row], &mut spot);
        }
        let now = crossings(table, down, &spot);
        if now < best.0 {
            best = (now, table.clone());
        }
    }
    *table = best.1;
}

fn crossings(table: &[Vec<usize>], down: &[Vec<usize>], spot: &[f32]) -> usize {
    table
        .iter()
        .map(|row| {
            let links: Vec<(f32, f32)> =
                row.iter().flat_map(|i| down[*i].iter().map(|j| (spot[*i], spot[*j]))).collect();
            let crossed = |(i, a): (usize, &(f32, f32))| {
                links[i + 1..].iter().filter(|b| (a.0 - b.0) * (a.1 - b.1) < 0.0).count()
            };
            links.iter().enumerate().map(crossed).sum::<usize>()
        })
        .sum()
}

/// The middle of each node along its row: near its neighbours, never overlapping.
fn line_up(table: &[Vec<usize>], wide: &[f32], up: &[Vec<usize>], down: &[Vec<usize>], gap: f32) -> Vec<f32> {
    let mut x = vec![0.0; wide.len()];
    for row in table {
        settle(row, wide, gap, &mut x, |_| 0.0);
    }
    for sweep in 0..=SWEEPS {
        let onward = sweep % 2 == 0;
        let near = if onward { up } else { down };
        for k in 0..table.len() {
            let row = &table[if onward { k } else { table.len() - 1 - k }];
            let want: Vec<f32> = row.iter().map(|i| middle(&near[*i], |j| x[j]).unwrap_or(x[*i])).collect();
            settle(row, wide, gap, &mut x, |k| want[k]);
        }
    }
    let left = x.iter().zip(wide).map(|(x, w)| x - w / 2.0).fold(f32::MAX, f32::min);
    x.iter_mut().for_each(|x| *x -= left);
    x
}

/// Puts a row as close to `want` as it goes with the gaps kept. Those that
/// would overlap share a block, which sits where its members want on average.
fn settle(row: &[usize], wide: &[f32], gap: f32, x: &mut [f32], want: impl Fn(usize) -> f32) {
    let mut offsets = Vec::with_capacity(row.len());
    let mut blocks: Vec<(f32, usize)> = Vec::new();
    let mut offset = 0.0;
    for (k, i) in row.iter().enumerate() {
        if k > 0 {
            // Links side by side need less room than nodes do.
            let beside = wide[row[k - 1]].max(wide[*i]);
            offset += (wide[row[k - 1]] + wide[*i]) / 2.0 + if beside > THREAD { gap } else { gap / 3.0 };
        }
        offsets.push(offset);
        let mut block = (want(k) - offset, 1);
        while let Some(last) = blocks.last().copied().filter(|b| b.0 / b.1 as f32 >= block.0 / block.1 as f32) {
            blocks.pop();
            block = (block.0 + last.0, block.1 + last.1);
        }
        blocks.push(block);
    }
    let mut k = 0;
    for (sum, count) in blocks {
        for _ in 0..count {
            x[row[k]] = sum / count as f32 + offsets[k];
            k += 1;
        }
    }
}
