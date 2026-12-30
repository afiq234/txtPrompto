//! The page itself: drawn pages or flowing text, selection, and the tools
//! that appear beside a selection.
//!
//! `geometry` knows where things are, `flow` lays out text, `bars` holds the
//! controls around them, `lens` is the focus magnifier. This file keeps the scroll position, pictures and
//! pointer, and puts it all on screen.

mod bars;
mod editing;
pub mod flow;
pub mod geometry;
mod lens;
mod turn;

use std::{
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{component::scroll::ScrollableElement, prelude::*, *};
use promto_kit::{Loader, chip_on, icon, icon_button};

use self::{
    editing::EditForm,
    flow::{FlowLayout, Look},
    geometry::{GAP, MARGIN, Stack, nearest, room_for_two, word_at},
    lens::{Lens, POWER, around_edge},
    turn::{Still, Turn},
};
use super::{
    model::{AppModel, ModelEvent, act, on_click},
    style::{self, hsla, motion},
};
use crate::{
    action::{Action, Cmd},
    color::{Picture, Rgb},
    doc::{
        self, Kind, bands,
        edit::Family,
        engine::{Shot, Tint},
    },
    state::{FormFor, PageTurn, Selection, Spot, Zoom},
};

/// No picture wider than this, whatever the zoom, to bound memory.
const MAX_PIXELS: u32 = 4096;
/// The width of flowing text at the usual size.
const COLUMN: f32 = 700.0;
/// Space around flowing text when it is shown as a sheet.
const SHEET: f32 = 44.0;
/// Pages drawn sooner than this need no animation.
const PATIENCE: Duration = Duration::from_millis(250);
/// A click waits this long to be sure it is not the first of a double-click.
const TAP_WAIT: Duration = Duration::from_millis(260);
/// The bookmark drawn in the chip on a bookmarked page.
const MARK_ICON: &[u8] = include_bytes!("../../../assets/bookmark/bookmark.svg");
/// Space between the chip and the corner of the page.
const CHIP_INSET: f32 = 12.0;
/// How long a new chip takes to settle in.
const CHIP_IN: Duration = Duration::from_millis(320);

pub struct Reader {
    model: Entity<AppModel>,
    focus: FocusHandle,
    /// Key of the book everything below belongs to.
    book: String,
    scroll: ScrollHandle,
    jump: Option<usize>,

    pictures: HashMap<usize, (Shot, Arc<RenderImage>)>,
    dropped: Vec<Arc<RenderImage>>,
    asked: Vec<Shot>,
    /// The page on screen has had no picture since then.
    waiting: Option<Instant>,
    stack: Option<Stack>,
    /// The page being read and how far down it the window starts, to hold the
    /// place when the zoom or window changes.
    anchor: (usize, f32),

    flow: Option<Rc<FlowLayout>>,
    flow_page: Option<usize>,

    /// What was last drawn, and of which page, to turn away from it.
    still: Option<Still>,
    place: Option<usize>,
    turn: Option<Turn>,
    /// Stop a turn part of the way, for the tests.
    pub hold_turn: Option<f32>,
    /// Counts presses, so that a click waiting to turn the page knows if
    /// another came after it, as in a double-click.
    taps: usize,
    /// When the last click that could turn the page came.
    tapped: Option<Instant>,
    /// The bookmarks as last drawn, and of which book, to see one being added.
    marks_seen: (String, std::collections::BTreeSet<usize>),
    /// The page whose chip is coming in, and since when.
    chip_in: Option<(usize, Instant)>,
    /// Where each bookmark chip was last drawn, so that a click takes it off.
    chip_spots: Vec<(Bounds<Pixels>, usize)>,

    /// Top left of the content on screen, as last drawn.
    origin: Point<Pixels>,
    view: Bounds<Pixels>,
    press: Option<Press>,
    /// Around the selection on screen.
    chosen: Option<Bounds<Pixels>>,
    tools_width: Pixels,
    /// Comments on screen.
    notes: Vec<(Bounds<Pixels>, SharedString)>,
    form: Option<Entity<EditForm>>,
    lens: Lens,
    _subscriptions: [Subscription; 2],
}

struct Press {
    at: Point<Pixels>,
    now: Point<Pixels>,
    dragging: bool,
}

/// What to paint, worked out before painting starts.
#[derive(Clone, Default)]
struct Scene {
    fills: Vec<(Bounds<Pixels>, Hsla, Pixels)>,
    pictures: Vec<(Bounds<Pixels>, Arc<RenderImage>)>,
    /// The page each picture is of.
    pages: Vec<usize>,
    frames: Vec<(Bounds<Pixels>, Hsla)>,
    marks: Vec<(Bounds<Pixels>, Hsla)>,
    /// New text as it is being typed, with the box around it.
    draft: Option<(Bounds<Pixels>, Vec<ShapedLine>, Hsla)>,
    /// Paint the laid-out text at this place.
    text: Option<Point<Pixels>>,
    cursor: Option<Hitbox>,
    /// Chips on bookmarked pages: the top right corner of each, its page, and
    /// how far it has come in, from 0 to 1.
    chips: Vec<(Point<Pixels>, usize, f32)>,
    /// Blurred, as only what is in the lens is to be read.
    soft: bool,
}

impl Reader {
    pub fn new(model: Entity<AppModel>, focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        let subscriptions = [
            cx.observe(&model, |this, model, cx| {
                // Take what is meant for the view before the next drawing.
                let (key, jump) = model.update(cx, |m, _| {
                    let book = m.state.book.as_mut();
                    book.map_or((String::new(), None), |b| (b.info.key.clone(), b.jump.take()))
                });
                if this.book != key {
                    this.forget(key);
                }
                this.jump = jump.or(this.jump);
                cx.notify();
            }),
            cx.subscribe(&model, |this, _, event: &ModelEvent, cx| {
                if let ModelEvent::Shot(key, shot, picture) = event
                    && *key == this.book
                    && let Some(image) = render_image(picture)
                {
                    if this.lens.want_fine == Some(*shot) {
                        // Too late to be of use once the lens is gone.
                        if this.lens_is_on() {
                            let old = this.lens.fine.replace((*shot, image));
                            this.dropped.extend(old.map(|(_, i)| i));
                        }
                    } else {
                        let old = this.pictures.insert(shot.page, (*shot, image));
                        this.dropped.extend(old.map(|(_, i)| i));
                    }
                    cx.notify();
                }
            }),
        ];
        Self {
            model,
            focus,
            book: String::new(),
            scroll: ScrollHandle::new(),
            jump: None,
            pictures: HashMap::new(),
            dropped: Vec::new(),
            asked: Vec::new(),
            waiting: None,
            stack: None,
            anchor: (0, 0.0),
            flow: None,
            flow_page: None,
            still: None,
            place: None,
            turn: None,
            hold_turn: None,
            taps: 0,
            tapped: None,
            marks_seen: Default::default(),
            chip_in: None,
            chip_spots: Vec::new(),
            origin: Point::default(),
            view: Bounds::default(),
            press: None,
            chosen: None,
            tools_width: px(480.0),
            notes: Vec::new(),
            form: None,
            lens: Lens::default(),
            _subscriptions: subscriptions,
        }
    }

    fn forget(&mut self, key: String) {
        self.end_turn();
        self.book = key;
        (self.still, self.place) = (None, None);
        self.scroll = ScrollHandle::new();
        self.dropped.extend(self.pictures.drain().map(|(_, (_, i))| i));
        self.asked.clear();
        let lens = &mut self.lens;
        self.dropped.extend(lens.soft.drain(..).chain(lens.fine.take()).map(|(_, i)| i));
        (lens.want_fine, lens.scene) = (None, None);
        (self.waiting, self.stack, self.flow, self.flow_page) = (None, None, None, None);
        (self.press, self.chosen, self.jump) = (None, None, None);
        self.anchor = (0, 0.0);
    }

    fn is_flowing(&self, cx: &App) -> bool {
        self.model.read(cx).state.book.as_ref().is_some_and(|b| b.is_flowing())
    }

    /// Where a point on screen is in the text.
    fn spot_at(&self, at: Point<Pixels>, near: bool, cx: &App) -> Option<Spot> {
        let b = self.model.read(cx).state.book.as_ref()?;
        let at = at - self.origin;
        if b.is_flowing() {
            return self.flow.as_ref()?.index_at(at, near).map(|i| (b.page, i));
        }
        let (page, [x, y]) = self.stack.as_ref()?.nearest_page(f32::from(at.x), f32::from(at.y));
        nearest(b.texts.get(page)?.as_ref()?, x, y, near).map(|i| (page, i))
    }

    /// The page under a point, and where on it.
    fn point_at(&self, at: Point<Pixels>) -> Option<(usize, [f32; 2])> {
        let stack = self.stack.as_ref()?;
        let at = at - self.origin;
        let (page, [x, y]) = stack.nearest_page(f32::from(at.x), f32::from(at.y));
        let [_, _, w, h] = stack.place(page).map(|v| v / stack.scale);
        (x >= 0.0 && y >= 0.0 && x <= w && y <= h).then_some((page, [x, y]))
    }

    // The pointer: drag to select, double-click for a word, click to clear

    fn pressed(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.taps += 1;
        // A click on a bookmark takes it off, and does nothing else.
        if let Some(&(_, page)) = self.chip_spots.iter().find(|(z, _)| z.contains(&e.position)) {
            self.press = None;
            act(&self.model, Action::RemoveBookmark(page), cx);
            return;
        }
        let edit = self.model.read(cx).state.book.as_ref().map(|b| (b.edit.form.is_some(), b.edit.placing));
        match edit {
            // The text being changed stays chosen until the form is done.
            Some((true, _)) => return,
            Some((_, true)) => {
                window.focus(&self.focus, cx);
                if let Some((page, at)) = self.point_at(e.position) {
                    act(&self.model, Action::PlaceText(page, at), cx);
                }
                return;
            }
            _ => {}
        }
        window.focus(&self.focus, cx);
        // Of two pages, the one touched is the one being read.
        if self.stack.as_ref().is_some_and(|s| s.across > 1)
            && !self.is_flowing(cx)
            && let Some((page, _)) = self.point_at(e.position)
            && self.model.read(cx).state.book.as_ref().is_some_and(|b| b.page != page)
        {
            act(&self.model, Action::PageSeen(page), cx);
        }
        if e.click_count == 2 {
            self.press = None;
            let Some((page, at)) = self.spot_at(e.position, false, cx) else { return };
            let book = self.model.read(cx).state.book.as_ref();
            let word = book.and_then(|b| b.shown_chars(page)).and_then(|c| word_at(c, at));
            if let Some(w) = word {
                self.select(Some(Selection { from: (page, w.start), to: (page, w.end), done: true }), cx);
            }
            return;
        }
        self.press = Some(Press { at: e.position, now: e.position, dragging: false });
    }

    fn moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(press) = &mut self.press else { return };
        press.now = at;
        if !press.dragging {
            let away = at - press.at;
            if f32::from(away.x).hypot(f32::from(away.y)) < 3.0 {
                return;
            }
            press.dragging = true;
            // Start from where the button went down, not where the drag was noticed.
            let from = press.at;
            let start = self.spot_at(from, false, cx);
            self.select(start.map(|s| Selection { from: s, to: s, done: false }), cx);
        }
        self.extend(false, cx);
    }

    fn extend(&mut self, done: bool, cx: &mut Context<Self>) {
        let Some(press) = &self.press else { return };
        let now = self.model.read(cx).state.book.as_ref().and_then(|b| b.selection);
        if let Some(sel) = now
            && let Some(to) = self.spot_at(press.now, true, cx)
        {
            let next = Selection { to, done, ..sel };
            if next != sel {
                self.select(Some(next), cx);
            }
        }
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        match &self.press {
            Some(p) if p.dragging => self.extend(true, cx),
            Some(_) if self.model.read(cx).state.book.as_ref().is_some_and(|b| b.selection.is_some()) => {
                self.select(None, cx);
            }
            Some(p) => {
                let at = p.at;
                self.tap(at, cx);
            }
            None => {}
        }
        self.press = None;
    }

    /// When pages turn like paper, a click on the right half of the view goes to
    /// the next page, and on the left half to the one before, as in a book.
    /// Turning upward, a click does nothing: the pages go on by scrolling.
    /// Dragging still chooses text, and a double-click a word.
    fn tap(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let set = &self.model.read(cx).state.settings;
        if !set.page_flip || set.page_turn == PageTurn::Upward {
            return;
        }
        let forward = at.x >= self.view.center().x;
        // A second click soon after the first is a double-click, and turns nothing.
        let now = Instant::now();
        if self.tapped.take().is_some_and(|t| now - t < TAP_WAIT) {
            return;
        }
        self.tapped = Some(now);
        let tap = self.taps;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TAP_WAIT).await;
            this.update(cx, |this, cx| {
                if this.taps == tap && this.press.is_none() {
                    act(&this.model, Action::Cmd(if forward { Cmd::NextPage } else { Cmd::PrevPage }), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn select(&self, selection: Option<Selection>, cx: &mut Context<Self>) {
        act(&self.model, Action::Select(selection), cx);
    }

    // Working out what to draw. These run while GPUI is laying out the frame,
    // so anything that changes the state waits until it is done.

    fn later(&self, action: Action, cx: &mut Context<Self>) {
        let model = self.model.clone();
        cx.defer(move |cx| act(&model, action, cx));
    }

    /// Leave what is on screen by turning the page.
    fn start_turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.end_turn();
        let set = &self.model.read(cx).state.settings;
        if set.page_flip {
            let upward = set.page_turn == PageTurn::Upward;
            self.turn = self.still.clone().map(|old| Turn::new(old, forward, upward));
            // It ends even if the window draws no frames meanwhile.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(turn::TIME).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
    }

    fn end_turn(&mut self) {
        if let Some(turn) = self.turn.take() {
            // Pictures only the turn still had.
            let kept = |i: &Arc<RenderImage>| self.pictures.values().any(|(_, k)| Arc::ptr_eq(i, k));
            let gone = turn.old.pictures.into_iter().map(|(_, i)| i).filter(|i| !kept(i));
            self.dropped.extend(gone);
        }
    }

    fn paint_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(turn), Some(new)) = (&self.turn, &self.still) else { return };
        let progress = self.hold_turn.unwrap_or_else(|| turn.progress());
        // A page folded in a window of another size would not fit.
        if progress >= 1.0 || turn.old.view != new.view {
            self.end_turn();
        } else {
            turn.paint(new, progress, window, cx);
        }
        window.request_animation_frame();
    }

    /// Size the pages for a window this big, and scroll to where we should be.
    fn arrange_pages(&mut self, view: Size<Pixels>, cx: &mut Context<Self>) -> Option<Size<Pixels>> {
        let s = &self.model.read(cx).state;
        let b = s.book.as_ref()?;
        let room = room_for_two(f32::from(view.width));
        let across = if s.settings.two_pages && room && b.info.sizes.len() > 1 { 2 } else { 1 };
        let stack = Stack::new(&b.info.sizes, b.page, b.zoom, [f32::from(view.width), f32::from(view.height)], across);
        let (seen, had_room) = (b.scale, b.room_for_two);
        let last = b.info.sizes.len() - 1;
        // Turning sideways, the pages go only one way: scrolling stays on the page.
        let lock = (s.settings.page_flip && s.settings.page_turn == PageTurn::Sideways).then_some(b.page.min(last));
        let to = if let Some(page) = self.jump.take().map(|p| p.min(last)) {
            let [from, to] = [self.place.replace(page).unwrap_or(page), page].map(|p| stack.first_of_row(p));
            if from != to {
                self.start_turn(to > from, cx);
            }
            Some(stack.top(page) - GAP)
        } else if self
            .stack
            .as_ref()
            .is_some_and(|old| (old.scale - stack.scale).abs() > 0.0005 || old.across != stack.across)
        {
            Some(stack.from_anchor(self.anchor))
        } else {
            None
        };
        if let Some(y) = to {
            // Keep the middle of the page in the middle when it is wider.
            let x = (stack.width - f32::from(view.width)).max(0.0) / 2.0;
            self.scroll.set_offset(point(px(-x), px(-y.max(0.0))));
        }
        if let Some(page) = lock {
            let first = stack.first_of_row(page);
            let next = first + stack.across;
            let top = (stack.top(first) - GAP).max(0.0);
            let bottom = if next <= last { stack.top(next) } else { stack.height };
            let high = (bottom - f32::from(view.height)).max(top);
            let now = self.scroll.offset();
            let y = -f32::from(now.y);
            if y < top - 0.5 || y > high + 0.5 {
                self.scroll.set_offset(point(now.x, px(-y.clamp(top, high))));
            }
        }
        if (stack.scale - seen).abs() > 0.0005 {
            self.later(Action::ScaleSeen(stack.scale), cx);
        }
        if room != had_room {
            self.later(Action::RoomForTwo(room), cx);
        }
        let content = size(px(stack.width), px(stack.height));
        self.stack = Some(stack);
        Some(content)
    }

    fn pages_scene(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Scene {
        let mut scene = Scene::default();
        self.view = window.content_mask().bounds;
        self.origin = bounds.origin;
        self.chosen = None;
        let glass = self.lens_at(window, cx);
        let Some(stack) = &self.stack else { return scene };
        let s = &self.model.read(cx).state;
        let Some(b) = &s.book else { return scene };
        let t = s.theme();
        let top = f32::from(self.view.top() - bounds.top()).max(0.0);
        let bottom = top + f32::from(self.view.size.height);
        let (first, last) = stack.showing(top, bottom);
        let middle = f32::from(bounds.left()) + stack.width / 2.0;
        let edges = [f32::from(self.view.left()), f32::from(self.view.right())];
        // Kept even on both sides, so that a sheet folds in the middle.
        let half = stack.half.min(middle - edges[0]).min(edges[1] - middle);
        let (span, paired) = ([middle - half, middle + half], stack.across > 1);
        let (backdrop, back) = (hsla(s.backdrop().bg), hsla(t.paper.mix(t.ink, 0.07)));
        let current = stack.reading(b.page, top, bottom);
        self.anchor = stack.anchor(current, top);

        let pixels = window.scale_factor();
        let tint = Tint { paper: t.paper, ink: t.ink };
        let shot = |page: usize| {
            let width = (b.info.sizes[page][0] * stack.scale * pixels).round() as u32;
            Shot { page, width: width.clamp(1, MAX_PIXELS), tint, rev: b.edit.shown }
        };
        self.notes.clear();
        watch_marks(&mut self.marks_seen, &mut self.chip_in, b);
        for page in first..=last {
            let [x, y, w, h] = stack.place(page).map(px);
            let rect = Bounds::new(bounds.origin + point(x, y), size(w, h));
            scene.fills.push((rect, hsla(t.paper), px(3.0)));
            // The picture from before the page was turned has another shape.
            let fits = |i: &RenderImage| {
                let z = i.size(0);
                (z.width.0 as f32 / z.height.0.max(1) as f32 - w / h).abs() < 0.02 * (w / h)
            };
            if let Some((_, image)) = self.pictures.get(&page).filter(|(_, i)| fits(i)) {
                scene.pictures.push((rect, image.clone()));
                scene.pages.push(page);
            }
            scene.frames.push((rect, hsla(t.border)));
            if b.bookmarks.contains(&page) {
                let inset = px(CHIP_INSET);
                scene.chips.push((point(rect.right() - inset, rect.top() + inset), page, self.chip_shown(page)));
            }
            let Some(text) = &b.texts[page] else { continue };
            let on_screen = |z: [f32; 4]| {
                let [l, t, r, b] = z.map(|v| px(v * stack.scale));
                Bounds::from_corners(rect.origin + point(l, t), rect.origin + point(r, b))
            };
            for hit in found(&text.chars, &s.query) {
                let boxes = bands(&text.boxes[hit]);
                scene.marks.extend(boxes.into_iter().map(|z| (on_screen(z).dilate(px(1.0)), style::marker(&t))));
            }
            self.notes.extend(text.notes.iter().map(|(z, note)| (on_screen(*z), note.clone().into())));
            if let Some(form) = &b.edit.form
                && let FormFor::Spot { page: on, at } = form.what
                && on == page
            {
                let from = rect.origin + point(px(at[0] * stack.scale), px(at[1] * stack.scale));
                let draft = draft(&form.text, &form.look, stack.scale, from, hsla(t.ink), window, cx);
                self.chosen = Some(draft.0);
                scene.draft = Some(draft);
            }
            if let Some(range) = b.selection.and_then(|s| s.on_page(page, text.chars.len())) {
                for z in bands(&text.boxes[range]) {
                    let z = on_screen(z);
                    scene.marks.push((z, hsla(t.accent).opacity(0.32)));
                    self.chosen = Some(self.chosen.map_or(z, |r| r.union(&z)));
                }
            }
        }

        // Ask for what is on screen, then its neighbours, then drop the rest.
        let near = first.saturating_sub(2)..=(last + 3).min(b.info.sizes.len() - 1);
        let mut want: Vec<Shot> = near.clone().map(shot).collect();
        want.sort_by_key(|z| (z.page < first || z.page > last, z.page < first, z.page));
        let missing = (first..=last).any(|p| !self.pictures.contains_key(&p));
        // On the way to another page, what is on screen is not the page wanted.
        let settled = self.jump.is_none() && b.jump.is_none();
        let page_seen = (settled && current != b.page).then_some(current);
        if settled {
            self.place = Some(current);
        }
        self.still = Some(Still {
            view: self.view,
            backdrop,
            back,
            pages: scene.fills.iter().map(|(z, c, _)| (*z, *c)).collect(),
            pictures: scene.pictures.clone(),
            frames: scene.frames.clone(),
            text: None,
            span,
            paired,
        });

        let far: Vec<usize> = self.pictures.keys().copied().filter(|p| !near.contains(p)).collect();
        self.dropped.extend(far.iter().filter_map(|p| self.pictures.remove(p)).map(|(_, i)| i));
        want.retain(|z| self.pictures.get(&z.page).is_none_or(|(have, _)| have != z));
        self.lens.want_fine = match glass.and_then(|at| self.point_at(at)) {
            Some((page, _)) => {
                let usual = shot(page);
                let width = (usual.width as f32 * POWER).round() as u32;
                Some(Shot { width: width.min(MAX_PIXELS), ..usual }).filter(|fine| *fine != usual)
            }
            // One still being drawn may arrive, unless it is now the usual size.
            None => self.lens.want_fine.filter(|z| !want.contains(z)),
        };
        if let Some(fine) = self.lens.want_fine.filter(|_| glass.is_some())
            && self.lens.fine.as_ref().is_none_or(|(have, _)| *have != fine)
        {
            let next = want.iter().take_while(|z| (first..=last).contains(&z.page)).count();
            want.insert(next, fine);
        }
        if want != self.asked {
            self.model.read(cx).want(want.clone());
            self.asked = want;
        }
        if let Some(page) = page_seen {
            self.later(Action::PageSeen(page), cx);
        }
        self.wait_for(missing, cx);
        scene
    }

    /// Start or stop being patient about a missing picture.
    fn wait_for(&mut self, missing: bool, cx: &mut Context<Self>) {
        if !missing {
            self.waiting = None;
        } else if self.waiting.is_none() {
            self.waiting = Some(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PATIENCE).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
    }

    fn overdue(&self) -> bool {
        self.waiting.is_some_and(|t| t.elapsed() >= PATIENCE)
    }

    fn arrange_flow(&mut self, view: Size<Pixels>, sheet: bool, window: &Window, cx: &mut Context<Self>) -> Option<f32> {
        let (page, here) = self.model.update(cx, |m, _| {
            let b = m.state.book.as_mut()?;
            let here = b.page;
            Some((b.flow_page(here)?, here))
        })?;
        let s = &self.model.read(cx).state;
        let (t, set) = (s.theme(), &s.settings);
        let around = MARGIN + if sheet { SHEET } else { 0.0 };
        let look = Look {
            width: (f32::from(view.width) - 2.0 * around)
                .min(COLUMN * (set.font_size / 18.0).max(0.8))
                .max(80.0)
                .round(),
            font: style::font_named(&set.book_font, cx),
            size: set.font_size,
            line_height: set.line_height,
            ink: t.ink,
            paper: t.paper,
            muted: t.ink.mix(t.paper, 0.4),
        };
        if self.flow.as_ref().is_none_or(|f| !Arc::ptr_eq(&f.page, &page) || f.look != look) {
            self.flow = Some(Rc::new(FlowLayout::new(page, look, window, cx)));
        }
        // A new page starts at its top, and so does one asked for by name.
        if self.flow_page.replace(here) != Some(here) || self.jump.take().is_some() {
            self.scroll.set_offset(Point::default());
        }
        let from = self.place.replace(here).unwrap_or(here);
        if from != here {
            self.start_turn(here > from, cx);
        }
        self.flow.as_ref().map(|f| f.height)
    }

    fn flow_scene(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Scene {
        let mut scene = Scene::default();
        self.view = window.content_mask().bounds;
        self.origin = bounds.origin;
        self.chosen = None;
        let Some(flow) = &self.flow else { return scene };
        let s = &self.model.read(cx).state;
        let Some(b) = &s.book else { return scene };
        let t = s.theme();
        for hit in found(&flow.page.chars, &s.query) {
            scene.marks.extend(flow.bands(&hit).into_iter().map(|z| (z + bounds.origin, style::marker(&t))));
        }
        if let Some(range) = b.selection.and_then(|x| x.on_page(b.page, flow.page.chars.len())) {
            for z in flow.bands(&range) {
                let z = z + bounds.origin;
                scene.marks.push((z, hsla(t.accent).opacity(0.32)));
                self.chosen = Some(self.chosen.map_or(z, |r| r.union(&z)));
            }
        }
        scene.text = Some(bounds.origin);
        // Without a sheet, the whole view is the page.
        let sheet = s.settings.background.is_some() || s.settings.keep_book_colors;
        let page = if sheet {
            let below = px(80.0);
            Bounds::from_corners(
                bounds.origin - point(px(SHEET), px(0.0)),
                bounds.bottom_right() + point(px(SHEET), below),
            )
        } else {
            self.view
        };
        watch_marks(&mut self.marks_seen, &mut self.chip_in, b);
        if b.bookmarks.contains(&b.page) {
            // On a sheet, in its corner; else just beside the top of the text.
            let at = if sheet { page.top_right() } else { bounds.top_right() + point(px(150.0), px(0.0)) };
            let at = point(at.x.min(self.view.right()) - px(CHIP_INSET), at.y + px(CHIP_INSET));
            scene.chips.push((at, b.page, self.chip_shown(b.page)));
        }
        self.still = Some(Still {
            view: self.view,
            backdrop: hsla(s.backdrop().bg),
            back: hsla(t.paper.mix(t.ink, 0.07)),
            pages: vec![(page, hsla(t.paper))],
            pictures: Vec::new(),
            frames: Vec::new(),
            text: Some((bounds.origin, flow.clone())),
            span: [f32::from(page.left().max(self.view.left())), f32::from(page.right().min(self.view.right()))],
            paired: false,
        });
        scene
    }

    /// How far a page's chip has come in, from 0 to 1.
    fn chip_shown(&self, page: usize) -> f32 {
        match self.chip_in {
            Some((p, since)) if p == page => (since.elapsed().as_secs_f32() / CHIP_IN.as_secs_f32()).min(1.0),
            _ => 1.0,
        }
    }

    /// Show a text pointer over text.
    fn cursor(&self, window: &mut Window, cx: &App) -> Option<Hitbox> {
        let at = window.mouse_position();
        let b = self.model.read(cx).state.book.as_ref()?;
        if b.edit.form.is_some() {
            return None;
        }
        (self.view.contains(&at) && (b.edit.placing || self.press.is_some() || self.spot_at(at, false, cx).is_some()))
            .then(|| window.insert_hitbox(self.view, HitboxBehavior::Normal))
    }

    fn paint(&mut self, scene: Scene, window: &mut Window, cx: &mut Context<Self>) {
        for (rect, color, round) in scene.fills {
            window.paint_quad(gpui_kit::fill(rect, color).corner_radii(round));
        }
        for (rect, image) in scene.pictures {
            let whole = if scene.soft { around_edge(rect, &image) } else { rect };
            window.paint_image(rect, whole, Corners::all(px(3.0)), image, 0, false).ok();
        }
        for (rect, color) in scene.frames {
            window.paint_quad(outline(rect.dilate(px(1.0)), color, BorderStyle::Solid).corner_radii(px(3.0)));
        }
        for (rect, color) in scene.marks {
            window.paint_quad(gpui_kit::fill(rect, color).corner_radii(px(2.0)));
        }
        if let Some((area, lines, edge)) = scene.draft {
            window.paint_quad(outline(area.dilate(px(3.0)), edge, BorderStyle::Dashed).corner_radii(px(2.0)));
            let step = area.size.height / lines.len().max(1) as f32;
            for (i, line) in lines.iter().enumerate() {
                let at = area.origin + point(px(0.0), step * i as f32);
                line.paint(at, step, TextAlign::Left, None, window, cx).ok();
            }
        }
        if let Some(origin) = scene.text.filter(|_| scene.soft) {
            self.paint_soft_text(origin, window, cx);
        } else if let (Some(origin), Some(flow)) = (scene.text, &self.flow) {
            flow.paint(origin, self.view, window, cx);
        }
        self.chip_spots.clear();
        if !scene.chips.is_empty() {
            let s = &self.model.read(cx).state;
            let look = ChipLook::new(s, cx);
            for (at, page, shown) in &scene.chips {
                let spot = paint_chip(*at, *page, *shown, &look, window, cx);
                let hand = window.insert_hitbox(spot, HitboxBehavior::Normal);
                window.set_cursor_style(CursorStyle::PointingHand, &hand);
                self.chip_spots.push((spot, *page));
            }
        }
        if self.chip_in.is_some_and(|(_, since)| since.elapsed() < CHIP_IN) {
            window.request_animation_frame();
        }
        if let Some(over) = &scene.cursor {
            let placing = self.model.read(cx).state.book.as_ref().is_some_and(|b| b.edit.placing);
            window.set_cursor_style(if placing { CursorStyle::Crosshair } else { CursorStyle::IBeam }, over);
        }
        for old in self.dropped.drain(..) {
            window.drop_image(old).ok();
        }

        // A drag goes on outside the view, so listen everywhere.
        let view = cx.entity();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase.bubble() {
                view.update(cx, |this, cx| {
                    if this.press.is_some() {
                        this.moved(e.position, cx);
                    }
                    cx.notify();
                });
            }
        });
        let view = cx.entity();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase.capture() && e.button == MouseButton::Left {
                view.update(cx, |this, cx| this.released(cx));
            }
        });

        // Keep going past the edge of the window.
        if let Some(press) = self.press.as_ref().filter(|p| p.dragging) {
            let (y, v) = (press.now.y, self.view);
            let edge = px(24.0);
            let past = (y - v.bottom() + edge).max(px(0.0)) - (v.top() + edge - y).max(px(0.0));
            if past != px(0.0) {
                let end = self.scroll.max_offset().y;
                let now = self.scroll.offset();
                self.scroll.set_offset(point(now.x, (now.y - past * 0.4).min(px(0.0)).max(-end)));
                cx.defer_in_view(|this, cx| {
                    this.extend(false, cx);
                    cx.notify();
                });
                window.request_animation_frame();
            }
        }
    }

    /// With the lens up, keep the scene for it and blur the one behind it.
    fn look_through(&mut self, scene: &mut Scene, window: &Window, cx: &App) {
        self.lens.scene = None;
        let Some(at) = self.lens_at(window, cx) else { return };
        let mut clear = scene.clone();
        if let Some(b) = &self.model.read(cx).state.book {
            let widths: Vec<f32> = b.info.sizes.iter().map(|z| z[0]).collect();
            for (page, shown) in scene.pages.iter().zip(&mut scene.pictures) {
                let Some((shot, image)) = self.pictures.get(page).cloned() else { continue };
                if let Some(soft) = self.softened(shot, &image, widths[*page]) {
                    shown.1 = soft;
                }
            }
        }
        if let Some((fine, image)) = &self.lens.fine
            && self.lens.want_fine == Some(*fine)
            && let Some(i) = clear.pages.iter().position(|p| *p == fine.page)
        {
            clear.pictures[i].1 = image.clone();
        }
        scene.soft = true;
        self.lens.scene = Some((at, clear));
    }

    /// The scrolling part: `content` big, painted by `scene`.
    fn canvas(
        &self,
        content: Size<Pixels>,
        scene: fn(&mut Self, Bounds<Pixels>, &mut Window, &mut Context<Self>) -> Scene,
        cx: &Context<Self>,
    ) -> Canvas<Scene> {
        let (before, during) = (cx.entity(), cx.entity());
        canvas(
            move |bounds, window, cx| {
                before.update(cx, |this, cx| {
                    let mut made = scene(this, bounds, window, cx);
                    made.cursor = this.cursor(window, cx);
                    this.look_through(&mut made, window, cx);
                    made
                })
            },
            move |_, scene, window, cx| during.update(cx, |this, cx| this.paint(scene, window, cx)),
        )
        .w(content.width)
        .h(content.height)
    }

    fn scroller(&self, id: &'static str, cx: &Context<Self>) -> impl ParentElement + Styled + IntoElement + use<> {
        div()
            .id((id, self.book_number()))
            .test_support()
            .role(Role::Document)
            .aria_label("Page")
            .size_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                // Under the lens the wheel moves the page along, to read on.
                if e.modifiers.secondary(cx) && !this.is_flowing(cx) && !this.lens_is_on() {
                    this.drop_lens(cx);
                    let turned = f32::from(e.delta.pixel_delta(px(20.0)).y);
                    this.zoom_by((turned * 0.004).exp(), cx);
                    cx.stop_propagation();
                } else {
                    // Drawn again, so that scrolling sideways-turned pages stays on the page.
                    cx.notify();
                }
            }))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.zoom_by(1.0 + e.delta, cx)))
    }

    /// A new scroll area for each book, so none inherits another's place.
    fn book_number(&self) -> u64 {
        self.book.bytes().fold(7, |h: u64, b| h.wrapping_mul(31).wrapping_add(b.into()))
    }

    fn zoom_by(&mut self, k: f32, cx: &mut Context<Self>) {
        if let Some(stack) = &self.stack
            && !self.is_flowing(cx)
        {
            act(&self.model, Action::SetZoom(Zoom::Fixed(stack.scale * k)), cx);
        }
    }

    fn pages(&mut self, view: Size<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let Some(content) = self.arrange_pages(view, cx) else { return Empty.into_any_element() };
        self.scroller("pages", cx).child(self.canvas(content, Self::pages_scene, cx)).into_any_element()
    }

    fn flowing(&mut self, view: Size<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.model.read(cx).state;
        // A sheet of paper on the background, once those two can differ.
        let sheet = s.settings.background.is_some() || s.settings.keep_book_colors;
        let paper = hsla(s.theme().paper);
        let Some(height) = self.arrange_flow(view, sheet, window, cx) else {
            self.end_turn();
            self.still = None;
            return bars::no_text(&self.model, cx).into_any_element();
        };
        let width = self.flow.as_ref().map_or(0.0, |f| f.look.width);
        let text = self.canvas(size(px(width), px(height)), Self::flow_scene, cx);
        let page = div()
            .flex()
            .flex_col()
            .flex_none()
            .bg(paper)
            .child(text)
            .child(self.turn_page(cx).w(px(width)))
            .when(sheet, |s| s.px(px(SHEET)).my(px(GAP)).rounded_md().shadow_md());
        self.scroller("flow", cx)
            .overflow_x_hidden()
            .when(!sheet, |s| s.bg(paper))
            .child(div().flex().flex_col().items_center().child(page))
            .into_any_element()
    }

    /// Previous and next, below the text.
    fn turn_page(&self, cx: &App) -> Div {
        let s = &self.model.read(cx).state;
        let Some(b) = &s.book else { return div() };
        // On the paper, which may be white in a dark window.
        let ink = hsla(s.theme().ink);
        let (first, last) = (b.page == 0, b.page + 1 >= b.info.len());
        div()
            .flex()
            .justify_between()
            .pt_4()
            .pb_5()
            .child(div().when(!first, |s| {
                s.child(
                    chip_on(ink, "previous", "Previous", cx)
                        .icon(icon("arrow-left"))
                        .on_click(on_click(&self.model, || Action::Cmd(Cmd::PrevPage))),
                )
            }))
            .child(div().when(!last, |s| {
                s.child(
                    chip_on(ink, "next", "Next", cx)
                        .icon(icon("arrow-right"))
                        .on_click(on_click(&self.model, || Action::Cmd(Cmd::NextPage))),
                )
            }))
    }

    /// Open and close the form as the state says.
    fn follow_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = self.model.read(cx).state.book.as_ref().and_then(|b| b.edit.form.clone());
        match form {
            Some(f) => {
                if self.form.as_ref().is_none_or(|old| old.read(cx).what != f.what) {
                    self.form = Some(cx.new(|cx| EditForm::new(self.model.clone(), &f, window, cx)));
                }
            }
            None if self.form.take().is_some() => {
                // Give the keys back to the page.
                let focus = self.focus.clone();
                window.defer(cx, move |window, cx| focus.focus(window, cx));
            }
            None => {}
        }
    }

    /// The form, under the text it is about or over it, where there is room.
    fn beside(&self, form: Entity<EditForm>) -> AnyElement {
        let view = self.view;
        const TALL: Pixels = px(250.0);
        let edge = px(8.0);
        let width = px(400.0).min(view.size.width - edge * 2.0);
        let around = self.chosen.unwrap_or(Bounds::new(view.center(), Size::default()));
        let left = (around.center().x - width / 2.0).min(view.right() - edge - width).max(view.left() + edge);
        let place = div().absolute().left(left - view.left()).w(width);
        if around.bottom() + TALL < view.bottom() || around.top() - TALL < view.top() {
            let top = (around.bottom() + edge).min(view.bottom() - TALL).max(view.top() + edge);
            place.top(top - view.top())
        } else {
            place.bottom(view.bottom() - around.top() + edge)
        }
        .child(form)
        .into_any_element()
    }

    /// A sign at each comment. Pointing at it shows the words.
    fn comments(&self, cx: &App) -> Vec<AnyElement> {
        let accent = hsla(self.model.read(cx).state.theme().accent);
        let view = self.view;
        let shown = self.notes.iter().filter(|(z, _)| z.top() > view.top() && z.bottom() < view.bottom());
        shown
            .enumerate()
            .map(|(i, (z, note))| {
                div()
                    .absolute()
                    .left(z.right() - view.left() - px(4.0))
                    .top(z.top() - view.top() - px(14.0))
                    .child(icon_button(("comment", i), "message-square-text", note.clone()).text_color(accent))
                    .into_any_element()
            })
            .collect()
    }

    /// Tools beside a finished selection, kept inside the reader.
    fn tools(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = &self.model.read(cx).state;
        let b = s.book.as_ref()?;
        if let Some(form) = &self.form {
            return Some(self.beside(form.clone()));
        }
        b.selection.filter(|x| x.done)?;
        let (around, view) = (self.chosen?, self.view);
        if !around.intersects(&view) {
            return None;
        }
        // PDFs have a second row, for editing.
        let tall = if b.info.pdf && !b.is_flowing() { px(70.0) } else { px(42.0) };
        let room = tall + px(12.0);
        let below = around.bottom() + room < view.bottom();
        let top = if below {
            around.bottom() + px(8.0)
        } else {
            (around.top() - px(8.0)).max(view.top() + room).min(view.bottom() - px(8.0)) - tall
        };
        let room = (view.size.width - px(16.0)).max(px(100.0));
        let width = self.tools_width.min(room);
        let left = (around.center().x - width / 2.0).max(view.left() + px(8.0)).min(view.right() - px(8.0) - width);
        let this = cx.entity();
        Some(
            div()
                .absolute()
                .top(top - view.top())
                .left(left - view.left())
                .max_w(room)
                .child(bars::selection_tools(&self.model, cx))
                .child(
                    canvas(
                        move |b, window, cx| {
                            this.update(cx, |this, _| {
                                if (this.tools_width - b.size.width).abs() > px(1.0) {
                                    this.tools_width = b.size.width;
                                    window.request_animation_frame();
                                }
                            });
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element(),
        )
    }
}

/// Roughly what will be written, to see where it will sit.
fn draft(
    text: &str,
    look: &doc::edit::Look,
    scale: f32,
    at: Point<Pixels>,
    ink: Hsla,
    window: &Window,
    cx: &App,
) -> (Bounds<Pixels>, Vec<ShapedLine>, Hsla) {
    let family = match look.family {
        Family::Named(name) => name,
        Family::Serif => "Times New Roman",
        Family::Mono => "Courier New",
        Family::Sans | Family::Own => "Arial",
    };
    let mut font = font(style::font_named(family, cx));
    if look.bold {
        font.weight = FontWeight::BOLD;
    }
    if look.italic {
        font.style = FontStyle::Italic;
    }
    // Black is what the theme draws as ink.
    let color = if look.color == [0; 3] { ink } else { hsla(Rgb(look.color[0], look.color[1], look.color[2])) };
    let size = px(look.size * scale);
    let lines: Vec<ShapedLine> = text
        .split('\n')
        .map(|l| {
            let run = TextRun {
                len: l.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(SharedString::from(l.to_owned()), size, &[run], None)
        })
        .collect();
    let width = lines.iter().map(|l| l.width()).fold(size, Pixels::max);
    let area = Bounds::new(at, gpui_kit::size(width, size * 1.25 * lines.len() as f32));
    (area, lines, ink.opacity(0.5))
}

fn found(chars: &[char], query: &str) -> Vec<Range<usize>> {
    if query.trim().chars().count() < 2 { Vec::new() } else { doc::find(chars, query) }
}

/// GPUI wants blue first.
pub fn render_image(p: &Picture) -> Option<Arc<RenderImage>> {
    let mut bytes = p.rgba.clone();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(p.width, p.height, bytes)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

trait DeferInView<T> {
    fn defer_in_view(&mut self, f: impl FnOnce(&mut T, &mut Context<T>) + 'static);
}

impl<T: 'static> DeferInView<T> for Context<'_, T> {
    fn defer_in_view(&mut self, f: impl FnOnce(&mut T, &mut Context<T>) + 'static) {
        let this = self.entity();
        self.defer(move |cx| this.update(cx, f));
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_form(window, cx);
        let s = &self.model.read(cx).state;
        let backdrop = hsla(s.backdrop().bg);
        let flowing = self.is_flowing(cx);
        let editing = !flowing && s.book.as_ref().is_some_and(|b| b.edit.bar);
        let text_face = flowing && s.book.as_ref().is_some_and(|b| b.info.kind == Kind::Paged);
        let how = motion(s.settings.loading);
        let (body, over, bar) = (cx.entity(), cx.entity(), self.scroll.clone());
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(backdrop)
            .when(text_face, |el| el.child(bars::text_bar(&self.model, cx)))
            .when(editing, |el| el.child(editing::bar(&self.model, cx)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    // Built once its size is known, as the zoom depends on it.
                    .child(container_query(move |view, window, cx| {
                        body.update(cx, |this, cx| {
                            if flowing { this.flowing(view, window, cx) } else { this.pages(view, cx) }
                        })
                    }))
                    // Built after the page, as it goes beside the selection.
                    .child(
                        div().absolute().inset_0().child(container_query(move |_, _, cx| {
                            over.update(cx, |this, cx| {
                                let turning = this.turn.is_some();
                                let late = !flowing && !turning && this.overdue();
                                let reader = cx.entity();
                                div()
                                    .size_full()
                                    .relative()
                                    .when(late, |s| {
                                        s.flex()
                                            .items_center()
                                            .justify_center()
                                            .child(Loader::new("drawing-page", "Drawing the page").motion(how).bare())
                                    })
                                    .map(|s| {
                                        // The lens waits for a turn to end, so there is only one of them.
                                        if this.lens.scene.is_some() {
                                            let paint = move |_, (), window: &mut Window, cx: &mut App| {
                                                reader.update(cx, |this, cx| this.paint_lens(window, cx));
                                            };
                                            return s.child(canvas(|_, _, _| {}, paint).absolute().inset_0());
                                        }
                                        s.when(turning, |s| {
                                            let paint = move |_, (), window: &mut Window, cx: &mut App| {
                                                reader.update(cx, |this, cx| this.paint_turn(window, cx));
                                            };
                                            s.child(canvas(|_, _, _| {}, paint).absolute().inset_0())
                                        })
                                        .when(!flowing && !turning, |s| s.children(this.comments(cx)))
                                        .children(this.tools(cx))
                                    })
                            })
                        })),
                    )
                    .scrollbar(&bar, gpui_kit::component::scroll::ScrollbarAxis::Both),
            )
    }
}

/// Used by the tests: where a character is on screen.
impl Reader {
    pub fn place_of(&self, page: usize, char_box: [f32; 4]) -> Option<Bounds<Pixels>> {
        let stack = self.stack.as_ref()?;
        let [x, y, ..] = stack.place(page);
        let [l, t, r, b] = char_box.map(|v| v * stack.scale);
        let at = |a: f32, b: f32| self.origin + point(px(x + a), px(y + b));
        Some(Bounds::from_corners(at(l, t), at(r, b)))
    }

    /// Which change to the PDF the picture of a page shows.
    pub fn picture_rev(&self, page: usize) -> Option<u64> {
        self.pictures.get(&page).map(|(shot, _)| shot.rev)
    }

    /// Where the bookmarks on screen were last drawn.
    pub fn bookmark_spots(&self) -> Vec<Bounds<Pixels>> {
        self.chip_spots.iter().map(|(z, _)| *z).collect()
    }

    /// A page is on its way over.
    pub fn is_turning(&self) -> bool {
        self.turn.is_some()
    }

    pub fn picture_count(&self) -> usize {
        self.pictures.len()
    }

    /// The paper behind the words, as drawn.
    pub fn paper(&self, cx: &App) -> Rgb {
        self.model.read(cx).state.theme().paper
    }
}

/// The colours and type of the bookmark chip, from the theme.
struct ChipLook {
    glass: Hsla,
    edge: Hsla,
    text: Hsla,
    icon: Hsla,
    font: Font,
    /// How big, 1 being the usual size.
    scale: f32,
}

impl ChipLook {
    fn new(s: &crate::state::State, cx: &App) -> Self {
        let t = s.theme();
        Self {
            glass: hsla(t.raised),
            edge: hsla(t.border),
            text: hsla(t.text),
            icon: hsla(t.accent),
            font: font(style::font_named(&s.settings.ui_font, cx)),
            scale: s.settings.bookmark_size.clamp(0.6, 2.0),
        }
    }
}

/// A small frosted pill with a bookmark and the page number, its top right
/// corner at `corner`. Coming in, it fades in and drops into place. Gives
/// where it is.
fn paint_chip(
    corner: Point<Pixels>,
    page: usize,
    shown: f32,
    look: &ChipLook,
    window: &mut Window,
    cx: &mut App,
) -> Bounds<Pixels> {
    let k = 1.0 - (1.0 - shown.clamp(0.0, 1.0)).powi(3);
    let z = look.scale;
    let (height, icon, pad, gap) = (px(26.0 * z), px(12.0 * z), px(10.0 * z), px(6.0 * z));
    let run = TextRun {
        len: 0,
        font: Font { weight: FontWeight::SEMIBOLD, ..look.font.clone() },
        color: look.text.opacity(k),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let label = format!("Page {}", page + 1);
    let run = TextRun { len: label.len(), ..run };
    let line = window.text_system().shape_line(label.into(), px(12.0 * z), &[run], None);
    let width = pad + icon + gap + line.width() + pad;
    let top = corner.y - px(6.0 * (1.0 - k));
    let chip = Bounds::new(point(corner.x - width, top), size(width, height));
    let round = Corners::all(height / 2.0);
    window.paint_drop_shadows(
        chip,
        round,
        &[BoxShadow {
            color: black().opacity(0.16 * k),
            offset: point(px(0.0), px(4.0)),
            blur_radius: px(14.0),
            spread_radius: px(0.0),
            inset: false,
        }],
    );
    // Glass: the panel colour, partly clear, lighter along its top.
    window.paint_quad(gpui_kit::fill(chip, look.glass.opacity(0.78 * k)).corner_radii(round));
    let sheen = linear_gradient(180.0, linear_color_stop(white().opacity(0.14 * k), 0.0), linear_color_stop(white().opacity(0.0), 0.6));
    window.paint_quad(gpui_kit::fill(chip, sheen).corner_radii(round));
    window.paint_quad(outline(chip, look.edge.opacity(0.9 * k), BorderStyle::Solid).corner_radii(round));
    let mark = Bounds::new(point(chip.left() + pad, chip.center().y - icon / 2.0), size(icon, icon));
    window.paint_svg(mark, "bookmark/bookmark.svg".into(), Some(MARK_ICON), TransformationMatrix::unit(), look.icon.opacity(k), cx).ok();
    let at = point(mark.right() + gap, chip.top());
    line.paint(at, height, TextAlign::Left, None, window, cx).ok();
    chip
}

/// Notice a bookmark just added, so that its chip comes in gently.
fn watch_marks(
    seen: &mut (String, std::collections::BTreeSet<usize>),
    pop: &mut Option<(usize, Instant)>,
    b: &crate::state::OpenBook,
) {
    if seen.0 == b.info.key
        && let Some(&page) = b.bookmarks.difference(&seen.1).next()
    {
        *pop = Some((page, Instant::now()));
    }
    if seen.0 != b.info.key || seen.1 != b.bookmarks {
        *seen = (b.info.key.clone(), b.bookmarks.clone());
    }
}
