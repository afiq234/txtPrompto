//! Codex through its app-server, the interface its own editor plugins use.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Cancel, Request, base64, process::Agent};
use crate::data::Provider;

const QUICK: Duration = Duration::from_secs(30);

fn connect(p: &Provider, cancel: &Cancel) -> Result<Agent, String> {
    let mut agent = Agent::spawn(&p.command, &p.args)?;
    let info = json!({"clientInfo": {"name": "txtpromto", "title": "txtPromto", "version": env!("CARGO_PKG_VERSION")}});
    agent.call("initialize", info, cancel, QUICK, &mut |_| {})?;
    agent.notify("initialized", json!({}))?;
    let account = agent.call("account/read", json!({}), cancel, QUICK, &mut |_| {})?;
    if account["account"].is_null() && account["requiresOpenaiAuth"] == true {
        return Err("Codex is not signed in".into());
    }
    Ok(agent)
}

pub fn run(req: &Request, cancel: &Cancel, text: &mut dyn FnMut(&str)) -> Result<(), String> {
    let mut agent = connect(&req.provider, cancel).map_err(|e| with_setup(e, &req.provider))?;
    let mut thread = json!({
        "ephemeral": true,
        "sandbox": "read-only",
        "approvalPolicy": "never",
        "cwd": agent.cwd,
        "baseInstructions": req.system,
    });
    if !req.model.is_empty() {
        thread["model"] = json!(req.model);
    }
    let started = agent.call("thread/start", thread, cancel, QUICK, &mut |_| {})?;

    let mut input: Vec<Value> = req
        .images
        .iter()
        .map(|i| json!({"type": "image", "url": format!("data:image/jpeg;base64,{}", base64(i))}))
        .collect();
    input.push(json!({"type": "text", "text": req.flattened()}));
    let turn = agent
        .request("turn/start", json!({"threadId": started["thread"]["id"], "input": input}))?;

    let mut spoke = false;
    let mut item = Value::Null;
    loop {
        let msg = agent
            .read(cancel, Duration::from_secs(300))?
            .ok_or_else(|| agent.last_words("Codex stopped before answering"))?;
        let params = &msg["params"];
        match msg["method"].as_str() {
            Some("item/agentMessage/delta") => {
                if let Some(t) = params["delta"].as_str() {
                    // Separate messages within a turn are separate paragraphs.
                    if spoke && item != params["itemId"] {
                        text("\n\n");
                    }
                    item = params["itemId"].clone();
                    spoke = true;
                    text(t);
                }
            }
            Some("turn/completed") => {
                return match params["turn"]["error"]["message"].as_str() {
                    Some(e) => Err(e.into()),
                    None => Ok(()),
                };
            }
            Some(_) => agent.refuse(&msg)?,
            None if msg["id"] == turn && msg.get("error").is_some() => {
                return Err(msg["error"]["message"].as_str().unwrap_or("Codex could not answer").into());
            }
            None => {}
        }
    }
}

fn with_setup(e: String, p: &Provider) -> String {
    if e == "Stopped" { e } else { format!("{e}. {}", p.setup) }
}

pub fn probe(p: &Provider) -> Result<Vec<String>, String> {
    let cancel = Cancel::default();
    let mut agent = connect(p, &cancel)?;
    let list = agent.call("model/list", json!({}), &cancel, QUICK, &mut |_| {})?;
    let rows = list["data"].as_array().cloned().unwrap_or_default();
    Ok(rows
        .iter()
        .filter(|m| m["hidden"] != true)
        .filter_map(|m| m["model"].as_str().map(str::to_owned))
        .collect())
}
