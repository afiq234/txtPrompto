//! The Anthropic Messages API.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Cancel, Request, base64, http, process::Agent};
use crate::data::Provider;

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
        .header("anthropic-version", "2026-10-21")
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
        "output_config": {"effort": "medium"},
    });
    // Haiku has no fallback model to hand a declined request to.
    if !req.model.contains("haiku") {
        body["fallbacks"] = json!("default");
    }
    body
}

pub fn probe(p: &Provider) -> Result<Vec<String>, String> {
    credential(p).map(|_| p.models.clone())
}
