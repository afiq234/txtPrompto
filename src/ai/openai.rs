//! Any server that speaks OpenAI's chat completions: Ollama, LM Studio,
//! llama.cpp, vLLM, OpenAI, xAI and many more.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Cancel, Model, Request, base64, http};
use crate::data::Provider;

pub fn run(req: &Request, cancel: &Cancel, text: &mut dyn FnMut(&str)) -> Result<(), String> {
    if req.model.is_empty() {
        return Err(format!("No model chosen. {}", req.provider.setup));
    }
    let mut request = http::agent().post(format!("{}/chat/completions", req.provider.base_url));
    if let Some(key) = http::key(&req.provider) {
        request = request.header("authorization", format!("Bearer {key}"));
    }
    http::stream(request, &body(req), cancel, &mut |event| {
        if let Some(e) = event.get("error") {
            return Err(e["message"].as_str().unwrap_or("The model reported an error").into());
        }
        let choice = &event["choices"][0];
        if let Some(t) = choice["delta"]["content"].as_str().filter(|t| !t.is_empty()) {
            text(t);
        }
        match choice["finish_reason"].as_str() {
            Some("length") => Err("The answer was cut off at the model's length limit".into()),
            Some("content_filter") => Err("The model declined to answer this".into()),
            Some(_) => Ok(false),
            None => Ok(true),
        }
    })
}

fn body(req: &Request) -> Value {
    let last = req.turns.len().saturating_sub(1);
    let mut messages = vec![json!({"role": "system", "content": req.system})];
    for (i, t) in req.turns.iter().enumerate() {
        let role = if t.from_reader { "user" } else { "assistant" };
        if i < last || req.images.is_empty() {
            messages.push(json!({"role": role, "content": t.text}));
            continue;
        }
        let mut content = vec![json!({"type": "text", "text": t.text})];
        content.extend(req.images.iter().map(
            |img| json!({"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{}", base64(img))}}),
        ));
        messages.push(json!({"role": role, "content": content}));
    }
    let mut body = json!({"model": req.model, "stream": true, "messages": messages});
    if !req.effort.is_empty() {
        body["reasoning_effort"] = json!(req.effort);
    }
    body
}

pub fn probe(p: &Provider) -> Result<Vec<Model>, String> {
    let key = http::key(p);
    if !p.key_env.is_empty() && key.is_none() {
        return Err("No API key found".into());
    }
    let mut request = http::agent()
        .get(format!("{}/models", p.base_url))
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .build();
    if let Some(key) = key {
        request = request.header("authorization", format!("Bearer {key}"));
    }
    let mut response = request.call().map_err(|_| "Not running".to_owned())?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        return Err(http::explain(status, &text));
    }
    let list: Value = serde_json::from_str(&text).map_err(|_| "Unexpected reply from the server")?;
    let models: Vec<Model> = list["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().map(|id| Model::known(p, id)))
        .collect();
    if models.is_empty() { Err("No models installed".into()) } else { Ok(models) }
}
