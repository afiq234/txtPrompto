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
    pub models: Vec<String>,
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
