//! Everything that can happen, as data.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{
    ai::{AiEvent, Status},
    doc::{
        Book, PageText,
        edit::{Edit, Look},
        engine::Edited,
    },
    light::Reading,
    color::Rgb,
    state::{BookMemory, Form, Loading, Mode, Phase, Selection, Zoom},
};

/// Commands with no arguments: what a key or a toolbar button can trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cmd {
    Open,
    CloseBook,
    ExportText,
    Settings,
    OpenConfig,
    Quit,
    NextPage,
    PrevPage,
    FirstPage,
    LastPage,
    GoToPage,
    ZoomIn,
    ZoomOut,
    FitWidth,
    FitPage,
    TwoPages,
    TurnSideways,
    TurnUpward,
    ToggleBookmark,
    NextBookmark,
    ToggleAssistant,
    WidenAssistant,
    ToggleSidebar,
    ToggleText,
    Find,
    FocusMode,
    FocusComposer,
    NewChat,
    StopAnswer,
    TranscribePage,
    TranscribeBook,
    StopTranscribing,
    Roadmap,
    Copy,
    SelectPage,
    ClearSelection,
    CommandPalette,
    Shortcuts,
    CheckUpdates,
    /// Close, put the downloaded version in place, and open again.
    InstallUpdate,
    WhatsNew,
    About,
    Escape,

    // Editing a PDF
    ToggleEdit,
    EditText,
    DeleteText,
    AddText,
    Highlight,
    Underline,
    Strikeout,
    Comment,
    ClearMarks,
    RotateLeft,
    RotateRight,
    Undo,
    Redo,
    SaveCopyAs,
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
    /// Take the bookmark off a page, as when its bookmark is clicked.
    RemoveBookmark(usize),
    Opened(PathBuf, Result<(Box<Book>, BookMemory), String>),
    PageText(String, usize, PageText),
    GoTo(usize),
    /// The page now under the reader's eyes, reported by the view.
    PageSeen(usize),
    SetZoom(Zoom),
    ScaleSeen(f32),
    /// Whether two pages fit side by side, reported by the view.
    RoomForTwo(bool),
    Select(Option<Selection>),
    Search(String),
    ShowTab(crate::state::Tab),

    // Editing
    /// Where new text goes: a page, and a point on it.
    PlaceText(usize, [f32; 2]),
    Form(Form),
    ApplyForm,
    CancelForm,
    MarkColor([u8; 3]),
    Edited(String, u64, Result<Box<Edited>, String>),
    Look(String, Look),
    SaveCopyTo(PathBuf),
    Saved(String, Result<PathBuf, String>),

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
    /// A provider and one of its models.
    PickModel(String, String),
    /// How hard to think. Empty goes back to what is usual.
    SetEffort(String),
    /// A provider and one of its models, starred or no longer.
    ToggleFavorite(String, String),
    ProbeProviders,
    ProviderStatus(String, Status),

    // Transcription
    Transcribe(Scope),
    StopTranscribing,
    Transcript(u64, usize, Result<String, String>),
    ExportText,

    // Light and look
    Light(Reading),
    /// The desktop turned dark or light.
    SystemDark(bool),
    SetBacklight(bool),
    BacklightWas(Result<f32, String>),
    SetTheme(String),
    SetDim(f32),
    SetWarmth(f32),
    SetFontSize(f32),
    SetLanguage(String),
    Prefer(Preference),
    ResetSettings,

    // New versions
    /// The app has opened, as this version.
    Started(String),
    /// Time to look, if the reader lets the app do so by itself.
    UpdateDue,
    Upgrade(Phase),
    /// Everything is in place to close and come back as the new version.
    UpdatePrepared(Result<(), String>),
    /// Put the popup about a new version away.
    DismissNudge,

    Notice(String),
    DismissNotice,
    CloseDialog,
}

/// One choice on the settings screen that needs nothing but remembering.
/// `None` for a colour means the theme decides.
#[derive(Clone, Debug, PartialEq)]
pub enum Preference {
    Mode(Mode),
    LightTheme(String),
    DarkTheme(String),
    Accent(Option<Rgb>),
    TextColor(Option<Rgb>),
    BookColor(Option<Rgb>),
    Background(Option<Rgb>),
    KeepBookColors(bool),
    UiFont(String),
    UiFontSize(f32),
    BookFont(String),
    LineHeight(f32),
    RestoreLast(bool),
    PageFlip(bool),
    BookmarkSize(f32),
    AutoUpdate(bool),
    DevelopmentBuilds(bool),
    Loading(Loading),
}

/// Work the outside world has to do. `update` only describes it.
#[derive(Debug)]
pub enum Effect {
    PickFile,
    Load(PathBuf),
    CloseBook,
    Edit { rev: u64, edits: Vec<Edit> },
    /// Find out how the text at a character of a page is set.
    Look(usize, usize),
    PickCopy(PathBuf),
    SaveCopy(PathBuf),
    Ask { job: u64, request: crate::ai::Request, page_image: Option<usize> },
    Transcribe { job: u64, page: usize, request: crate::ai::Request },
    Cancel(u64),
    ProbeProviders,
    Export { name: String, text: String },
    SaveSettings,
    SaveMemory,
    ReadBacklight,
    SetBacklight(f32),
    CheckUpdate,
    PrepareUpdate(PathBuf),
    /// Dismiss the popup about a new version after a minute from now.
    NudgeTimeout,
    /// Something only the window can do.
    Host(HostRequest),
}

/// What the runtime cannot do alone. Whoever owns the window carries it out,
/// so neither `update` nor `runtime` needs to know which toolkit draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostRequest {
    Copy(String),
    FocusComposer,
    FocusSearch,
    FocusPageBox,
    /// Show the roadmap, or put it out of sight.
    Roadmap,
    Fullscreen(bool),
    OpenFolder(PathBuf),
    Quit,
}
