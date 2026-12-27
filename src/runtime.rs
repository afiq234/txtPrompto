//! Carries out effects: files, threads, dialogs and models. Results come back
//! as actions.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
};

use eframe::egui;
use serde::{Serialize, de::DeserializeOwned};

use crate::{
    action::{Action, Effect},
    ai::{self, AiEvent, Cancel, Request},
    data,
    doc::{
        self,
        engine::{Engine, FromEngine, Shot, ToEngine},
    },
    light,
    state::{BookMemory, Settings, State},
};

/// A sender that also wakes the window.
#[derive(Clone)]
pub struct Bus {
    tx: Sender<Action>,
    ctx: egui::Context,
}

impl Bus {
    pub fn send(&self, action: Action) -> bool {
        let ok = self.tx.send(action).is_ok();
        self.ctx.request_repaint();
        ok
    }
}

pub struct Runtime {
    bus: Bus,
    pub rx: Receiver<Action>,
    /// Finished page pictures, kept apart from actions because they are big
    /// and belong to the view, not the state.
    pub shots: Receiver<(String, Shot, egui::ColorImage)>,
    pub engine: Engine,
    running: HashMap<u64, Cancel>,
    pub focus_composer: bool,
    pub focus_search: bool,
}

impl Runtime {
    pub fn new(ctx: &egui::Context, watch_light: Option<Vec<data::ClockPoint>>) -> Self {
        let (tx, rx) = channel();
        let bus = Bus { tx, ctx: ctx.clone() };
        let (shot_tx, shots) = channel();
        let out = bus.clone();
        let engine = Engine::start(move |msg| match msg {
            FromEngine::Opened(path, result) => {
                let result = result.map(|book| {
                    let memory = memory_file(&book.key).and_then(|f| read_json(&f)).unwrap_or_default();
                    (book, memory)
                });
                out.send(Action::Opened(path, result));
            }
            FromEngine::Text(key, page, text) => {
                out.send(Action::PageText(key, page, text));
            }
            FromEngine::Shot(key, shot, img) => {
                let _ = shot_tx.send((key, shot, img));
                out.ctx.request_repaint();
            }
        });
        if let Some(clock) = watch_light {
            let out = bus.clone();
            std::thread::spawn(move || light::watch(clock, |r| out.send(Action::Light(r))));
        }
        Self { bus, rx, shots, engine, running: HashMap::new(), focus_composer: false, focus_search: false }
    }

    pub fn run(&mut self, state: &mut State, effect: Effect) {
        match effect {
            Effect::PickFile => {
                let bus = self.bus.clone();
                std::thread::spawn(move || {
                    let picked = rfd::FileDialog::new()
                        .set_title("Open a book or document")
                        .add_filter("Books and documents", doc::EXTENSIONS)
                        .add_filter("All files", &["*"])
                        .pick_file();
                    if let Some(path) = picked {
                        bus.send(Action::OpenPath(path));
                    }
                });
            }
            Effect::Load(path) => self.engine.send(ToEngine::Open(path)),
            Effect::CloseBook => {
                state.book = None;
                state.chat = Default::default();
                self.engine.send(ToEngine::Close);
            }
            Effect::Ask { job, request, page_image } => {
                let bus = self.bus.clone();
                self.start(job, request, page_image, move |event| {
                    bus.send(Action::Ai(job, event));
                });
            }
            Effect::Transcribe { job, page, request } => {
                let bus = self.bus.clone();
                let mut text = String::new();
                self.start(job, request, Some(page), move |event| match event {
                    AiEvent::Text(t) => text += &t,
                    AiEvent::Done => {
                        bus.send(Action::Transcript(job, page, Ok(unfence(&text).to_owned())));
                    }
                    AiEvent::Failed(e) => {
                        bus.send(Action::Transcript(job, page, Err(e)));
                    }
                });
            }
            Effect::Cancel(job) => {
                if let Some(c) = self.running.remove(&job) {
                    c.set();
                }
            }
            Effect::ProbeProviders => {
                for p in state.tables.providers.clone() {
                    let bus = self.bus.clone();
                    std::thread::spawn(move || {
                        let status = ai::probe(&p);
                        bus.send(Action::ProviderStatus(p.id, status));
                    });
                }
            }
            Effect::Copy(text) => self.bus.ctx.copy_text(text),
            Effect::Export { name, text } => {
                let bus = self.bus.clone();
                std::thread::spawn(move || {
                    let dialog = rfd::FileDialog::new()
                        .set_title("Export text")
                        .set_file_name(name)
                        .add_filter("Markdown", &["md"])
                        .add_filter("Plain text", &["txt"]);
                    if let Some(path) = dialog.save_file() {
                        bus.send(Action::Notice(match std::fs::write(&path, text) {
                            Ok(()) => format!("Saved {}", path.display()),
                            Err(e) => format!("Could not save {}: {e}", path.display()),
                        }));
                    }
                });
            }
            Effect::SaveSettings => save_settings(&state.settings),
            Effect::SaveMemory => save_memory(state),
            Effect::ReadBacklight => {
                let bus = self.bus.clone();
                std::thread::spawn(move || bus.send(Action::BacklightWas(light::backlight())));
            }
            Effect::SetBacklight(level) => {
                let bus = self.bus.clone();
                std::thread::spawn(move || {
                    if let Err(e) = light::set_backlight(level) {
                        bus.send(Action::Notice(e));
                    }
                });
            }
            Effect::FocusComposer => self.focus_composer = true,
            Effect::FocusSearch => self.focus_search = true,
            Effect::Fullscreen(on) => {
                self.bus.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
            }
        }
    }

