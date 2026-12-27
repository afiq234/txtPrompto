//! What the HTTP transports share: requests, keys and event streams.

use std::{
    io::{BufRead, BufReader},
    time::Duration,
};

use serde_json::Value;

use super::Cancel;
use crate::data::Provider;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        // Local models may load for a while before the first word.
        .timeout_recv_response(Some(Duration::from_secs(300)))
        .build()
        .new_agent()
}

/// A key from the environment, or from keys.env in the config folder, which
/// also works when the app is started from an icon.
pub fn key(p: &Provider) -> Option<String> {
    if p.key_env.is_empty() {
        return None;
    }
    let clean = |s: &str| s.trim().trim_matches(['"', '\'']).to_owned();
    let from_env = std::env::var(&p.key_env).ok().map(|s| clean(&s)).filter(|s| !s.is_empty());
    from_env.or_else(|| {
        let text = std::fs::read_to_string(crate::data::config_dir()?.join("keys.env")).ok()?;
        text.lines().find_map(|l| {
            let (name, value) = l.trim().trim_start_matches("export ").split_once('=')?;
            (name.trim() == p.key_env).then(|| clean(value)).filter(|v| !v.is_empty())
        })
    })
}

/// POST and hand each server-sent event to `event` until it returns false.
pub fn stream(
    request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &Value,
    cancel: &Cancel,
    event: &mut dyn FnMut(&Value) -> Result<bool, String>,
) -> Result<(), String> {
    let mut response = request.send_json(body).map_err(|e| format!("Could not reach the model: {e}"))?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        return Err(explain(status, &text));
    }
    for line in BufReader::new(response.into_body().into_reader()).lines() {
        if cancel.is_set() {
            return Err("Stopped".into());
        }
        let line = line.map_err(|e| format!("The connection to the model broke: {e}"))?;
        let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
        if data == "[DONE]" {
            return Ok(());
        }
        if let Ok(v) = serde_json::from_str::<Value>(data)
            && !event(&v)?
        {
            return Ok(());
        }
    }
    Err("The connection to the model ended early".into())
}

pub fn explain(status: u16, body: &str) -> String {
    let parsed: Value = serde_json::from_str(body).unwrap_or_default();
    let detail = parsed["error"]["message"].as_str().or_else(|| parsed["error"].as_str()).unwrap_or(body);
    let detail: String = detail.chars().take(300).collect();
    match status {
        401 | 403 => format!("The key was not accepted: {detail}"),
        429 => format!("Too many requests, or out of credit: {detail}"),
        _ => format!("The model returned an error ({status}): {detail}"),
    }
}

/// Text in one Anthropic stream event, or the reason the answer ended badly.
/// Claude Code forwards these same events.
pub fn anthropic_delta(event: &Value) -> Result<Option<&str>, String> {
    match event["type"].as_str() {
        Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
            Ok(event["delta"]["text"].as_str())
        }
        Some("message_delta") => match event["delta"]["stop_reason"].as_str() {
            Some("refusal") => Err("Claude declined to answer this".into()),
            Some("max_tokens") => Err("The answer was cut off at the model's length limit".into()),
            _ => Ok(None),
        },
        Some("error") => Err(event["error"]["message"].as_str().unwrap_or("Claude reported an error").into()),
        _ => Ok(None),
    }
}
