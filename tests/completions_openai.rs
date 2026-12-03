mod common;

use anylm::{Chunk, Completions, Error, FinishReason, Messages, Role, Tool, Usage};
use common::{MockServer, Reply};
use serde_json::json;

async fn read_all(stream: &mut anylm::Stream<'_>) -> Vec<Chunk> {
    let mut out = vec![];
    while let Some(chunk) = stream.next().await {
        out.push(chunk.unwrap());
    }
    out
}

fn text_reply() -> Reply {
    Reply::sse(&[
        r#"{"id":"c1","model":"m","choices":[{"index":0,"delta":{"role":"assistant","content":""}}]}"#,
        r#"{"choices":[{"index":0,"delta":{"reasoning_content":"Hmm"}}]}"#,
        r#"{"choices":[{"index":0,"delta":{"content":"Hel"}}]}"#,
        r#"{"choices":[{"index":0,"delta":{"content":"lo"}}]}"#,
        r#"{"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":2,"total_tokens":7,"completion_tokens_details":{"reasoning_tokens":1}}}"#,
        "[DONE]",
    ])
}

#[tokio::test]
async fn streams_text_and_exposes_reasoning_finish_reason_and_usage() {
    let server = MockServer::start(vec![text_reply()]).await;
    let mut messages = Messages::new().user("hi");

    let mut stream = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .send(&mut messages)
        .await
        .unwrap();

    // the stream yields only text parts here
    let chunks = read_all(&mut stream).await;
    assert_eq!(chunks, vec![Chunk::Text("Hel".into()), Chunk::Text("lo".into())]);

    assert_eq!(stream.reasoning(), "Hmm");
    assert_eq!(stream.finish_reason(), Some(&FinishReason::Stop));
    assert_eq!(
        stream.usage(),
        Some(&Usage {
            prompt_tokens: 5,
            completion_tokens: 2,
            total_tokens: 7,
            cached_tokens: 0,
            reasoning_tokens: 1,
        })
    );
    drop(stream);

    // the answer is appended to the dialog (reasoning is not)
    assert_eq!(messages.len(), 2);
    assert_eq!(messages.messages[1].role, Role::Assistant);
    assert_eq!(messages.messages[1].text(), "Hello");
}

#[tokio::test]
async fn request_body_is_valid_openai() {
    let server = MockServer::start(vec![text_reply()]).await;
    let mut messages = Messages::new().system("be brief").user("hi");

    Completions::openai()
        .base_url(&server.url)
        .key("secret")
        .model("m")
        .temperature(0.7)
        .complete(&mut messages)
        .await
        .unwrap();

    let req = server.last();
    assert_eq!(req.path, "/v1/chat/completions");
    assert_eq!(req.header("authorization"), Some("Bearer secret"));

    assert_eq!(req.body["model"], "m");
    assert_eq!(req.body["stream"], true);
    assert_eq!(req.body["stream_options"]["include_usage"], true);
    assert_eq!(req.body["temperature"], 0.7);
    // `-1` (default) means "unlimited" - the field must be omitted
    assert!(req.body.get("max_tokens").is_none());
    assert_eq!(
        req.body["messages"],
        json!([
            {"role": "system", "content": "be brief"},
            {"role": "user", "content": "hi"}
        ])
    );
    // internal fields never leak
    assert!(req.body.get("tokens_count").is_none());
    assert!(req.body.get("schema").is_none());
}

#[tokio::test]
async fn max_tokens_is_sent_when_set_and_base_url_with_version_is_not_doubled() {
    let server = MockServer::start(vec![text_reply()]).await;
    let mut messages = Messages::new().user("hi");

    Completions::openai()
        .base_url(format!("{}/v1/", server.url))
        .model("m")
        .max_tokens(256)
        .complete(&mut messages)
        .await
        .unwrap();

    let req = server.last();
    assert_eq!(req.path, "/v1/chat/completions");
    assert_eq!(req.body["max_tokens"], 256);
}

#[tokio::test]
async fn images_are_sent_as_openai_parts_with_detail_inside() {
    let server = MockServer::start(vec![text_reply()]).await;
    let mut messages = Messages::new().user(vec![
        anylm::Content::image_url("data:image/png;base64,AAAA", Some("high".into())).unwrap(),
        anylm::Content::text("what is it?"),
    ]);

    Completions::openai()
        .base_url(&server.url)
        .model("m")
        .complete(&mut messages)
        .await
        .unwrap();

    let content = &server.last().body["messages"][0]["content"];
    assert_eq!(content[0]["type"], "image_url");
    assert_eq!(content[0]["image_url"]["url"], "data:image/png;base64,AAAA");
    assert_eq!(content[0]["image_url"]["detail"], "high");
    assert_eq!(content[1], json!({"type": "text", "text": "what is it?"}));
}

