//! The tables that drive the app: providers, assists, themes, light, keys.
//!
//! Each ships as TOML inside the binary. A file of the same name in the user's
//! config folder is laid over it: rows with a known `id` change that row, rows
//! with a new `id` are added.

use std::{collections::BTreeMap, path::PathBuf};

use eframe::egui::Color32;
use serde::{Deserialize, Deserializer, de::DeserializeOwned};

use crate::action::Cmd;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hex(pub Color32);

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Color32::from_hex(&s)
            .map(Hex)
            .map_err(|_| serde::de::Error::custom(format!("{s} is not a #rrggbb colour")))
    }
}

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
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub key_env: String,
    /// Models to offer when the provider cannot list its own.
    #[serde(default)]
    pub models: Vec<String>,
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
    pub bg: Hex,
    pub panel: Hex,
    pub raised: Hex,
    pub border: Hex,
    pub text: Hex,
    pub muted: Hex,
    pub accent: Hex,
    pub paper: Hex,
    pub ink: Hex,
}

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
        let tables = Self {
            providers: providers.row,
            assists,
            themes: themes.row,
            light,
            keys: keys.keys,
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
