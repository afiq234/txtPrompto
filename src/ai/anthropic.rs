//! The Anthropic Messages API.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Cancel, Model, Request, base64, http, process::Agent};
use crate::data::Provider;

const VERSION: &str = "2026-10-21";

/// Header name and value: an API key, or the `ant auth login` sign-in.
fn credential(p: &Provider) -> Result<(&'static str, String), String> {
    if let Some(key) = http::key(p) {
        return Ok(("x-api-key", key));
    }
    let mut ant = Agent::spawn("ant", &["auth", "print-credentials", "--access-token"])
        .map_err(|_| "No API key or sign-in found".to_owned())?;
    ant.close_stdin();
    match ant.raw_line(Duration::from_secs(20)) {
        Some(token) if !token.trim().is_empty() => Ok(("authorization", format!("Bearer {}", token.trim()))),
        _ => Err("No API key or sign-in found".into()),
    }
}

pub fn run(req: &Request, cancel: &Cancel, text: &mut dyn FnMut(&str)) -> Result<(), String> {
    let (name, value) = credential(&req.provider).map_err(|e| format!("{e}. {}", req.provider.setup))?;
    let request = http::agent()
        .post(format!("{}/messages", req.provider.base_url))
        .header(name, value)
        .header("anthropic-version", VERSION)
        .header("anthropic-beta", "server-side-fallback-2026-07-01");
    http::stream(request, &body(req), cancel, &mut |event| {
        if let Some(t) = http::anthropic_delta(event)? {
            text(t);
        }
        Ok(event["type"] != "message_stop")
    })
}

fn body(req: &Request) -> Value {
    let last = req.turns.len().saturating_sub(1);
    let messages: Vec<Value> = req
        .turns
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut content = Vec::new();
            if i == last {
                content.extend(req.images.iter().map(|img| {
                    json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": base64(img)}})
                }));
            }
            content.push(json!({"type": "text", "text": t.text}));
            json!({"role": if t.from_reader { "user" } else { "assistant" }, "content": content})
        })
        .collect();
    let mut body = json!({
        "model": req.model,
        "max_tokens": 64000,
        "stream": true,
        "system": req.system,
        "messages": messages,
        // Follow-up questions reread the same page, so cache the conversation.
        "cache_control": {"type": "ephemeral"},
    });
    if !req.effort.is_empty() {
        body["output_config"] = json!({"effort": req.effort});
    }
    // Haiku has no fallback model to hand a declined request to.
    if !req.model.contains("haiku") {
        body["fallbacks"] = json!("default");
    }
    body
}

pub fn probe(p: &Provider) -> Result<Vec<Model>, String> {
    let (name, value) = credential(p)?;
    let request = http::agent()
        .get(format!("{}/models?limit=100", p.base_url))
        .header(name, value)
        .header("anthropic-version", VERSION)
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .build();
    // Without a list there are still the models in the table.
    let Ok(mut response) = request.call() else { return Ok(Vec::new()) };
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    match status {
        401 | 403 => Err(http::explain(status, &text)),
        200 => Ok(parse(p, &serde_json::from_str(&text).unwrap_or_default())),
        _ => Ok(Vec::new()),
    }
}

/// The models in the table come first, in its order. The rest are extra.
fn parse(p: &Provider, list: &Value) -> Vec<Model> {
    let place = |id: &str| p.models.iter().position(|m| m == id).unwrap_or(usize::MAX);
    let mut models: Vec<Model> = list["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let mut model = Model::known(p, m["id"].as_str()?);
            if let Some(name) = m["display_name"].as_str() {
                model.name = name.into();
            }
            let effort = &m["capabilities"]["effort"];
            if effort.is_object() {
                model.efforts.retain(|e| effort["supported"] != false && effort[e.as_str()]["supported"] == true);
            }
            model.more = !p.models.is_empty() && place(&model.id) == usize::MAX;
            Some(model)
        })
        .collect();
    models.sort_by_key(|m| place(&m.id));
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_models_the_api_lists() {
        let t = crate::data::Tables::builtin();
        let yes = json!({"supported": true});
        let made = parse(
            t.provider("anthropic-api"),
            &json!({"data": [
                {"id": "claude-new-9", "display_name": "Claude New 9"},
                {"id": "claude-opus-5-5", "display_name": "Claude Opus 5.5",
                 "capabilities": {"effort": {"supported": true, "low": yes, "max": yes}}},
                {"id": "claude-haiku-4-5", "capabilities": {"effort": {"supported": false}}},
            ]}),
        );
        assert_eq!((made[0].id.as_str(), made[0].more), ("claude-opus-5-5", false), "ours come first");
        assert_eq!(made[0].efforts, ["low", "max"]);
        assert_eq!((made[1].id.as_str(), made[1].more), ("claude-new-9", true));
        assert_eq!((made[2].name.as_str(), made[2].efforts.len()), ("Claude Haiku 4.5", 0));
    }
}
