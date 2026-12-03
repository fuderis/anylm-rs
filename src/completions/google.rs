//! Google Gemini API (`:streamGenerateContent`).

use super::{Chunk, Completions, FinishReason, Response, Stream, Usage, stream::*};
use crate::{Image, api::*, error::ResponseError, http, prelude::*, utils};

use reqwest::header::ACCEPT;

pub(super) async fn send<'a>(
    c: &Completions,
    messages: &'a mut Messages,
) -> Result<Stream<'a>, Error> {
    let body = build_body(c, messages)?;
    let key = c.resolve_api_key();

    let mut request = c
        .client()?
        .post(c.url())
        .header(ACCEPT, "text/event-stream")
        .json(&body);

    if !key.is_empty() {
        request = request.header("x-goog-api-key", key);
    }

    let response = http::check(request.send().await?).await?;
    Ok(Stream::new(messages, response, Box::new(GoogleDecoder::default())))
}

// --- request ---

fn build_body(c: &Completions, messages: &Messages) -> Result<JsonValue, Error> {
    let (system, contents) = convert_messages(messages)?;

    let mut config = json!({
        // Gemini accepts temperature in 0..=2 only
        "temperature": utils::f32_to_f64(c.temperature.clamp(0.0, 2.0)),
    });

    if c.max_tokens > 0 {
        config["maxOutputTokens"] = json!(c.max_tokens);
    }

    if let Some(schema) = &c.schema
        && let Some(extra) = schema.to_google_format()?.as_object()
    {
        for (key, value) in extra {
            config[key.as_str()] = value.clone();
        }
    }

    // Gemini rejects unknown fields, so only the documented ones are sent:
    let mut body = json!({
        "contents": contents,
        "generationConfig": config,
    });

    if let Some(system) = system {
        body["system_instruction"] = system;
    }

    if !c.tools.is_empty() {
        let declarations = c
            .tools
            .iter()
            .map(declaration)
            .collect::<Result<Vec<_>, _>>()?;

        body["tools"] = json!([{ "function_declarations": declarations }]);
    }

    Ok(body)
}

/// Function declaration of one tool.
fn declaration(tool: &Tool) -> Result<JsonValue, Error> {
    let mut decl = tool.to_json_tool()?;
    JsonSchema::strip_keys(&mut decl, &["additionalProperties"]);

    // Gemini rejects objects without properties: a tool without arguments has no `parameters`
    let no_params = decl
        .pointer("/parameters/properties")
        .and_then(|p| p.as_object())
        .is_none_or(|p| p.is_empty());

    if no_params && let Some(obj) = decl.as_object_mut() {
        obj.remove("parameters");
    }

    Ok(decl)
}

/// Converts the dialog into `(system_instruction, contents)`.
///
/// Gemini has only `user` / `model` roles: tool results are `functionResponse` parts of a user
/// content, and they need the function *name*, which a tool message doesn't have (only the call id).
fn convert_messages(messages: &Messages) -> Result<(Option<JsonValue>, Vec<JsonValue>), Error> {
    let names: HashMap<&str, &str> = messages
        .sendable()
        .flat_map(|m| &m.tool_calls)
        .map(|call| (call.id.as_str(), call.func.name.as_str()))
        .collect();

    let mut system: Vec<JsonValue> = Vec::new();
    let mut out: Vec<JsonValue> = Vec::new();

    for msg in messages.sendable() {
        match msg.role {
            Role::System => {
                let text = msg.text();
                if !text.is_empty() {
                    system.push(json!({ "text": text }));
                }
            }

            Role::User => push_parts(&mut out, "user", content_parts(msg)?),

            Role::Assistant => {
                let mut parts = content_parts(msg)?;
                for call in &msg.tool_calls {
                    parts.push(json!({
                        "functionCall": {
                            "name": call.func.name,
                            "args": call.arguments_value(),
                        }
                    }));
                }
                push_parts(&mut out, "model", parts);
            }

            Role::Tool => {
                let name = names
                    .get(msg.tool_call_id.as_str())
                    .copied()
                    .unwrap_or(msg.tool_call_id.as_str());

                let mut parts = vec![json!({
                    "functionResponse": {
                        "name": name,
                        "response": tool_result(&msg.text()),
                    }
                })];

                for part in &msg.content {
                    if let Content::Image { image, .. } = part {
                        parts.push(image_part(image)?);
                    }
                }
                push_parts(&mut out, "user", parts);
            }
        }
    }

    let system = (!system.is_empty()).then(|| json!({ "parts": system }));
    Ok((system, out))
}

/// Text (non-empty only) and image parts.
fn content_parts(msg: &Message) -> Result<Vec<JsonValue>, Error> {
    let mut parts = Vec::new();

    for part in &msg.content {
        match part {
            Content::Text { text } if text.is_empty() => {}
            Content::Text { text } => parts.push(json!({ "text": text })),
            Content::Image { image, .. } => parts.push(image_part(image)?),
        }
    }
    Ok(parts)
}