#[tokio::test]
async fn tool_calls_are_accumulated_and_the_dialog_is_ready_for_the_next_turn() {
    let server = MockServer::start(vec![
        Reply::sse(&[
            r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"weather","arguments":""}}]}}]}"#,
            r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"loca"}}]}}]}"#,
            r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"tion\":\"London\"}"}}]}}]}"#,
            r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"id":"call_b","function":{"name":"time"}}]}}]}"#,
            r#"{"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
            "[DONE]",
        ]),
        Reply::sse(&[
            r#"{"choices":[{"index":0,"delta":{"content":"It is sunny."},"finish_reason":"stop"}]}"#,
            "[DONE]",
        ]),
    ])
    .await;

    let lm = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .tool(
            Tool::new("weather", "Weather")
                .required_property("location", anylm::JsonSchema::string("")),
        );

    let mut messages = Messages::new().user("weather in London?");
    let response = lm.complete(&mut messages).await.unwrap();

    assert_eq!(response.finish_reason, Some(FinishReason::ToolCalls));
    assert_eq!(response.tool_calls.len(), 2);
    assert_eq!(response.tool_calls[0].id, "call_a");
    assert_eq!(response.tool_calls[0].func.json_str, r#"{"location":"London"}"#);
    // a tool without arguments gets `{}`
    assert_eq!(response.tool_calls[1].func.name, "time");
    assert_eq!(response.tool_calls[1].func.json_str, "{}");

    // the assistant message with tool calls is already in the dialog
    assert_eq!(messages.len(), 2);
    assert_eq!(messages.messages[1].tool_calls.len(), 2);

    messages.add_tool("call_a", "sunny, 20C");
    messages.add_tool("call_b", "12:00");
    let answer = lm.complete(&mut messages).await.unwrap();
    assert_eq!(answer.text, "It is sunny.");

    // the second request carries the whole tool exchange:
    let sent = &server.last().body;
    assert_eq!(sent["tools"][0]["function"]["name"], "weather");

    let msgs = sent["messages"].as_array().unwrap();
    assert_eq!(msgs[1]["role"], "assistant");
    assert!(msgs[1]["content"].is_null());
    assert_eq!(msgs[1]["tool_calls"][0]["id"], "call_a");
    assert_eq!(msgs[1]["tool_calls"][0]["function"]["arguments"], r#"{"location":"London"}"#);
    assert_eq!(msgs[2], json!({"role": "tool", "tool_call_id": "call_a", "content": "sunny, 20C"}));
    assert_eq!(msgs[3]["tool_call_id"], "call_b");
}

#[tokio::test]
async fn tool_calls_without_an_index_are_not_lost() {
    let server = MockServer::start(vec![Reply::sse(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"id":"x1","function":{"name":"a","arguments":"{\"k\":1}"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"id":"x2","function":{"name":"b","arguments":"{}"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
    ])])
    .await;

    let mut messages = Messages::new().user("go");
    let response = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .complete(&mut messages)
        .await
        .unwrap();

    let names: Vec<_> = response.tool_calls.iter().map(|c| c.func.name.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(response.tool_calls[0].func.json_str, r#"{"k":1}"#);
}

#[tokio::test]
async fn refusal_is_streamed_as_text_and_stored() {
    let server = MockServer::start(vec![Reply::sse(&[
        r#"{"choices":[{"delta":{"refusal":"I can't help with that."},"finish_reason":"content_filter"}]}"#,
    ])])
    .await;

    let mut messages = Messages::new().user("bad");
    let mut stream = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .send(&mut messages)
        .await
        .unwrap();

    let chunks = read_all(&mut stream).await;
    assert_eq!(stream.finish_reason(), Some(&FinishReason::ContentFilter));
    drop(stream);

    assert_eq!(chunks, vec![Chunk::Text("I can't help with that.".into())]);
    assert_eq!(messages.last().unwrap().text(), "I can't help with that.");
}

#[tokio::test]
async fn http_error_surfaces_the_server_message() {
    let server = MockServer::start(vec![Reply::json(
        401,
        r#"{"error":{"message":"Incorrect API key","type":"invalid_request_error","code":"invalid_api_key"}}"#,
    )])
    .await;

    let mut messages = Messages::new().user("hi");
    let err = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .send(&mut messages)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::ResponseError(_)));
    assert_eq!(err.status(), Some(401));
    let text = err.to_string();
    assert!(text.contains("Incorrect API key"), "{text}");
    assert!(text.contains("invalid_api_key"), "{text}");

    // nothing is added to the dialog on failure
    assert_eq!(messages.len(), 1);
}

#[tokio::test]
async fn non_json_http_error_is_not_empty() {
    let server = MockServer::start(vec![Reply::text(502, "Bad Gateway")]).await;

    let mut messages = Messages::new().user("hi");
    let err = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .send(&mut messages)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Http { status: 502, .. }));
    assert!(err.to_string().contains("Bad Gateway"));
}

