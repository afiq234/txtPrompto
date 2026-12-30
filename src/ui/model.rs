//! The one place where state, `update` and `Runtime` meet the toolkit.
//!
//! Views hold an `Entity<AppModel>`, read its state and dispatch actions.
//! They do not know about each other.

use std::{
    path::PathBuf,
    time::{Duration, Instant, UNIX_EPOCH},
};

use gpui_kit::*;

use crate::{
    action::{Action, Effect, HostRequest},
    color::Picture,
    data::Tables,
    doc::engine::{Shot, ToEngine},
    runtime::{self, Runtime},
    state::{Phase, Settings, State},
    update::update,
};

pub struct AppModel {
    pub state: State,
    runtime: Runtime,
    /// Off in tests, which must not touch the person's own files.
    persist: bool,
    /// Settings change many times a second while a slider moves.
    saving: Option<Task<()>>,
    /// Puts the popup about a new version away. A later popup starts it anew.
    nudging: Option<Task<()>>,
    probed: Option<Instant>,
}

/// How long the popup about a new version stays.
const NUDGE: Duration = Duration::from_secs(60);

/// What views hear about beside a change of state.
pub enum ModelEvent {
    /// Something only the window can do.
    Host(HostRequest),
    /// A page picture is ready, for the book with this key.
    Shot(String, Shot, Picture),
    /// The front of a book, asked for with [`AppModel::want_covers`].
    Cover(PathBuf, Picture),
}

impl EventEmitter<ModelEvent> for AppModel {}

impl AppModel {
    pub fn new(tables: Tables, settings: Settings, runtime: Runtime, persist: bool) -> Self {
        Self { state: State::new(tables, settings), runtime, persist, saving: None, nudging: None, probed: None }
    }

    pub fn dispatch(&mut self, action: Action, cx: &mut Context<Self>) {
        self.state.now = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        for effect in update(&mut self.state, action) {
            match effect {
                Effect::SaveSettings | Effect::SaveMemory if !self.persist => {}
                Effect::SaveSettings => {
                    self.saving = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(400)).await;
                        this.update(cx, |this, _| runtime::save_settings(&this.state.settings)).ok();
                    }));
                }
                Effect::NudgeTimeout => {
                    self.nudging = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(NUDGE).await;
                        this.update(cx, |this, cx| this.dispatch(Action::DismissNudge, cx)).ok();
                    }));
                }
                effect => {
                    if let Some(request) = self.runtime.run(&mut self.state, effect) {
                        cx.emit(ModelEvent::Host(request));
                    }
                }
            }
        }
        cx.notify();
    }

    /// Whether anything may be written to the person's own files.
    pub fn persists(&self) -> bool {
        self.persist
    }

    /// Keep this copy up to date, if an installer put it here.
    pub fn watch_updates(&mut self) {
        if self.runtime.watch_updates() {
            self.state.upgrade.phase = Phase::Idle;
        }
    }

    /// Take in whatever other threads have sent.
    pub fn pump(&mut self, cx: &mut Context<Self>) {
        while let Ok(action) = self.runtime.rx.try_recv() {
            self.dispatch(action, cx);
        }
        while let Ok((key, shot, picture)) = self.runtime.shots.try_recv() {
            cx.emit(ModelEvent::Shot(key, shot, picture));
        }
        while let Ok((path, picture)) = self.runtime.covers.try_recv() {
            cx.emit(ModelEvent::Cover(path, picture));
        }
    }

    /// The page pictures the reader needs now, most urgent first.
    pub fn want(&self, shots: Vec<Shot>) {
        self.runtime.engine.send(ToEngine::Want(shots));
    }

    pub fn want_covers(&self, books: Vec<PathBuf>) {
        self.runtime.engine.send(ToEngine::Covers(books));
    }

    /// Ask every provider whether it is ready, unless that was just done.
    pub fn probe(&mut self, cx: &mut Context<Self>) {
        if self.probed.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            self.probed = Some(Instant::now());
            self.dispatch(Action::ProbeProviders, cx);
        }
    }

    pub fn on_exit(&mut self) {
        self.runtime.finish();
        if self.persist {
            runtime::save_memory(&self.state);
            runtime::save_settings(&self.state.settings);
        }
        // Leave the screen as we found it.
        if let Some(before) = self.state.light.backlight_before.take() {
            let _ = crate::light::set_backlight(before);
        }
        // Last: the new version may open before this one is gone.
        self.runtime.upgrade(&self.state);
    }
}

/// Dispatch from anywhere that has the model.
pub fn act(model: &Entity<AppModel>, action: Action, cx: &mut App) {
    model.update(cx, |m, cx| m.dispatch(action, cx));
}

/// A click handler that dispatches one action.
pub fn on_click(
    model: &Entity<AppModel>,
    action: impl Fn() -> Action + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let model = model.clone();
    move |_, _, cx| act(&model, action(), cx)
}
