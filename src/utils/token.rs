use crate::api::{Content, ToolCall};
use std::sync::OnceLock;
use tiktoken_rs::CoreBPE;

/// Returns the shared tokenizer (built once: loading the BPE ranks is expensive).
fn bpe() -> &'static CoreBPE {
    static BPE: OnceLock<CoreBPE> = OnceLock::new();
    BPE.get_or_init(|| tiktoken_rs::cl100k_base().expect("Failed to create tokenizer"))
}

/// Tokenizes text.
pub fn tokenize(text: &str) -> Vec<u32> {
    bpe().encode_with_special_tokens(text)
}

/// Returns tokens count in string.
pub fn count_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    tokenize(text).len()
}

/// Helper method to return the content tokens count.
pub fn content_tokens(content: &[Content]) -> usize {
    content
        .iter()
        .map(|c| match c {
            Content::Text { text } => count_tokens(text),
            Content::Image { detail, .. } => match detail.as_deref() {
                Some("high") => 170,
                Some("auto") => 110,
                _ => 85, // low (by default)
            },
        })
        .sum::<usize>()
}

/// Helper method to return the tool calls tokens count.
pub fn tool_calls_tokens(calls: &[ToolCall]) -> usize {
    calls
        .iter()
        .map(|c| count_tokens(&c.func.name) + count_tokens(&c.func.json_str))
        .sum::<usize>()
}
