//! The roadmap screen: choose what to draw, watch it being drawn, move around.
//!
//! It is given plain values and tells its owner what the reader wants through
//! [`RoadmapEvent`]. It does not know where text or answers come from.

mod canvas;
mod measure;

use gpui_kit::{
    component::{
        Disableable, Selectable, Sizable, Size as Scale,
        button::Button,
        input::{Input, InputEvent, InputState},
        popover::Popover,
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, EmptyState, Loader, Motion, Row, card, chip, icon, icon_button, primary};

use crate::{
    brief::{Chapter, Drawn, Progress, Scope},
    mermaid,
};
use canvas::{Canvas, OpenPage};

/// Maps kept for one book. The oldest goes first.
const KEEP: usize = 20;

/// A finished map. Everything else can be made from these words again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub title: String,
    pub mermaid: String,
    pub note: String,
}

pub enum RoadmapEvent {
    Generate(Scope),
    Stop,
    /// Counted from 1.
    OpenPage(usize),
    /// There is a new map in [`RoadmapView::saved`].
    Changed,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Book,
    Chapter,
    Ask,
}

struct Job {
    title: String,
    /// What is happening, in words.
    now: SharedString,
}

pub struct RoadmapView {
    chapters: Vec<Chapter>,
    motion: Motion,
    mode: Mode,
    chapter: usize,
    question: Entity<InputState>,
    canvas: Entity<Canvas>,
    saved: Vec<Saved>,
    /// The one on screen.
    shown: Option<usize>,
    job: Option<Job>,
    trouble: Option<SharedString>,
    chapters_open: bool,
    saved_open: bool,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<RoadmapEvent> for RoadmapView {}

impl RoadmapView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let question = cx.new(|cx| InputState::new(window, cx).placeholder("What should the roadmap show?"));
        let canvas = cx.new(|_| Canvas::new());
        let subscriptions = [
            cx.subscribe(&question, |this, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.generate(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe(&canvas, |_, _, OpenPage(page), cx| cx.emit(RoadmapEvent::OpenPage(*page))),
        ];
        Self {
            chapters: Vec::new(),
            motion: Motion::default(),
            mode: Mode::Book,
            chapter: 0,
            question,
            canvas,
            saved: Vec::new(),
            shown: None,
            job: None,
            trouble: None,
            chapters_open: false,
            saved_open: false,
            _subscriptions: subscriptions,
        }
    }

    /// Start over with another book and the maps kept for it.
    pub fn open(&mut self, chapters: Vec<Chapter>, saved: Vec<Saved>, cx: &mut Context<Self>) {
        (self.chapters, self.saved) = (chapters, saved);
        (self.mode, self.chapter, self.job, self.trouble) = (Mode::Book, 0, None, None);
        self.show(self.saved.len().checked_sub(1), cx);
    }

    /// Offer the chapter that this page, counted from 0, is in.
    pub fn set_page(&mut self, page: usize, cx: &mut Context<Self>) {
        if let Some(i) = self.chapters.iter().rposition(|c| c.depth == 0 && c.pages.contains(&page)) {
            self.chapter = i;
            cx.notify();
        }
    }

    pub fn set_motion(&mut self, motion: Motion, cx: &mut Context<Self>) {
        self.motion = motion;
        cx.notify();
    }

    pub fn saved(&self) -> &[Saved] {
        &self.saved
    }

    pub fn is_working(&self) -> bool {
        self.job.is_some()
    }

    /// The owner has started on what was asked for.
    pub fn begin(&mut self, scope: &Scope, cx: &mut Context<Self>) {
        let title = match scope {
            Scope::Book => "Whole book".to_owned(),
            Scope::Chapter(i) => self.chapters.get(*i).map_or(String::new(), |c| c.title.clone()),
            Scope::Question(q) => q.clone(),
        };
        self.job = Some(Job { title, now: "Reading".into() });
        self.trouble = None;
        self.canvas.update(cx, |c, cx| c.show(Default::default(), true, cx));
        cx.notify();
    }

    pub fn progress(&mut self, progress: Progress, cx: &mut Context<Self>) {
        let Some(job) = &mut self.job else { return };
        match progress {
            Progress::Reading { part, of } => job.now = format!("Reading part {part} of {of}").into(),
            Progress::Drawing(text) => {
                job.now = "Drawing".into();
                // The last line may be half of one.
                let whole = text.rfind('\n').map_or("", |at| &text[..at]);
                if let Ok(map) = mermaid::parse(whole) {
                    self.canvas.update(cx, |c, cx| c.show(map, false, cx));
                }
            }
        }
        cx.notify();
    }

    pub fn finish(&mut self, result: Result<Drawn, String>, cx: &mut Context<Self>) {
        let Some(job) = self.job.take() else { return };
        match result {
            Ok(drawn) => {
                self.saved.retain(|s| s.title != job.title);
                self.saved.push(Saved { title: job.title, mermaid: drawn.mermaid, note: drawn.note });
                let extra = self.saved.len().saturating_sub(KEEP);
                self.saved.drain(..extra);
                self.shown = Some(self.saved.len() - 1);
                self.draw_shown(false, cx);
                cx.emit(RoadmapEvent::Changed);
            }
            Err(why) => self.fail(why, cx),
        }
        cx.notify();
    }

    /// Give up on the job. The map from before comes back.
    pub fn fail(&mut self, why: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.job = None;
        self.show(self.shown, cx);
        self.trouble = Some(why.into());
        cx.notify();
    }

    fn show(&mut self, which: Option<usize>, cx: &mut Context<Self>) {
        self.shown = which;
        self.trouble = None;
        self.draw_shown(true, cx);
        cx.notify();
    }

    fn draw_shown(&mut self, anew: bool, cx: &mut Context<Self>) {
        let map = self.shown.and_then(|i| self.saved.get(i)).map(|s| mermaid::parse(&s.mermaid));
        let map = match map {
            Some(Err(why)) => {
                self.trouble = Some(why.into());
                Default::default()
            }
            map => map.and_then(Result::ok).unwrap_or_default(),
        };
        self.canvas.update(cx, |c, cx| c.show(map, anew, cx));
    }

    fn scope(&self, cx: &App) -> Option<Scope> {
        Some(match self.mode {
            Mode::Book => Scope::Book,
            Mode::Chapter => Scope::Chapter(self.chapters.get(self.chapter).map(|_| self.chapter)?),
            Mode::Ask => {
                let words = self.question.read(cx).value().trim().to_owned();
                (!words.is_empty()).then_some(Scope::Question(words))?
            }
        })
    }

    fn generate(&mut self, cx: &mut Context<Self>) {
        if self.job.is_none()
            && let Some(scope) = self.scope(cx)
        {
            cx.emit(RoadmapEvent::Generate(scope));
        }
    }

    fn choose(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        if mode == Mode::Ask {
            self.question.update(cx, |q, cx| q.focus(window, cx));
        }
        cx.notify();
    }

    fn chapter_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let name = self.chapters.get(self.chapter).map_or(String::new(), |c| shorten(&c.title, 34));
        let this = cx.entity();
        Popover::new("roadmap-chapters")
            .anchor(Anchor::TopLeft)
            .open(self.chapters_open)
            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                this.chapters_open = *open;
                cx.notify();
            }))
            .trigger(Button::new("roadmap-chapter").outline().small().label(name).dropdown_caret(true))
            .content(move |_, _, cx| {
                let view = this.read(cx);
                let rows = view.chapters.iter().enumerate().map(|(i, c)| {
                    let this = this.clone();
                    Row::new(("roadmap-chapter", i), c.title.clone())
                        .indent(px(14.0) * c.depth as f32)
                        .note(format!("{}", c.pages.start + 1))
                        .selected(i == view.chapter)
                        .on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| {
                                (this.chapter, this.chapters_open) = (i, false);
                                cx.notify();
                            });
                        })
                });
                list("roadmap-chapter-list", rows.collect())
            })
    }

    fn saved_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        Popover::new("roadmap-saved")
            .anchor(Anchor::TopRight)
            .open(self.saved_open)
            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                this.saved_open = *open;
                cx.notify();
            }))
            .trigger(icon_button("roadmap-saved-button", "history", "Earlier roadmaps"))
            .content(move |_, _, cx| {
                let view = this.read(cx);
                let rows = view.saved.iter().enumerate().rev().map(|(i, s)| {
                    let this = this.clone();
                    Row::new(("roadmap-saved", i), s.title.clone())
                        .icon("route")
                        .selected(view.shown == Some(i))
                        .on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| {
                                this.saved_open = false;
                                this.show(Some(i), cx);
                            });
                        })
                });
                list("roadmap-saved-list", rows.collect())
            })
    }

    fn bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let working = self.job.is_some();
        let has_map = !self.canvas.read(cx).is_empty();
        let modes = [
            (Mode::Book, "Whole book", "book-open"),
            (Mode::Chapter, "Chapter", "bookmark"),
            (Mode::Ask, "Ask", "message-circle"),
        ];
        let canvas = |f: fn(&mut Canvas, &mut Context<Canvas>)| {
            let canvas = self.canvas.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| canvas.update(cx, f)
        };
        let source = self.shown.and_then(|i| self.saved.get(i)).map(|s| s.mermaid.clone()).filter(|_| !working);
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_1()
            .min_h(px(44.0))
            .px_2()
            .py_1()
            .bg(p.panel)
            .border_b_1()
            .border_color(p.border)
            .children(modes.into_iter().filter(|(m, ..)| *m != Mode::Chapter || !self.chapters.is_empty()).map(
                |(mode, label, symbol)| {
                    chip(label, label)
                        .icon(icon(symbol))
                        .selected(self.mode == mode)
                        .on_click(cx.listener(move |this, _, window, cx| this.choose(mode, window, cx)))
                },
            ))
            .child(div().w_1())
            .when(self.mode == Mode::Chapter, |s| s.child(self.chapter_menu(cx)))
            .child(div().flex_1().min_w(px(if self.mode == Mode::Ask { 180.0 } else { 0.0 })).when(
                self.mode == Mode::Ask,
                |s| s.child(Input::new(&self.question).with_size(Scale::Small).aria_label("What to draw")),
            ))
            .child(if working {
                chip("roadmap-stop", "Stop")
                    .icon(icon("square"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(RoadmapEvent::Stop)))
            } else {
                primary("roadmap-generate", "Generate")
                    .small()
                    .icon(icon("wand-sparkles"))
                    .disabled(self.scope(cx).is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.generate(cx)))
            })
            .when(has_map, |s| {
                s.child(div().w_1())
                    .child(icon_button("roadmap-out", "minus", "Smaller").on_click(canvas(|c, cx| c.zoom_by(0.8, cx))))
                    .child(icon_button("roadmap-in", "plus", "Larger").on_click(canvas(|c, cx| c.zoom_by(1.25, cx))))
                    .child(icon_button("roadmap-fit", "scan", "See all of it").on_click(canvas(Canvas::fit)))
            })
            .when_some(source, |s, source| {
                s.child(icon_button("roadmap-copy", "copy", "Copy as Mermaid").on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(source.clone()));
                }))
            })
            .when(self.saved.len() > 1 && !working, |s| s.child(self.saved_menu(cx)))
    }

    /// What there is instead of a map.
    fn blank(&self) -> AnyElement {
        match &self.job {
            Some(job) => Loader::new("roadmap-loading", job.now.clone()).motion(self.motion).into_any_element(),
            None => EmptyState::new(
                "Draw a roadmap",
                "See what to learn first and where it leads. Choose the whole book or a chapter, or ask for the map \
                 you want.",
            )
            .into_any_element(),
        }
    }

    /// The small print over the bottom of the map.
    fn status(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let p = cx.palette();
        let shown = self.shown.and_then(|i| self.saved.get(i));
        let (text, color) = match (&self.trouble, &self.job, shown) {
            (Some(why), ..) => (why.clone(), p.danger),
            (_, Some(job), _) => (SharedString::from(format!("{} · {}…", shorten(&job.title, 60), job.now)), p.muted),
            (_, _, Some(s)) => (SharedString::from(format!("{} · {}", shorten(&s.title, 60), s.note)), p.muted),
            _ => return None,
        };
        let line = card(cx).id("roadmap-status").test_support().role(Role::Status).aria_label(text.clone());
        Some(
            div().absolute().bottom_2().left_2().right_2().flex().child(
                line.max_w_full().px_2().py_1().text_size(p.small()).text_color(color).child(text),
            ),
        )
    }
}

fn shorten(text: &str, most: usize) -> String {
    let short: String = text.chars().take(most).collect();
    if short.len() < text.len() { short.trim_end().to_owned() + "…" } else { short }
}

fn list(id: &'static str, rows: Vec<Row>) -> impl IntoElement {
    div().id(id).w(px(330.0)).max_h(px(360.0)).overflow_y_scroll().flex().flex_col().children(rows)
}

impl Render for RoadmapView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.canvas.read(cx).is_empty();
        div().size_full().flex().flex_col().bg(cx.palette().bg).child(self.bar(cx)).child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .map(|s| {
                    if empty {
                        s.flex().items_center().justify_center().p_4().child(self.blank())
                    } else {
                        s.child(self.canvas.clone())
                    }
                })
                .children(self.status(cx)),
        )
    }
}
