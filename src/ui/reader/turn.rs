//! Turning a page as in a paper book.
//!
//! The page being left is kept as it was last drawn, and folded away over the
//! new one, which is already in place. Of a pair, the back of the sheet is the
//! next page. A single page has a blank back and rolls up toward its spine.

use std::{rc::Rc, sync::Arc, time::{Duration, Instant}};

use gpui_kit::*;

use super::flow::FlowLayout;

pub const TIME: Duration = Duration::from_millis(520);
/// How far a shadow falls beside the sheet.
const SHADOW: f32 = 36.0;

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

/// Slow at both ends.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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
    pub fn new(old: Still, forward: bool) -> Self {
        Self { old, forward, start: Instant::now() }
    }

    /// How far it has come, from 0 to 1.
    pub fn progress(&self) -> f32 {
        self.start.elapsed().as_secs_f32() / TIME.as_secs_f32()
    }

    /// Draw over the new pages, which are on screen already.
    pub fn paint(&self, new: &Still, progress: f32, window: &mut Window, cx: &mut App) {
        let (old, view) = (&self.old, new.view);
        let t = ease(progress);
        let fold = Fold::new(new.span, new.paired, self.forward, t);
        // Shadows come and go, so nothing jumps at either end.
        let dark = (4.0 * t.min(1.0 - t)).min(1.0);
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
    }
}

#[cfg(test)]
mod tests {
    use super::{Fold, ease};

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
    }
}
