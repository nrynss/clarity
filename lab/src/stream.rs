//! Server-sent events from `streamGenerateContent?alt=sse`, merged into one
//! `generateContent`-shaped response.
//!
//! The whole body is read first (the [`crate::http::Http`] trait returns it
//! whole), so this is pure text handling: split events, parse each `data:`
//! payload as one JSON chunk, merge. A body that is plain JSON instead of
//! events (one response object, or the array of chunks the endpoint returns
//! without `alt=sse`) is accepted as the chunks it holds.

use anyhow::{Result, bail};
use serde_json::{Map, Value, json};

/// The JSON chunks of a stream body, in order.
pub fn parse_chunks(text: &str) -> Result<Vec<Value>> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let v: Value = serde_json::from_str(trimmed)
            .map_err(|e| anyhow::anyhow!("the response is not valid JSON: {e}"))?;
        return Ok(match v {
            Value::Array(a) => a,
            other => vec![other],
        });
    }
    let mut chunks = Vec::new();
    let mut data: Vec<&str> = Vec::new();
    let mut event = 0usize;
    let mut flush = |data: &mut Vec<&str>, chunks: &mut Vec<Value>| -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        event += 1;
        let payload = data.join("\n");
        data.clear();
        if payload.trim().is_empty() || payload.trim() == "[DONE]" {
            return Ok(());
        }
        let v: Value = serde_json::from_str(&payload)
            .map_err(|e| anyhow::anyhow!("stream event {event} is not valid JSON: {e}"))?;
        chunks.push(v);
        Ok(())
    };
    for line in text.lines() {
        if line.is_empty() {
            flush(&mut data, &mut chunks)?;
        } else if let Some(rest) = line.strip_prefix("data:") {
            data.push(rest.strip_prefix(' ').unwrap_or(rest));
        }
        // `event:`, `id:`, `retry:` and `:` comment lines carry nothing here.
    }
    flush(&mut data, &mut chunks)?;
    Ok(chunks)
}

/// Every `details[].fieldViolations` pair (field, description) of an error
/// body, in order. Google's `INVALID_ARGUMENT` names the rejected field here.
/// Shared with the non-200 path in [`crate::distill`], so a mid-stream error
/// chunk prints exactly what a rejected call prints.
pub fn field_violations(error: Option<&Value>) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let Some(details) = error
        .and_then(|j| j.pointer("/error/details"))
        .and_then(Value::as_array)
    else {
        return out;
    };
    for detail in details {
        let Some(violations) = detail.get("fieldViolations").and_then(Value::as_array) else {
            continue;
        };
        for v in violations {
            out.push((
                v.get("field").and_then(Value::as_str).unwrap_or(""),
                v.get("description").and_then(Value::as_str).unwrap_or(""),
            ));
        }
    }
    out
}

/// Merge chunks into one `generateContent` response: all parts of candidate 0
/// in order, `finishReason` and `usageMetadata` from the last chunk that has
/// them, `promptFeedback`, `modelVersion` and `responseId` if any chunk has
/// them. An `error` object in any chunk, or no chunk at all, is an error.
pub fn merge_chunks(chunks: &[Value]) -> Result<Value> {
    if chunks.is_empty() {
        bail!("the stream held no chunks");
    }
    let mut parts: Vec<Value> = Vec::new();
    let mut role: Option<Value> = None;
    let mut finish: Option<Value> = None;
    let mut finish_message: Option<Value> = None;
    let mut top = Map::new();
    for (i, chunk) in chunks.iter().enumerate() {
        if let Some(err) = chunk.get("error") {
            let status = err
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("no status");
            // In full, like the non-200 path: the whole scrubbed stream is
            // already on disk, but the printed error should name the field on
            // its own (T2.1c).
            let message = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut msg = format!("stream chunk {} is an error ({status}): {message}", i + 1);
            for (field, description) in field_violations(Some(chunk)) {
                msg.push_str(&format!("\n  {field}: {description}"));
            }
            bail!("{msg}");
        }
        for key in [
            "usageMetadata",
            "promptFeedback",
            "modelVersion",
            "responseId",
        ] {
            if let Some(v) = chunk.get(key).filter(|v| !v.is_null()) {
                top.insert(key.to_string(), v.clone());
            }
        }
        if let Some(cand) = chunk.pointer("/candidates/0") {
            if let Some(ps) = cand.pointer("/content/parts").and_then(Value::as_array) {
                parts.extend(ps.iter().cloned());
            }
            if let Some(r) = cand.pointer("/content/role") {
                role = Some(r.clone());
            }
            if let Some(f) = cand.get("finishReason").filter(|f| !f.is_null()) {
                finish = Some(f.clone());
            }
            if let Some(m) = cand.get("finishMessage").filter(|m| !m.is_null()) {
                finish_message = Some(m.clone());
            }
        }
    }
    let mut content = json!({"parts": parts});
    if let Some(r) = role {
        content["role"] = r;
    }
    let mut cand = json!({"content": content});
    if let Some(f) = finish {
        cand["finishReason"] = f;
    }
    if let Some(m) = finish_message {
        cand["finishMessage"] = m;
    }
    let mut merged = Map::new();
    merged.insert("candidates".to_string(), json!([cand]));
    merged.extend(top);
    Ok(Value::Object(merged))
}

/// Parse a whole stream body and merge it.
pub fn merge_stream(text: &str) -> Result<Value> {
    merge_chunks(&parse_chunks(text)?)
}
