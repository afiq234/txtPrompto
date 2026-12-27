//! The map itself: drawn at any size, moved by dragging, and each topic a
//! button that leads to its page.

use std::rc::Rc;

use gpui_kit::{component::tooltip::Tooltip, prelude::*, *};
use promto_kit::ActivePalette;

use super::measure;
use crate::{
    graph::{End, Line, Roadmap, Shape},
    layout::{Layout, Rect},
};

const NEAR: f32 = 2.5;
const FAR: f32 = 0.12;
const MARGIN: f32 = 28.0;

/// A topic was chosen that is about this page, counted from 1.
pub struct OpenPage(pub usize);

struct Drag {
    from: Point<Pixels>,
    pan: Point<Pixels>,
    moved: bool,
}

/// Where the reader is looking.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// As wide as the window, from the top: large enough to read.
    Start,
    Whole,
    Chosen,
}

pub struct Canvas {
    map: Rc<(Roadmap, Layout)>,
    look: Look,
    zoom: f32,
    pan: Point<Pixels>,
    drag: Option<Drag>,
    /// The part of the window it was last drawn in.
    area: Bounds<Pixels>,
}

impl EventEmitter<OpenPage> for Canvas {}

impl Canvas {
    pub fn new() -> Self {
        Self {
            map: Rc::default(),
            look: Look::Start,
            zoom: 1.0,
            pan: Point::default(),
            drag: None,
            area: Bounds::default(),
        }
    }