#[tokio::test]
async fn error_event_inside_the_stream_is_an_error_chunk() {
    let server = MockServer::start(vec![Reply::sse(&[
        r#"{"choices":[{"delta":{"content":"par"}}]}"#,
        r#"{"error":{"message":"server exploded","code":"server_error"}}"#,
    ])])
    .await;

    let mut messages = Messages::new().user("hi");
    let mut stream = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .send(&mut messages)
        .await
        .unwrap();

    assert_eq!(stream.next().await.unwrap().unwrap(), Chunk::Text("par".into()));
    let err = stream.next().await.unwrap().unwrap_err();
    assert!(err.to_string().contains("server exploded"));
    assert!(stream.next().await.is_none());

    // a partial answer can be kept explicitly:
    let response = stream.finish();
    assert_eq!(response.text, "par");
    assert_eq!(messages.last().unwrap().text(), "par");
}

#[tokio::test]
async fn the_same_configuration_can_be_reused_for_many_requests() {
    // `schema` and `proxy` used to be consumed by the first request
    let server = MockServer::start(vec![text_reply()]).await;

    let lm = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .schema(anylm::JsonSchema::object("x").required_property("a", anylm::JsonSchema::string("")));

    for _ in 0..2 {
        let mut messages = Messages::new().user("hi");
        lm.complete(&mut messages).await.unwrap();
    }

    for req in server.requests() {
        assert_eq!(req.body["response_format"]["type"], "json_schema");
    }
    assert_eq!(server.requests().len(), 2);
}

#[tokio::test]
async fn bad_dialogs_are_rejected_before_any_request() {
    let server = MockServer::start(vec![text_reply()]).await;
    let lm = Completions::openai().base_url(&server.url).model("m");

    let mut empty = Messages::new();
    assert!(matches!(lm.send(&mut empty).await.unwrap_err(), Error::BadRequest));

    let mut only_system = Messages::new().system("sys");
    assert!(matches!(lm.send(&mut only_system).await.unwrap_err(), Error::BadRequest));

    let mut ends_with_assistant = Messages::new().user("q").assistant("a", vec![]);
    assert!(matches!(lm.send(&mut ends_with_assistant).await.unwrap_err(), Error::BadRequest));

    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn context_limit_trims_old_turns_before_sending() {
    let server = MockServer::start(vec![text_reply()]).await;
    let long = "word ".repeat(300);

    let mut messages = Messages::new()
        .system("sys")
        .user(long.as_str())
        .assistant(long.as_str(), vec![])
        .user("latest question");

    Completions::openai()
        .base_url(&server.url)
        .model("m")
        .context_limit(100)
        .complete(&mut messages)
        .await
        .unwrap();

    let sent = server.last().body["messages"].as_array().unwrap().clone();
    assert_eq!(sent[0]["role"], "system");
    assert_eq!(sent[1]["content"], "latest question");
    assert_eq!(sent.len(), 2);

    // and the overflow is reported when even the last turn is too big
    let mut huge = Messages::new().user(long.as_str());
    let err = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .context_limit(10)
        .send(&mut huge)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::ContextOverflowing));
}

#[tokio::test]
async fn empty_stream_is_an_error() {
    let server = MockServer::start(vec![Reply::sse(&[])]).await;

    let mut messages = Messages::new().user("hi");
    let err = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .complete(&mut messages)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::EmptyResponse));
}

#[tokio::test]
async fn chunks_serialize_to_json() {
    let chunk = Chunk::Text("hi".into());
    let v = serde_json::to_value(&chunk).unwrap();
    assert_eq!(v, json!("hi"));
    assert_eq!(serde_json::from_value::<Chunk>(v).unwrap(), chunk);

    let tool = Chunk::Tool(anylm::ToolCall {
        id: "1".into(),
        kind: "function".into(),
        func: anylm::ToolCallFunction { name: "t".into(), json_str: "{}".into() },
    });
    let v = serde_json::to_value(&tool).unwrap();
    assert_eq!(serde_json::from_value::<Chunk>(v).unwrap(), tool);
}

#[tokio::test]
async fn malformed_event_is_an_error_not_silence() {
    let server = MockServer::start(vec![Reply::sse(&[
        r#"{"choices":[{"delta":{"content":"ok"}}]}"#,
        "this is not json",
    ])])
    .await;

    let mut messages = Messages::new().user("hi");
    let mut stream = Completions::openai()
        .base_url(&server.url)
        .model("m")
        .send(&mut messages)
        .await
        .unwrap();

    assert_eq!(stream.next().await.unwrap().unwrap(), Chunk::Text("ok".into()));

    let err = stream.next().await.unwrap().unwrap_err();
    assert!(matches!(err, Error::InvalidResponse(_)));
    assert!(err.to_string().contains("this is not json"));
}
