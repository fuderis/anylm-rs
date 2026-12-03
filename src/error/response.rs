//! Provider error payloads (`{"error": {...}}` and friends).

use crate::prelude::*;
use std::fmt;

/// The LM error message (normalized across OpenAI / Anthropic / Google / local servers).
#[derive(Debug, Clone, Default, Serialize)]
pub struct ResponseErrorMessage {
    /// Human-readable message.
    pub message: String,
    /// Provider error type (`invalid_request_error`, `rate_limit_error`, `INVALID_ARGUMENT`, ...).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Provider error code (numbers are converted to strings).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The request parameter that caused the error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    /// HTTP status code (if known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Any other fields of the payload.
    #[serde(flatten, skip_serializing_if = "HashMap::is_empty")]
    pub extra: HashMap<String, JsonValue>,
}

impl fmt::Display for ResponseErrorMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = self.message.trim();
        write!(f, "{}", if msg.is_empty() { "unknown error" } else { msg })?;

        let mut details = Vec::new();
        if let Some(status) = self.status {
            details.push(format!("HTTP {status}"));
        }
        if let Some(kind) = &self.kind {
            details.push(format!("type: {kind}"));
        }
        if let Some(code) = &self.code {
            details.push(format!("code: {code}"));
        }
        if let Some(param) = &self.param {
            details.push(format!("param: {param}"));
        }
        if !details.is_empty() {
            write!(f, " ({})", details.join(", "))?;
        }

        if !self.extra.is_empty() {
            if let Ok(extra) = json::to_string(&self.extra) {
                write!(f, ": {extra}")?;
            }
        }
        Ok(())
    }
}

/// The LM error structure
#[derive(Debug, Clone, Serialize)]
pub struct ResponseError {
    pub error: ResponseErrorMessage,
}

impl fmt::Display for ResponseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for ResponseError {}

fn stringify(v: &JsonValue) -> Option<String> {
    match v {
        JsonValue::String(s) if !s.is_empty() => Some(s.clone()),
        JsonValue::Number(n) => Some(n.to_string()),
        JsonValue::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

impl ResponseError {
    /// Parses an error from a JSON value.
    ///
    /// Understands:
    /// * `{"error": {"message", "type", "code", "param"}}` (OpenAI, Anthropic, Google, ...),
    /// * `{"error": "text"}` (LM Studio, Ollama, proxies),
    /// * `{"message": "text"}` (some gateways).
    pub fn from_value(value: &JsonValue) -> Option<Self> {
        let obj = value.as_object()?;

        let message = match obj.get("error") {
            Some(JsonValue::Object(err)) => {
                let mut msg = ResponseErrorMessage {
                    message: err
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    kind: err.get("type").and_then(stringify),
                    code: err.get("code").and_then(stringify),
                    param: err.get("param").and_then(stringify),
                    status: None,
                    extra: HashMap::new(),
                };

                // Google puts a textual status ("INVALID_ARGUMENT") next to the numeric code:
                if msg.kind.is_none() {
                    msg.kind = err.get("status").and_then(stringify);
                }

                for (k, v) in err {
                    if !matches!(k.as_str(), "message" | "type" | "code" | "param" | "status")
                        && !v.is_null()
                    {
                        msg.extra.insert(k.clone(), v.clone());
                    }
                }

                if msg.message.is_empty() {
                    msg.message = "the server returned an error without a message".to_string();
                }
                msg
            }
            Some(JsonValue::String(s)) if !s.is_empty() => ResponseErrorMessage {
                message: s.clone(),
                code: obj.get("code").and_then(stringify),
                ..Default::default()
            },
            Some(JsonValue::Null) | None => {
                let message = obj.get("message")?.as_str()?;
                if message.is_empty() || obj.contains_key("choices") {
                    return None;
                }
                ResponseErrorMessage {
                    message: message.to_string(),
                    code: obj.get("code").and_then(stringify),
                    ..Default::default()
                }
            }
            Some(other) => ResponseErrorMessage {
                message: other.to_string(),
                ..Default::default()
            },
        };

        Some(Self { error: message })
    }

    /// Extracts an error from a streamed event (`{"error": ...}`), `None` for normal events.
    pub(crate) fn from_event(event: &JsonValue) -> Option<Self> {
        let obj = event.as_object()?;
        if obj.get("error").is_some_and(|e| !e.is_null()) {
            return Self::from_value(event);
        }
        None
    }

    /// Parse string from response buffer
    pub fn from_str(s: &str) -> Option<Self> {
        let value = json::from_str::<JsonValue>(s).ok()?;
        Self::from_value(&value)
    }
}
