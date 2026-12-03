use crate::{api::ToolCall, prelude::*};

/// Token usage of a completion.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Prompt (input) tokens.
    pub prompt_tokens: usize,
    /// Generated (output) tokens, including reasoning ones.
    pub completion_tokens: usize,
    /// Total tokens.
    pub total_tokens: usize,
    /// Prompt tokens served from the provider cache.
    pub cached_tokens: usize,
    /// Tokens spent on reasoning ("thinking").
    pub reasoning_tokens: usize,
}

/// The reason why the generation has stopped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    /// The model finished its answer (or hit a stop sequence).
    Stop,
    /// The `max_tokens` limit was reached - the answer is truncated.
    Length,
    /// The model requests tool calls.
    ToolCalls,
    /// The answer was stopped by a safety filter / refusal.
    ContentFilter,
    /// Any other provider-specific reason.
    Other(String),
}

impl FinishReason {
    pub(crate) fn from_openai(s: &str) -> Self {
        match s {
            "stop" => Self::Stop,
            "length" => Self::Length,
            "tool_calls" | "function_call" => Self::ToolCalls,
            "content_filter" => Self::ContentFilter,
            other => Self::Other(other.to_string()),
        }
    }

    pub(crate) fn from_anthropic(s: &str) -> Self {
        match s {
            "end_turn" | "stop_sequence" => Self::Stop,
            "max_tokens" | "model_context_window_exceeded" => Self::Length,
            "tool_use" => Self::ToolCalls,
            "refusal" => Self::ContentFilter,
            other => Self::Other(other.to_string()),
        }
    }

    pub(crate) fn from_google(s: &str, has_tool_calls: bool) -> Self {
        match s {
            "STOP" if has_tool_calls => Self::ToolCalls,
            "STOP" => Self::Stop,
            "MAX_TOKENS" => Self::Length,
            "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII"
            | "IMAGE_SAFETY" => Self::ContentFilter,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Everything the server said in one completion.
///
/// Filled while the stream is read; returned by `Stream::collect` / `Completions::complete`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Response {
    /// The answer text (a refusal is included).
    pub text: String,
    /// The reasoning ("thinking") text.
    pub reasoning: String,
    /// Requested tool calls.
    pub tool_calls: Vec<ToolCall>,
    /// Token usage (if the server reported it).
    pub usage: Option<Usage>,
    /// Why the generation stopped (if the server reported it).
    pub finish_reason: Option<FinishReason>,
}

impl Response {
    /// True if the server sent nothing meaningful at all.
    pub(crate) fn is_blank(&self) -> bool {
        self.text.is_empty()
            && self.reasoning.is_empty()
            && self.tool_calls.is_empty()
            && self.usage.is_none()
            && self.finish_reason.is_none()
    }
}
