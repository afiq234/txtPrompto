//! The whole application as plain data.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use crate::{
    ai::{Model, Status},
    color::Rgb,
    data::{Provider, Tables, Theme},
    doc::{
        Book, FlowPage, Kind, PageText, bands,
        edit::{Edit, Look, Patch},
        flow,
    },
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

/// Which way a page goes over when it turns like paper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageTurn {
    /// Across, toward the spine, as in a book.
    #[default]
    Sideways,
    /// From the bottom up, as in a pad bound along its top.
    Upward,
}

/// What to show while something takes its time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Loading {
    /// A golden fox running round. Settings from before it say "butterflies".
    #[default]
    #[serde(alias = "butterflies")]
    Fox,
    Spinner,
    /// The same fox, holding still.
    Still,
    /// The fox with an open book, turning page after page.
    Reading,
    /// The fox curling up to sleep, and waking again.
    Sleeping,
}

/// What decides between the light theme and the dark one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Follow the desktop.
    #[default]
    System,
    Light,
    Dark,
    /// Follow the light in the room, by `light.toml`.
    Room,
}

/// Where the app is with its own next version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// No installer put this copy here, so none may replace it.
    #[default]
    Unmanaged,
    Idle,
    Checking,
    Current,
    Downloading { version: String, percent: u8 },
    /// Downloaded and checked. It goes in place when the app closes.
    Ready { version: String, file: PathBuf },
    Installing { version: String, file: PathBuf },
    Failed(String),
}

impl Phase {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading { .. } | Self::Installing { .. })
    }
}

impl std::fmt::Display for Phase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unmanaged => write!(f, "This copy was not put here by an installer, so it does not update itself."),
            Self::Idle => write!(f, "Not checked yet."),
            Self::Checking => write!(f, "Looking for a new version."),
            Self::Current => write!(f, "This is the newest version."),
            Self::Downloading { version, percent } => write!(f, "Downloading version {version}: {percent}%"),
            Self::Ready { version, .. } => write!(f, "Version {version} is ready to install."),
            Self::Installing { version, .. } => write!(f, "Installing version {version}."),
            Self::Failed(why) => write!(f, "{why}"),
        }
    }
}

/// What the popup in the corner says about a version that is ready.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nudge {
    /// The first time this version is ready.
    New,
    /// It was ready before, and still is not in use.
    Forgotten,
}

impl Nudge {
    pub fn text(self) -> &'static str {
        match self {
            Self::New => "Hey, there's a new update",
            Self::Forgotten => "Hey, don't forget to update",
        }
    }
}

#[derive(Default)]
pub struct Upgrade {
    pub phase: Phase,
    /// Shown for a minute, or until someone closes it.
    pub nudge: Option<Nudge>,
    /// Someone wants to hear how the look for a new version ends.
    pub asked: bool,
    /// Open again once the new version is in place.
    pub restart: bool,
    /// What is being looked for is no longer wanted: look again after it.
    pub stale: bool,
}

/// Something shown over everything else until it is dismissed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    Settings,
    CommandPalette,
    Shortcuts,
    /// What changed: this many of the newest notes.
    WhatsNew(usize),
    About,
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

/// What a form will do when it is applied.
#[derive(Clone, Debug, PartialEq)]
pub enum FormFor {
    /// Change these characters of a page.
    Passage { page: usize, range: std::ops::Range<usize> },
    /// Write new text here.
    Spot { page: usize, at: [f32; 2] },
    /// Comment on these places.
    Comment(Vec<Patch>),
}

/// The small window for typing into a PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub what: FormFor,
    pub text: String,
    pub look: Look,
    /// The text as it was, to tell what really changed.
    pub was: String,
    /// How it was set. `None` until the engine has looked.
    pub base: Option<Look>,
}

pub const MARK_COLORS: [[u8; 3]; 5] =
    [[255, 214, 0], [120, 220, 100], [90, 180, 255], [255, 130, 180], [235, 60, 50]];

/// Changes to the open PDF. They live in a copy; the original stays as it is.
#[derive(Default)]
pub struct Editing {
    pub bar: bool,
    pub edits: Vec<Edit>,
    pub undone: Vec<Edit>,
    /// Edits as they were before the ones now being made, if any are.
    pub waiting: Option<(Vec<Edit>, Vec<Edit>)>,
    /// Counts up with every change asked for, and the one now showing.
    pub rev: u64,
    pub shown: u64,
    pub form: Option<Form>,
    /// The next click on a page places new text.
    pub placing: bool,
    pub color: usize,
    pub copy: Option<PathBuf>,
    pub saved: bool,
}

