//! The frame loop: collect actions, update, run effects, draw.

use std::path::PathBuf;

use eframe::egui;

use crate::{
    action::{Action, Cmd},
    data::Tables,
    runtime::{self, Runtime},
    state::{Settings, State},
    ui::{self, View},
    update::update,
};

pub struct App {
    pub state: State,
    pub runtime: Runtime,
    view: View,
    /// Off in tests, which must not touch the person's own files.
    persist: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, file: Option<PathBuf>) -> Self {
        let (tables, problems) = Tables::load();
        let settings = runtime::load_settings();
        let clock = tables.light.clock.clone();
        let mut app = Self::with(ctx, tables, settings, Some(clock));
        app.persist = true;
        if !problems.is_empty() {
            app.state.notice = Some(problems.join("\n"));
        }
        app.dispatch(Action::ProbeProviders);
        if app.state.settings.backlight {
            app.dispatch(Action::SetBacklight(true));
        }
        if let Some(path) = file {
            // Relative to where the command was typed.
            let path = std::path::absolute(&path).unwrap_or(path);
            app.dispatch(Action::OpenPath(path));
        }
        app
    }

    pub fn with(
        ctx: &egui::Context,
        tables: Tables,
        settings: Settings,
        light: Option<Vec<crate::data::ClockPoint>>,
    ) -> Self {
        ui::style::install_fonts(ctx);
        Self {
            runtime: Runtime::new(ctx, light),
            view: View::default(),
            state: State::new(tables, settings),
            persist: false,
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        self.state.now = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        for effect in update(&mut self.state, action) {
            use crate::action::Effect::{SaveMemory, SaveSettings};
            if self.persist || !matches!(effect, SaveMemory | SaveSettings) {
                self.runtime.run(&mut self.state, effect);
            }
        }
    }

    fn shortcuts(&self, ctx: &egui::Context, out: &mut Vec<Action>) {
        let typing = ctx.egui_wants_keyboard_input();
        ctx.input_mut(|i| {
            // egui turns the copy key into its own event.
            if !typing && i.events.iter().any(|e| matches!(e, egui::Event::Copy)) {
                out.push(Action::Cmd(Cmd::Copy));
            }
            let keys = self.state.tables.keys.iter().map(|(k, c)| (k.as_str(), Action::Cmd(*c)));
            let assists = self.state.tables.assists.row.iter().filter(|a| !a.key.is_empty());
            let assists = assists.map(|a| (a.key.as_str(), Action::Assist(a.id.clone())));
            for (text, action) in keys.chain(assists) {
                let Some(shortcut) = parse_shortcut(text) else { continue };
                // Bare keys belong to the text box while someone is typing.
                let bare = shortcut.modifiers.is_none() && shortcut.logical_key != egui::Key::F11;
                if (!typing || !bare) && i.consume_shortcut(&shortcut) {
                    out.push(action);
                }
            }
        });
    }

    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        while let Ok(action) = self.runtime.rx.try_recv() {
            self.dispatch(action);
        }
        while let Ok((key, shot, image)) = self.runtime.shots.try_recv() {
            self.view.reader.receive(&ctx, &key, shot, image);
        }

        let mut out = Vec::new();
        self.shortcuts(&ctx, &mut out);
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.iter().next().map(|f| f.path().to_path_buf())) {
            out.push(Action::OpenPath(path));
        }
        for action in out.drain(..) {
            self.dispatch(action);
        }

        self.view.focus_composer |= std::mem::take(&mut self.runtime.focus_composer);
        self.view.focus_search |= std::mem::take(&mut self.runtime.focus_search);
        ui::draw(ui, &mut self.state, &mut self.view, &self.runtime.engine, &mut out);
        let acted = !out.is_empty();
        for action in out {
            self.dispatch(action);
        }
        if acted {
            ctx.request_repaint();
        }
    }
}

/// "ctrl+shift+j" as egui understands it.
pub fn parse_shortcut(text: &str) -> Option<egui::KeyboardShortcut> {
    let mut modifiers = egui::Modifiers::NONE;
    // "ctrl++" means the plus key, so split off the key first.
    let (mods, key) = match text.strip_suffix("++") {
        Some(m) => (m, "+"),
        None => text.rsplit_once('+').unwrap_or(("", text)),
    };
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        modifiers = modifiers
            | match m {
                "ctrl" => egui::Modifiers::COMMAND,
                "shift" => egui::Modifiers::SHIFT,
                "alt" => egui::Modifiers::ALT,
                _ => return None,
            };
    }
    let key = egui::Key::ALL
        .iter()
        .copied()
        .find(|k| k.name().eq_ignore_ascii_case(key) || k.symbol_or_name().eq_ignore_ascii_case(key))
        .or_else(|| egui::Key::from_name(key))
        .or(match key {
            "arrowright" => Some(egui::Key::ArrowRight),
            "arrowleft" => Some(egui::Key::ArrowLeft),
            "arrowup" => Some(egui::Key::ArrowUp),
            "arrowdown" => Some(egui::Key::ArrowDown),
            _ => None,
        })?;
    Some(egui::KeyboardShortcut::new(modifiers, key))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.persist {
            runtime::save_memory(&self.state);
            runtime::save_settings(&self.state.settings);
        }
        // Leave the screen as we found it.
        if let Some(before) = self.state.light.backlight_before {
            let _ = crate::light::set_backlight(before);
        }
    }
}