fn image_part(image: &Image) -> Result<JsonValue, Error> {
    match image.parts() {
        Some((mime, data)) => Ok(json!({ "inline_data": { "mime_type": mime, "data": data } })),
        None if image.is_remote() => Err(Error::Unsupported(
            "the Google API can't load remote image urls, use a base64 data url \
             (Image::from_file / Image::from_base64)"
                .to_string(),
        )),
        None => Err(Error::InvalidBase64Url),
    }
}

/// `functionResponse.response` must be an object.
fn tool_result(text: &str) -> JsonValue {
    match json::from_str::<JsonValue>(text.trim()) {
        Ok(v) if v.is_object() => v,
        _ => json!({ "result": text }),
    }
}

/// Appends parts to the last content if it has the same role (all function responses of one
/// turn must be in a single content), otherwise creates a new content.
fn push_parts(out: &mut Vec<JsonValue>, role: &str, parts: Vec<JsonValue>) {
    if parts.is_empty() {
        return;
    }

    if let Some(last) = out.last_mut()
        && last["role"] == role
        && let Some(arr) = last["parts"].as_array_mut()
    {
        arr.extend(parts);
        return;
    }

    out.push(json!({ "role": role, "parts": parts }));
}

// --- response ---

/// Google Gemini stream decoder.
#[derive(Default)]
struct GoogleDecoder {
    has_tool_calls: bool,
    seq: usize,
}

fn number(v: Option<&JsonValue>) -> usize {
    v.and_then(|v| v.as_u64()).unwrap_or(0) as usize
}

impl Decoder for GoogleDecoder {
    fn feed(&mut self, event: &JsonValue, out: &mut Response) -> Result<Vec<Chunk>, Error> {
        if let Some(err) = ResponseError::from_event(event) {
            return Err(Error::ResponseError(err));
        }

        // the prompt itself was rejected:
        if let Some(reason) = event
            .pointer("/promptFeedback/blockReason")
            .and_then(|r| r.as_str())
        {
            let details = event
                .pointer("/promptFeedback/blockReasonMessage")
                .and_then(|r| r.as_str())
                .map(|m| format!(": {m}"))
                .unwrap_or_default();

            return Err(Error::Blocked(format!("prompt blocked ({reason}){details}")));
        }

        let mut chunks = Vec::new();

        let candidate = event
            .get("candidates")
            .and_then(|c| c.as_array())
            .and_then(|c| c.first());

        if let Some(candidate) = candidate {
            let parts = candidate.pointer("/content/parts").and_then(|p| p.as_array());

            for part in parts.into_iter().flatten() {
                if let Some(call) = part.get("functionCall") {
                    chunks.extend(self.tool_call(call));
                } else if let Some(text) = part.get("text").and_then(|t| t.as_str())
                    && !text.is_empty()
                {
                    if part.get("thought").and_then(|t| t.as_bool()).unwrap_or(false) {
                        out.reasoning.push_str(text);
                    } else {
                        chunks.push(Chunk::Text(text.to_string()));
                    }
                }
            }

            if let Some(reason) = candidate.get("finishReason").and_then(|r| r.as_str()) {
                out.finish_reason = Some(FinishReason::from_google(reason, self.has_tool_calls));
            }
        }

        // usage is cumulative: the latest value wins
        if let Some(u) = event.get("usageMetadata").filter(|u| u.is_object()) {
            let prompt = number(u.get("promptTokenCount"));
            let candidates = number(u.get("candidatesTokenCount"));
            let thoughts = number(u.get("thoughtsTokenCount"));
            let total = number(u.get("totalTokenCount"));

            out.usage = Some(Usage {
                prompt_tokens: prompt,
                completion_tokens: candidates + thoughts,
                total_tokens: if total > 0 {
                    total
                } else {
                    prompt + candidates + thoughts
                },
                cached_tokens: number(u.get("cachedContentTokenCount")),
                reasoning_tokens: thoughts,
            });
        }

        Ok(chunks)
    }

    fn finish(&mut self, _out: &mut Response) -> Vec<Chunk> {
        Vec::new()
    }
}

impl GoogleDecoder {
    /// Gemini sends function calls whole (not in pieces).
    fn tool_call(&mut self, call: &JsonValue) -> Option<Chunk> {
        let tool = PartialToolCall {
            id: call
                .get("id")
                .and_then(|i| i.as_str())
                .unwrap_or("")
                .to_string(),
            name: call
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string(),
            args_buf: call.get("args").map(|a| a.to_string()).unwrap_or_default(),
        };

        let call = tool.finish(&mut self.seq)?;
        self.has_tool_calls = true;
        Some(Chunk::Tool(call))
    }
}
