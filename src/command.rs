//! What each command is called, and when it can be used. Menus, the command
//! palette, tooltips and the list of shortcuts all read this one table.

use crate::{
    action::Cmd,
    data::Tables,
    doc::Kind,
    state::{Face, PageTurn, Phase, State, Zoom},
};

impl Cmd {
    /// In the order the command palette lists them.
    pub const ALL: &[Self] = &[
        Self::Open,
        Self::CloseBook,
        Self::ExportText,
        Self::SaveCopyAs,
        Self::Settings,
        Self::OpenConfig,
        Self::Find,
        Self::Copy,
        Self::SelectPage,
        Self::ClearSelection,
        Self::ToggleEdit,
        Self::EditText,
        Self::DeleteText,
        Self::AddText,
        Self::Highlight,
        Self::Underline,
        Self::Strikeout,
        Self::Comment,
        Self::ClearMarks,
        Self::RotateLeft,
        Self::RotateRight,
        Self::Undo,
        Self::Redo,
        Self::ToggleSidebar,
        Self::ToggleAssistant,
        Self::WidenAssistant,
        Self::ToggleText,
        Self::FocusMode,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::FitWidth,
        Self::FitPage,
        Self::TwoPages,
        Self::TurnSideways,
        Self::TurnUpward,
        Self::PrevPage,
        Self::NextPage,
        Self::FirstPage,
        Self::LastPage,
        Self::GoToPage,
        Self::ToggleBookmark,
        Self::NextBookmark,
        Self::FocusComposer,
        Self::NewChat,
        Self::StopAnswer,
        Self::TranscribePage,
        Self::TranscribeBook,
        Self::StopTranscribing,
        Self::Roadmap,
        Self::CommandPalette,
        Self::Shortcuts,
        Self::CheckUpdates,
        Self::InstallUpdate,
        Self::WhatsNew,
        Self::About,
        Self::Escape,
        Self::Quit,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open File…",
            Self::CloseBook => "Close Book",
            Self::ExportText => "Export Text…",
            Self::Settings => "Settings",
            Self::OpenConfig => "Open Configuration Folder",
            Self::Quit => "Exit",
            Self::NextPage => "Next Page",
            Self::PrevPage => "Previous Page",
            Self::FirstPage => "First Page",
            Self::LastPage => "Last Page",
            Self::GoToPage => "Go to Page…",
            Self::ToggleBookmark => "Bookmark This Page",
            Self::NextBookmark => "Next Bookmark",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::FitWidth => "Fit Width",
            Self::FitPage => "Fit Whole Page",
            Self::TwoPages => "Two Pages",
            Self::TurnSideways => "Turn Pages Sideways",
            Self::TurnUpward => "Turn Pages Upward",
            Self::ToggleAssistant => "Assistant Panel",
            Self::WidenAssistant => "Wide Assistant",
            Self::ToggleSidebar => "Contents and Search",
            Self::ToggleText => "Clean Text",
            Self::Find => "Find in Book",
            Self::FocusMode => "Focus Mode",
            Self::FocusComposer => "Ask a Question",
            Self::NewChat => "New Session",
            Self::StopAnswer => "Stop Answer",
            Self::TranscribePage => "Transcribe This Page",
            Self::TranscribeBook => "Transcribe Remaining Pages",
            Self::StopTranscribing => "Stop Transcribing",
            Self::Roadmap => "Roadmap",
            Self::Copy => "Copy",
            Self::SelectPage => "Select Page",
            Self::ClearSelection => "Clear Selection",
            Self::CommandPalette => "Command Palette…",
            Self::Shortcuts => "Keyboard Shortcuts",
            Self::CheckUpdates => "Check for Updates…",
            Self::InstallUpdate => "Restart to Update",
            Self::WhatsNew => "What's New",
            Self::About => "About txtPromto",
            Self::Escape => "Dismiss",
            Self::ToggleEdit => "Edit PDF",
            Self::EditText => "Edit Text…",
            Self::DeleteText => "Delete Text",
            Self::AddText => "Add Text",
            Self::Highlight => "Highlight",
            Self::Underline => "Underline",
            Self::Strikeout => "Strike Out",
            Self::Comment => "Comment…",
            Self::ClearMarks => "Remove Marks",
            Self::RotateLeft => "Turn Page Left",
            Self::RotateRight => "Turn Page Right",
            Self::Undo => "Undo Change",
            Self::Redo => "Redo Change",
            Self::SaveCopyAs => "Save Edited Copy As…",
        }
    }

    pub fn enabled(self, s: &State) -> bool {
        let book = s.book.as_ref();
        let paged = book.filter(|b| b.info.kind == Kind::Paged);
        // Editing works on the original pages of a PDF.
        let pdf = book.filter(|b| b.info.pdf && !b.is_flowing());
        match self {
            Self::CloseBook
            | Self::ExportText
            | Self::GoToPage
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::Find
            | Self::ToggleSidebar
            | Self::Roadmap
            | Self::SelectPage
            | Self::ToggleBookmark => book.is_some(),
            Self::NextBookmark => book.is_some_and(|b| !b.bookmarks.is_empty()),
            Self::NextPage => s.next_page().is_some(),
            Self::PrevPage => s.prev_page().is_some(),
            Self::LastPage => book.is_some_and(|b| b.page + 1 < b.info.len()),
            Self::FirstPage => book.is_some_and(|b| b.page > 0),
            Self::FitWidth | Self::FitPage | Self::TwoPages => book.is_some_and(|b| !b.is_flowing()),
            Self::ToggleText => paged.is_some(),
            Self::TranscribePage => paged.is_some() && s.queue.job.is_none(),
            Self::TranscribeBook => {
                s.queue.job.is_none() && paged.is_some_and(|b| b.transcripts.len() < b.info.len())
            }
            Self::StopTranscribing => s.queue.job.is_some(),
            Self::Copy | Self::ClearSelection => book.is_some_and(|b| b.selection.is_some()),
            Self::ToggleEdit | Self::AddText | Self::RotateLeft | Self::RotateRight => pdf.is_some(),
            Self::Highlight | Self::Underline | Self::Strikeout | Self::Comment | Self::ClearMarks => {
                pdf.is_some_and(|b| b.selection.is_some())
            }
            Self::EditText | Self::DeleteText => pdf.is_some_and(|b| b.selected_range().is_some()),
            Self::Undo => pdf.is_some_and(|b| !b.edit.edits.is_empty()),
            Self::Redo => pdf.is_some_and(|b| !b.edit.undone.is_empty()),
            Self::SaveCopyAs => pdf.is_some_and(|b| !b.edit.edits.is_empty() || b.edit.copy.is_some()),
            Self::CheckUpdates => !s.upgrade.phase.busy(),
            Self::InstallUpdate => matches!(s.upgrade.phase, Phase::Ready { .. }),
            Self::NewChat => !s.chat.messages.is_empty(),
            Self::StopAnswer => s.chat.job.is_some(),
            _ => true,
        }
    }

    /// The command is a switch, and it is on.
    pub fn checked(self, s: &State) -> bool {
        let book = s.book.as_ref();
        match self {
            Self::ToggleSidebar => book.is_some() && s.settings.sidebar_open,
            Self::ToggleAssistant => s.settings.assistant_open,
            Self::WidenAssistant => s.settings.assistant_open && s.assistant_wide,
            Self::ToggleText => book.is_some_and(|b| b.face == Face::Text),
            Self::FocusMode => s.focus,
            Self::ToggleEdit => book.is_some_and(|b| b.edit.bar && !b.is_flowing()),
            Self::AddText => book.is_some_and(|b| b.edit.placing),
            Self::FitWidth => book.is_some_and(|b| !b.is_flowing() && b.zoom == Zoom::Width),
            Self::FitPage => book.is_some_and(|b| !b.is_flowing() && b.zoom == Zoom::Page),
            Self::TwoPages => book.is_some_and(|b| !b.is_flowing()) && s.settings.two_pages,
            Self::ToggleBookmark => book.is_some_and(|b| b.bookmarks.contains(&b.page)),
            Self::TurnSideways => s.settings.page_flip && s.settings.page_turn == PageTurn::Sideways,
            Self::TurnUpward => s.settings.page_flip && s.settings.page_turn == PageTurn::Upward,
            _ => false,
        }
    }
}

