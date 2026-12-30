//! Shortcuts and menu entries as GPUI actions.

use gpui_kit::{component::input, *};
use promto_kit::{BarItem, BarMenu};

use crate::{
    data::Tables,
    ui::picker,
    menu::{Edit, Entry, Menu, Run},
};

/// The key context of the whole window.
pub const CONTEXT: &str = "Shell";

/// Runs one menu entry. One action type is enough, as the entry is data.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = txtpromto, no_json)]
pub struct Invoke(pub Run);

actions!(txtpromto, [OpenMenuBar]);

/// "ctrl+shift+j" from the tables, the way GPUI writes it.
pub fn keystroke(text: &str) -> Option<String> {
    // "ctrl++" means the plus key, so split off the key first.
    let (mods, key) = match text.strip_suffix("++") {
        Some(m) => (m, "+"),
        None => text.rsplit_once('+').unwrap_or(("", text)),
    };
    let mut out = String::new();
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        out += match m {
            // Command on macOS.
            "ctrl" => "secondary-",
            "shift" => "shift-",
            "alt" => "alt-",
            _ => return None,
        };
    }
    let key = key.strip_prefix("arrow").unwrap_or(key);
    let named = ["right", "left", "up", "down", "home", "end", "pageup", "pagedown", "escape", "space", "enter", "tab"]
        .contains(&key)
        || ["delete", "backspace", "insert"].contains(&key)
        || key.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)));
    if !named && key.chars().count() != 1 {
        return None;
    }
    out += key;
    // Which system does not matter here, only that it can be read.
    Keystroke::parse_with_os(&out, OperatingSystem::Linux).is_ok().then_some(out)
}

/// Bind every shortcut in the tables.
pub fn bind(tables: &Tables, cx: &mut App) {
    let commands = tables.keys.iter().map(|(k, c)| (k.as_str(), Run::Cmd(*c)));
    let assists = tables.assists.row.iter().filter(|a| !a.key.is_empty());
    let assists = assists.map(|a| (a.key.as_str(), Run::Assist(a.id.clone())));
    let bindings = commands.chain(assists).filter_map(|(text, run)| {
        let keys = keystroke(text)?;
        // Bare keys belong to the text box while someone is typing.
        let bare = !text.contains('+') && !text.starts_with('f') && text != "escape";
        let context = if bare { "Shell && !Input && !PopupMenu" } else { CONTEXT };
        let context = KeyBindingContextPredicate::parse(context).ok()?;
        KeyBinding::load(&keys, Box::new(Invoke(run)), Some(context.into()), false, None, cx).ok()
    });
    let models = (0..picker::SHORTCUTS).filter_map(|i| {
        let context = KeyBindingContextPredicate::parse(picker::CONTEXT).ok()?;
        let keys = format!("secondary-{}", i + 1);
        KeyBinding::load(&keys, Box::new(picker::PickAt(i)), Some(context.into()), false, None, cx).ok()
    });
    let bindings: Vec<_> = bindings.chain(models).chain([KeyBinding::new("f10", OpenMenuBar, Some(CONTEXT))]).collect();
    cx.bind_keys(bindings);
}

fn gpui_action(run: &Run) -> Box<dyn Action> {
    match run {
        // Text boxes have their own actions for these.
        Run::Edit(edit) => match edit {
            Edit::Undo => Box::new(input::Undo),
            Edit::Redo => Box::new(input::Redo),
            Edit::Cut => Box::new(input::Cut),
            Edit::Copy => Box::new(input::Copy),
            Edit::Paste => Box::new(input::Paste),
            Edit::SelectAll => Box::new(input::SelectAll),
        },
        run => Box::new(Invoke(run.clone())),
    }
}

/// The app's menus in the form the menu bar component takes.
pub fn bar(menus: Vec<Menu>) -> Vec<BarMenu> {
    menus.into_iter().map(|m| BarMenu { title: m.label.into(), items: m.items.into_iter().map(bar_item).collect() }).collect()
}

fn bar_item(entry: Entry) -> BarItem {
    match entry {
        Entry::Separator => BarItem::Separator,
        Entry::Item { label, run, enabled, checked } => {
            BarItem::Item { label: label.into(), action: gpui_action(&run), enabled, checked }
        }
        Entry::Submenu { label, items } => {
            BarItem::Submenu { label: label.into(), items: items.into_iter().map(bar_item).collect() }
        }
    }
}
