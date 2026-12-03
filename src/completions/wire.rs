//! Helpers shared by the provider-specific request builders.

use crate::{api::*, prelude::*};

/// Joins all text parts of the message.
pub(crate) fn text_of(msg: &Message) -> String {
    msg.content
        .iter()
        .filter_map(|c| c.as_text())
        .collect::<Vec<_>>()
        .join("")
}

/// Returns true if the message contains images.
pub(crate) fn has_images(msg: &Message) -> bool {
    msg.content
        .iter()
        .any(|c| matches!(c, Content::Image { .. }))
}

/// Parses tool call arguments into a JSON object (`{}` if empty or invalid).
pub(crate) fn tool_input(call: &ToolCall) -> JsonValue {
    match json::from_str::<JsonValue>(call.func.json_str.trim()) {
        Ok(v) if v.is_object() => v,
        _ => json!({}),
    }
}

/// Tool result text as a JSON object (for APIs that require an object).
pub(crate) fn tool_result_object(text: &str) -> JsonValue {
    match json::from_str::<JsonValue>(text.trim()) {
        Ok(v) if v.is_object() => v,
        _ => json!({ "result": text }),
    }
}

/// Generates an unique tool call id when the server didn't provide one.
pub(crate) fn fallback_tool_id(name: &str, seq: &mut usize) -> String {
    *seq += 1;
    format!("call_{name}_{seq}")
}

/// `f32` -> `f64` without the binary noise (`0.7` stays `0.7`, not `0.699999988...`).
pub(crate) fn num(v: f32) -> f64 {
    v.to_string().parse::<f64>().unwrap_or(v as f64)
}
