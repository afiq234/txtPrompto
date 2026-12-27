//! The whole application as plain data.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use crate::{
    ai::Status,
    data::Tables,
    doc::{Book, FlowPage, Kind, PageText, flow},
    light::LightState,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    Width,
    Page,
    Fixed(f32),
}

/// Which face of the book is showing: its own pages, or clean text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Pages,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Contents,
    Search,
}

/// A place in the text: page, then character within it.
pub type Spot = (usize, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub from: Spot,
    pub to: Spot,
    /// The pointer is up, so tools may appear beside it.
    pub done: bool,
}

impl Selection {
    pub fn ordered(&self) -> (Spot, Spot) {
        if self.from <= self.to { (self.from, self.to) } else { (self.to, self.from) }
    }

    /// The selected characters of one page, as a half-open range.
    pub fn on_page(&self, page: usize, len: usize) -> Option<std::ops::Range<usize>> {
        let (a, b) = self.ordered();
        if page < a.0 || page > b.0 {
            return None;
        }
        let start = if page == a.0 { a.1 } else { 0 };
        let end = if page == b.0 { b.1 } else { len };
        let range = start.min(len)..end.min(len);
        (!range.is_empty()).then_some(range)
    }
}

pub struct OpenBook {
    pub info: Book,
    pub texts: Vec<Option<Arc<PageText>>>,
    /// Text-face pages, laid out as blocks, made when first shown.
    pub flow: HashMap<usize, Arc<FlowPage>>,
    pub page: usize,
    /// A page the view should scroll to. The view takes it.
    pub jump: Option<usize>,
    pub zoom: Zoom,
    /// Points per page unit on screen, as last drawn.
    pub scale: f32,
    pub face: Face,
    pub selection: Option<Selection>,
    pub transcripts: BTreeMap<usize, Transcript>,
}

impl OpenBook {
    pub fn is_flowing(&self) -> bool {
        self.info.kind == Kind::Flow || self.face == Face::Text
    }

    pub fn flow_page(&mut self, page: usize) -> Option<Arc<FlowPage>> {
        if self.info.kind == Kind::Flow {
            return self.info.flow.get(page).cloned();
        }
        if !self.flow.contains_key(&page) {
            let made = match self.transcripts.get(&page) {
                Some(t) => flow::from_markdown(&t.text),
                None => {
                    let text = self.texts.get(page)?.as_ref()?;
                    if text.is_scan() {
                        return None;
                    }
                    flow::from_markdown(&text.to_markdown())
                }
            };
            self.flow.insert(page, Arc::new(made));
        }
        self.flow.get(&page).cloned()
    }

