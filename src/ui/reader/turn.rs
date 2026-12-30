//! Turning a page as in a paper book.
//!
//! The page being left is kept as it was last drawn, and folded away over the
//! new one, which is already in place. Of a pair, the back of the sheet is the
//! next page. A single page has a blank back and rolls up toward its spine.
//!
//! Or, if chosen, upward: the page lifts from its lower edge and rolls up out
//! of the way, as in a pad bound along its top.

use std::{rc::Rc, sync::Arc, time::{Duration, Instant}};

use gpui_kit::*;

use super::flow::FlowLayout;

pub const TIME: Duration = Duration::from_millis(640);
/// How far a shadow falls beside the sheet.
const SHADOW: f32 = 44.0;

/// What was drawn, to draw it again somewhere else.
#[derive(Clone)]
pub struct Still {
    pub view: Bounds<Pixels>,
    pub backdrop: Hsla,
    /// The blank back of a page.
    pub back: Hsla,
    /// The pages, each with its paper.
    pub pages: Vec<(Bounds<Pixels>, Hsla)>,
    pub pictures: Vec<(Bounds<Pixels>, Arc<RenderImage>)>,
    pub frames: Vec<(Bounds<Pixels>, Hsla)>,
    pub text: Option<(Point<Pixels>, Rc<FlowLayout>)>,
    /// Where the pages begin and end sideways.
    pub span: [f32; 2],
    pub paired: bool,
}

pub struct Turn {
    pub old: Still,
    forward: bool,
    /// From the bottom up, instead of across.
    upward: bool,
    start: Instant,
}

/// Where the sheet is bent, and where its loose edge is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fold {
    bend: f32,
    edge: f32,
    /// The old pages show on the left of the bend, and the new ones on the right.
    old_on_left: bool,
}

impl Fold {
    /// `t` goes from 0 to 1.
    fn new([from, to]: [f32; 2], paired: bool, forward: bool, t: f32) -> Self {
        let middle = (from + to) / 2.0;
        let (bend, edge) = match (paired, forward) {
            // The sheet is as wide behind the bend as it was in front of it.
            (true, true) => {
                let bend = to + (middle - to) * t;
                (bend, 2.0 * bend - to)
            }
            (true, false) => {
                let bend = from + (middle - from) * t;
                (bend, 2.0 * bend - from)
            }
            (false, _) => {
                let gone = if forward { t } else { 1.0 - t };
                let bend = to + (from - to) * gone;
                (bend, bend - ((to - bend) * 0.5).min(bend - from))
            }
        };
        Self { bend, edge, old_on_left: forward }
    }
}

/// Slow at both ends, quick in the middle.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 }
}

/// Light a sheet from `bend` to `edge` as a curve: dark where it turns over,
/// bright toward its loose edge, with a fine line along that edge.
fn light(sheet: Bounds<Pixels>, bend: f32, edge: f32, window: &mut Window) {
    let toward = |dark: Hsla, at: f32| {
        let angle = if edge > bend { 90.0 } else { 270.0 };
        linear_gradient(angle, linear_color_stop(dark, 0.0), linear_color_stop(dark.opacity(0.0), at))
    };
    let away = |bright: Hsla, at: f32| {
        let angle = if edge > bend { 270.0 } else { 90.0 };
        linear_gradient(angle, linear_color_stop(bright, 0.0), linear_color_stop(bright.opacity(0.0), at))
    };
    clipped(sheet, window, |window| {
        window.paint_quad(fill(sheet, toward(black().opacity(0.14), 0.6)));
        window.paint_quad(fill(sheet, away(white().opacity(0.20), 0.45)));
        let rim = band(sheet, edge, edge + if edge > bend { -1.0 } else { 1.0 });
        window.paint_quad(fill(rim, black().opacity(0.10)));
    });
}

/// The part of `area` between two places, in either order.
fn band(area: Bounds<Pixels>, a: f32, b: f32) -> Bounds<Pixels> {
    let (left, right) = (px(a.min(b)).max(area.left()), px(a.max(b)).min(area.right()));
    Bounds::from_corners(point(left, area.top()), point(right.max(left), area.bottom()))
}

fn clipped(to: Bounds<Pixels>, window: &mut Window, draw: impl FnOnce(&mut Window)) {
    if to.size.width > px(0.0) && to.size.height > px(0.0) {
        window.with_content_mask(Some(ContentMask { bounds: to }), draw);
    }
}

impl Still {
    /// Draw it within `clip`, moved sideways.
    fn paint(&self, by: f32, clip: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let by = point(px(by), px(0.0));
        clipped(clip, window, |window| {
            window.paint_quad(fill(clip, self.backdrop));
            for (page, paper) in &self.pages {
                window.paint_quad(fill(*page + by, *paper).corner_radii(px(3.0)));
            }
            for (at, image) in &self.pictures {
                let at = *at + by;
                window.paint_image(at, at, Corners::all(px(3.0)), image.clone(), 0, false).ok();
            }
            for (page, color) in &self.frames {
                let edge = (*page + by).dilate(px(1.0));
                window.paint_quad(outline(edge, *color, BorderStyle::Solid).corner_radii(px(3.0)));
            }
            if let Some((at, flow)) = &self.text {
                flow.paint(*at + by, clip, window, cx);
            }
        });
    }

