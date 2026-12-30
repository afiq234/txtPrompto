//! The focus magnifier: while Ctrl is held, the page around the pointer is
//! larger inside a round glass, and everything outside it is blurred.
//!
//! GPUI can neither blur nor cut to a circle. So pictures of pages are blurred
//! here, text is drawn many times faintly a little apart, and what is in the
//! glass is painted through strips whose stepped ends the rim hides.

use std::{sync::Arc, time::Duration};

use gpui_kit::*;

use super::{Reader, Scene};
use crate::{doc::engine::Shot, ui::style::hsla};

/// How much larger things are in the glass.
pub const POWER: f32 = 1.5;
/// Held for less than this, Ctrl is the start of a shortcut.
const HOLD: Duration = Duration::from_millis(220);
const RADIUS: f32 = 220.0;
const RIM: f32 = 4.0;
/// Page units averaged into one pixel of a blurred picture.
const GRAIN: f32 = 1.3;
/// How far text is smeared, as a share of its size.
const SMEAR: f32 = 0.26;
/// Text drawn this many times, this faintly, is about as dark as before.
const COPIES: usize = 28;
const FAINT: f32 = 0.055;

/// How far along holding Ctrl is.
#[derive(Default)]
pub enum Hold {
    #[default]
    Off,
    Soon(#[allow(dead_code, reason = "dropping it stops the wait")] Task<()>),
    On,
}

#[derive(Default)]
pub struct Lens {
    hold: Hold,
    /// Ctrl alone was down when last heard of.
    held: bool,
    /// The scene to look at through the glass, and where the glass is.
    pub scene: Option<(Point<Pixels>, Scene)>,
    /// The page under the pointer, drawn finely enough to be enlarged.
    pub fine: Option<(Shot, Arc<RenderImage>)>,
    pub want_fine: Option<Shot>,
    pub soft: Vec<(Shot, Arc<RenderImage>)>,
}

impl Reader {
    /// The modifier keys changed, wherever the focus is.
    pub fn modifiers_changed(&mut self, now: Modifiers, cx: &mut Context<Self>) {
        let held = now == Modifiers::secondary_key(cx);
        if held == self.lens.held {
            return;
        }
        self.lens.held = held;
        if !held {
            return self.drop_lens(cx);
        }
        self.lens.hold = Hold::Soon(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            this.update(cx, |this, cx| {
                this.lens.hold = Hold::On;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Put the glass away until Ctrl is pressed again.
    pub fn drop_lens(&mut self, cx: &mut Context<Self>) {
        if matches!(std::mem::take(&mut self.lens.hold), Hold::On) {
            let lens = &mut self.lens;
            self.dropped.extend(lens.soft.drain(..).chain(lens.fine.take()).map(|(_, i)| i));
            lens.scene = None;
            cx.notify();
        }
    }

    /// The window is no longer in use, so the key coming up will go unheard.
    pub fn window_left(&mut self, cx: &mut Context<Self>) {
        self.lens.held = false;
        self.drop_lens(cx);
    }

    pub fn lens_is_on(&self) -> bool {
        matches!(self.lens.hold, Hold::On)
    }

    /// The middle of the glass, if it is showing.
    pub fn lens_at(&self, window: &Window, cx: &App) -> Option<Point<Pixels>> {
        let at = window.mouse_position();
        let s = &self.model.read(cx).state;
        let edit = &s.book.as_ref()?.edit;
        // A turning page is shown as it is; the glass comes back after it.
        let free = self.turn.is_none() && s.dialog.is_none() && edit.form.is_none() && !edit.placing;
        (self.lens_is_on() && free && self.view.contains(&at)).then_some(at)
    }

    /// The blurred picture of a page, made the first time it is needed.
    pub fn softened(&mut self, shot: Shot, image: &RenderImage, page_width: f32) -> Option<Arc<RenderImage>> {
        if let Some((_, soft)) = self.lens.soft.iter().find(|(s, _)| *s == shot) {
            return Some(soft.clone());
        }
        let old = self.lens.soft.extract_if(.., |(s, _)| s.page == shot.page);
        self.dropped.extend(old.map(|(_, i)| i));
        let size = image.size(0);
        let (w, h) = (size.width.0 as u32, size.height.0 as u32);
        let grain = (w as f32 / page_width * GRAIN).round().max(1.0) as u32;
        let (bytes, w, h) = soften(image.as_bytes(0)?, w, h, grain);
        let (bytes, w, h) = edged(&bytes, w, h);
        let buffer = image::RgbaImage::from_raw(w, h, bytes)?;
        let soft = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        self.lens.soft.push((shot, soft.clone()));
        Some(soft)
    }

    /// The laid-out text, blurred.
    pub fn paint_soft_text(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(flow) = &self.flow else { return };
        let reach = flow.look.size * SMEAR;
        // A spiral like a sunflower's, closer together in the middle. On plain
        // rings the copies would show as outlines.
        let places: Vec<_> = (0..COPIES)
            .map(|i| {
                let far = reach * ((i as f32 + 0.5) / COPIES as f32).powf(0.7);
                let (y, x) = (i as f32 * 2.399_963).sin_cos();
                point(px(x * far), px(y * far))
            })
            .collect();
        // One layer, as thousands of overlapping letters are slow to put in order.
        window.paint_layer(|window| {
            for l in &flow.blocks {
                let at = origin + l.at;
                if !Bounds::new(at, l.block.size()).dilate(px(20.0)).intersects(&self.view) {
                    continue;
                }
                let faint = l.block.redrawn(1.0, FAINT, window);
                for away in &places {
                    faint.paint(at + *away, window, cx);
                }
            }
        });
    }

    /// The glass and what is in it.
    pub fn paint_lens(&mut self, window: &mut Window, cx: &mut App) {
        let Some((middle, scene)) = self.lens.scene.take() else { return };
        let s = &self.model.read(cx).state;
        let (t, backdrop) = (s.theme(), hsla(s.backdrop().bg));
        let ground = if scene.text.is_some() { hsla(t.paper) } else { backdrop };
        let rim = hsla(t.ink.mix(t.paper, 0.45));

        let radius = RADIUS.min(f32::from(self.view.size.width.min(self.view.size.height)) * 0.45);
        let glass = Bounds::centered_at(middle, size(px(radius * 2.0), px(radius * 2.0)));
        let round = Corners::all(px(radius));
        let shadow = BoxShadow {
            color: black().opacity(0.35),
            offset: point(px(0.0), px(6.0)),
            blur_radius: px(24.0),
            spread_radius: px(0.0),
            inset: false,
        };
        window.paint_drop_shadows(glass, round, &[shadow]);
        window.paint_quad(gpui_kit::fill(glass, ground).corner_radii(round));

        // The point under the pointer stays where it is.
        let to = |p: Point<Pixels>| middle + (p - middle) * POWER;
        let large = |b: &Bounds<Pixels>| Bounds::from_corners(to(b.origin), to(b.bottom_right()));
        let mut texts = Vec::new();
        if let (Some(origin), Some(flow)) = (scene.text, &self.flow) {
            for l in &flow.blocks {
                let at = origin + l.at;
                if large(&Bounds::new(at, l.block.size())).dilate(px(20.0)).intersects(&glass) {
                    texts.push((to(at), l.block.redrawn(POWER, 1.0, window)));
                }
            }
        }
        // Strips that share a row of pixels would paint it twice.
        let pixels = window.scale_factor();
        let whole = |y: Pixels| px((f32::from(y) * pixels).round() / pixels);
        for [half, top, bottom] in strips(radius, RIM - 1.0) {
            let strip = Bounds::from_corners(
                point(middle.x - px(half), whole(middle.y + px(top))),
                point(middle.x + px(half), whole(middle.y + px(bottom))),
            );
            window.with_content_mask(Some(ContentMask { bounds: strip }), |window| {
                for (rect, color, r) in &scene.fills {
                    window.paint_quad(gpui_kit::fill(large(rect), *color).corner_radii(*r * POWER));
                }
                for (rect, image) in &scene.pictures {
                    let rect = large(rect);
                    window.paint_image(rect, rect, Corners::all(px(3.0 * POWER)), image.clone(), 0, false).ok();
                }
                for (rect, color) in &scene.marks {
                    window.paint_quad(gpui_kit::fill(large(rect), *color).corner_radii(px(2.0 * POWER)));
                }
                for (at, block) in &texts {
                    block.paint(*at, window, cx);
                }
            });
        }
        window.paint_quad(quad(glass, round, transparent_black(), px(RIM), rim, BorderStyle::Solid));
    }
}

/// Strips that fill a circle around zero: half the width, top and bottom of
/// each. They stay inside it, and leave out nothing further than `slack` from
/// its edge.
fn strips(radius: f32, slack: f32) -> Vec<[f32; 3]> {
    let inner = radius - slack;
    let step = radius * radius - inner * inner;
    let (mut from, mut out) = (0.0_f32, Vec::new());
    while from < inner {
        // As far as the corner can go before it touches the circle.
        let to = (from * from + step).sqrt().min(radius);
        let half = (inner * inner - from * from).sqrt();
        out.push([half, from, to]);
        out.push([half, -to, -from]);
        from = to;
    }
    out
}

/// A small blurred copy of a picture of four-byte pixels, to be drawn as large
/// as the original. Each of its pixels stands for `grain` by `grain`.
fn soften(bytes: &[u8], width: u32, height: u32, grain: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = ((width / grain).max(1) as usize, (height / grain).max(1) as usize);
    let (width, height) = (width as usize, height as usize);
    // A few samples each are enough, however large the picture is.
    let skip = (grain as usize / 4).max(1);
    let mut small = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut count) = ([0_u32; 4], 0);
            for row in (y * height / h..(y + 1) * height / h).step_by(skip) {
                for column in (x * width / w..(x + 1) * width / w).step_by(skip) {
                    let i = (row * width + column) * 4;
                    for (s, b) in sum.iter_mut().zip(&bytes[i..i + 4]) {
                        *s += u32::from(*b);
                    }
                    count += 1;
                }
            }
            small.push(sum.map(|s| s as f32 / count.max(1) as f32));
        }
    }
    // Averaging neighbours again and again comes close to a true blur.
    for _ in 0..3 {
        for (step, along, place) in [(1, w, (|x, _| x) as fn(usize, usize) -> usize), (w, h, |_, y| y)] {
            let old = small.clone();
            for (i, out) in small.iter_mut().enumerate() {
                let at = place(i % w, i / w);
                let before = old[if at > 0 { i - step } else { i }];
                let after = old[if at + 1 < along { i + step } else { i }];
                *out = std::array::from_fn(|c| (before[c] + old[i][c] + after[c]) / 3.0);
            }
        }
    }
    (small.iter().flatten().map(|v| v.round() as u8).collect(), w as u32, h as u32)
}

/// The picture with its outermost pixels repeated once around it. Stretched,
/// a picture's edges mix with whatever is next to it in memory.
fn edged(bytes: &[u8], w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let mut out = Vec::with_capacity(((w + 2) * (h + 2) * 4) as usize);
    for y in 0..h + 2 {
        for x in 0..w + 2 {
            let i = ((y.clamp(1, h) - 1) * w + x.clamp(1, w) - 1) as usize * 4;
            out.extend_from_slice(&bytes[i..i + 4]);
        }
    }
    (out, w + 2, h + 2)
}

/// Where such a picture goes for all but the added edge to fill `rect`.
pub fn around_edge(rect: Bounds<Pixels>, image: &RenderImage) -> Bounds<Pixels> {
    let z = image.size(0);
    let one = |length: Pixels, pixels: i32| length / (pixels - 2).max(1) as f32;
    let edge = point(one(rect.size.width, z.width.0), one(rect.size.height, z.height.0));
    Bounds::from_corners(rect.origin - edge, rect.bottom_right() + edge)
}

#[cfg(test)]
mod tests {
    // Not everything, as GPUI has a `test` of its own.
    use super::{RADIUS, edged, soften, strips};

