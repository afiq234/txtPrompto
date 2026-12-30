//! Claude Code in print mode, using the sign-in it already has.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Cancel, Model, Request, base64, http, process::Agent, words};
use crate::data::Provider;

const ARGS: [&str; 12] = [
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
];

pub fn run(req: &Request, cancel: &Cancel, text: &mut dyn FnMut(&str)) -> Result<(), String> {
    let mut args: Vec<&str> = req.provider.args.iter().map(String::as_str).collect();
    args.extend(ARGS);
    if !req.model.is_empty() {
        args.extend(["--model", &req.model]);
    }
    if !req.effort.is_empty() {
        args.extend(["--effort", &req.effort]);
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

pub fn probe(p: &Provider) -> Result<Vec<Model>, String> {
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
        _ => Ok(list(p).unwrap_or_default()),
    }
}

/// Ask Claude Code which models this account has. Nothing goes to a model.
fn list(p: &Provider) -> Option<Vec<Model>> {
    let args: Vec<&str> = p.args.iter().map(String::as_str).chain(ARGS).collect();
    let mut agent = Agent::spawn(&p.command, &args).ok()?;
    agent
        .write(&json!({"type": "control_request", "request_id": "models", "request": {"subtype": "initialize"}}))
        .ok()?;
    while let Some(msg) = agent.read(&Cancel::default(), Duration::from_secs(20)).ok()? {
        if msg["type"] == "control_response" {
            return Some(parse(&msg["response"]["response"]["models"]));
        }
    }
    None
}

fn parse(models: &Value) -> Vec<Model> {
    let rows = models.as_array().map_or(&[][..], Vec::as_slice);
    // The first row only says which of the others is used unless one is named.
    let standard = rows.iter().find(|m| m["value"] == "default").map(|m| &m["resolvedModel"]);
    let mut found = false;
    rows.iter()
        .filter(|m| m["value"] != "default")
        .filter_map(|m| {
            let (id, name) = (m["value"].as_str()?, m["displayName"].as_str()?);
            let standard = !found && standard.is_some_and(|s| s.is_string() && *s == m["resolvedModel"]);
            found |= standard;
            Some(Model {
                id: id.into(),
                name: if name.starts_with("Claude") { name.into() } else { format!("Claude {name}") },
                efforts: words(&m["supportedEffortLevels"]),
                effort: String::new(),
                standard,
                more: m["overflow"] == true,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_models_claude_code_lists() {
        let made = parse(&json!([
            {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)"},
            {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5",
             "supportedEffortLevels": ["low", "max"]},
            {"value": "claude-haiku-4-5-20251001", "resolvedModel": "claude-haiku-4-5-20251001",
             "displayName": "Haiku 4.5", "overflow": true},
        ]));
        assert_eq!(made.len(), 2, "the default is not a model of its own");
        assert_eq!((made[0].name.as_str(), made[0].standard, made[0].more), ("Claude Opus 5.5", true, false));
        assert_eq!(made[0].efforts, ["low", "max"]);
        assert_eq!((made[1].efforts.len(), made[1].standard, made[1].more), (0, false, true));
        assert!(parse(&Value::Null).is_empty());
    }
}