    /// A shadow from one place to another on the pages, darkest at the first.
    fn shade(&self, by: f32, from: f32, to: f32, dark: f32, window: &mut Window) {
        let angle = if to > from { 90.0 } else { 270.0 };
        for (page, _) in &self.pages {
            let page = page.intersect(&Bounds { origin: self.view.origin - point(px(by), px(0.0)), ..self.view });
            let strip = Bounds::from_corners(
                point(px(from.min(to)), page.top()),
                point(px(from.max(to)), page.bottom()),
            );
            clipped(page + point(px(by), px(0.0)), window, |window| {
                window.paint_quad(fill(
                    strip,
                    linear_gradient(
                        angle,
                        linear_color_stop(black().opacity(dark), 0.0),
                        linear_color_stop(black().opacity(0.0), 1.0),
                    ),
                ));
            });
        }
    }
}

impl Turn {
    pub fn new(old: Still, forward: bool, upward: bool) -> Self {
        Self { old, forward, upward, start: Instant::now() }
    }

    /// How far it has come, from 0 to 1.
    pub fn progress(&self) -> f32 {
        self.start.elapsed().as_secs_f32() / TIME.as_secs_f32()
    }

    /// Draw over the new pages, which are on screen already.
    pub fn paint(&self, new: &Still, progress: f32, window: &mut Window, cx: &mut App) {
        if self.upward {
            return self.paint_upward(new, progress, window, cx);
        }
        let (old, view) = (&self.old, new.view);
        let t = ease(progress);
        let fold = Fold::new(new.span, new.paired, self.forward, t);
        // Shadows come and go, so nothing jumps at either end.
        let dark = (3.0 * t.min(1.0 - t)).min(1.0);
        let (left, right) = (f32::from(view.left()), f32::from(view.right()));
        let (bend, edge) = (fold.bend, fold.edge);
        // The sheet lies on the side it is turned to.
        let away = if edge > bend { -1.0 } else { 1.0 };

        old.paint(0.0, band(view, bend, if fold.old_on_left { left } else { right }), window, cx);
        let (on_left, on_right) = if fold.old_on_left { (old, new) } else { (new, old) };
        let (beyond, under) = if away > 0.0 { (on_right, on_left) } else { (on_left, on_right) };
        beyond.shade(0.0, bend, bend + away * SHADOW, 0.20 * dark, window);
        under.shade(0.0, edge, edge - away * SHADOW, 0.15 * dark, window);

        let sheet = band(view, bend, edge);
        if new.paired {
            let by = edge - new.span[if self.forward { 0 } else { 1 }];
            new.paint(by, sheet, window, cx);
            clipped(sheet, window, |window| new.shade(by, bend, edge, 0.15 * dark, window));
        } else {
            // The sheet is the page that is leaving or coming.
            let page = if self.forward { old } else { new };
            for (at, _) in &page.pages {
                let part = sheet.intersect(at);
                clipped(part, window, |window| window.paint_quad(fill(part, page.back)));
            }
            clipped(sheet, window, |window| page.shade(0.0, bend, edge, 0.15 * dark, window));
        }
        // Only the paper is lit, not what is around it.
        let (lit, by) = match (new.paired, self.forward) {
            (true, forward) => (new, edge - new.span[if forward { 0 } else { 1 }]),
            (false, true) => (old, 0.0),
            (false, false) => (new, 0.0),
        };
        for (at, _) in &lit.pages {
            light(sheet.intersect(&(*at + point(px(by), px(0.0)))), bend, edge, window);
        }
    }
}

/// Where a page rolled upward is bent, and where its rolled-up edge is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lift {
    bend: f32,
    edge: f32,
}

impl Lift {
    /// `t` goes from 0 to 1. Going back is going forward in reverse.
    fn new([top, bottom]: [f32; 2], forward: bool, t: f32) -> Self {
        let gone = if forward { t } else { 1.0 - t };
        let bend = bottom + (top - bottom) * gone;
        // The lifted part is rolled up over the page, as a roll half as long.
        let edge = bend - ((bottom - bend) * 0.5).min(bend - top);
        Self { bend, edge }
    }
}

/// The part of `area` between two heights, in either order.
fn rows(area: Bounds<Pixels>, a: f32, b: f32) -> Bounds<Pixels> {
    let (top, bottom) = (px(a.min(b)).max(area.top()), px(a.max(b)).min(area.bottom()));
    Bounds::from_corners(point(area.left(), top), point(area.right(), bottom.max(top)))
}

/// A gradient from one height toward another, `from` at the first.
fn upright(strip: Bounds<Pixels>, downward: bool, from: Hsla, at: f32, window: &mut Window) {
    let angle = if downward { 180.0 } else { 0.0 };
    window.paint_quad(fill(strip, linear_gradient(angle, linear_color_stop(from, 0.0), linear_color_stop(from.opacity(0.0), at))));
}

