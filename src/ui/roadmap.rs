//! Where the app and roadmaps meet. This is the only file that knows both the app and the
//! crate `promto-roadmap`, which does the actual work: it hands over the
//! book's text, lends it the chosen model, and keeps the finished maps.
//!
//! A job here is not part of `State`. Nothing else in the app depends on one,
//! so if a roadmap goes wrong, reading and the assistant carry on.

use std::path::PathBuf;

use futures::{StreamExt, channel::mpsc::unbounded};
use gpui_kit::*;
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
    state::OpenBook,
};

pub struct Roadmap {
    model: Entity<AppModel>,
    view: Entity<RoadmapView>,
    /// The book it is about.
    book: Option<String>,
    /// Dropping the task stops listening; the flag stops the model.
    job: Option<(Cancel, Task<()>)>,
    _subscriptions: [Subscription; 2],
}

/// What whoever shows the roadmap has to know.
pub enum RoadmapNews {
    /// A topic led to a page of the book.
    WentToPage,
    /// Its book was closed.
    Gone,
}

impl EventEmitter<RoadmapNews> for Roadmap {}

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

impl Roadmap {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = cx.new(|cx| RoadmapView::new(window, cx));
        let subscriptions = [cx.observe(&model, Self::follow), cx.subscribe(&view, Self::asked)];
        Self {
            model,
            view,
            book: None,
            job: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn view(&self) -> Entity<RoadmapView> {
        self.view.clone()
    }

    pub fn is_working(&self, cx: &App) -> bool {
        self.view.read(cx).is_working()
    }

    /// Get ready to be shown for the open book. False if there is none.
    pub fn prepare(&mut self, cx: &mut Context<Self>) -> bool {
        let s = &self.model.read(cx).state;
        let Some(b) = &s.book else { return false };
        let (page, how) = (b.page, motion(s.settings.loading));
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
        true
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some((cancel, _)) = self.job.take() {
            cancel.set();
            self.view.update(cx, |v, cx| v.fail("Stopped", cx));
        }
    }

    fn follow(&mut self, model: Entity<AppModel>, cx: &mut Context<Self>) {
        let key = model.read(cx).state.book.as_ref().map(|b| &b.info.key);
        if self.book.is_some() && key != self.book.as_ref() {
            self.stop(cx);
            self.book = None;
            cx.emit(RoadmapNews::Gone);
        }
    }

    fn asked(&mut self, _: Entity<RoadmapView>, event: &RoadmapEvent, cx: &mut Context<Self>) {
        match event {
            RoadmapEvent::Generate(scope) => self.generate(scope.clone(), cx),
            RoadmapEvent::Stop => self.stop(cx),
            RoadmapEvent::OpenPage(page) => {
                act(&self.model, Action::GoTo(page - 1), cx);
                cx.emit(RoadmapNews::WentToPage);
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
        let (provider, model, effort) = (s.provider().clone(), s.model(), s.effort());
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
                    effort: effort.clone(),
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