/// "ctrl+shift+j" as a person would write it: "Ctrl+Shift+J".
pub fn pretty_keys(text: &str) -> String {
    let (mods, key) = match text.strip_suffix("++") {
        Some(m) => (m, "+"),
        None => text.rsplit_once('+').unwrap_or(("", text)),
    };
    let word = |w: &str| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let key = match key {
        "arrowright" => "Right".into(),
        "arrowleft" => "Left".into(),
        "arrowup" => "Up".into(),
        "arrowdown" => "Down".into(),
        "pagedown" => "Page Down".into(),
        "pageup" => "Page Up".into(),
        "escape" => "Esc".into(),
        k => word(k),
    };
    mods.split('+').filter(|m| !m.is_empty()).map(word).chain([key]).collect::<Vec<_>>().join("+")
}

/// Every shortcut of a command.
pub fn keys_of(tables: &Tables, cmd: Cmd) -> Vec<String> {
    tables.keys.iter().filter(|(_, c)| **c == cmd).map(|(k, _)| pretty_keys(k)).collect()
}

/// What a button for this command says when pointed at.
pub fn hint(tables: &Tables, cmd: Cmd) -> String {
    let label = cmd.label().trim_end_matches('…');
    match keys_of(tables, cmd).first() {
        Some(k) => format!("{label} ({k})"),
        None => label.to_owned(),
    }
}
