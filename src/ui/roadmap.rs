//! The roadmap tab. This is the only file that knows both the app and the
//! crate `promto-roadmap`, which does the actual work: it hands over the
//! book's text, lends it the chosen model, and keeps the finished maps.
//!
//! A job here is not part of `State`. Nothing else in the app depends on one,
//! so if a roadmap goes wrong, reading and the assistant carry on.

use std::path::PathBuf;

use futures::{StreamExt, channel::mpsc::unbounded};
use gpui_kit::{prelude::*, *};
use promto_kit::{ActivePalette, icon, icon_button};
use promto_roadmap::{
    brief::{self, Drawn, Page, Progress, Scope, Source},
    view::{RoadmapEvent, RoadmapView, Saved},
};
use serde::{Deserialize, Serialize};

use super::{
    model::{AppModel, act},
    style::motion,
};
use crate::{
    action::Action,
    ai::{self, Cancel, Request, Turn},
    data,
    doc::Kind,
    runtime::{read_json, write_json},
    state::{Face, OpenBook},
};

pub struct RoadmapTab {
    model: Entity<AppModel>,
    view: Entity<RoadmapView>,
    /// There is a tab, and it is the one in front.
    open: bool,
    front: bool,
    /// The book it is about, and where the reader was in it.
    book: Option<String>,
    place: Option<(usize, Face)>,
    /// Dropping the task stops listening; the flag stops the model.
    job: Option<(Cancel, Task<()>)>,
    _subscriptions: [Subscription; 2],
}

enum Report {
    Progress(Progress),
    Done(Result<Drawn, String>),
}

/// A finished map in its file.
#[derive(Serialize, Deserialize)]
struct Kept {
    title: String,
    mermaid: String,
    note: String,
}

impl RoadmapTab {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = cx.new(|cx| RoadmapView::new(window, cx));
        let subscriptions = [cx.observe(&model, Self::follow), cx.subscribe(&view, Self::asked)];
        Self {
            model,
            view,
            open: false,
            front: false,
            book: None,
            place: None,
            job: None,
            _subscriptions: subscriptions,
        }
    }

    /// The tab, if it is the one to show.
    pub fn in_front(&self) -> Option<Entity<RoadmapView>> {
        (self.open && self.front).then(|| self.view.clone())
    }

    /// Open it, or change between it and the book.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        let s = &self.model.read(cx).state;
        let Some(b) = &s.book else { return };
        let (page, how) = (b.page, motion(s.settings.loading));
        self.front = !(self.open && self.front);
        self.open = true;
        if self.book.as_ref() != Some(&b.info.key) {
            let key = b.info.key.clone();
            let outline: Vec<_> = b.info.outline.iter().map(|o| (o.title.clone(), o.depth, o.page)).collect();
            let chapters = brief::chapters(&outline, b.info.len());
            let kept: Vec<Kept> = self.file(&key, cx).and_then(|f| read_json(&f)).unwrap_or_default();
            let kept = kept.into_iter().map(|k| Saved { title: k.title, mermaid: k.mermaid, note: k.note }).collect();
            self.book = Some(key);
            self.view.update(cx, |v, cx| v.open(chapters, kept, cx));
        }
        self.view.update(cx, |v, cx| {
            v.set_motion(how, cx);
            v.set_page(page, cx);
        });
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.stop(cx);
        (self.open, self.front) = (false, false);
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some((cancel, _)) = self.job.take() {
            cancel.set();
            self.view.update(cx, |v, cx| v.fail("Stopped", cx));
        }
    }

    fn follow(&mut self, model: Entity<AppModel>, cx: &mut Context<Self>) {
        let book = model.read(cx).state.book.as_ref();
        let (key, place) = (book.map(|b| b.info.key.clone()), book.map(|b| (b.page, b.face)));
        if self.book.is_some() && key != self.book {
            self.close(cx);
            self.book = None;
        } else if self.front && place != self.place {
            // Something led to another page, so that is what to look at.
            self.front = false;
            cx.notify();
        }
        self.place = place;
    }

    fn asked(&mut self, _: Entity<RoadmapView>, event: &RoadmapEvent, cx: &mut Context<Self>) {
        match event {
            RoadmapEvent::Generate(scope) => self.generate(scope.clone(), cx),
            RoadmapEvent::Stop => self.stop(cx),
            RoadmapEvent::OpenPage(page) => {
                self.front = false;
                act(&self.model, Action::GoTo(page - 1), cx);
                cx.notify();
            }
            RoadmapEvent::Changed => self.keep(cx),
        }
    }

    fn generate(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.stop(cx);
        let s = &self.model.read(cx).state;
        let Some(b) = &s.book else { return };
        let source = match source(b) {
            Ok(source) => source,
            Err(why) => return self.view.update(cx, |v, cx| v.fail(why, cx)),
        };
        let (provider, model) = (s.provider().clone(), s.model());
        let cancel = Cancel::default();
        let (tx, mut rx) = unbounded();
        self.view.update(cx, |v, cx| v.begin(&scope, cx));

        let stopped = cancel.clone();
        std::thread::spawn(move || {
            let mut ask = |prompt: &brief::Prompt, say: &mut dyn FnMut(&str)| {
                if stopped.is_set() {
                    return Err("Stopped".to_owned());
                }
                let request = Request {
                    provider: provider.clone(),
                    model: model.clone(),
                    system: prompt.system.clone(),
                    turns: vec![Turn { from_reader: true, text: prompt.text.clone() }],
                    images: Vec::new(),
                };
                ai::run(&request, &stopped, say)
            };
            // Nobody listens any more once the reader has stopped it.
            let mut tell = |p| drop(tx.unbounded_send(Report::Progress(p)));
            let made = brief::draw(&source, &scope, provider.context_chars, &mut ask, &mut tell);
            let made = made.map(|d| Drawn { note: format!("{} · {}", d.note, provider.name), ..d });
            drop(tx.unbounded_send(Report::Done(made)));
        });
        let task = cx.spawn(async move |this, cx| {
            while let Some(mut report) = rx.next().await {
                // Words can come faster than they can be drawn. Only the
                // newest matters, as each holds everything before it.
                while let Ok(newer) = rx.try_recv() {
                    report = newer;
                }
                let told = this.update(cx, |this, cx| match report {
                    Report::Progress(p) => this.view.update(cx, |v, cx| v.progress(p, cx)),
                    Report::Done(result) => {
                        this.job = None;
                        this.view.update(cx, |v, cx| v.finish(result, cx));
                    }
                });
                if told.is_err() {
                    return;
                }
            }
        });
        self.job = Some((cancel, task));
    }

    fn file(&self, key: &str, cx: &App) -> Option<PathBuf> {
        let dir = data::data_dir().filter(|_| self.model.read(cx).persists())?;
        Some(dir.join("roadmaps").join(format!("{key}.json")))
    }

    fn keep(&self, cx: &App) {
        if let Some(file) = self.book.as_ref().and_then(|key| self.file(key, cx)) {
            let kept = self.view.read(cx).saved().iter().cloned();
            let kept = kept.map(|s| Kept { title: s.title, mermaid: s.mermaid, note: s.note });
            write_json(&file, &kept.collect::<Vec<_>>());
        }
    }
}