    /// The characters behind a selection in the face now showing.
    fn shown_chars(&self, page: usize) -> Option<&[char]> {
        if self.info.kind == Kind::Flow {
            Some(&self.info.flow.get(page)?.chars)
        } else if self.face == Face::Text {
            Some(&self.flow.get(&page)?.chars)
        } else {
            Some(&self.texts.get(page)?.as_ref()?.chars)
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection?;
        let (a, b) = sel.ordered();
        let mut out = String::new();
        for page in a.0..=b.0 {
            let Some(chars) = self.shown_chars(page) else { continue };
            if let Some(range) = sel.on_page(page, chars.len()) {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.extend(&chars[range]);
            }
        }
        let text = crate::doc::unwrap_lines(&out);
        (!text.trim().is_empty()).then(|| text.trim().to_owned())
    }

    /// Best text we hold for a page: a transcription, else the text layer.
    pub fn best_text(&self, page: usize) -> Option<String> {
        if let Some(t) = self.transcripts.get(&page) {
            return Some(t.text.clone());
        }
        let text = self.texts.get(page)?.as_ref()?;
        (!text.is_scan()).then(|| text.to_markdown())
    }

    pub fn memory(&self, chat: &Chat) -> BookMemory {
        BookMemory {
            page: self.page,
            transcripts: self.transcripts.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
            messages: chat.messages.clone(),
            locked: chat.locked,
            updated: chat.updated,
            past: chat.past.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transcript {
    pub text: String,
    /// Who read it, for the reader to judge.
    pub by: String,
}

/// What txtPromto remembers about a book between visits.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BookMemory {
    pub page: usize,
    pub transcripts: BTreeMap<String, Transcript>,
    /// The session that was open, then its lock and time.
    pub messages: Vec<Message>,
    pub locked: bool,
    pub updated: u64,
    /// The other sessions about this book.
    pub past: Vec<Session>,
}

/// A conversation that is not open now, but can be opened again.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub messages: Vec<Message>,
    /// Kept as it is: no new questions, and it cannot be deleted.
    pub locked: bool,
    /// When it last changed, in seconds since 1970. Zero if unknown.
    pub updated: u64,
}

/// What to call a session in a list: how it began.
pub fn session_title(messages: &[Message]) -> String {
    let Some(m) = messages.first() else { return "New session".into() };
    let text = if m.quote.is_empty() { m.text.clone() } else { format!("{}: {}", m.text, m.quote) };
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Reader,
    Assistant,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    /// What the panel shows.
    pub text: String,
    /// The passage it is about, shown as a quote.
    #[serde(default)]
    pub quote: String,
    /// What the model received, when that is more than `text`.
    #[serde(default)]
    pub sent: String,
    /// Small print: which page or model.
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub error: String,
}

#[derive(Default)]
pub struct Chat {
    pub messages: Vec<Message>,
    pub draft: String,
    pub job: Option<u64>,
    pub locked: bool,
    pub updated: u64,
    /// Sessions left earlier, in the order they were left.
    pub past: Vec<Session>,
}

impl Chat {
    /// Put the open session away and leave an empty one. The draft stays.
    pub fn put_away(&mut self) {
        let messages = std::mem::take(&mut self.messages);
        let locked = std::mem::take(&mut self.locked);
        let updated = std::mem::take(&mut self.updated);
        if !messages.is_empty() {
            self.past.push(Session { messages, locked, updated });
        }
    }
}

#[derive(Default)]
pub struct Queue {
    pub job: Option<u64>,
    pub pages: Vec<usize>,
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    pub title: String,
    pub page: usize,
    pub pages: usize,
}

/// Saved between runs.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub provider: String,
    pub models: BTreeMap<String, String>,
    pub theme: String,
    pub auto_light: bool,
    pub backlight: bool,
    pub dim: f32,
    pub warmth: f32,
    pub font_size: f32,
    pub language: String,
    pub assistant_open: bool,
    pub sidebar_open: bool,
    pub recent: Vec<Recent>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: "claude".into(),
            models: BTreeMap::new(),
            theme: "dusk".into(),
            auto_light: true,
            backlight: false,
            dim: 0.0,
            warmth: 0.0,
            font_size: 18.0,
            language: "English".into(),
            assistant_open: true,
            sidebar_open: false,
            recent: Vec::new(),
        }
    }
}

pub struct Hit {
    pub page: usize,
    pub before: String,
    pub hit: String,
    pub after: String,
}

pub struct State {
    pub tables: Tables,
    pub settings: Settings,
    pub book: Option<OpenBook>,
    pub loading: Option<PathBuf>,
    pub chat: Chat,
    pub queue: Queue,
    pub status: HashMap<String, Status>,
    pub light: LightState,
    pub query: String,
    pub hits: Vec<Hit>,
    pub tab: Tab,
    pub assistant_wide: bool,
    pub focus: bool,
    pub notice: Option<String>,
    pub next_job: u64,
    /// Seconds since 1970, set by the app before each action.
    pub now: u64,
}

impl State {
    pub fn new(tables: Tables, settings: Settings) -> Self {
        Self {
            light: LightState::default(),
            tables,
            settings,
            book: None,
            loading: None,
            chat: Chat::default(),
            queue: Queue::default(),
            status: HashMap::new(),
            query: String::new(),
            hits: Vec::new(),
            tab: Tab::Contents,
            assistant_wide: false,
            focus: false,
            notice: None,
            next_job: 1,
            now: 0,
        }
    }

    pub fn provider(&self) -> &crate::data::Provider {
        self.tables.provider(&self.settings.provider)
    }

    /// The chosen model, or empty to let the provider decide.
    pub fn model(&self) -> String {
        let p = self.provider();
        if let Some(m) = self.settings.models.get(&p.id) {
            return m.clone();
        }
        // HTTP servers need a name; the CLIs have their own default.
        use crate::data::Transport::*;
        match p.transport {
            AnthropicHttp | OpenaiHttp => self.models().first().cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub fn models(&self) -> Vec<String> {
        let p = self.provider();
        match self.status.get(&p.id) {
            Some(s) if !s.models.is_empty() => s.models.clone(),
            _ => p.models.clone(),
        }
    }

    pub fn theme(&self) -> &crate::data::Theme {
        self.tables.theme(&self.settings.theme)
    }
}
