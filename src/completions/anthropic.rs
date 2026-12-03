//! Anthropic API (`/v1/messages`).

use super::{Chunk, Completions, FinishReason, Response, Stream, Usage, stream::*};
use crate::{Image, api::*, error::ResponseError, http, prelude::*, utils};

use reqwest::header::ACCEPT;
use std::collections::BTreeMap;

const DEFAULT_MAX_TOKENS: i32 = 8192;
const DEFAULT_VERSION: &str = "2023-06-01";

pub(super) async fn send<'a>(
    c: &Completions,
    messages: &'a mut Messages,
) -> Result<Stream<'a>, Error> {
    let body = build_body(c, messages)?;
    let key = c.resolve_api_key();
    let version = c.api_version.as_deref().unwrap_or(DEFAULT_VERSION);

    let mut request = c
        .client()?
        .post(c.url())
        .header(ACCEPT, "text/event-stream")
        .header("anthropic-version", version)
        .json(&body);

    if !key.is_empty() {
        request = request.header("x-api-key", key);
    }

    let response = http::check(request.send().await?).await?;
    Ok(Stream::new(messages, response, Box::new(AnthropicDecoder::default())))
}

// --- request ---

fn build_body(c: &Completions, messages: &Messages) -> Result<JsonValue, Error> {
    let (system, msgs) = convert_messages(messages)?;
    let max_tokens = if c.max_tokens > 0 {
        c.max_tokens
    } else {
        DEFAULT_MAX_TOKENS
    };

    let mut body = json!({
        "model": c.model,
        "max_tokens": max_tokens,
        "messages": msgs,
        "stream": true,
        // Anthropic accepts temperature in 0..=1 only
        "temperature": utils::f32_to_f64(c.temperature.clamp(0.0, 1.0)),
    });

    if !system.is_empty() {
        body["system"] = json!(system);
    }

    if let Some(schema) = &c.schema {
        body["output_config"] = schema.to_anthropic_format()?;
    }

    if !c.tools.is_empty() {
        let tools = c
            .tools
            .iter()
            .map(|t| t.to_anthropic_format())
            .collect::<Result<Vec<_>, _>>()?;
        body["tools"] = json!(tools);
    }

    Ok(body)
}

/// Converts the dialog into `(system blocks, messages)`.
///
/// Anthropic has no `system` / `tool` roles: the system prompt is a top-level field and tool
/// results are `tool_result` blocks of a user message.
fn convert_messages(messages: &Messages) -> Result<(Vec<JsonValue>, Vec<JsonValue>), Error> {
    let mut system = Vec::new();
    let mut out: Vec<JsonValue> = Vec::new();

    for msg in messages.sendable() {
        match msg.role {
            Role::System => {
                let text = msg.text();
                if !text.is_empty() {
                    system.push(json!({ "type": "text", "text": text }));
                }
            }

            Role::User => push_blocks(&mut out, "user", content_blocks(msg)?),

            Role::Assistant => {
                let mut blocks = content_blocks(msg)?;
                for call in &msg.tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": call.id,
                        "name": call.func.name,
                        "input": call.arguments_value(),
                    }));
                }
                push_blocks(&mut out, "assistant", blocks);
            }

            Role::Tool => {
                let content = if msg.has_images() {
                    json!(content_blocks(msg)?)
                } else {
                    json!(msg.text())
                };

                let result = json!({
                    "type": "tool_result",
                    "tool_use_id": msg.tool_call_id,
                    "content": content,
                });
                push_blocks(&mut out, "user", vec![result]);
            }
        }
    }

    Ok((system, out))
}

/// Text (non-empty only: Anthropic rejects empty text blocks) and image blocks.
fn content_blocks(msg: &Message) -> Result<Vec<JsonValue>, Error> {
    let mut blocks = Vec::new();

    for part in &msg.content {
        match part {
            Content::Text { text } if text.is_empty() => {}
            Content::Text { text } => blocks.push(json!({ "type": "text", "text": text })),
            Content::Image { image, .. } => blocks.push(image_block(image)?),
        }
    }
    Ok(blocks)
}

fn image_block(image: &Image) -> Result<JsonValue, Error> {
    if let Some((mime, data)) = image.parts() {
        Ok(json!({
            "type": "image",
            "source": { "type": "base64", "media_type": mime, "data": data }
        }))
    } else if image.is_remote() {
        Ok(json!({ "type": "image", "source": { "type": "url", "url": image.url } }))
    } else {
        Err(Error::InvalidBase64Url)
    }
}

/// Appends blocks to the last message if it has the same role (all tool results of one turn
/// must be in a single user message), otherwise creates a new message.
fn push_blocks(out: &mut Vec<JsonValue>, role: &str, blocks: Vec<JsonValue>) {
    if blocks.is_empty() {
        return;
    }

    if let Some(last) = out.last_mut()
        && last["role"] == role
        && let Some(arr) = last["content"].as_array_mut()
    {
        arr.extend(blocks);
        return;
    }

    out.push(json!({ "role": role, "content": blocks }));
}

