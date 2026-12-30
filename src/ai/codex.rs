//! Codex through its app-server, the interface its own editor plugins use.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Cancel, Model, Request, base64, process::Agent};
use crate::data::Provider;

const QUICK: Duration = Duration::from_secs(30);

/// Thread items that mean Codex is doing something other than answering.
const ACTIONS: [&str; 8] = [
    "commandExecution",
    "fileChange",
    "mcpToolCall",
    "dynamicToolCall",
    "collabAgentToolCall",
    "webSearch",
    "imageView",
    "imageGeneration",
];

fn connect(p: &Provider, cancel: &Cancel) -> Result<Agent, String> {
    let mut args = p.args.clone();
    loop {
        match connect_with(p, &args, cancel) {
            // Codex refuses to start over a setting its version does not have.
            // A feature it does not know cannot be on, so leave that one out.
            Err(e) => match unknown_setting(&e, &args) {
                Some(at) => drop(args.drain(at - 1..=at)),
                None => return Err(e),
            },
            ok => return ok,
        }
    }
}

/// Where in `args` the setting is that Codex says it does not know.
fn unknown_setting(error: &str, args: &[String]) -> Option<usize> {
    let name = error.split_once("unknown configuration field `")?.1.split('`').next()?;
    let at = args.iter().position(|a| a.strip_prefix(name).is_some_and(|rest| rest.starts_with('=')))?;
    (at > 0 && args[at - 1] == "-c" && name.starts_with("features.")).then_some(at)
}

fn connect_with(p: &Provider, args: &[String], cancel: &Cancel) -> Result<Agent, String> {
    let mut agent = Agent::spawn(&p.command, args)?;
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
    let mut start = json!({"threadId": started["thread"]["id"], "input": input});
    if !req.effort.is_empty() {
        start["effort"] = json!(req.effort);
    }
    let turn = agent
        .request("turn/start", start)?;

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
            Some("item/started") if params["item"]["type"].as_str().is_some_and(|t| ACTIONS.contains(&t)) => {
                agent.kill();
                return Err(super::stray_tool(params["item"]["type"].as_str().unwrap_or_default()));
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

pub fn probe(p: &Provider) -> Result<Vec<Model>, String> {
    let cancel = Cancel::default();
    let mut agent = connect(p, &cancel)?;
    let list = agent.call("model/list", json!({}), &cancel, QUICK, &mut |_| {})?;
    Ok(parse(&list["data"]))
}

fn parse(models: &Value) -> Vec<Model> {
    let rows = models.as_array().into_iter().flatten().filter(|m| m["hidden"] != true);
    rows.filter_map(|m| {
        let id = m["model"].as_str()?;
        let levels = m["supportedReasoningEfforts"].as_array().into_iter().flatten();
        Some(Model {
            id: id.into(),
            name: m["displayName"].as_str().filter(|n| !n.is_empty()).unwrap_or(id).into(),
            efforts: levels.filter_map(|l| l["reasoningEffort"].as_str().map(str::to_owned)).collect(),
            effort: m["defaultReasoningEffort"].as_str().unwrap_or_default().into(),
            standard: m["isDefault"] == true,
            more: false,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_models_codex_lists() {
        let made = parse(&json!([
            {"model": "gpt-a", "displayName": "GPT-A", "isDefault": true, "defaultReasoningEffort": "medium",
             "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "medium"}]},
            {"model": "gpt-b"},
            {"model": "gpt-c", "hidden": true},
        ]));
        assert_eq!(made.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["GPT-A", "gpt-b"]);
        assert_eq!((made[0].efforts.len(), made[0].effort.as_str(), made[0].standard), (2, "medium", true));
        assert!(made[1].efforts.is_empty());
    }

    #[test]
    fn only_unknown_features_are_dropped() {
        let args = ["-c", "features.goals=false", "-c", "sandbox=x", "app-server"].map(String::from);
        let err = |f: &str| format!("stopped: Error: unknown configuration field `{f}` for -c/--config.");
        assert_eq!(unknown_setting(&err("features.goals"), &args), Some(1));
        assert_eq!(unknown_setting(&err("sandbox"), &args), None);
        assert_eq!(unknown_setting("Codex is not signed in", &args), None);
    }
}
