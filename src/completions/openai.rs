//! OpenAI-compatible API (`/v1/chat/completions`).

use super::{Chunk, Completions, FinishReason, Response, Stream, Usage, stream::*};
use crate::{api::*, error::ResponseError, http, prelude::*, utils};

use reqwest::header::ACCEPT;
use std::collections::BTreeMap;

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
        request = request.bearer_auth(key);
    }

    let response = http::check(request.send().await?).await?;
    Ok(Stream::new(messages, response, Box::new(OpenAiDecoder::default())))
}

// --- request ---

fn build_body(c: &Completions, messages: &Messages) -> Result<JsonValue, Error> {
    let official = c.is_default_base_url();
    let msgs: Vec<JsonValue> = messages.sendable().map(message_json).collect();

    let mut body = json!({
        "model": c.model,
        "messages": msgs,
        "stream": true,
        "stream_options": { "include_usage": true },
        "temperature": utils::f32_to_f64(c.temperature),
    });

    // `-1` / `0` means "no limit" (LM Studio style): the field is just omitted
    if c.max_tokens > 0 {
        // the official API deprecated `max_tokens` in favour of `max_completion_tokens`
        let key = if official {
            "max_completion_tokens"
        } else {
            "max_tokens"
        };
        body[key] = json!(c.max_tokens);
    }

    if let Some(schema) = &c.schema {
        body["response_format"] = schema.to_openai_format_for(official)?;
    }

    if !c.tools.is_empty() {
        let tools = c
            .tools
            .iter()
            .map(|t| t.to_openai_format())
            .collect::<Result<Vec<_>, _>>()?;
        body["tools"] = json!(tools);
    }

    Ok(body)
}

fn content_part(part: &Content) -> JsonValue {
    match part {
        Content::Text { text } => json!({ "type": "text", "text": text }),
        Content::Image { image, detail } => {
            let mut img = json!({ "url": image.url });
            if let Some(detail) = detail {
                img["detail"] = json!(detail);
            }
            json!({ "type": "image_url", "image_url": img })
        }
    }
}

/// A plain string is understood by every server, parts are used only for images.
fn content_json(msg: &Message) -> JsonValue {
    if msg.has_images() {
        json!(msg.content.iter().map(content_part).collect::<Vec<_>>())
    } else {
        json!(msg.text())
    }
}

fn message_json(msg: &Message) -> JsonValue {
    match msg.role {
        Role::System => json!({ "role": "system", "content": msg.text() }),

        Role::User => json!({ "role": "user", "content": content_json(msg) }),

        Role::Assistant => {
            let text = msg.text();
            let mut v = json!({ "role": "assistant" });

            // `content` must be null (not "") when there is only a tool call
            v["content"] = if text.is_empty() && !msg.tool_calls.is_empty() {
                JsonValue::Null
            } else {
                json!(text)
            };

            if !msg.tool_calls.is_empty() {
                v["tool_calls"] = json!(msg.tool_calls);
            }
            v
        }

        Role::Tool => json!({
            "role": "tool",
            "tool_call_id": msg.tool_call_id,
            "content": content_json(msg),
        }),
    }
}

// --- response ---

/// OpenAI stream decoder.
#[derive(Default)]
struct OpenAiDecoder {
    tools: BTreeMap<usize, PartialToolCall>,
    last_tool: Option<usize>,
    seq: usize,
}

