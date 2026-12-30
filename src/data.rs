//! The tables that drive the app: providers, assists, themes, light,
//! keys, menus.
//!
//! Each ships as TOML inside the binary. A file of the same name in the user's
//! config folder is laid over it: rows with a known `id` change that row, rows
//! with a new `id` are added.

use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, de::DeserializeOwned};

use crate::{action::Cmd, color::Rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Transport {
    ClaudeCli,
    Codex,
    Acp,
    AnthropicHttp,
    OpenaiHttp,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub transport: Transport,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Sent as `_meta` when an agent session opens.
    #[serde(default)]
    pub session_meta: Option<serde_json::Value>,
    /// Tools an agent may use. Any other tool call ends the answer.
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub key_env: String,
    /// Models to offer when the provider cannot list its own.
    #[serde(default)]
    pub models: Vec<String>,
    /// How hard those models can be asked to think, least first.
    #[serde(default)]
    pub efforts: Vec<String>,
    /// How hard they think unless the reader or the provider says otherwise.
    #[serde(default)]
    pub effort: String,
    #[serde(default)]
    pub icon: String,
    /// Runs on this machine, so nothing you read leaves it.
    #[serde(default)]
    pub local: bool,
    #[serde(default)]
    pub vision: bool,
    /// How much page text to send. Small local models overflow easily.
    #[serde(default = "default_context")]
    pub context_chars: usize,
    #[serde(default)]
    pub setup: String,
}

fn default_danger() -> Rgb {
    Rgb(0xe0, 0x55, 0x4a)
}

fn default_context() -> usize {
    60_000
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Context {
    None,
    Page,
    Nearby,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    Selection,
    Page,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Assist {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub key: String,
    pub on: Vec<Place>,
    pub context: Context,
    pub prompt: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Assists {
    pub system: String,
    pub transcribe_system: String,
    pub transcribe_prompt: String,
    pub row: Vec<Assist>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub bg: Rgb,
    pub panel: Rgb,
    pub raised: Rgb,
    pub border: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    #[serde(default = "default_danger")]
    pub danger: Rgb,
    pub paper: Rgb,
    pub ink: Rgb,
}

impl Theme {
    /// The same theme drawn on another background. Text that would be lost on
    /// it is replaced; the page keeps its own paper and ink.
    pub fn over(&self, bg: Rgb) -> Self {
        let mut t = Self { bg, ..self.clone() };
        if t.text.contrast(bg) < 4.5 {
            t.text = bg.readable();
        }
        if t.muted.contrast(bg) < 4.5 {
            t.muted = t.text.mix(bg, 0.25);
        }
        t.raised = bg.mix(t.text, 0.08);
        t.border = bg.mix(t.text, 0.18);
        t
    }

    /// Warmth and dimming worked into the colours of the app but not the page.
    pub fn veiled(&self, warmth: f32, dim: f32) -> Self {
        let veil = |c: Rgb| c.mix(AMBER, warmth * self.amber()).mix(Rgb(0, 0, 0), dim);
        Self {
            bg: veil(self.bg),
            panel: veil(self.panel),
            raised: veil(self.raised),
            border: veil(self.border),
            text: veil(self.text),
            muted: veil(self.muted),
            accent: veil(self.accent),
            danger: veil(self.danger),
            ..self.clone()
        }
    }

    /// Amber takes out blue. On dark pages it would add light, so go easy.
    pub fn amber(&self) -> f32 {
        if self.dark { 0.05 } else { 0.16 }
    }
}

/// The colour of warmth.
pub const AMBER: Rgb = Rgb(255, 140, 20);

#[derive(Clone, Debug, Deserialize)]
pub struct LightLevel {
    pub id: String,
    pub name: String,
    pub max_lux: f32,
    pub theme: String,
    pub dim: f32,
    pub warmth: f32,
    pub backlight: f32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ClockPoint {
    pub hour: f32,
    pub lux: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LightTable {
    pub hysteresis: f32,
    pub row: Vec<LightLevel>,
    pub clock: Vec<ClockPoint>,
}

#[derive(Deserialize)]
struct Rows<T> {
    row: Vec<T>,
}

/// One menu in the menu bar. See `menus.toml` for what an item may say.
#[derive(Clone, Debug, Deserialize)]
pub struct MenuRow {
    pub id: String,
    pub label: String,
    pub items: Vec<String>,
}

#[derive(Deserialize)]
struct Keys {
    keys: BTreeMap<String, Cmd>,
}

#[derive(Clone, Debug)]
pub struct Tables {
    pub providers: Vec<Provider>,
    pub assists: Assists,
    pub themes: Vec<Theme>,
    pub light: LightTable,
    pub keys: BTreeMap<String, Cmd>,
    pub menus: Vec<MenuRow>,
}

impl Tables {
    /// Built-in tables only.
    pub fn builtin() -> Self {
        Self::load_from(None).0
    }

    /// Built-in tables with the user's files laid over them. A file that does
    /// not parse is skipped and reported, so a typo never stops the app.
    pub fn load() -> (Self, Vec<String>) {
        Self::load_from(config_dir())
    }

    pub fn load_from(dir: Option<PathBuf>) -> (Self, Vec<String>) {
        let mut problems = Vec::new();
        macro_rules! table {
            ($name:literal) => {
                read_table(
                    $name,
                    include_str!(concat!("../assets/tables/", $name, ".toml")),
                    dir.as_ref(),
                    &mut problems,
                )
            };
        }
        let providers: Rows<Provider> = table!("providers");
        let assists: Assists = table!("assists");
        let themes: Rows<Theme> = table!("themes");
        let light: LightTable = table!("light");
        let keys: Keys = table!("keys");
        let menus: Rows<MenuRow> = table!("menus");
        let tables = Self {
            providers: providers.row,
            assists,
            themes: themes.row,
            light,
            keys: keys.keys,
            menus: menus.row,
        };
        (tables, problems)
    }

    pub fn provider(&self, id: &str) -> &Provider {
        self.providers.iter().find(|p| p.id == id).unwrap_or(&self.providers[0])
    }

    pub fn theme(&self, id: &str) -> &Theme {
        self.themes.iter().find(|t| t.id == id).unwrap_or(&self.themes[0])
    }

    pub fn assist(&self, id: &str) -> Option<&Assist> {
        self.assists.row.iter().find(|a| a.id == id)
    }
}

fn read_table<T: DeserializeOwned>(
    name: &str,
    builtin: &str,
    dir: Option<&PathBuf>,
    problems: &mut Vec<String>,
) -> T {
    let base: toml::Table = builtin.parse().expect("built-in table is valid TOML");
    if let Some(path) = dir.map(|d| d.join(format!("{name}.toml")))
        && let Ok(text) = std::fs::read_to_string(&path)
    {
        let merged = text.parse::<toml::Table>().map_err(|e| e.to_string()).and_then(|user| {
            let mut merged = base.clone();
            overlay(&mut merged, user);
            toml::Value::Table(merged).try_into::<T>().map_err(|e| e.to_string())
        });
        match merged {
            Ok(t) => return t,
            Err(e) => problems.push(format!("Ignored {}: {e}", path.display())),
        }
    }
    toml::Value::Table(base).try_into().expect("built-in table matches its type")
}

fn overlay(base: &mut toml::Table, user: toml::Table) {
    use toml::Value::{Array, Table};
    for (key, value) in user {
        match (base.get_mut(&key), value) {
            (Some(Table(b)), Table(u)) => overlay(b, u),
            (Some(Array(rows)), Array(new)) if new.iter().all(|r| r.get("id").is_some()) => {
                for row in new {
                    let same = rows.iter_mut().find(|r| r.get("id") == row.get("id"));
                    match (same, row) {
                        (Some(Table(b)), Table(u)) => overlay(b, u),
                        (_, row) => rows.push(row),
                    }
                }
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("txtpromto"))
}

pub fn data_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("txtpromto"))
}
