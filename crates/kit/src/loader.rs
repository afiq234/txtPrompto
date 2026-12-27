//! What to watch while something loads: an open book with butterflies rising
//! out of its pages.
//!
//! [`scene`] works out every shape from the moment alone, in a square one unit
//! wide. It needs no window, so the drawing can be tested and any moment of it
//! can be shown as a still picture.

use std::{f32::consts::TAU, time::Duration};

use gpui_kit::{
    component::{Sizable, spinner::Spinner},
    prelude::*,
    *,
};

use crate::ActivePalette;

/// One time round: every butterfly has flown and the pages are back.
const CYCLE: Duration = Duration::from_millis(7200);
const FLYERS: usize = 6;
const PAGE_TURNS: f32 = 2.0;

/// How much should move while loading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// The book and its butterflies.
    #[default]
    Butterflies,
    /// A plain spinner.
    Spinner,
    /// The book, holding still.
    Still,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Cover,
    Paper,
    PaperEdge,
    Print,
    Body,
    /// One of the wing colours, by number.
    Wing(usize),
    WingSpot(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move([f32; 2]),
    Line([f32; 2]),
    /// A curve: where it bends to, then where it ends.
    Curve([f32; 2], [f32; 2]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub paint: Paint,
    pub opacity: f32,
    /// A closed outline.
    pub steps: Vec<Step>,
}

/// Everything to draw at `t`, which runs from 0 to 1 and round again.
pub fn scene(t: f32) -> Vec<Shape> {
    let mut out = book(t);
    for i in 0..FLYERS {
        let life = (t + i as f32 / FLYERS as f32).fract();
        out.extend(butterfly(i, life));
    }
    out
}

fn book(t: f32) -> Vec<Shape> {
    use Step::{Curve, Line, Move};
    // Everything is drawn for the right-hand side and mirrored for the left.
    let side = |s: f32, steps: &[Step]| -> Vec<Step> {
        let m = |p: [f32; 2]| [0.5 + s * p[0], p[1]];
        steps
            .iter()
            .map(|step| match *step {
                Move(p) => Move(m(p)),
                Line(p) => Line(m(p)),
                Curve(c, p) => Curve(m(c), m(p)),
            })
            .collect()
    };
    let mut out = Vec::new();
    let mut add = |paint, opacity, steps| out.push(Shape { paint, opacity, steps });
    for s in [-1.0, 1.0] {
        let cover =
            [Move([0.0, 0.67]), Line([0.40, 0.63]), Line([0.44, 0.88]), Line([0.03, 0.935]), Line([0.0, 0.935])];
        add(Paint::Cover, 1.0, side(s, &cover));
        // Two sheets, one under the other, give the book some thickness.
        for (paint, drop) in [(Paint::PaperEdge, 0.022), (Paint::Paper, 0.0)] {
            let page = [
                Move([0.0, 0.66]),
                Curve([0.17, 0.56], [0.37, 0.605]),
                Line([0.405, 0.835 + drop]),
                Curve([0.19, 0.79 + drop], [0.0, 0.89 + drop]),
            ];
            add(paint, 1.0, side(s, &page));
        }
        for i in 0..4 {
            let v = 0.18 + i as f32 * 0.19;
            let y = |x: f32| {
                let top = 0.66 - 0.30 * x + 0.42 * x * x;
                let bottom = 0.89 - 0.42 * x + 0.70 * x * x;
                top + (bottom - top) * v
            };
            let end = if i == 3 { 0.21 } else { 0.32 };
            let (a, b, mid) = (0.055, end, (0.055 + end) / 2.0);
            let line = [
                Move([a, y(a)]),
                Curve([mid, y(mid) - 0.004], [b, y(b)]),
                Line([b, y(b) + 0.009]),
                Curve([mid, y(mid) + 0.005], [a, y(a) + 0.009]),
            ];
            add(Paint::Print, 0.5, side(s, &line));
        }
    }
    // A page turning from right to left, resting at the end of each turn.
    let turn = ((t * PAGE_TURNS).fract() * 1.6).min(1.0);
    if turn > 0.0 && turn < 1.0 {
        let angle = smooth(turn) * TAU / 2.0;
        let (x, lift) = (angle.cos(), angle.sin());
        let page = [
            Move([0.0, 0.66]),
            Curve([0.16 * x, 0.57 - 0.20 * lift], [0.37 * x, 0.605 - 0.24 * lift]),
            Line([0.405 * x, 0.835 - 0.20 * lift]),
            Curve([0.19 * x, 0.80 - 0.16 * lift], [0.0, 0.89]),
        ];
        add(Paint::PaperEdge, 1.0, side(1.0, &page));
    }
    out
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn butterfly(i: usize, life: f32) -> Vec<Shape> {
    use Step::{Curve, Line, Move};
    // Each has its own side, reach and rhythm, so they never fly in step.
    let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
    let reach = [0.33, 0.27, 0.10, 0.38, 0.22, 0.15][i % 6];
    let sway = life * TAU * (1.0 + (i % 3) as f32 * 0.4) + i as f32;
    // Shrunk to nothing at the book, so a flight can begin again unseen.
    let grown = smooth((life * 3.5).min(1.0));
    let opacity = grown * smooth(((1.0 - life) * 4.0).min(1.0));
    if opacity <= 0.001 {
        return Vec::new();
    }
    let x = 0.5 + side * reach * smooth(life) + 0.035 * grown * sway.sin();
    let y = 0.68 - 0.55 * life.powf(0.85) + 0.015 * (sway * 1.7).cos() * grown;
    let size = (0.062 + 0.012 * (i % 3) as f32) * (0.25 + 0.75 * grown);
    let tilt = side * 0.45 * (1.0 - life) + 0.22 * sway.cos();
    // Wings narrow as they lift. Whole beats, so the loop has no seam.
    let beats = (14 + i * 2) as f32;
    let open = 0.28 + 0.72 * (0.5 + 0.5 * (life * TAU * beats).cos());

    let (sin, cos) = tilt.sin_cos();
    let place = |s: f32, p: [f32; 2]| {
        let (px, py) = (p[0] * s * size, p[1] * size);
        [x + px * cos - py * sin, y + px * sin + py * cos]
    };
    let shape = |paint: Paint, s: f32, steps: &[Step]| Shape {
        paint,
        opacity,
        steps: steps
            .iter()
            .map(|step| match *step {
                Move(p) => Move(place(s, p)),
                Line(p) => Line(place(s, p)),
                Curve(c, p) => Curve(place(s, c), place(s, p)),
            })
            .collect(),
    };
    let upper = [
        Move([0.0, 0.02]),
        Curve([0.18, -0.95], [0.92, -0.92]),
        Curve([1.30, -0.62], [0.92, -0.08]),
        Curve([0.50, 0.16], [0.0, 0.10]),
    ];
    let lower = [
        Move([0.0, 0.04]),
        Curve([0.62, -0.02], [0.78, 0.30]),
        Curve([0.80, 0.80], [0.42, 0.78]),
        Curve([0.10, 0.62], [0.0, 0.20]),
    ];
    let spot = [
        Move([0.62, -0.62]),
        Curve([0.84, -0.74], [0.90, -0.52]),
        Curve([0.80, -0.30], [0.62, -0.38]),
        Curve([0.52, -0.50], [0.62, -0.62]),
    ];
    let mut out = Vec::new();
    for s in [-open, open] {
        out.push(shape(Paint::Wing(i), s, &lower));
        out.push(shape(Paint::Wing(i), s, &upper));
        out.push(shape(Paint::WingSpot(i), s, &spot));
    }
    let body = [Move([0.0, -0.36]), Curve([0.13, 0.05], [0.0, 0.56]), Curve([-0.13, 0.05], [0.0, -0.36])];
    out.push(shape(Paint::Body, 1.0, &body));
    for s in [-1.0, 1.0] {
        let feeler =
            [Move([0.0, -0.32]), Curve([0.06, -0.62], [0.26, -0.74]), Line([0.27, -0.70]), Curve([0.10, -0.58], [0.03, -0.30])];
        out.push(shape(Paint::Body, s, &feeler));
    }
    out
}

/// Shows that something is on its way.
#[derive(IntoElement)]
pub struct Loader {
    id: ElementId,
    size: Pixels,
    motion: Motion,
    label: SharedString,
    caption: bool,
}

impl Loader {
    /// `label` says what is loading, to people and to screen readers.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), size: px(160.0), motion: Motion::default(), label: label.into(), caption: true }
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn motion(mut self, motion: Motion) -> Self {
        self.motion = motion;
        self
    }

    /// Leave the words out of sight, for small places.
    pub fn bare(mut self) -> Self {
        self.caption = false;
        self
    }
}

impl RenderOnce for Loader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let (small, muted, side) = (p.small(), p.muted, self.size);
        let picture = match self.motion {
            Motion::Spinner => Spinner::new().with_size(side.min(px(32.0))).color(p.accent).into_any_element(),
            // A moment with every butterfly well spread.
            Motion::Still => div().size(side).child(moment(0.06)).into_any_element(),
            Motion::Butterflies => div()
                .size(side)
                .with_animation("flight", Animation::new(CYCLE).repeat().with_max_fps(60.0), |s, t| s.child(moment(t)))
                .into_any_element(),
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.label.clone())
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(picture)
            .when(self.caption, |s| s.child(div().text_size(small).text_color(muted).child(self.label)))
    }
}