/// The book as the crate wants it, or why it has to wait.
fn source(b: &OpenBook) -> Result<Source, String> {
    // A PDF is read page by page after it opens. A picture never has text.
    let unread = b.texts.iter().filter(|t| t.is_none()).count();
    if unread > 0 && b.info.len() > 1 {
        let done = b.info.len() - unread;
        return Err(format!("Still reading the book, {done} of {} pages. Try again in a moment.", b.info.len()));
    }
    let text = |page: usize| match b.info.kind {
        Kind::Flow => b.info.flow.get(page).map(|f| f.chars.iter().collect()),
        Kind::Paged => b.best_text(page),
    };
    let outline: Vec<_> = b.info.outline.iter().map(|o| (o.title.clone(), o.depth, o.page)).collect();
    Ok(Source {
        title: b.info.title.clone(),
        pages: (0..b.info.len()).map(|i| Page { number: i + 1, text: text(i).unwrap_or_default() }).collect(),
        chapters: brief::chapters(&outline, b.info.len()),
    })
}

/// The tabs over the page. None until there is something to choose between.
impl Render for RoadmapTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        if !self.open {
            return div();
        }
        let title = self.model.read(cx).state.book.as_ref().map_or(String::new(), |b| b.info.title.clone());
        let working = self.view.read(cx).is_working();
        let tab = |id: &'static str, name: &'static str, symbol: &str, label: String, on: bool| {
            let hover = p.hover();
            div()
                .id(id)
                .test_support()
                .role(Role::Tab)
                .aria_label(name)
                .aria_selected(on)
                .flex()
                .items_center()
                .gap_2()
                .h_full()
                .min_w_0()
                .max_w(px(260.0))
                .px_3()
                .border_r_1()
                .border_color(p.border)
                .text_size(p.small())
                .cursor_pointer()
                .map(|s| if on { s.bg(p.bg) } else { s.text_color(p.muted).hover(move |s| s.bg(hover)) })
                .child(icon(symbol).size(px(13.0)).flex_none().when(on, |i| i.text_color(p.accent)))
                .child(div().min_w_0().truncate().child(label))
        };
        let name = if working { "Roadmap…" } else { "Roadmap" };
        div()
            .flex()
            .flex_none()
            .h(px(32.0))
            .bg(p.panel)
            .border_b_1()
            .border_color(p.border)
            .child(tab("tab-book", "Book tab", "book-open", title, !self.front).on_click(cx.listener(|this, _, _, cx| {
                this.front = false;
                cx.notify();
            })))
            .child(
                tab("tab-roadmap", "Roadmap tab", "route", name.into(), self.front)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.front = true;
                        cx.notify();
                    }))
                    .child(icon_button("close-roadmap", "x", "Close the roadmap").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            this.close(cx);
                        },
                    ))),
            )
    }
}
