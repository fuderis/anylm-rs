use super::{Content, IntoContents, Message, Role, Visibility};
use crate::{Image, api::ToolCall, prelude::*, utils};

use std::path::Path;
use tokio::{fs, io};

/// Request messages (the dialog context).
///
/// `Messages` is a plain value: completions borrow it as `&mut Messages`,
/// stream the answer and append the assistant message when the stream ends.
/// No `Arc<Mutex<_>>` is needed.
#[derive(Default, Debug, Clone, Eq, PartialEq)]
pub struct Messages {
    pub messages: Vec<Message>,
    pub tokens_count: usize,
}

impl Messages {
    /// Creates empty messages list.
    pub fn new() -> Self {
        Self {
            messages: vec![],
            tokens_count: 0,
        }
    }

    /// Reads messages from file.
    pub async fn read(path: impl AsRef<Path>) -> Result<Self, Error> {
        let contents = fs::read_to_string(path.as_ref()).await?;
        let mut messages = Vec::new();

        // read file lines
        for (idx, line) in contents.lines().enumerate() {
            let line = line.trim();
            if !line.is_empty() {
                let msg: Message =
                    json::from_str(line).map_err(|source| Error::InvalidMessagesFile {
                        line: idx + 1,
                        source: Box::new(source),
                    })?;
                messages.push(msg);
            }
        }

        let mut this = Self {
            messages,
            tokens_count: 0,
        };
        this.count_tokens();

        Ok(this)
    }

    /// Saves messages to file.
    pub async fn save(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        let mut contents = String::new();

        // write file lines:
        for msg in &self.messages {
            let json_line = json::to_string(msg)?;
            contents.push_str(&json_line);
            contents.push('\n');
        }

        // writing into a temp file and renaming: a crash can't corrupt the history
        let path = path.as_ref();
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);

        fs::write(&tmp, contents).await?;
        if let Err(e) = fs::rename(&tmp, path).await {
            let _ = fs::remove_file(&tmp).await;
            return Err(e.into());
        }
        Ok(())
    }

    /// Saves last message to file.
    pub async fn save_last(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        let Some(last_msg) = self.messages.last() else {
            return Ok(());
        };

        let mut json_line = json::to_string(last_msg)?;
        json_line.push('\n');

        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path.as_ref())
            .await?;

        use io::AsyncWriteExt;
        file.write_all(json_line.as_bytes()).await?;

        Ok(())
    }

    /// Saves last N messages to file.
    pub async fn save_last_n(&self, path: impl AsRef<Path>, count: usize) -> Result<(), Error> {
        if count == 0 || self.messages.is_empty() {
            return Ok(());
        }

        let skip_amount = self.messages.len().saturating_sub(count);
        let new_messages = &self.messages[skip_amount..];

        let mut contents = String::new();
        for msg in new_messages {
            let json_line = json::to_string(msg)?;
            contents.push_str(&json_line);
            contents.push('\n');
        }

        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path.as_ref())
            .await?;

        use io::AsyncWriteExt;
        file.write_all(contents.as_bytes()).await?;

        Ok(())
    }

    /// Adds message to request.
    pub fn message(mut self, msg: Message) -> Self {
        self.tokens_count += msg.tokens_count;
        self.messages.push(msg);
        self
    }
    /// Adds message to request.
    pub fn add_message(&mut self, msg: Message) {
        self.tokens_count += msg.tokens_count;
        self.messages.push(msg);
    }

    /// Adds messages to request.
    pub fn messages(mut self, msgs: Vec<Message>) -> Self {
        for msg in msgs {
            self.tokens_count += msg.tokens_count;
            self.messages.push(msg);
        }
        self
    }
    /// Adds messages to request.
    pub fn add_messages(&mut self, msgs: Vec<Message>) {
        for msg in msgs {
            self.tokens_count += msg.tokens_count;
            self.messages.push(msg);
        }
    }

    /// Adds system message to request.
    pub fn system(self, content: impl IntoContents) -> Self {
        self.message(Message::system(content.into_contents()))
    }
    /// Adds user message to request.
    pub fn user(self, content: impl IntoContents) -> Self {
        self.message(Message::user(content.into_contents()))
    }
    /// Adds assistant message to request.
    pub fn assistant(self, content: impl IntoContents, tool_calls: Vec<ToolCall>) -> Self {
        self.message(Message::assistant(content.into_contents(), tool_calls))
    }
    /// Adds tool message to request.
    pub fn tool(self, tool_call_id: impl Into<String>, content: impl IntoContents) -> Self {
        self.message(Message::tool(content.into_contents(), tool_call_id.into()))
    }

    /// Adds system message to request.
    pub fn add_system(&mut self, content: impl IntoContents) {
        self.add_message(Message::system(content.into_contents()));
    }
    /// Adds user message to request.
    pub fn add_user(&mut self, content: impl IntoContents) {
        self.add_message(Message::user(content.into_contents()));
    }
    /// Adds assistant message to request.
    pub fn add_assistant(&mut self, content: impl IntoContents, tool_calls: Vec<ToolCall>) {
        self.add_message(Message::assistant(content.into_contents(), tool_calls));
    }
    /// Adds tool message to request.
    pub fn add_tool(&mut self, tool_call_id: impl Into<String>, content: impl IntoContents) {
        self.add_message(Message::tool(content.into_contents(), tool_call_id.into()));
    }

    /// Returns the messages count.
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    /// Returns true if there are no messages.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Returns the last message.
    pub fn last(&self) -> Option<&Message> {
        self.messages.last()
    }

    /// Returns the last message (mutable).
    pub fn last_mut(&mut self) -> Option<&mut Message> {
        self.messages.last_mut()
    }

    /// Iterates over the messages.
    pub fn iter(&self) -> std::slice::Iter<'_, Message> {
        self.messages.iter()
    }

    /// Returns the last assistant message.
    pub fn last_assistant(&self) -> Option<&Message> {
        self.messages.iter().rev().find(|m| m.role.is_assistant())
    }

    /// Removes all messages.
    pub fn clear(&mut self) {
        self.messages.clear();
        self.tokens_count = 0;
    }

    /// Iterates over the messages that are sent to LLM (all except `Debug` ones).
    pub fn sendable(&self) -> impl Iterator<Item = &Message> {
        self.messages
            .iter()
            .filter(|m| m.visibility != Visibility::Debug)
    }
}