    #[test]
    fn strips_fill_the_circle_up_to_the_rim() {
        for radius in [60.0_f32, RADIUS] {
            let all = strips(radius, 3.0);
            assert!(all.len() < 80, "few enough to paint every frame: {}", all.len());
            for [half, top, bottom] in &all {
                assert!(half.hypot(top.abs().max(bottom.abs())) <= radius + 0.01, "a corner sticks out");
            }
            for i in 0..720 {
                let (y, x) = (i as f32).to_radians().sin_cos();
                let (x, y) = (x * (radius - 3.01), y * (radius - 3.01));
                let covered = all.iter().any(|[half, top, bottom]| x.abs() <= *half && y >= *top && y <= *bottom);
                assert!(covered, "a gap at {x}, {y}");
            }
        }
    }

    #[test]
    fn softening_smears_an_edge_and_keeps_flat_colour() {
        let (w, h) = (90, 61);
        let picture = |f: fn(usize) -> u8| (0..w * h).flat_map(|i| [f(i % w), 7, 9, 255]).collect::<Vec<u8>>();
        let (flat, sw, sh) = soften(&picture(|_| 200), w as u32, h as u32, 3);
        assert_eq!((sw, sh), (30, 20));
        assert!(flat.as_chunks::<4>().0.iter().all(|p| *p == [200, 7, 9, 255]));

        let (edge, ..) = soften(&picture(|x| if x < 45 { 0 } else { 255 }), w as u32, h as u32, 3);
        let row: Vec<u8> = edge.as_chunks::<4>().0[..30].iter().map(|p| p[0]).collect();
        assert_eq!((row[0], row[29]), (0, 255));
        assert!((60..200).contains(&row[14]) && row.is_sorted(), "{row:?}");
    }

    #[test]
    fn an_edge_repeats_what_is_beside_it() {
        let (out, w, h) = edged(&[1, 1, 1, 1, 2, 2, 2, 2], 2, 1);
        let firsts: Vec<u8> = out.iter().step_by(4).copied().collect();
        assert_eq!((firsts, w, h), ([1, 1, 2, 2].repeat(3), 4, 3));
    }

    #[test]
    fn a_picture_smaller_than_the_grain_survives() {
        assert_eq!(soften(&[1, 2, 3, 255], 1, 1, 8), (vec![1, 2, 3, 255], 1, 1));
    }
}
