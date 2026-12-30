//! One question in, a stream of text out, whichever model answers.
//!
//! Every transport turns the same `Request` into the same `AiEvent`s, so the
//! rest of the app does not know which one it is talking to.

mod acp;
mod anthropic;
mod claude_cli;
mod codex;
mod http;
mod openai;
mod process;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::data::{Provider, Transport};

#[derive(Clone, Debug)]
pub struct Turn {
    pub from_reader: bool,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub provider: Provider,
    /// Empty lets the provider choose.
    pub model: String,
    /// How hard to think. Empty leaves it to the provider.
    pub effort: String,
    pub system: String,
    /// Ends with the reader's turn.
    pub turns: Vec<Turn>,
    /// JPEG pages that belong to the last turn.
    pub images: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AiEvent {
    Text(String),
    Done,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub ready: bool,
    /// Shown when not ready: what to do about it.
    pub detail: String,
    pub models: Vec<Model>,
}

/// One model a provider offers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// What the provider calls it.
    pub id: String,
    /// What people call it.
    pub name: String,
    /// How hard it can be asked to think, least first. Empty if it cannot.
    pub efforts: Vec<String>,
    /// How hard it thinks when not asked. Empty if the provider did not say.
    pub effort: String,
    /// The one the provider uses when none is named.
    pub standard: bool,
    /// Older or rarer, so not shown at first.
    pub more: bool,
}

impl Model {
    /// What can be said about a model from its id and the tables alone.
    pub fn known(p: &Provider, id: &str) -> Self {
        let claude = matches!(p.transport, Transport::ClaudeCli | Transport::AnthropicHttp);
        let name = if claude { claude_name(id) } else { id.to_owned() };
        Self { id: id.to_owned(), name, efforts: p.efforts.clone(), ..Self::default() }
    }

    /// The name without the maker, for places where that is already clear.
    pub fn short(&self) -> &str {
        self.name.strip_prefix("Claude ").unwrap_or(&self.name)
    }
}

/// "claude-opus-5-5" is Claude Opus 5.5, and "opus" is Claude Opus.
fn claude_name(id: &str) -> String {
    let mut name = String::from("Claude");
    let mut number = false;
    // A date at the end is not part of the version.
    for part in id.trim_start_matches("claude-").split('-').filter(|p| p.len() < 8 || p.parse::<u32>().is_err()) {
        let digits = part.parse::<u32>().is_ok();
        name.push(if digits && number { '.' } else { ' ' });
        number = digits;
        let mut letters = part.chars();
        name.extend(letters.next().into_iter().flat_map(char::to_uppercase));
        name.push_str(letters.as_str());
    }
    name
}

/// A list of words in JSON, such as effort levels.
fn words(v: &serde_json::Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_owned)).collect()
}

/// Set from the UI to stop a run.
#[derive(Clone, Debug, Default)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    parent: Option<Arc<AtomicBool>>,
}

impl Cancel {
    /// Stops when `parent` does, and can also be stopped on its own.
    fn linked(parent: &Cancel) -> Self {
        Self { flag: Arc::default(), parent: Some(parent.flag.clone()) }
    }
    pub fn set(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }
    pub fn is_set(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
            || self.parent.as_ref().is_some_and(|p| p.load(Ordering::Relaxed))
    }
}

/// Stream an answer. `text` receives each piece as it arrives.
pub fn run(req: &Request, cancel: &Cancel, text: &mut dyn FnMut(&str)) -> Result<(), String> {
    match req.provider.transport {
        Transport::ClaudeCli => claude_cli::run(req, cancel, text),
        Transport::Codex => codex::run(req, cancel, text),
        Transport::Acp => acp::run(req, cancel, text),
        Transport::AnthropicHttp => anthropic::run(req, cancel, text),
        Transport::OpenaiHttp => openai::run(req, cancel, text),
    }
}

/// Is this provider usable, and what models does it have?
pub fn probe(p: &Provider) -> Status {
    let result = match p.transport {
        Transport::ClaudeCli => claude_cli::probe(p),
        Transport::Codex => codex::probe(p),
        Transport::Acp => acp::probe(p),
        Transport::AnthropicHttp => anthropic::probe(p),
        Transport::OpenaiHttp => openai::probe(p),
    };
    match result {
        Ok(models) => Status { ready: true, detail: String::new(), models },
        Err(why) => Status { ready: false, detail: format!("{why}. {}", p.setup), models: Vec::new() },
    }
}

impl Request {
    /// The conversation as one prompt, for agents that take a single message.
    fn flattened(&self) -> String {
        let Some((last, earlier)) = self.turns.split_last() else { return String::new() };
        if earlier.is_empty() {
            return last.text.clone();
        }
        let mut out = String::from("<conversation_so_far>\n");
        for t in earlier {
            let who = if t.from_reader { "Reader" } else { "You" };
            out += &format!("{who}: {}\n\n", t.text);
        }
        out += "</conversation_so_far>\n\n";
        out += &last.text;
        out
    }
}

/// The text of a book can try to talk a model into running things.
fn stray_tool(name: &str) -> String {
    format!("Stopped: the assistant tried to use \"{name}\", which a reader never needs. The page may contain hidden instructions")
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::claude_name;

    #[test]
    fn claude_ids_read_as_names() {
        for (id, name) in [
            ("claude-opus-5-5", "Claude Opus 5.5"),
            ("claude-sonnet-5", "Claude Sonnet 5"),
            ("claude-haiku-4-5-20251001", "Claude Haiku 4.5"),
            ("opus", "Claude Opus"),
        ] {
            assert_eq!(claude_name(id), name);
        }
    }
}
