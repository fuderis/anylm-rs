#![cfg(feature = "anthropic")]

mod common;

use anylm::{Chunk, Completions, Content, Error, FinishReason, Image, Messages, Tool};
use common::{MockServer, Reply};
use serde_json::json;

fn text_reply() -> Reply {
    Reply::sse_named(&[
        ("message_start", r#"{"type":"message_start","message":{"id":"m1","model":"claude","usage":{"input_tokens":10,"cache_read_input_tokens":4,"output_tokens":1}}}"#),
        ("content_block_start", r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Let me think"}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"abc"}}"#),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
        ("content_block_start", r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#),
        ("ping", r#"{"type":"ping"}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hel"}}"#),
        ("content_block_delta", r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"lo"}}"#),
        ("content_block_stop", r#"{"type":"content_block_stop","index":1}"#),
        ("message_delta", r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}"#),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ])
}

#[tokio::test]
async fn streams_text_thinking_usage_and_finish_reason() {
    let server = MockServer::start(vec![text_reply()]).await;
    let mut messages = Messages::new().user("hi");

    let response = Completions::anthropic()
        .base_url(&server.url)
        .key("k")
        .model("claude")
        .complete(&mut messages)
        .await
        .unwrap();

    assert_eq!(response.text, "Hello");
    assert_eq!(response.reasoning, "Let me think");
    assert_eq!(response.finish_reason, Some(FinishReason::Stop));

    let usage = response.usage.unwrap();
    assert_eq!(usage.prompt_tokens, 14); // input + cache read
    assert_eq!(usage.cached_tokens, 4);
    assert_eq!(usage.completion_tokens, 7);
    assert_eq!(usage.total_tokens, 21);

    assert_eq!(messages.last().unwrap().text(), "Hello");
}

#[tokio::test]
async fn request_uses_the_anthropic_format() {
    let server = MockServer::start(vec![text_reply()]).await;
    let mut messages = Messages::new()
        .system("be brief")
        .user(vec![
            Content::Image {
                image: Image::from_base64("data:image/png;base64,AAAA").unwrap(),
                detail: None,
            },
            Content::text("what is it?"),
        ]);

    Completions::anthropic()
        .base_url(&server.url)
        .key("k")
        .model("claude")
        .tool(Tool::new("t", "d").required_property("a", anylm::JsonSchema::string("")))
        .complete(&mut messages)
        .await
        .unwrap();

    let req = server.last();
    assert_eq!(req.path, "/v1/messages");
    assert_eq!(req.header("x-api-key"), Some("k"));
    assert_eq!(req.header("anthropic-version"), Some("2023-06-01"));
    assert!(req.header("authorization").is_none());

    // `system` is a top-level field, not a message
    assert_eq!(req.body["system"], json!([{"type": "text", "text": "be brief"}]));
    assert_eq!(req.body["max_tokens"], 8192);
    assert_eq!(req.body["stream"], true);

    let msgs = req.body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0]["role"], "user");
    assert_eq!(
        msgs[0]["content"][0],
        json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}})
    );
    assert_eq!(msgs[0]["content"][1], json!({"type": "text", "text": "what is it?"}));

    assert_eq!(req.body["tools"][0]["name"], "t");
    assert!(req.body["tools"][0].get("input_schema").is_some());
}

#[tokio::test]
async fn tool_use_roundtrip() {
    let server = MockServer::start(vec![
        Reply::sse_named(&[
            ("message_start", r#"{"type":"message_start","message":{"usage":{"input_tokens":1,"output_tokens":1}}}"#),
            ("content_block_start", r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#),
            ("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Checking."}}"#),
            ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
            ("content_block_start", r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"weather","input":{}}}"#),
            ("content_block_delta", r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":""}}"#),
            ("content_block_delta", r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"location\":"}}"#),
            ("content_block_delta", r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"London\"}"}}"#),
            ("content_block_stop", r#"{"type":"content_block_stop","index":1}"#),
            ("content_block_start", r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_2","name":"time","input":{}}}"#),
            ("content_block_stop", r#"{"type":"content_block_stop","index":2}"#),
            ("message_delta", r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}}"#),
            ("message_stop", r#"{"type":"message_stop"}"#),
        ]),
        text_reply(),
    ])
    .await;

    let lm = Completions::anthropic().base_url(&server.url).key("k").model("claude");
    let mut messages = Messages::new().system("sys").user("weather?");

    let response = lm.complete(&mut messages).await.unwrap();
    assert_eq!(response.text, "Checking.");
    assert_eq!(response.finish_reason, Some(FinishReason::ToolCalls));
    assert_eq!(response.tool_calls.len(), 2);
    assert_eq!(response.tool_calls[0].id, "toolu_1");
    assert_eq!(response.tool_calls[0].func.json_str, r#"{"location":"London"}"#);
    assert_eq!(response.tool_calls[1].func.json_str, "{}");

    messages.add_tool("toolu_1", "sunny");
    messages.add_tool("toolu_2", "12:00");
    lm.complete(&mut messages).await.unwrap();

    let sent = server.last().body["messages"].as_array().unwrap().clone();
    assert_eq!(sent.len(), 3); // user, assistant, user(tool results)

    assert_eq!(sent[1]["role"], "assistant");
    assert_eq!(sent[1]["content"][0], json!({"type": "text", "text": "Checking."}));
    assert_eq!(
        sent[1]["content"][1],
        json!({"type": "tool_use", "id": "toolu_1", "name": "weather", "input": {"location": "London"}})
    );
    assert_eq!(sent[1]["content"][2]["input"], json!({}));

    // both results are in ONE user message
    assert_eq!(sent[2]["role"], "user");
    assert_eq!(
        sent[2]["content"][0],
        json!({"type": "tool_result", "tool_use_id": "toolu_1", "content": "sunny"})
    );
    assert_eq!(sent[2]["content"][1]["tool_use_id"], "toolu_2");
}

#[tokio::test]
async fn error_event_and_http_error() {
    let server = MockServer::start(vec![Reply::sse_named(&[(
        "error",
        r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
    )])])
    .await;

    let mut messages = Messages::new().user("hi");
    let err = Completions::anthropic()
        .base_url(&server.url)
        .key("k")
        .model("claude")
        .complete(&mut messages)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Overloaded"), "{err}");

    let server = MockServer::start(vec![Reply::json(
        400,
        r#"{"type":"error","error":{"type":"invalid_request_error","message":"max_tokens: required"}}"#,
    )])
    .await;
    let mut messages = Messages::new().user("hi");
    let err = Completions::anthropic()
        .base_url(&server.url)
        .model("claude")
        .send(&mut messages)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::ResponseError(_)));
    assert!(err.to_string().contains("max_tokens: required"));
}

#[tokio::test]
async fn text_chunks_are_not_swallowed_by_a_wrong_decoder() {
    // regression: an untagged enum used to parse every Anthropic event as an "empty OpenAI chunk"
    let server = MockServer::start(vec![text_reply()]).await;
    let mut messages = Messages::new().user("hi");
    let mut stream = Completions::anthropic()
        .base_url(&server.url)
        .model("claude")
        .send(&mut messages)
        .await
        .unwrap();

    let mut texts = vec![];
    while let Some(chunk) = stream.next().await {
        if let Chunk::Text(t) = chunk.unwrap() {
            texts.push(t);
        }
    }
    assert_eq!(texts, ["Hel", "lo"]);
}