    /// `anew` starts from the top; otherwise it stays where the reader moved it.
    pub fn show(&mut self, map: Roadmap, anew: bool, cx: &mut Context<Self>) {
        let made = measure::all(&map);
        self.map = Rc::new((map, made));
        if anew {
            self.look = Look::Start;
        }
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.map.0.nodes.is_empty()
    }

    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.look = Look::Whole;
        cx.notify();
    }

    /// Larger or smaller around the middle.
    pub fn zoom_by(&mut self, k: f32, cx: &mut Context<Self>) {
        self.zoom_at(self.area.center(), k, cx);
    }

    fn zoom_at(&mut self, at: Point<Pixels>, k: f32, cx: &mut Context<Self>) {
        let zoom = (self.zoom * k).clamp(FAR, NEAR);
        // What is under the pointer stays under it.
        let at = at - self.area.origin;
        self.pan = at - (at - self.pan) * (zoom / self.zoom);
        (self.zoom, self.look) = (zoom, Look::Chosen);
        cx.notify();
    }

    fn arrange(&mut self, view: Size<Pixels>) {
        let [w, h] = self.map.1.size;
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let (across, down) = ((vw - 2.0 * MARGIN) / w.max(1.0), (vh - 2.0 * MARGIN) / h.max(1.0));
        self.zoom = match self.look {
            Look::Chosen => return,
            Look::Whole => across.min(down).clamp(FAR, 1.0),
            Look::Start => across.max(across.min(down)).clamp(0.5, 1.0),
        };
        // In the middle if there is room, or else from the start.
        let place = |room: f32, size: f32| ((room - size * self.zoom) / 2.0).max(MARGIN);
        self.pan = point(px(place(vw, w)), px(place(vh, h)));
    }

    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let Some(drag) = &mut self.drag else { return };
        let away = e.position - drag.from;
        drag.moved |= f32::from(away.x).hypot(f32::from(away.y)) > 3.0;
        if drag.moved {
            self.pan = drag.pan + away;
            self.look = Look::Chosen;
            cx.notify();
        }
    }

    fn turned(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let by = e.delta.pixel_delta(px(40.0));
        if e.modifiers.secondary(cx) {
            return self.zoom_at(e.position, (f32::from(by.y) * 0.004).exp(), cx);
        }
        // A wheel that only goes up and down goes sideways with Shift.
        let by = if e.modifiers.shift && by.x == px(0.0) { point(by.y, px(0.0)) } else { by };
        self.pan += by;
        self.look = Look::Chosen;
        cx.notify();
    }

    fn placed(&self, r: Rect) -> Div {
        let z = self.zoom;
        div()
            .absolute()
            .left(self.pan.x + px(r.x * z))
            .top(self.pan.y + px(r.y * z))
            .w(px(r.w * z))
            .h(px(r.h * z))
    }

    fn seen(&self, r: Rect) -> bool {
        let z = self.zoom;
        let (x, y) = (f32::from(self.pan.x) + r.x * z, f32::from(self.pan.y) + r.y * z);
        let size = self.area.size;
        // Before the first drawing the size is not known.
        size.width <= px(0.0)
            || (x + r.w * z > -80.0
                && y + r.h * z > -80.0
                && x < f32::from(size.width) + 80.0
                && y < f32::from(size.height) + 80.0)
    }

    fn group(&self, i: usize, r: Rect, cx: &App) -> impl IntoElement + use<> {
        let (p, z) = (cx.palette(), self.zoom);
        let tone = tone(Some(i), cx);
        self.placed(r)
            .rounded(px(14.0 * z))
            .border_1()
            .border_color(tone.opacity(0.4))
            .bg(tone.opacity(if p.dark { 0.10 } else { 0.07 }))
            .px(px(22.0 * z))
            .pt(px(12.0 * z))
            .text_size(px(measure::GROUP_TITLE * z))
            .line_height(px(measure::GROUP_TITLE * measure::LINE * z))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .overflow_hidden()
            .child(self.map.0.groups[i].title.clone())
    }

    fn node(&self, i: usize, r: Rect, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (p, z, n) = (cx.palette(), self.zoom, &self.map.0.nodes[i]);
        let tone = tone(n.group, cx);
        let round = if n.shape == Shape::Round { (r.h / 2.0).min(24.0) } else { 9.0 };
        let (page, hover) = (n.page, p.raised.blend(tone.opacity(0.16)));
        let line = |size: f32| div().text_size(px(size * z)).line_height(px(size * measure::LINE * z));
        self.placed(r)
            .id(("topic", i))
            .test_support()
            .role(Role::Button)
            .aria_label(n.title.clone())
            .rounded(px(round * z))
            .bg(if n.shape == Shape::Round { p.raised.blend(tone.opacity(0.22)) } else { p.raised })
            .border_color(tone.opacity(0.75))
            .map(|s| if n.shape == Shape::Decision { s.border_2().border_dashed() } else { s.border_1() })
            .p(px(measure::PAD * z))
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(3.0 * z))
            .when(n.shape != Shape::Box, |s| s.text_center())
            .child(line(measure::TITLE).font_weight(FontWeight::SEMIBOLD).child(n.title.clone()))
            .when(!n.detail.is_empty(), |s| {
                s.child(line(measure::DETAIL).text_color(p.text.blend(p.muted.opacity(0.7))).child(n.detail.clone()))
            })
            .when_some(page, |s, page| {
                s.cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(line(measure::DETAIL).text_color(p.accent).child(format!("p. {page}")))
                    .tooltip(move |window, cx| Tooltip::new(format!("Read page {page}")).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // Letting go after moving the map is not choosing.
                        if !this.drag.take().is_some_and(|d| d.moved) {
                            cx.emit(OpenPage(page));
                        }
                    }))
            })
    }

    fn label(&self, text: &str, at: [f32; 2], cx: &App) -> impl IntoElement + use<> {
        let (p, z) = (cx.palette(), self.zoom);
        const WIDE: f32 = 150.0;
        let h = measure::DETAIL * measure::LINE;
        self.placed(Rect { x: at[0] - WIDE / 2.0, y: at[1] - h / 2.0, w: WIDE, h }).flex().justify_center().child(
            div()
                .px(px(5.0 * z))
                .rounded(px(5.0 * z))
                .bg(p.bg)
                .text_size(px(measure::DETAIL * z))
                .line_height(px(h * z))
                .text_color(p.muted)
                .truncate()
                .child(text.to_owned()),
        )
    }

    fn links(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (map, zoom, pan) = (self.map.clone(), self.zoom, self.pan);
        let this = cx.entity();
        canvas(
            move |bounds, _, cx| this.update(cx, |this, _| this.area = bounds),
            move |bounds, (), window, cx| {
                let at = |p: [f32; 2]| bounds.origin + pan + point(px(p[0] * zoom), px(p[1] * zoom));
                for route in &map.1.routes {
                    let edge = &map.0.edges[route.edge];
                    let from = match edge.from {
                        End::Group(g) => Some(g),
                        End::Node(n) => map.0.nodes[n].group,
                    };
                    let strong = edge.line == Line::Thick || matches!(edge.from, End::Group(_));
                    let color = tone(from, cx).opacity(if edge.line == Line::Dotted { 0.6 } else { 0.9 });
                    let wide = (if strong { 2.6 } else { 1.5 } * zoom).max(0.8);
                    let mut path = PathBuilder::stroke(px(wide));
                    if edge.line == Line::Dotted {
                        path = path.dash_array(&[px(5.0 * zoom), px(4.0 * zoom)]);
                    }
                    path.move_to(at(route.start));
                    for [a, b, end] in &route.curves {
                        path.cubic_bezier_to(at(*end), at(*a), at(*b));
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                    if let (true, Some([_, b, end])) = (edge.arrow, route.curves.last()) {
                        // Links arrive straight on, so the head points along the last handle.
                        let (dx, dy) = ((end[0] - b[0]).signum(), (end[1] - b[1]).signum());
                        let along = if (end[0] - b[0]).abs() > (end[1] - b[1]).abs() { [dx, 0.0] } else { [0.0, dy] };
                        let (long, half) = if strong { (10.0, 6.0) } else { (8.0, 4.5) };
                        let back = [end[0] - along[0] * long, end[1] - along[1] * long];
                        let mut head = PathBuilder::fill();
                        head.move_to(at(*end));
                        head.line_to(at([back[0] + along[1] * half, back[1] + along[0] * half]));
                        head.line_to(at([back[0] - along[1] * half, back[1] - along[0] * half]));
                        head.close();
                        if let Ok(head) = head.build() {
                            window.paint_path(head, color.opacity(1.0));
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }

    fn scene(&mut self, view: Size<Pixels>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.arrange(view);
        let cx = &*cx;
        let map = self.map.clone();
        let (roadmap, made) = &*map;
        let boxes = made.groups.iter().enumerate().filter_map(|(i, r)| Some((i, (*r)?)));
        let groups: Vec<_> = boxes.filter(|(_, r)| self.seen(*r)).map(|(i, r)| self.group(i, r, cx)).collect();
        let labels = made.routes.iter().filter(|r| !roadmap.edges[r.edge].label.is_empty());
        let labels: Vec<_> = labels.map(|r| self.label(&roadmap.edges[r.edge].label, r.label, cx)).collect();
        let nodes = made.nodes.iter().copied().enumerate().filter(|(_, r)| self.seen(*r));
        let nodes: Vec<_> = nodes.map(|(i, r)| self.node(i, r, cx)).collect();
        div().size_full().relative().children(groups).child(self.links(cx)).children(labels).children(nodes)
    }
}

/// Each group has a colour of its own, starting from the reader's accent.
fn tone(group: Option<usize>, cx: &App) -> Hsla {
    let p = cx.palette();
    match group {
        Some(g) => {
            let (s, l) = if p.dark { (0.5, 0.66) } else { (0.52, 0.44) };
            Hsla { h: (p.accent.h + g as f32 * 0.137).fract(), s, l, a: 1.0 }
        }
        None => p.muted,
    }
}

impl Render for Canvas {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        div()
            .id("roadmap-canvas")
            .size_full()
            .overflow_hidden()
            .cursor(if self.drag.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    // The keys go back from the question box to the window.
                    window.blur(cx);
                    this.drag = Some(Drag { from: e.position, pan: this.pan, moved: false });
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.moved(e, cx)))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| this.turned(e, cx)))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.zoom_at(e.position, 1.0 + e.delta, cx)))
            // Built once its size is known, as the first zoom depends on it.
            .child(container_query(move |view, _, cx| this.update(cx, |this, cx| this.scene(view, cx))))
    }
}