// --- response ---

/// Anthropic stream decoder.
#[derive(Default)]
struct AnthropicDecoder {
    tools: BTreeMap<usize, PartialToolCall>,
    usage: Usage,
    seq: usize,
}

impl AnthropicDecoder {
    /// `input_tokens` doesn't include the cache, so it's added to get the real prompt size.
    fn read_usage(&mut self, u: &JsonValue, out: &mut Response) {
        let count = |key: &str| u.get(key).and_then(|v| v.as_u64()).map(|v| v as usize);

        let cache_read = count("cache_read_input_tokens").unwrap_or(0);
        let cache_write = count("cache_creation_input_tokens").unwrap_or(0);

        if let Some(input) = count("input_tokens").filter(|&n| n > 0) {
            self.usage.prompt_tokens = input + cache_read + cache_write;
            self.usage.cached_tokens = cache_read;
        }
        // usage of `message_delta` is cumulative
        if let Some(output) = count("output_tokens") {
            self.usage.completion_tokens = output;
        }

        self.usage.total_tokens = self.usage.prompt_tokens + self.usage.completion_tokens;
        out.usage = Some(self.usage.clone());
    }

    fn finish_tool(&mut self, idx: usize) -> Option<Chunk> {
        let tool = self.tools.remove(&idx)?;
        tool.finish(&mut self.seq).map(Chunk::Tool)
    }
}

fn str_at<'v>(v: &'v JsonValue, key: &str) -> Option<&'v str> {
    v.get(key).and_then(|s| s.as_str()).filter(|s| !s.is_empty())
}

impl Decoder for AnthropicDecoder {
    fn feed(&mut self, event: &JsonValue, out: &mut Response) -> Result<Vec<Chunk>, Error> {
        if let Some(err) = ResponseError::from_event(event) {
            return Err(Error::ResponseError(err));
        }

        let kind = event.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let idx = event.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
        let mut chunks = Vec::new();

        match kind {
            "message_start" => {
                if let Some(usage) = event.pointer("/message/usage") {
                    self.read_usage(usage, out);
                }
            }

            "content_block_start" => {
                let Some(block) = event.get("content_block") else {
                    return Ok(chunks);
                };

                match block.get("type").and_then(|t| t.as_str()) {
                    Some("tool_use") => {
                        let tool = PartialToolCall {
                            id: str_at(block, "id").unwrap_or("").to_string(),
                            name: str_at(block, "name").unwrap_or("").to_string(),
                            args_buf: String::new(),
                        };
                        self.tools.insert(idx, tool);
                    }
                    Some("text") => {
                        if let Some(text) = str_at(block, "text") {
                            chunks.push(Chunk::Text(text.to_string()));
                        }
                    }
                    Some("thinking") => {
                        if let Some(text) = str_at(block, "thinking") {
                            out.reasoning.push_str(text);
                        }
                    }
                    // redacted thinking, server tools, ...
                    _ => {}
                }
            }

            "content_block_delta" => {
                let Some(delta) = event.get("delta") else {
                    return Ok(chunks);
                };

                match delta.get("type").and_then(|t| t.as_str()) {
                    Some("text_delta") => {
                        if let Some(text) = str_at(delta, "text") {
                            chunks.push(Chunk::Text(text.to_string()));
                        }
                    }
                    Some("thinking_delta") => {
                        if let Some(text) = str_at(delta, "thinking") {
                            out.reasoning.push_str(text);
                        }
                    }
                    Some("input_json_delta") => {
                        if let Some(json) = str_at(delta, "partial_json")
                            && let Some(tool) = self.tools.get_mut(&idx)
                        {
                            tool.args_buf.push_str(json);
                        }
                    }
                    // signature_delta, citations_delta
                    _ => {}
                }
            }

            "content_block_stop" => chunks.extend(self.finish_tool(idx)),

            "message_delta" => {
                if let Some(reason) = event.pointer("/delta/stop_reason").and_then(|r| r.as_str()) {
                    out.finish_reason = Some(FinishReason::from_anthropic(reason));
                }
                if let Some(usage) = event.get("usage") {
                    self.read_usage(usage, out);
                }
            }

            // "message_stop", "ping" and unknown events:
            _ => {}
        }

        Ok(chunks)
    }

    fn finish(&mut self, _out: &mut Response) -> Vec<Chunk> {
        // the connection was closed before `content_block_stop`:
        let indexes: Vec<usize> = self.tools.keys().copied().collect();
        indexes
            .into_iter()
            .filter_map(|idx| self.finish_tool(idx))
            .collect()
    }
}