pub struct OpenBook {
    pub info: Book,
    pub edit: Editing,
    pub texts: Vec<Option<Arc<PageText>>>,
    /// Text-face pages, laid out as blocks, made when first shown.
    pub flow: HashMap<usize, Arc<FlowPage>>,
    pub page: usize,
    /// A page the view should scroll to. The view takes it.
    pub jump: Option<usize>,
    pub zoom: Zoom,
    /// Points per page unit on screen, as last drawn.
    pub scale: f32,
    /// The view is wide enough for two pages, as last drawn.
    pub room_for_two: bool,
    pub face: Face,
    pub selection: Option<Selection>,
    pub transcripts: BTreeMap<usize, Transcript>,
    /// Pages marked to come back to.
    pub bookmarks: BTreeSet<usize>,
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
    pub fn shown_chars(&self, page: usize) -> Option<&[char]> {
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

    /// The selected characters if they are on one page, without blank ends.
    pub fn selected_range(&self) -> Option<(usize, std::ops::Range<usize>)> {
        let sel = self.selection?;
        let (a, b) = sel.ordered();
        let chars = &self.texts.get(a.0)?.as_ref()?.chars;
        let mut range = sel.on_page(a.0, chars.len()).filter(|_| a.0 == b.0)?;
        while !range.is_empty() && chars[range.start].is_whitespace() {
            range.start += 1;
        }
        while !range.is_empty() && chars[range.end - 1].is_whitespace() {
            range.end -= 1;
        }
        (!range.is_empty()).then_some((a.0, range))
    }

    /// Where the selection lies, line by line.
    pub fn selected_patches(&self) -> Vec<Patch> {
        let Some(sel) = self.selection else { return Vec::new() };
        let (a, b) = sel.ordered();
        (a.0..=b.0)
            .filter_map(|page| {
                let text = self.texts.get(page)?.as_ref()?;
                let boxes = bands(&text.boxes[sel.on_page(page, text.chars.len())?]);
                (!boxes.is_empty()).then_some((page, boxes))
            })
            .collect()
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
            bookmarks: self.bookmarks.iter().copied().collect(),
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
    /// Pages marked to come back to.
    pub bookmarks: Vec<usize>,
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
    /// The model chosen for each provider, by their ids.
    pub models: BTreeMap<String, String>,
    /// How hard to think, by provider.
    pub efforts: BTreeMap<String, String>,
    /// Starred models, as provider and model.
    pub favorites: Vec<(String, String)>,
    pub mode: Mode,
    pub light_theme: String,
    pub dark_theme: String,
    /// The theme in use now, worked out from the three above.
    pub theme: String,
    pub accent: Option<Rgb>,
    /// Words in the app itself.
    pub text_color: Option<Rgb>,
    /// Words in the book.
    pub book_color: Option<Rgb>,
    /// What lies behind the book. The book itself does not change with it.
    pub background: Option<Rgb>,
    /// Show the book in its own colours, whatever the app looks like.
    pub keep_book_colors: bool,
    pub ui_font: String,
    pub ui_font_size: f32,
    pub book_font: String,
    pub line_height: f32,
    /// Open the last book again at the start.
    pub restore_last: bool,
    /// A book to open once, after an update closed it.
    pub reopen: Option<PathBuf>,
    /// Look for new versions and install them when the app closes.
    pub auto_update: bool,
    /// Follow every merge to `development` instead of the releases.
    pub development_builds: bool,
    /// The version that ran last, to tell when an update came in between.
    pub last_version: String,
    /// How many notes in `CHANGELOG.md` there were then.
    pub notes_seen: usize,
    /// The version the reader was last told is ready, to remind them the next time.
    pub announced: String,
    pub loading: Loading,
    pub backlight: bool,
    pub dim: f32,
    pub warmth: f32,
    pub font_size: f32,
    /// Show drawn pages in pairs, where there is room.
    pub two_pages: bool,
    /// Turn pages like paper instead of changing them at once.
    pub page_flip: bool,
    /// Which way it turns.
    pub page_turn: PageTurn,
    /// How big the bookmark on a page is drawn, 1 being the usual size.
    pub bookmark_size: f32,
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
            efforts: BTreeMap::new(),
            favorites: Vec::new(),
            mode: Mode::System,
            light_theme: "daylight".into(),
            dark_theme: "dusk".into(),
            theme: "daylight".into(),
            accent: None,
            text_color: None,
            book_color: None,
            background: None,
            keep_book_colors: false,
            ui_font: "Arial".into(),
            ui_font_size: 14.0,
            book_font: "Arial".into(),
            line_height: 1.6,
            restore_last: false,
            reopen: None,
            auto_update: true,
            development_builds: crate::upgrade::DEVELOPMENT,
            last_version: String::new(),
            notes_seen: 0,
            announced: String::new(),
            loading: Loading::Fox,
            backlight: false,
            dim: 0.0,
            warmth: 0.0,
            font_size: 18.0,
            two_pages: false,
            page_flip: true,
            page_turn: PageTurn::Sideways,
            bookmark_size: 1.0,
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
    /// The desktop is dark.
    pub system_dark: bool,
    pub query: String,
    pub hits: Vec<Hit>,
    pub tab: Tab,
    pub assistant_wide: bool,
    pub focus: bool,
    pub dialog: Option<Dialog>,
    pub notice: Option<String>,
    pub upgrade: Upgrade,
    pub next_job: u64,
    /// Seconds since 1970, set by the app before each action.
    pub now: u64,
}

impl State {
    pub fn new(tables: Tables, settings: Settings) -> Self {
        Self {
            light: LightState::default(),
            system_dark: false,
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
            dialog: None,
            notice: None,
            upgrade: Upgrade::default(),
            next_job: 1,
            now: 0,
        }
    }

    /// How many pages one step forward or back passes over.
    fn step(&self) -> usize {
        let two = self.book.as_ref().is_some_and(|b| b.room_for_two && !b.is_flowing());
        if two && self.settings.two_pages { 2 } else { 1 }
    }

    /// The page after this one, or after this pair. `None` at the end.
    pub fn next_page(&self) -> Option<usize> {
        let (b, step) = (self.book.as_ref()?, self.step());
        Some((b.page / step + 1) * step).filter(|p| *p < b.info.len())
    }

    pub fn prev_page(&self) -> Option<usize> {
        let (b, step) = (self.book.as_ref()?, self.step());
        Some((b.page / step).checked_sub(1)? * step)
    }

    pub fn provider(&self) -> &Provider {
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
            AnthropicHttp | OpenaiHttp => self.models().into_iter().next().map(|m| m.id).unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub fn models(&self) -> Vec<Model> {
        self.models_of(self.provider())
    }

    /// What a provider says it has, or what the tables know until it does.
    pub fn models_of(&self, p: &Provider) -> Vec<Model> {
        match self.status.get(&p.id) {
            Some(s) if !s.models.is_empty() => s.models.clone(),
            _ => p.models.iter().map(|id| Model::known(p, id)).collect(),
        }
    }

    /// The model that will answer, if it is known which one that is.
    pub fn current_model(&self) -> Option<Model> {
        let id = self.model();
        let named = |m: &Model| if id.is_empty() { m.standard } else { m.id == id };
        let listed = self.models().into_iter().find(named);
        listed.or_else(|| (!id.is_empty()).then(|| Model::known(self.provider(), &id)))
    }

    /// How hard the model will think: as chosen, or else as is usual for it.
    /// Empty when it cannot be told.
    pub fn effort(&self) -> String {
        let p = self.provider();
        let model = self.current_model();
        let (levels, usual) = model.as_ref().map_or((&p.efforts, ""), |m| (&m.efforts, m.effort.as_str()));
        let chosen = self.settings.efforts.get(&p.id).map_or("", String::as_str);
        let level = [chosen, usual, &p.effort].into_iter().find(|e| levels.iter().any(|l| l == e));
        level.unwrap_or_default().to_owned()
    }

    pub fn is_favorite(&self, provider: &str, model: &str) -> bool {
        self.settings.favorites.iter().any(|(p, m)| p == provider && m == model)
    }

    /// The colours to draw with: the theme, then what the reader changed.
    pub fn theme(&self) -> Theme {
        let set = &self.settings;
        let mut t = self.tables.theme(&set.theme).clone();
        if let Some(c) = set.accent {
            t.accent = c;
        }
        if let Some(c) = set.text_color {
            t.text = c;
            t.muted = c.mix(t.panel, 0.35);
        }
        if set.keep_book_colors {
            t = t.veiled(set.warmth, set.dim);
            (t.paper, t.ink) = (Rgb::WHITE, Rgb(0x11, 0x11, 0x13));
        }
        if let Some(c) = set.book_color {
            t.ink = c;
        }
        t
    }

    /// The theme for what lies behind the book.
    pub fn backdrop(&self) -> Theme {
        let t = self.theme();
        match self.settings.background {
            Some(bg) => t.over(bg),
            None => t,
        }
    }

    /// Warmth and dimming to lay over the whole window. Nothing when the book
    /// has to keep its colours: then `theme` has them worked in already.
    pub fn veil(&self) -> (f32, f32) {
        let set = &self.settings;
        if set.keep_book_colors { (0.0, 0.0) } else { (set.warmth, set.dim) }
    }
}
