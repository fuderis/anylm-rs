[![github]](https://github.com/fuderis/anylm-rs)&ensp;
[![crates-io]](https://crates.io/crates/anylm)&ensp;
[![docs-rs]](https://docs.rs/anylm)

[github]: https://img.shields.io/badge/github-8da0cb?style=for-the-badge&labelColor=555555&logo=github
[crates-io]: https://img.shields.io/badge/crates.io-fc8d62?style=for-the-badge&labelColor=555555&logo=rust
[docs-rs]: https://img.shields.io/badge/docs.rs-66c2a5?style=for-the-badge&labelColor=555555&logo=docs.rs

# AnyLM: Universal API for Every AI

**Sick of juggling separate APIs for each AI model, wrestling with their quirky syntax and endless docs?**<br>

I was too. That's why I built `AnyLM`: learn one intuitive API once, then use it across any service: LLMs, embeddings, vision models, you name it.

## Supported

* **Standards**: `OpenAI`, `Anthropic` and `Google Gemini` API standards (what 90% of AI uses).
* **Services**: `LM Studio`, `ChatGPT`, `Cerebras`, `OpenRouter`, `Perplexity`, `Claude`, `Gemini` and `Voyage`.
* **Full response parsing**: text, reasoning ("thinking"), refusals, tool calls, token usage and finish reasons are all extracted from the stream. Chunks are just `Text` and `Tool`, the rest is available from the stream.
* **Own streaming**: a small SSE parser on top of `reqwest`, no extra HTTP crate; errors (including the ones sent by the model mid-stream) come as `Err` of the chunk `Result`.
* **Stream Response**: read the answer in parts without waiting for the full completion, or collect it with one call.
* **Plain `&mut Messages`**: no `Arc<Mutex<_>>`, no locks, no background tasks. The answer is appended to your dialog automatically.
* **Context Control**: `context_limit(tokens)` trims the oldest dialog turns before sending.
* **Image View**: files, `base64` data urls and (for OpenAI/Anthropic) remote urls.
* **Structured Output**: JSON answers by schema (hand-written or `#[derive(Schema)]`).
* **Tool Calls**: complete multi-turn tool loops for all three standards.
* **Embeddings**: OpenAI, Voyage-like and Google embeddings with a unified response.
* **Readable errors**: server messages, HTTP statuses and error codes are never lost.
* **Proxy Support**: proxy/vpn request tunneling.

## Installation

```toml
[dependencies]
anylm = "0.8"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

| Feature       | Default | Description                                                  |
| ------------- | :-----: | ------------------------------------------------------------ |
| `rustls`      |   yes   | TLS via `rustls` (mutually exclusive with `native-tls`)      |
| `native-tls`  |    -    | TLS via the system library                                   |
| `anthropic`   |   yes   | Anthropic API (`Completions::anthropic()`)                   |
| `google`      |   yes   | Google Gemini API (`Completions::google()`)                  |
| `derive`      |    -    | `#[derive(Schema)]` for structured output and tools          |

## Examples

### LM Studio (OpenAI standard)

```rust,no_run
use anylm::{Chunk, Completions, Messages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // the dialog is a plain value:
    let mut messages = Messages::new().user("Hello, how are you doing?");

    // send request (the dialog is borrowed until the stream is over):
    let mut response = Completions::openai()
        .base_url("http://127.0.0.1:1234")
        .model("qwen/qwen3-vl-4b")
        .send(&mut messages)
        .await?;

    // read response stream:
    while let Some(chunk) = response.next().await {
        if let Chunk::Text(text) = chunk? {
            eprint!("{text}");
        }
    }
    println!();

    // the assistant message is already in the dialog:
    assert_eq!(messages.len(), 2);
    Ok(())
}
```

### Claude (Anthropic standard)

```rust,no_run
use anylm::{Completions, Messages, Proxy};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut messages = Messages::new()
        .system("You are a helpful assistant.")
        .user("Hello, how are you doing?");

    // `complete()` reads the whole stream and returns the collected response:
    let response = Completions::anthropic()
        .model("claude-opus-4-6")
        .read_key("ANTHROPIC_API_KEY")? // env var
        .proxy(Proxy::all("socks5://127.0.0.1:1080")?)
        .complete(&mut messages)
        .await?;

    println!("{}", response.text);
    println!("tokens: {:?}", response.usage);
    println!("finish reason: {:?}", response.finish_reason);
    Ok(())
}
```

### Gemini (Google standard)

```rust,no_run
use anylm::{Completions, Messages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut messages = Messages::new().user("Hello, how are you doing?");

    let text = Completions::google()
        .model("gemini-2.5-flash")
        .read_key("GEMINI_API_KEY")? // env var
        .send(&mut messages)
        .await?
        .collect_text()
        .await?;

    println!("{text}");
    Ok(())
}
```

> If no key is set explicitly, the default environment variable of the provider is used
> (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`), but only for the official hosts.

### Everything in the stream

A stream yields `Result<Chunk, Error>`, and `Chunk` has only two variants: `Text` and `Tool`.
Everything else the server reports is available from the stream itself:

```rust,no_run
use anylm::{Chunk, Completions, Messages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut messages = Messages::new().user("Why is the sky blue?");

    let mut stream = Completions::openai()
        .base_url("http://127.0.0.1:1234")
        .model("qwen/qwen3-vl-4b")
        .send(&mut messages)
        .await?;

    while let Some(chunk) = stream.next().await {
        match chunk? {
            Chunk::Text(text) => print!("{text}"),
            Chunk::Tool(call) => println!("tool: {}({})", call.func.name, call.func.json_str),
        }
    }

    // known when the stream is over (and partially while it goes):
    println!("\nreasoning: {}", stream.reasoning());
    println!("usage: {:?}", stream.usage());
    println!("finish reason: {:?}", stream.finish_reason());
    Ok(())
}
```

| What          | Where                                  | OpenAI                              | Anthropic                         | Google                    |
| ------------- | -------------------------------------- | ----------------------------------- | --------------------------------- | ------------------------- |
| Answer text   | `Chunk::Text`                          | `delta.content`, `delta.refusal`    | `text_delta`                      | `parts[].text`            |
| Tool call     | `Chunk::Tool` (arguments accumulated)  | `delta.tool_calls`                  | `tool_use` + `input_json_delta`   | `functionCall`            |
| Reasoning     | `stream.reasoning()`                   | `reasoning_content` / `reasoning`   | `thinking_delta`                  | `parts[]` with `thought`  |
| Token usage   | `stream.usage()`                       | `usage` (cached / reasoning tokens) | `message_start` + `message_delta` | `usageMetadata`           |
| Finish reason | `stream.finish_reason()`               | `finish_reason`                     | `stop_reason`                     | `finishReason`            |
| Errors        | `Err(Error)` of the item               | `{"error": ...}`                    | `error` event                     | `{"error": ...}`          |

Tool calls are emitted once, when their arguments are complete. Every call gets an id (generated if the server has none).
`stream.collect()` / `Completions::complete()` read everything at once and return a `Response` with all of these fields.

### Messages

`Messages` is an ordinary struct: pass `&mut` where you need it.

```rust,no_run
use anylm::{Completions, Messages};

async fn ask(lm: &Completions, dialog: &mut Messages, question: &str) -> Result<String, anylm::Error> {
    dialog.add_user(question);
    Ok(lm.complete(dialog).await?.text)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let lm = Completions::new(anylm::ApiKind::OpenAi)
        .base_url("http://127.0.0.1:1234")
        .model("qwen/qwen3-vl-4b")
        .context_limit(8_000); // trim the oldest turns automatically

    let mut dialog = Messages::new().system("Answer in one sentence.");

    println!("{}", ask(&lm, &mut dialog, "What is Rust?").await?);
    println!("{}", ask(&lm, &mut dialog, "And who made it?").await?);

    // persistence:
    dialog.save("dialog.jsonl").await?;
    let restored = Messages::read("dialog.jsonl").await?;
    assert_eq!(restored.len(), dialog.len());
    Ok(())
}
```

Useful methods: `add_system/user/assistant/tool`, `push_str`, `slice`, `trim_to_tokens`, `save`, `save_last`, `save_last_n`, `read`, `iter`, `last`, `clear`. The builder methods accept `&str`, `String`, `Content` or `Vec<Content>`.

### ImageView

```rust,no_run
use anylm::{Completions, Content, Messages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // a missing file or an unknown extension is an `Err`, never a panic:
    let mut messages = Messages::new().user(vec![
        Content::image_file("test-image.png", None)?,
        Content::text("What's on the picture?"),
    ]);

    let response = Completions::openai()
        .base_url("http://127.0.0.1:1234")
        .model("qwen/qwen3-vl-4b")
        .complete(&mut messages)
        .await?;

    println!("{}", response.text);
    Ok(())
}
```

Also: `Content::image_url("data:image/png;base64,...", detail)` and `Content::image_remote("https://...", detail)` (not supported by Google).

### Structured Output (JSON)

```rust,no_run
use anylm::{Completions, Messages, api::Schema};

#[derive(Debug, serde::Deserialize)]
#[allow(dead_code)]
struct Person {
    first_name: String,
    last_name: Option<String>,
    age: u8,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut messages = Messages::new().user("John Smith, 30 years old");

    let response = Completions::openai()
        .base_url("http://127.0.0.1:1234")
        .model("qwen/qwen2.5-vl-7b")
        .schema(
            Schema::object("The user structure")
                .required_property("first_name", Schema::string("The user first name"))
                .optional_property("last_name", Schema::string("The user last name"))
                .required_property("age", Schema::integer("The user age")),
        )
        .complete(&mut messages)
        .await?;

    let person: Person = serde_json::from_str(&response.text)?;
    println!("{person:#?}");
    Ok(())
}
```

With the `derive` feature the schema can be generated from the type: `#[derive(anylm::Schema)]` + `Person::schema()` (see `examples/routerai_schema.rs`).
For the official OpenAI API the schema is converted to *strict* mode automatically (optional fields become nullable).

### Tool Calls

```rust,no_run
use anylm::{Chunk, Completions, Messages, Tool, api::Schema};

#[derive(Debug, serde::Deserialize)]
struct LocationData {
    location: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut messages = Messages::new()
        .system("You are a helpful assistant.")
        .user("What's the weather like in London?");

    let lm = Completions::openai()
        .base_url("http://127.0.0.1:1234")
        .model("qwen/qwen3-vl-4b")
        .tool(
            Tool::new("weather", "Search weather by location")
                .required_property("location", Schema::string("The location")),
        );

    // 1. the model calls the tool:
    let response = lm.complete(&mut messages).await?;

    // 2. run the tools, put the results into the dialog:
    for call in &response.tool_calls {
        if call.func.name == "weather" {
            let args: LocationData = call.parse_args()?;
            messages.add_tool(call.id.clone(), format!("74°F, Cloudy in {}", args.location));
        }
    }

    // 3. the model answers using the results:
    if !response.tool_calls.is_empty() {
        let mut stream = lm.send(&mut messages).await?;
        while let Some(chunk) = stream.next().await {
            if let Chunk::Text(t) = chunk? {
                print!("{t}");
            }
        }
    }
    Ok(())
}
```

Every standard gets its native wire format: `tool_calls` / `tool` messages for OpenAI, `tool_use` / `tool_result` blocks (grouped into one user message) for Anthropic, `functionCall` / `functionResponse` parts for Gemini.

### Embeddings

```rust,no_run
use anylm::embeddings::Embeddings;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // 1. Indexing: save user music preferences into the vector database
    let doc = Embeddings::openai()
        .base_url("http://127.0.0.1:1234")
        .model("nomic-ai/nomic-embed-text-v1.5")
        .input("Loves classical piano music by Ludovico Einaudi.")
        .document() // storage optimization
        .send()
        .await?;

    // 2. Retrieval: search context when user requests music playback
    let query = Embeddings::openai()
        .base_url("http://127.0.0.1:1234")
        .model("nomic-ai/nomic-embed-text-v1.5")
        .input("Play my lovely music!")
        .query() // search optimization
        .send()
        .await?;

    let score = doc.data[0].cosine_similarity(&query.data[0]);
    println!("dims: {}, similarity: {score:.3}", doc.data[0].embedding.len());
    Ok(())
}
```

`.document()` / `.query()` are translated per standard: a `search_document: ` / `search_query: ` text prefix for custom OpenAI-compatible servers (nomic-like models; official OpenAI gets plain text), `input_type` for Voyage-like APIs, `taskType` for Gemini.

## Error handling

All fallible functions return `anylm::Error`, whose `Display` is always descriptive:

| Variant                                    | When                                                          |
| ------------------------------------------ | ------------------------------------------------------------- |
| `ResponseError`                            | the server returned `{"error": ...}` (message, type, code, HTTP status) |
| `Http { status, body }`                    | non-success status with a non-JSON body                       |
| `Blocked`                                  | prompt/answer blocked by a safety filter (Gemini)             |
| `EmptyResponse` / `InvalidResponse`        | the server answered with nothing / with garbage               |
| `BadRequest` / `EmptyInput`                | the dialog is empty or doesn't end with a user/tool message / no embeddings input |
| `ContextOverflowing`                       | the last turn alone doesn't fit into `context_limit`          |
| `ToolArguments { tool, .. }`               | the model produced invalid tool arguments                     |
| `InvalidMessagesFile { line, .. }`         | a broken line in a saved dialog                               |
| `UnsupportedImage` / `InvalidBase64Url` / `Unsupported` | bad or unsupported images / features               |
| `Io`, `Var`, `Json`, `Reqwest`             | underlying errors (a broken connection mid-stream is `Reqwest`)                                             |

`error.status()` returns the HTTP status and `error.is_retryable()` tells whether a retry (429, 5xx, timeouts) makes sense.

## Migration from 0.7

* `Messages` is no longer wrapped: remove `.wrap()` / `.lock().await` and pass `&mut messages` to `send`.
* `send` takes `&self`: the configuration (schema, proxy, version) is no longer consumed by the first request.
* `Chunk` is still `Text` / `Tool`. `Stream::next` yields `Result<Chunk, anylm::Error>` (was `Box<dyn Error>`); reasoning, usage and finish reason are read from the stream (`reasoning()`, `usage()`, `finish_reason()`).
* `pearce` is gone: HTTP is `reqwest` (re-exported as `anylm::reqwest`, `anylm::Proxy` is `reqwest::Proxy`), streaming is built in. `Error::Pearce` is removed.
* `Completions::openai()` / `anthropic()` / `google()` return `Completions` itself; the `OpenAiCompletions` & co wrappers are removed.
* `anylm::chunk` is now `anylm::error::ResponseError`.
* `Content::from(&Path)` was removed (it panicked on a missing file): use `Content::image_file(path, None)?`.
* Default hosts no longer contain the version (`https://api.openai.com`): a custom `base_url` with or without `/v1` both work.
* TLS certificate verification is no longer disabled when a proxy is used; opt in with `.danger_accept_invalid_certs(true)`.
* `Completions::tokens_count` was removed (it was never updated).

## License & Feedback

> This library is distributed under the [MIT](https://github.com/fuderis/anylm-rs/blob/main/LICENSE.md) license.

You can contact me via [GitHub](https://github.com/fuderis) or send a message to my [E-Mail](mailto:synapdrake@ya.ru).<br>
Contributions, bug reports, feature requests, and feedback are always welcome.
