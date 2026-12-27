//! The menu bar as data. `menus` turns `menus.toml` and the state of the app
//! into entries with a label, a state and something to run. It draws nothing,
//! so a menu bar, a native menu or a test can all use it.

use std::path::PathBuf;

use serde::{Deserialize, de::IntoDeserializer};

use crate::{
    action::{Action, Cmd, Preference},
    data::Place,
    state::{Mode, State},
};

/// Editing the text box that has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// What choosing an entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    Cmd(Cmd),
    Edit(Edit),
    Assist(String),
    OpenPath(PathBuf),
    Theme(String),
    Mode(Mode),
    Provider(String),
}

impl Run {
    /// The action behind an entry. Edits have none: they go to the text box.
    pub fn action(self) -> Option<Action> {
        Some(match self {
            Self::Cmd(c) => Action::Cmd(c),
            Self::Edit(_) => return None,
            Self::Assist(id) => Action::Assist(id),
            Self::OpenPath(p) => Action::OpenPath(p),
            Self::Theme(id) => Action::SetTheme(id),
            Self::Mode(m) => Action::Prefer(Preference::Mode(m)),
            Self::Provider(id) => Action::SetProvider(id),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Separator,
    Item { label: String, run: Run, enabled: bool, checked: bool },
    Submenu { label: String, items: Vec<Entry> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub id: String,
    pub label: String,
    pub items: Vec<Entry>,
}

pub const MODES: [(Mode, &str); 4] = [
    (Mode::System, "Follow System"),
    (Mode::Light, "Light"),
    (Mode::Dark, "Dark"),
    (Mode::Room, "Match Room Light"),
];

/// `typing` says a text box has the keyboard, so editing applies to it.
pub fn menus(s: &State, typing: bool) -> Vec<Menu> {
    let menu = |row: &crate::data::MenuRow| {
        let mut items: Vec<Entry> = Vec::new();
        for name in &row.items {
            let made = entries(s, name, typing);
            // An empty list must not leave two lines in a row.
            if made == [Entry::Separator] && matches!(items.last(), None | Some(Entry::Separator)) {
                continue;
            }
            items.extend(made);
        }
        if items.last() == Some(&Entry::Separator) {
            items.pop();
        }
        Menu { id: row.id.clone(), label: row.label.clone(), items }
    };
    s.tables.menus.iter().map(menu).collect()
}

fn item(label: impl Into<String>, run: Run, enabled: bool, checked: bool) -> Entry {
    Entry::Item { label: label.into(), run, enabled, checked }
}

fn command(s: &State, cmd: Cmd) -> Entry {
    item(cmd.label(), Run::Cmd(cmd), cmd.enabled(s), cmd.checked(s))
}

fn entries(s: &State, name: &str, typing: bool) -> Vec<Entry> {
    let edit = |label: &str, e: Edit| vec![item(label, Run::Edit(e), typing, false)];
    let submenu = |label: &str, items: Vec<Entry>| {
        if items.is_empty() { Vec::new() } else { vec![Entry::Submenu { label: label.into(), items }] }
    };
    match name {
        "-" => vec![Entry::Separator],
        "undo" if typing => edit("Undo", Edit::Undo),
        "redo" if typing => edit("Redo", Edit::Redo),
        "cut" => edit("Cut", Edit::Cut),
        "paste" => edit("Paste", Edit::Paste),
        // These work on the book as well, as undo and redo do.
        "copy" if typing => edit("Copy", Edit::Copy),
        "select-all" if typing => edit("Select All", Edit::SelectAll),
        "select-all" => vec![item("Select All", Run::Cmd(Cmd::SelectPage), Cmd::SelectPage.enabled(s), false)],
        "@recent" => {
            let recent = s.settings.recent.iter();
            submenu("Open Recent", recent.map(|r| item(&r.title, Run::OpenPath(r.path.clone()), true, false)).collect())
        }
        "@appearance" => {
            let modes = MODES.iter();
            let modes = modes.map(|(m, label)| item(*label, Run::Mode(*m), true, s.settings.mode == *m));
            submenu("Appearance", modes.collect())
        }
        "@themes" => {
            let themes = s.tables.themes.iter();
            let themes = themes.map(|t| item(&t.name, Run::Theme(t.id.clone()), true, s.settings.theme == t.id));
            submenu("Theme", themes.collect())
        }
        "@providers" => {
            let now = &s.provider().id;
            let rows = s.tables.providers.iter();
            submenu("Model", rows.map(|p| item(&p.name, Run::Provider(p.id.clone()), true, *now == p.id)).collect())
        }
        "@selection-assists" => assists(s, Place::Selection),
        "@page-assists" => assists(s, Place::Page),
        // Anything else is a command, by the name it has in keys.toml.
        _ => named(name).map(|c| command(s, c)).into_iter().collect(),
    }
}

fn assists(s: &State, place: Place) -> Vec<Entry> {
    let ready = match place {
        Place::Selection => s.book.as_ref().is_some_and(|b| b.selection.is_some()),
        Place::Page => s.book.is_some(),
    };
    let rows = s.tables.assists.row.iter().filter(|a| a.on.contains(&place));
    rows.map(|a| item(&a.label, Run::Assist(a.id.clone()), ready, false)).collect()
}

/// The command with this name, as the tables spell it.
pub fn named(name: &str) -> Option<Cmd> {
    let name: serde::de::value::StrDeserializer<'_, serde::de::value::Error> = name.into_deserializer();
    Cmd::deserialize(name).ok()
}
