//! Claude Code in print mode, using the sign-in it already has.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Cancel, Request, base64, http, process::Agent};
use crate::data::Provider;

pub fn run(req: &Request, cancel: &Cancel, text: &mut dyn FnMut(&str)) -> Result<(), String> {
    let mut args: Vec<&str> = req.provider.args.iter().map(String::as_str).collect();
    args.extend([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
        "--no-session-persistence",
        // No tools, no plugins, no project files: only the page and the question.
        "--tools",
        "",
        "--safe-mode",
        "--strict-mcp-config",
    ]);
    if !req.model.is_empty() {
        args.extend(["--model", &req.model]);
    }
    // A file, because Windows cannot pass line breaks to a .cmd launcher.
    let file = prompt_file(&req.system)?;
    let path = file.to_string_lossy().into_owned();
    args.extend(["--system-prompt-file", &path]);

    let mut agent = Agent::spawn(&req.provider.command, &args)
        .map_err(|e| format!("{e}. {}", req.provider.setup))?;
    let mut content: Vec<Value> = req
        .images
        .iter()
        .map(|i| json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": base64(i)}}))
        .collect();
    content.push(json!({"type": "text", "text": req.flattened()}));
    agent.write(&json!({"type": "user", "message": {"role": "user", "content": content}}))?;
    agent.close_stdin();

    let mut spoke = false;
    while let Some(msg) = agent.read(cancel, Duration::from_secs(300))? {
        match msg["type"].as_str() {
            Some("stream_event") => {
                if let Some(t) = http::anthropic_delta(&msg["event"])? {
                    spoke = true;
                    text(t);
                }
            }
            Some("result") => {
                let said = msg["result"].as_str().unwrap_or_default();
                if msg["is_error"] == true {
                    return Err(if said.is_empty() { "Claude could not answer".into() } else { said.into() });
                }
                if !spoke && !said.is_empty() {
                    text(said);
                }
                return Ok(());
            }
            _ => {}
        }
    }
    Err(agent.last_words("Claude stopped before answering"))
}

/// One file per distinct prompt, reused between runs.
fn prompt_file(system: &str) -> Result<std::path::PathBuf, String> {
    let dir = crate::data::data_dir().unwrap_or_else(std::env::temp_dir).join("prompts");
    let path = dir.join(format!("{}.txt", crate::doc::fingerprint(system.as_bytes())));
    if std::fs::read_to_string(&path).is_ok_and(|s| s == system) {
        return Ok(path);
    }
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&path, system))
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

pub fn probe(p: &Provider) -> Result<Vec<String>, String> {
    let mut agent = Agent::spawn(&p.command, &["auth", "status", "--json"])?;
    agent.close_stdin();
    let mut all = String::new();
    // The status is one JSON object, which may be spread over several lines.
    while let Some(line) = agent.raw_line(Duration::from_secs(20)) {
        all += &line;
    }
    match serde_json::from_str::<Value>(&all) {
        Ok(v) if v["loggedIn"] == false => Err("Not signed in".into()),
        // An older version without this command can still work.
        _ => Ok(p.models.clone()),
    }
}