impl<'a> IntoIterator for &'a Messages {
    type Item = &'a Message;
    type IntoIter = std::slice::Iter<'a, Message>;

    fn into_iter(self) -> Self::IntoIter {
        self.messages.iter()
    }
}

impl IntoIterator for Messages {
    type Item = Message;
    type IntoIter = std::vec::IntoIter<Message>;

    fn into_iter(self) -> Self::IntoIter {
        self.messages.into_iter()
    }
}

impl Extend<Message> for Messages {
    fn extend<T: IntoIterator<Item = Message>>(&mut self, iter: T) {
        for msg in iter {
            self.add_message(msg);
        }
    }
}

impl Messages {
    /// Finds index of response message, or creates a new one.
    ///
    /// * `None` - the assistant message: the last one is continued if it's an assistant
    ///   message, otherwise a new assistant message is created (so the text never
    ///   lands *before* tool results it follows).
    /// * `Some(id)` - the tool message with this `tool_call_id`.
    fn find_or_create_index(&mut self, tool_call_id: Option<&str>) -> usize {
        let found = match tool_call_id {
            None => match self.messages.last() {
                Some(last) if last.role == Role::Assistant => Some(self.messages.len() - 1),
                _ => None,
            },
            Some(id) => self
                .messages
                .iter()
                .rposition(|m| m.role == Role::Tool && m.tool_call_id == id),
        };

        if let Some(idx) = found {
            return idx;
        }

        let new_msg = match tool_call_id {
            Some(id) => Message::tool(vec![], id.to_string()),
            None => Message::assistant(vec![], vec![]),
        };
        self.add_message(new_msg);
        self.messages.len() - 1
    }

    /// Appends content into the target message and updates token counters.
    fn append_content(&mut self, tool_call_id: Option<&str>, content: Content, tokens: usize) {
        let idx = self.find_or_create_index(tool_call_id);
        let msg = &mut self.messages[idx];

        // glue neighbouring text parts together
        let mut merged = false;
        if let Content::Text { text } = &content {
            if let Some(Content::Text { text: last }) = msg.content.last_mut() {
                last.push_str(text);
                merged = true;
            }
        }
        if !merged {
            msg.content.push(content);
        }

        msg.tokens_count += tokens;
        self.tokens_count += tokens;
    }

    /// Push text content part into last message (assistant/tool).
    pub fn push_str(&mut self, tool_call_id: Option<&str>, text_part: &str) {
        if text_part.is_empty() {
            return;
        }

        // incremental counting: re-tokenizing the whole message on every streamed
        // part would be quadratic
        let tokens = utils::count_tokens(text_part);
        self.append_content(
            tool_call_id,
            Content::Text {
                text: text_part.to_string(),
            },
            tokens,
        );
    }

    /// Push new content into last message (assistant/tool).
    pub fn push_content(&mut self, tool_call_id: Option<&str>, content: impl Into<Content>) {
        let content = content.into();
        if content.is_empty() {
            return;
        }

        let tokens = utils::content_tokens(std::slice::from_ref(&content));
        self.append_content(tool_call_id, content, tokens);
    }

    /// Push new image content into last message (assistant/tool).
    pub fn push_image(&mut self, tool_call_id: Option<&str>, image: Image, detail: Option<String>) {
        let content = Content::Image { image, detail };
        let tokens = utils::content_tokens(std::slice::from_ref(&content));
        self.append_content(tool_call_id, content, tokens);
    }

