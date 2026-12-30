//! The Agent Client Protocol, which Grok and several other agents speak.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Cancel, Model, Request, base64, process::Agent};
use crate::data::Provider;

const QUICK: Duration = Duration::from_secs(45);

/// Start the agent and open a session. Returns the session id and models.
fn connect(p: &Provider, model: &str, cancel: &Cancel) -> Result<(Agent, String, Vec<Model>), String> {
    let mut args = p.args.clone();
    if !model.is_empty()
        && let Some(at) = args.iter().position(|a| a == "agent")
    {
        args.splice(at + 1..at + 1, ["--model".to_owned(), model.to_owned()]);
    }
    let mut agent = Agent::spawn(&p.command, &args)?;
    let hello = json!({
        "protocolVersion": 1,
        "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
        "clientInfo": {"name": "txtpromto", "title": "txtPromto", "version": env!("CARGO_PKG_VERSION")},
    });
    let info = agent.call("initialize", hello, cancel, QUICK, &mut |_| {})?;

    // Use a saved sign-in or a key. Never start a browser sign-in from here.
    let methods = info["authMethods"].as_array().cloned().unwrap_or_default();
    let saved = methods
        .iter()
        .filter_map(|m| m["id"].as_str())
        .find(|id| matches!(*id, "cached_token" | "xai.api_key"));
    if let Some(id) = saved {
        let how = json!({"methodId": id, "_meta": {"headless": true}});
        agent.call("authenticate", how, cancel, QUICK, &mut |_| {})?;
    }
    let cwd = agent.cwd.clone();
    let mut open = json!({"cwd": cwd, "mcpServers": []});
    if let Some(meta) = &p.session_meta {
        open["_meta"] = meta.clone();
    }
    let session = agent.call("session/new", open, cancel, QUICK, &mut |_| {})?;
    let id = session["sessionId"].as_str().ok_or("The assistant did not open a session")?.to_owned();

    let offered = [&session["models"], &info["_meta"]["modelState"]]
        .into_iter()
        .find(|m| m["availableModels"].is_array());
    let models = offered.map(parse).unwrap_or_default();
    Ok((agent, id, models))
}

pub fn run(req: &Request, cancel: &Cancel, text: &mut dyn FnMut(&str)) -> Result<(), String> {
    let (mut agent, session, _) = connect(&req.provider, &req.model, cancel)
        .map_err(|e| if e == "Stopped" { e } else { format!("{e}. {}", req.provider.setup) })?;
    let mut prompt = vec![json!({"type": "text", "text": format!("{}\n\n{}", req.system.trim(), req.flattened())})];
    prompt.extend(
        req.images.iter().map(|i| json!({"type": "image", "mimeType": "image/jpeg", "data": base64(i)})),
    );
    let mut stray = None;
    // Set when the agent reaches for a tool it was not given, to end the call.
    let halt = Cancel::linked(cancel);
    let done = agent.call(
        "session/prompt",
        json!({"sessionId": session, "prompt": prompt}),
        &halt,
        Duration::from_secs(300),
        &mut |msg: &Value| {
            let update = &msg["params"]["update"];
            if update["sessionUpdate"] == "agent_message_chunk"
                && let Some(t) = update["content"]["text"].as_str()
            {
                text(t);
            }
            if let Some(tool) = tool_name(update)
                && !req.provider.allowed_tools.contains(&tool)
            {
                stray = Some(tool);
                halt.set();
            }
        },
    );
    if let Some(tool) = stray {
        agent.kill();
        return Err(super::stray_tool(&tool));
    }
    let done = done?;
    match done["stopReason"].as_str() {
        Some("refusal") => Err("The model declined to answer this".into()),
        Some("max_tokens") => Err("The answer was cut off at the model's length limit".into()),
        _ => Ok(()),
    }
}

fn parse(offered: &Value) -> Vec<Model> {
    let rows = offered["availableModels"].as_array().into_iter().flatten();
    rows.filter_map(|m| {
        let id = m["modelId"].as_str()?;
        let name = m["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(id);
        Some(Model {
            id: id.into(),
            name: name.into(),
            standard: offered["currentModelId"] == id,
            ..Model::default()
        })
    })
    .collect()
}

/// The tool a session update reports, if it reports one starting.
fn tool_name(update: &Value) -> Option<String> {
    if update["sessionUpdate"] != "tool_call" {
        return None;
    }
    let meta = &update["_meta"];
    [&meta["x.ai/tool"]["name"], &meta["toolName"], &update["title"], &update["kind"]]
        .into_iter()
        .find_map(|v| v.as_str())
        .or(Some("unknown"))
        .map(str::to_owned)
}

pub fn probe(p: &Provider) -> Result<Vec<Model>, String> {
    connect(p, "", &Cancel::default()).map(|(_, _, models)| models)
}