impl Still {
    /// The pages on screen, as parts of the view.
    fn showing(&self) -> impl Iterator<Item = Bounds<Pixels>> + '_ {
        let view = self.view;
        self.pages.iter().map(move |(p, _)| p.intersect(&view)).filter(|p| p.size.height > px(0.0))
    }

    /// Where the pages on screen begin and end, top to bottom.
    fn height_span(&self) -> [f32; 2] {
        let (top, bottom) = self.showing().fold((f32::MAX, f32::MIN), |(t, b), p| {
            (t.min(f32::from(p.top())), b.max(f32::from(p.bottom())))
        });
        if top < bottom { [top, bottom] } else { [f32::from(self.view.top()), f32::from(self.view.bottom())] }
    }

    /// A shadow from one height to another on the pages, darkest at the first.
    fn shade_rows(&self, from: f32, to: f32, dark: f32, window: &mut Window) {
        for page in self.showing() {
            let strip = rows(page, from, to);
            clipped(strip, window, |window| upright(strip, to > from, black().opacity(dark), 1.0, window));
        }
    }

    /// The back of the sheet between two heights, rolled toward `edge`, lit as a curve.
    fn roll(&self, bend: f32, edge: f32, window: &mut Window) {
        let up = bend > edge;
        for page in self.showing() {
            let roll = rows(page, bend, edge);
            clipped(roll, window, |window| {
                window.paint_quad(fill(roll, self.back));
                upright(roll, !up, black().opacity(0.14), 0.6, window);
                upright(roll, up, white().opacity(0.20), 0.45, window);
                let rim = rows(roll, edge, edge + if up { 1.0 } else { -1.0 });
                window.paint_quad(fill(rim, black().opacity(0.10)));
            });
        }
    }
}

impl Turn {
    fn paint_upward(&self, new: &Still, progress: f32, window: &mut Window, cx: &mut App) {
        let view = new.view;
        // The sheet that rolls, and the page that lies under it.
        let (sheet, under) = if self.forward { (&self.old, new) } else { (new, &self.old) };
        let t = ease(progress);
        let Lift { bend, edge } = Lift::new(sheet.height_span(), self.forward, t);
        let dark = (3.0 * t.min(1.0 - t)).min(1.0);
        // Still flat above the bend; what is under it shows below.
        let (top, bottom) = (f32::from(view.top()), f32::from(view.bottom()));
        let old_part = if self.forward { rows(view, top, bend) } else { rows(view, bend, bottom) };
        self.old.paint(0.0, old_part, window, cx);
        under.shade_rows(bend, bend + SHADOW, 0.22 * dark, window);
        sheet.shade_rows(edge, edge - SHADOW * 0.6, 0.14 * dark, window);
        sheet.roll(bend, edge, window);
    }
}

#[cfg(test)]
mod tests {
    use super::{Fold, Lift, ease};

    const SPAN: [f32; 2] = [100.0, 900.0];

    #[test]
    fn a_sheet_goes_from_one_side_to_the_other() {
        let at = |forward, t| {
            let f = Fold::new(SPAN, true, forward, t);
            (f.bend, f.edge)
        };
        assert_eq!((at(true, 0.0), at(true, 1.0)), ((900.0, 900.0), (500.0, 100.0)));
        assert_eq!((at(false, 0.0), at(false, 1.0)), ((100.0, 100.0), (500.0, 900.0)));
    }

    #[test]
    fn a_single_page_rolls_up_without_leaving_its_place() {
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            let (go, back) = (Fold::new(SPAN, false, true, t), Fold::new(SPAN, false, false, 1.0 - t));
            assert!(go.edge >= SPAN[0] - 0.01 && go.edge <= go.bend && go.bend <= SPAN[1], "{go:?}");
            assert!((go.bend - back.bend).abs() < 0.01, "back is the same the other way round");
        }
        let end = Fold::new(SPAN, false, true, 1.0);
        assert_eq!((end.bend, end.edge), (100.0, 100.0), "nothing is left of it");
    }

    #[test]
    fn it_starts_and_ends_gently() {
        assert_eq!((ease(0.0), ease(0.5), ease(1.0), ease(7.0)), (0.0, 0.5, 1.0, 1.0));
        assert!(ease(0.1) < 0.05);
        assert!(ease(0.9) > 0.95);
    }

    #[test]
    fn a_page_rolls_upward_from_the_bottom() {
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            let (go, back) = (Lift::new(SPAN, true, t), Lift::new(SPAN, false, 1.0 - t));
            assert!(go.edge >= SPAN[0] - 0.01 && go.edge <= go.bend && go.bend <= SPAN[1], "{go:?}");
            assert!((go.bend - back.bend).abs() < 0.01, "back is the same the other way round");
        }
        let (start, end) = (Lift::new(SPAN, true, 0.0), Lift::new(SPAN, true, 1.0));
        assert_eq!((start.bend, start.edge), (900.0, 900.0), "it starts flat at the bottom");
        assert_eq!((end.bend, end.edge), (100.0, 100.0), "nothing is left of it at the top");
    }
}