    fn start(
        &mut self,
        job: u64,
        mut request: Request,
        page: Option<usize>,
        mut event: impl FnMut(AiEvent) + Send + 'static,
    ) {
        let cancel = Cancel::default();
        self.running.retain(|_, c| !c.is_set());
        self.running.insert(job, cancel.clone());
        let engine = self.engine.sender();
        std::thread::spawn(move || {
            if let Some(page) = page {
                let (tx, rx) = channel();
                let _ = engine.send(ToEngine::Picture(page, tx));
                match rx.recv().unwrap_or_else(|_| Err("The book was closed".into())) {
                    Ok(jpeg) => request.images.push(jpeg),
                    Err(e) => return event(AiEvent::Failed(e)),
                }
            }
            let result = ai::run(&request, &cancel, &mut |t| event(AiEvent::Text(t.to_owned())));
            event(match result {
                Ok(()) => AiEvent::Done,
                Err(e) => AiEvent::Failed(e),
            });
        });
    }
}

/// Models sometimes wrap a whole transcription in a code fence.
pub fn unfence(text: &str) -> &str {
    let t = text.trim();
    let inner = t.strip_prefix("```markdown").or_else(|| t.strip_prefix("```md")).or_else(|| t.strip_prefix("```\n"));
    match inner.and_then(|i| i.strip_suffix("```")) {
        Some(i) if !i.contains("```") => i.trim(),
        _ => t,
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Write beside the target and rename, so a crash cannot leave half a file.
fn write_json<T: Serialize>(path: &Path, value: &T) {
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        let part = path.with_extension("part");
        std::fs::write(&part, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(part, path)
    };
    if let Err(e) = write() {
        eprintln!("txtpromto: could not save {}: {e}", path.display());
    }
}

fn memory_file(key: &str) -> Option<PathBuf> {
    data::data_dir().map(|d| d.join("books").join(format!("{key}.json")))
}

pub fn save_memory(state: &State) {
    if let Some(b) = &state.book
        && let Some(path) = memory_file(&b.info.key)
    {
        write_json::<BookMemory>(&path, &b.memory(&state.chat));
    }
}

pub fn save_settings(settings: &Settings) {
    if let Some(d) = data::data_dir() {
        write_json(&d.join("settings.json"), settings);
    }
}

pub fn load_settings() -> Settings {
    data::data_dir().and_then(|d| read_json(&d.join("settings.json"))).unwrap_or_default()
}
