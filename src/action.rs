//! Everything that can happen, as data.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{
    ai::{AiEvent, Status},
    doc::{Book, PageText},
    light::Reading,
    state::{BookMemory, Selection, Zoom},
};

/// Commands with no arguments: what a key or a toolbar button can trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cmd {
    Open,
    CloseBook,
    NextPage,
    PrevPage,
    FirstPage,
    LastPage,
    ZoomIn,
    ZoomOut,
    FitWidth,
    FitPage,
    ToggleAssistant,
    WidenAssistant,
    ToggleSidebar,
    ToggleText,
    Find,
    FocusMode,
    FocusComposer,
    NewChat,
    Copy,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Page,
    /// Every page that has no transcription yet.
    Book,
}

#[derive(Debug)]
pub enum Action {
    Cmd(Cmd),

    // Book
    OpenPath(PathBuf),
    Opened(PathBuf, Result<(Box<Book>, BookMemory), String>),
    PageText(String, usize, PageText),
    GoTo(usize),
    /// The page now under the reader's eyes, reported by the view.
    PageSeen(usize),
    SetZoom(Zoom),
    ScaleSeen(f32),
    Select(Option<Selection>),
    Search(String),
    ShowTab(crate::state::Tab),

    // Assistant
    Assist(String),
    Ask,
    Draft(String),
    StopAi,
    /// Open a past session, by its place in `Chat::past`.
    OpenSession(usize),
    DeleteSession(usize),
    /// Lock or unlock the open session.
    LockSession(bool),
    Ai(u64, AiEvent),
    SetProvider(String),
    SetModel(String),
    ProbeProviders,
    ProviderStatus(String, Status),

    // Transcription
    Transcribe(Scope),
    StopTranscribing,
    Transcript(u64, usize, Result<String, String>),
    ExportText,

    // Light and look
    Light(Reading),
    SetAutoLight(bool),
    SetBacklight(bool),
    BacklightWas(Result<f32, String>),
    SetTheme(String),
    SetDim(f32),
    SetWarmth(f32),
    SetFontSize(f32),
    SetLanguage(String),

    Notice(String),
    DismissNotice,
}

/// Work the outside world has to do. `update` only describes it.
#[derive(Debug)]
pub enum Effect {
    PickFile,
    Load(PathBuf),
    CloseBook,
    Ask { job: u64, request: crate::ai::Request, page_image: Option<usize> },
    Transcribe { job: u64, page: usize, request: crate::ai::Request },
    Cancel(u64),
    ProbeProviders,
    Copy(String),
    Export { name: String, text: String },
    SaveSettings,
    SaveMemory,
    ReadBacklight,
    SetBacklight(f32),
    FocusComposer,
    FocusSearch,
    Fullscreen(bool),
}
