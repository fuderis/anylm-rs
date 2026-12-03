use super::{Chunk, FinishReason, Response, Usage, sse::*};
use crate::{api::*, error::truncate, prelude::*};

use futures::StreamExt;
use std::{collections::VecDeque, fmt, pin::Pin};

type Body = Pin<Box<dyn futures::Stream<Item = Result<Bytes, reqwest::Error>> + Send>>;

/// Turns the events of one provider (OpenAI / Anthropic / Google) into chunks.
pub(crate) trait Decoder: Send {
    /// Handles one event. Text parts and finished tool calls are returned,
    /// the rest (reasoning, usage, finish reason) is written into `out`.
    fn feed(&mut self, event: &JsonValue, out: &mut Response) -> Result<Vec<Chunk>, Error>;

    /// Called when the stream is over: flushes what is still buffered.
    fn finish(&mut self, out: &mut Response) -> Vec<Chunk>;
}

/// A tool call that is still being streamed.
#[derive(Default, Debug)]
pub(crate) struct PartialToolCall {
    pub id: String,
    pub name: String,
    pub args_buf: String,
}

impl PartialToolCall {
    /// Builds the final call; `None` if it has no name. Missing ids are generated.
    pub(crate) fn finish(self, seq: &mut usize) -> Option<ToolCall> {
        if self.name.is_empty() {
            return None;
        }

        let id = if self.id.is_empty() {
            *seq += 1;
            format!("call_{}_{}", self.name, seq)
        } else {
            self.id
        };

        // a tool without parameters arrives with empty arguments
        let json_str = if self.args_buf.trim().is_empty() {
            "{}".to_string()
        } else {
            self.args_buf
        };

        Some(ToolCall {
            id,
            kind: "function".to_string(),
            func: ToolCallFunction {
                name: self.name,
                json_str,
            },
        })
    }
}

/// Completions response stream reader.
///
/// Borrows the dialog (`&mut Messages`): when the server finishes the answer, the assistant
/// message (text + tool calls) is appended to it automatically. If you stop reading early,
/// call [`Stream::finish`] to keep the partial answer.
pub struct Stream<'a> {
    messages: &'a mut Messages,
    body: Body,
    sse: SseParser,
    decoder: Box<dyn Decoder>,
    queue: VecDeque<Chunk>,
    response: Response,
    error: Option<Error>,
    done: bool,
    committed: bool,
}

impl fmt::Debug for Stream<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stream")
            .field("response", &self.response)
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl<'a> Stream<'a> {
    pub(crate) fn new(
        messages: &'a mut Messages,
        response: reqwest::Response,
        decoder: Box<dyn Decoder>,
    ) -> Self {
        Self {
            messages,
            body: Box::pin(response.bytes_stream()),
            sse: SseParser::new(),
            decoder,
            queue: VecDeque::new(),
            response: Response::default(),
            error: None,
            done: false,
            committed: false,
        }
    }

    /// Reads the next chunk. Returns `None` when the stream is over.
    pub async fn next(&mut self) -> Option<Result<Chunk, Error>> {
        loop {
            if let Some(chunk) = self.queue.pop_front() {
                return Some(Ok(chunk));
            }
            if let Some(err) = self.error.take() {
                return Some(Err(err));
            }
            if self.done {
                return None;
            }

            match self.body.next().await {
                Some(Ok(bytes)) => {
                    let events = self.sse.push(&bytes);
                    if let Err(e) = self.handle(events) {
                        self.done = true;
                        return Some(Err(e));
                    }
                }
                Some(Err(e)) => {
                    self.done = true;
                    return Some(Err(e.into()));
                }
                None => {
                    let events = self.sse.finish();
                    if let Err(e) = self.handle(events) {
                        self.done = true;
                        return Some(Err(e));
                    }
                    self.end();
                }
            }
        }
    }

    /// Decodes SSE events.
    fn handle(&mut self, events: Vec<SseEvent>) -> Result<(), Error> {
        for event in events {
            let data = event.data.trim();

            if data == "[DONE]" {
                self.end();
                break;
            }

            let value: JsonValue = json::from_str(data).map_err(|e| {
                Error::InvalidResponse(format!(
                    "bad stream event ({e}): {}",
                    truncate(data, 300)
                ))
            })?;

            let chunks = self.decoder.feed(&value, &mut self.response)?;
            self.absorb(chunks);
        }
        Ok(())
    }

    /// Accumulates chunks into the response and queues them for the reader.
    fn absorb(&mut self, chunks: Vec<Chunk>) {
        for chunk in chunks {
            match &chunk {
                Chunk::Text(text) => self.response.text.push_str(text),
                Chunk::Tool(call) => self.response.tool_calls.push(call.clone()),
            }
            self.queue.push_back(chunk);
        }
    }

    /// The stream is over: flush the decoder and save the answer into the dialog (once).
    fn close(&mut self) {
        if self.committed {
            return;
        }
        self.committed = true;
        self.done = true;

        let rest = self.decoder.finish(&mut self.response);
        self.absorb(rest);

        if self.response.text.is_empty() && self.response.tool_calls.is_empty() {
            return;
        }

        let content = if self.response.text.is_empty() {
            vec![]
        } else {
            vec![Content::text(self.response.text.clone())]
        };
        self.messages
            .add_assistant(content, self.response.tool_calls.clone());
    }

    /// The server finished normally: a completely blank answer is an error.
    fn end(&mut self) {
        if self.committed {
            return;
        }
        self.close();

        if self.response.is_blank() {
            self.error = Some(Error::EmptyResponse);
        }
    }

    /// The reasoning ("thinking") text received so far (it is not stored in the dialog).
    pub fn reasoning(&self) -> &str {
        &self.response.reasoning
    }

    /// The answer text received so far.
    pub fn text(&self) -> &str {
        &self.response.text
    }

    /// Token usage (known when the server reports it, usually at the end).
    pub fn usage(&self) -> Option<&Usage> {
        self.response.usage.as_ref()
    }

    /// The finish reason (known at the end of the stream).
    pub fn finish_reason(&self) -> Option<&FinishReason> {
        self.response.finish_reason.as_ref()
    }

    /// Stops reading, saves what has been received into the dialog (if it's not saved yet)
    /// and returns the collected response.
    pub fn finish(mut self) -> Response {
        self.close();
        self.response
    }

    /// Reads the stream to the end and returns the collected response.
    pub async fn collect(mut self) -> Result<Response, Error> {
        while let Some(chunk) = self.next().await {
            chunk?;
        }
        Ok(self.response)
    }

    /// Reads the stream to the end and returns the answer text.
    pub async fn collect_text(self) -> Result<String, Error> {
        Ok(self.collect().await?.text)
    }
}
