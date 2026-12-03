//! A minimal incremental Server-Sent Events parser.
//!
//! Handles `\n` / `\r\n` line endings, `event:` / `data:` / `id:` / `retry:` fields,
//! comments (`: ping`), multi-line `data`, and events split across network chunks.

use bytes::BytesMut;

/// One parsed SSE event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SseEvent {
    /// The `event:` field (`message_start`, `content_block_delta`, ...).
    pub event: Option<String>,
    /// The `data:` payload (multiple `data:` lines are joined with `\n`).
    pub data: String,
}

/// Feeds on raw bytes, yields complete events.
#[derive(Debug, Default)]
pub struct SseParser {
    buf: BytesMut,
    event: Option<String>,
    data: Vec<String>,
}

impl SseParser {
    /// Creates a new parser.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds the next network chunk and returns the events completed by it.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        self.buf.extend_from_slice(bytes);

        let mut events = Vec::new();
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let line = self.buf.split_to(pos + 1);
            self.line(&line, &mut events);
        }
        events
    }

    /// Call when the connection is closed: dispatches an event that has no trailing blank line.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut events = Vec::new();

        if !self.buf.is_empty() {
            let rest = self.buf.split();
            self.line(&rest, &mut events);
        }
        self.dispatch(&mut events);
        events
    }

    fn line(&mut self, raw: &[u8], events: &mut Vec<SseEvent>) {
        let line = String::from_utf8_lossy(raw);
        let line = line.trim_end_matches(['\n', '\r']);

        // a blank line ends the event
        if line.is_empty() {
            self.dispatch(events);
            return;
        }

        // comment
        if line.starts_with(':') {
            return;
        }

        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };

        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => self.data.push(value.to_string()),
            // `id` and `retry` are not needed for LLM streams
            _ => {}
        }
    }

    fn dispatch(&mut self, events: &mut Vec<SseEvent>) {
        let event = self.event.take();
        if self.data.is_empty() {
            return;
        }

        events.push(SseEvent {
            event,
            data: std::mem::take(&mut self.data).join("\n"),
        });
    }
}