/// The drawing at one moment, filling the box it is put in.
fn moment(t: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let p = cx.palette().clone();
            let paper = if p.dark { p.text.blend(p.bg.opacity(0.12)) } else { hsla(0.11, 0.5, 0.985, 1.0) };
            let wing = |i: usize| match i % 3 {
                0 => p.accent,
                1 => Hsla { h: (p.accent.h + 0.42).fract(), s: 0.78, l: 0.62, a: 1.0 },
                _ => Hsla { h: (p.accent.h + 0.72).fract(), s: 0.62, l: 0.64, a: 1.0 },
            };
            let side = bounds.size.width.min(bounds.size.height);
            let at = |q: [f32; 2]| bounds.origin + point(side * q[0], side * q[1]);
            for shape in scene(t) {
                let mut path = PathBuilder::fill();
                for step in &shape.steps {
                    match *step {
                        Step::Move(q) => path.move_to(at(q)),
                        Step::Line(q) => path.line_to(at(q)),
                        Step::Curve(c, q) => path.curve_to(at(q), at(c)),
                    }
                }
                path.close();
                let color = match shape.paint {
                    Paint::Cover => p.accent,
                    Paint::Paper => paper,
                    Paint::PaperEdge => paper.blend(black().opacity(0.13)),
                    Paint::Print => black().opacity(0.55),
                    Paint::Body => p.text.blend(p.muted.opacity(0.3)),
                    Paint::Wing(i) => wing(i),
                    Paint::WingSpot(_) => white().opacity(0.55),
                };
                if let Ok(path) = path.build() {
                    window.paint_path(path, color.opacity(color.a * shape.opacity));
                }
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{Shape, Step, butterfly, scene};

    fn points(s: &Shape) -> Vec<[f32; 2]> {
        s.steps
            .iter()
            .flat_map(|s| match *s {
                Step::Move(p) | Step::Line(p) => vec![p],
                Step::Curve(c, p) => vec![c, p],
            })
            .collect()
    }

    #[test]
    fn stays_in_its_box_and_has_no_seam() {
        for i in 0..200 {
            for shape in scene(i as f32 / 200.0) {
                assert!((0.0..=1.0).contains(&shape.opacity));
                for p in points(&shape) {
                    assert!(p.iter().all(|v| (-0.02..=1.02).contains(v)), "{p:?} in {:?} at {i}", shape.paint);
                }
            }
        }
        let (a, b) = (scene(0.0), scene(0.999_99));
        let near = |s: &[Shape]| s.iter().filter(|s| s.opacity > 0.05).count();
        assert_eq!(near(&a), near(&b), "the loop ends as it begins");
    }

    #[test]
    fn butterflies_leave_from_the_book() {
        let low = |life| butterfly(0, life).iter().flat_map(points).map(|p| p[1]).fold(0.0, f32::max);
        assert!(low(0.03) > 0.6, "they start among the pages");
        assert!(low(0.9) < 0.3, "and end above them");
    }
}