impl OpenAiDecoder {
    /// Accumulates one `tool_calls[]` delta.
    fn tool_delta(&mut self, delta: &JsonValue) {
        let id = delta.get("id").and_then(|v| v.as_str()).unwrap_or("");

        // some servers don't send `index`: a new call is detected by a new `id`
        let idx = match delta.get("index").and_then(|v| v.as_u64()) {
            Some(i) => i as usize,
            None => match self.last_tool {
                Some(last)
                    if id.is_empty() || self.tools.get(&last).is_some_and(|t| t.id == id) =>
                {
                    last
                }
                Some(last) => last + 1,
                None => 0,
            },
        };
        self.last_tool = Some(idx);

        let tool = self.tools.entry(idx).or_default();

        if !id.is_empty() {
            tool.id = id.to_string();
        }

        let Some(func) = delta.get("function") else {
            return;
        };

        // the name is sent once, some servers repeat it in every delta
        if let Some(name) = func.get("name").and_then(|v| v.as_str())
            && tool.name.is_empty()
        {
            tool.name = name.to_string();
        }

        match func.get("arguments") {
            Some(JsonValue::String(args)) => tool.args_buf.push_str(args),
            // some servers (Ollama) send the arguments as an object
            Some(args @ JsonValue::Object(_)) => tool.args_buf = args.to_string(),
            _ => {}
        }
    }

    /// Turns the accumulated tool calls into chunks.
    fn flush_tools(&mut self) -> Vec<Chunk> {
        let tools = std::mem::take(&mut self.tools);

        tools
            .into_values()
            .filter_map(|tool| tool.finish(&mut self.seq))
            .map(Chunk::Tool)
            .collect()
    }
}

fn non_empty<'v>(v: &'v JsonValue, key: &str) -> Option<&'v str> {
    v.get(key).and_then(|s| s.as_str()).filter(|s| !s.is_empty())
}

fn number(v: Option<&JsonValue>) -> usize {
    v.and_then(|v| v.as_u64()).unwrap_or(0) as usize
}

fn parse_usage(u: &JsonValue) -> Usage {
    let prompt = number(u.get("prompt_tokens"));
    let completion = number(u.get("completion_tokens"));
    let total = number(u.get("total_tokens"));

    Usage {
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: if total > 0 { total } else { prompt + completion },
        cached_tokens: number(u.pointer("/prompt_tokens_details/cached_tokens")),
        reasoning_tokens: number(u.pointer("/completion_tokens_details/reasoning_tokens")),
    }
}

impl Decoder for OpenAiDecoder {
    fn feed(&mut self, event: &JsonValue, out: &mut Response) -> Result<Vec<Chunk>, Error> {
        if let Some(err) = ResponseError::from_event(event) {
            return Err(Error::ResponseError(err));
        }

        let mut chunks = Vec::new();

        let choices = event.get("choices").and_then(|c| c.as_array());
        for choice in choices.into_iter().flatten() {
            // only the first candidate is read (`n > 1` is not supported)
            if choice.get("index").and_then(|i| i.as_u64()).unwrap_or(0) != 0 {
                continue;
            }

            if let Some(delta) = choice.get("delta") {
                for key in ["reasoning_content", "reasoning", "thinking"] {
                    if let Some(text) = non_empty(delta, key) {
                        out.reasoning.push_str(text);
                        break;
                    }
                }

                if let Some(text) = non_empty(delta, "content") {
                    chunks.push(Chunk::Text(text.to_string()));
                }

                // a refusal is the answer too
                if let Some(text) = non_empty(delta, "refusal") {
                    chunks.push(Chunk::Text(text.to_string()));
                }

                for call in delta
                    .get("tool_calls")
                    .and_then(|t| t.as_array())
                    .into_iter()
                    .flatten()
                {
                    self.tool_delta(call);
                }

                // legacy function calling
                if let Some(func) = delta.get("function_call") {
                    self.tool_delta(&json!({ "index": 0, "function": func }));
                }
            }

            if let Some(reason) = non_empty(choice, "finish_reason") {
                chunks.extend(self.flush_tools());
                out.finish_reason = Some(FinishReason::from_openai(reason));
            }
        }

        if let Some(usage) = event.get("usage").filter(|u| u.is_object()) {
            out.usage = Some(parse_usage(usage));
        }

        Ok(chunks)
    }

    fn finish(&mut self, _out: &mut Response) -> Vec<Chunk> {
        self.flush_tools()
    }
}
