use crate::{api::ToolCall, prelude::*};

/// Completions response chunk.
///
/// A stream yields only the two things you act on: text parts and complete tool calls.
/// Problems (server errors, broken connection, malformed events) come as `Err` of the
/// `Result<Chunk, Error>` item. Everything else the server reports - reasoning, token usage,
/// finish reason - is available from the [`Stream`](super::Stream) itself
/// (`reasoning()`, `usage()`, `finish_reason()`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Chunk {
    /// A part of the answer text (a model refusal is delivered as text too).
    Text(String),
    /// A complete tool call: the arguments are fully accumulated.
    Tool(ToolCall),
}