    /// Removes the oldest dialog turns (user message + everything up to the next user message)
    /// until the context fits into `limit` tokens. System messages are always kept,
    /// the last turn is never removed.
    ///
    /// Returns the removed messages, or `Error::ContextOverflowing` if the dialog
    /// still doesn't fit (the last turn alone is too big).
    pub fn trim_to_tokens(&mut self, limit: usize) -> Result<Vec<Message>, Error> {
        let mut removed = vec![];

        while self.tokens_count > limit {
            let mut users = self
                .messages
                .iter()
                .enumerate()
                .filter(|(_, m)| m.role.is_user())
                .map(|(i, _)| i);

            let (Some(first), Some(second)) = (users.next(), users.next()) else {
                break;
            };
            drop(users);

            let tail = self.messages.split_off(second);
            let head = std::mem::take(&mut self.messages);
            for (i, msg) in head.into_iter().enumerate() {
                if i >= first && !msg.role.is_system() {
                    removed.push(msg);
                } else {
                    self.messages.push(msg);
                }
            }
            self.messages.extend(tail);
            self.count_tokens();
        }

        if self.tokens_count > limit {
            Err(Error::ContextOverflowing)
        } else {
            Ok(removed)
        }
    }

    /// Removes messages from the context and returns them [> 0 - from start, < 0 - from end].
    pub fn slice(&mut self, pairs_count: isize) -> Vec<Message> {
        if pairs_count == 0 || self.messages.is_empty() {
            return vec![];
        }

        let target_pairs = pairs_count.abs() as usize;
        let mut keep_flags = vec![true; self.messages.len()];
        let mut found_pairs = 0;

        if pairs_count > 0 {
            // slice from start
            let mut inside_pair = false;
            for idx in 0..self.messages.len() {
                let msg = &self.messages[idx];
                if msg.role == Role::System {
                    continue;
                }

                if msg.role == Role::User {
                    if inside_pair {
                        found_pairs += 1;
                        if found_pairs >= target_pairs {
                            break;
                        }
                    }
                    inside_pair = true;
                }

                if inside_pair {
                    keep_flags[idx] = false;
                }
            }
        } else {
            // slice from end
            let mut inside_pair = false;
            for idx in (0..self.messages.len()).rev() {
                let msg = &self.messages[idx];
                if msg.role == Role::System {
                    continue;
                }

                if msg.role == Role::Assistant || msg.role == Role::Tool {
                    inside_pair = true;
                }

                if inside_pair {
                    keep_flags[idx] = false;
                }

                if msg.role == Role::User && inside_pair {
                    found_pairs += 1;
                    inside_pair = false;
                    if found_pairs >= target_pairs {
                        break;
                    }
                }
            }
        }

        // collect messages
        let mut retained = Vec::with_capacity(self.messages.len());
        let mut extracted = Vec::with_capacity(target_pairs * 2);

        let original_messages = std::mem::take(&mut self.messages);
        for (idx, msg) in original_messages.into_iter().enumerate() {
            if keep_flags[idx] {
                retained.push(msg);
            } else {
                extracted.push(msg);
            }
        }

        self.messages = retained;
        self.count_tokens();

        extracted
    }

    /// Counts & updates the total tokens count.
    pub fn count_tokens(&mut self) -> usize {
        let mut total = 0;
        for msg in &mut self.messages {
            total += msg.count_tokens();
        }
        self.tokens_count = total;
        total
    }
}

impl Serialize for Messages {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.messages.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Messages {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let messages = Vec::<Message>::deserialize(deserializer)?;
        let mut this = Self {
            messages,
            tokens_count: 0,
        };
        this.count_tokens();

        Ok(this)
    }
}

impl From<Vec<Message>> for Messages {
    fn from(messages: Vec<Message>) -> Self {
        let mut this = Self {
            messages,
            tokens_count: 0,
        };

        this.count_tokens();
        this
    }
}

impl Messages {
    /// Serializes messages to JSON string, filtering out `Debug` messages
    /// and removing the `visibility` field from the result.
    pub fn to_json(&self) -> Result<JsonValue, Error> {
        let filtered_messages: Vec<serde_json::Value> = self
            .messages
            .iter()
            // exclude messages with the Debug visibility level
            .filter(|msg| msg.visibility != Visibility::Debug)
            .map(|msg| {
                // serializing message in Value
                let mut val = json::to_value(msg)?;

                // removing visibility field from the final JSON object
                if let JsonValue::Object(ref mut map) = val {
                    map.remove("visibility");
                }

                Ok::<JsonValue, Error>(val)
            })
            .collect::<Result<Vec<_>, _>>()?;

        // serializing the resulting array into a string
        let json = json::to_value(&filtered_messages)?;
        Ok(json)
    }
}
