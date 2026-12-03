#![cfg(feature = "google")]

mod common;

use anylm::{Chunk, Completions, Error, FinishReason, Messages, Tool};
use common::{MockServer, Reply};
use serde_json::json;

#[tokio::test]
async fn streams_text_thoughts_usage_and_finish_reason() {
    let server = MockServer::start(vec![Reply::sse(&[
        r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"pondering","thought":true}]}}]}"#,
        r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"Hel"}]}}],"usageMetadata":{"promptTokenCount":3,"candidatesTokenCount":1,"totalTokenCount":4}}"#,
        r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"lo"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":3,"candidatesTokenCount":2,"thoughtsTokenCount":5,"totalTokenCount":10,"cachedContentTokenCount":1}}"#,
    ])])
    .await;

    let mut messages = Messages::new().system("sys").user("hi");
    let mut stream = Completions::google()
        .base_url(&server.url)
        .key("k")
        .model("gemini-2.5-flash")
        .send(&mut messages)
        .await
        .unwrap();

    let mut chunks = vec![];
    while let Some(c) = stream.next().await {
        chunks.push(c.unwrap());
    }

    assert_eq!(chunks, vec![Chunk::Text("Hel".into()), Chunk::Text("lo".into())]);
    assert_eq!(stream.reasoning(), "pondering");
    assert_eq!(stream.finish_reason(), Some(&FinishReason::Stop));

    let u = stream.usage().unwrap();
    assert_eq!(u.prompt_tokens, 3);
    assert_eq!(u.completion_tokens, 7);
    assert_eq!(u.reasoning_tokens, 5);
    assert_eq!(u.total_tokens, 10);
    assert_eq!(u.cached_tokens, 1);
    drop(stream);

    assert_eq!(messages.last().unwrap().text(), "Hello");

    let req = server.last();
    assert_eq!(req.path, "/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse");
    assert_eq!(req.header("x-goog-api-key"), Some("k"));

    // Gemini rejects unknown fields: only the documented ones may be sent
    let keys: Vec<_> = req.body.as_object().unwrap().keys().cloned().collect();
    for k in &keys {
        assert!(["contents", "system_instruction", "generationConfig", "tools"].contains(&k.as_str()), "{k}");
    }
    assert_eq!(req.body["system_instruction"], json!({"parts": [{"text": "sys"}]}));
    assert_eq!(req.body["contents"], json!([{"role": "user", "parts": [{"text": "hi"}]}]));
    assert_eq!(req.body["generationConfig"]["temperature"], 0.7);
    assert!(req.body["generationConfig"].get("maxOutputTokens").is_none());
}

#[tokio::test]
async fn function_calls_roundtrip() {
    let server = MockServer::start(vec![
        Reply::sse(&[
            r#"{"candidates":[{"content":{"role":"model","parts":[{"functionCall":{"name":"weather","args":{"location":"London"}}},{"functionCall":{"name":"weather","args":{"location":"Paris"}}}]},"finishReason":"STOP"}]}"#,
        ]),
        Reply::sse(&[r#"{"candidates":[{"content":{"parts":[{"text":"ok"}]},"finishReason":"STOP"}]}"#]),
    ])
    .await;

    let lm = Completions::google()
        .base_url(&server.url)
        .model("g")
        .tool(Tool::new("weather", "d").required_property("location", anylm::JsonSchema::string("")))
        .tool(Tool::new("noargs", "no arguments"));

    let mut messages = Messages::new().user("weather?");
    let response = lm.complete(&mut messages).await.unwrap();

    // STOP + function calls means "tool calls"
    assert_eq!(response.finish_reason, Some(FinishReason::ToolCalls));
    assert_eq!(response.tool_calls.len(), 2);
    // ids of parallel calls to the same function are unique
    assert_ne!(response.tool_calls[0].id, response.tool_calls[1].id);

    messages.add_tool(response.tool_calls[0].id.clone(), r#"{"temp": 20}"#);
    messages.add_tool(response.tool_calls[1].id.clone(), "rainy");
    lm.complete(&mut messages).await.unwrap();

    let body = server.last().body;

    // one tools entry with all declarations; a tool without arguments has no `parameters`
    let decls = body["tools"][0]["function_declarations"].as_array().unwrap();
    assert_eq!(decls.len(), 2);
    assert!(decls[0].get("parameters").is_some());
    assert!(decls[1].get("parameters").is_none());
    assert!(!body["tools"].to_string().contains("additionalProperties"));

    let contents = body["contents"].as_array().unwrap();
    assert_eq!(contents.len(), 3); // user, model, user(function responses)
    assert_eq!(contents[1]["role"], "model");
    assert_eq!(
        contents[1]["parts"][0],
        json!({"functionCall": {"name": "weather", "args": {"location": "London"}}})
    );

    // function responses carry the function NAME and an object `response`
    assert_eq!(contents[2]["role"], "user");
    assert_eq!(
        contents[2]["parts"][0],
        json!({"functionResponse": {"name": "weather", "response": {"temp": 20}}})
    );
    assert_eq!(
        contents[2]["parts"][1],
        json!({"functionResponse": {"name": "weather", "response": {"result": "rainy"}}})
    );
}

#[tokio::test]
async fn blocked_prompt_and_http_errors_are_readable() {
    let server = MockServer::start(vec![Reply::sse(&[
        r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#,
    ])])
    .await;
    let mut messages = Messages::new().user("hi");
    let err = Completions::google()
        .base_url(&server.url)
        .model("g")
        .complete(&mut messages)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Blocked(_)));
    assert!(err.to_string().contains("SAFETY"));

    let server = MockServer::start(vec![Reply::json(
        400,
        r#"{"error":{"code":400,"message":"API key not valid.","status":"INVALID_ARGUMENT"}}"#,
    )])
    .await;
    let mut messages = Messages::new().user("hi");
    let err = Completions::google()
        .base_url(&server.url)
        .model("g")
        .send(&mut messages)
        .await
        .unwrap_err();
    assert_eq!(err.status(), Some(400));
    assert!(err.to_string().contains("API key not valid."));
}

#[tokio::test]
async fn remote_images_are_rejected_with_an_explanation() {
    let mut messages = Messages::new().user(vec![
        anylm::Content::image_remote("https://example.com/a.png", None).unwrap(),
        "what?".into(),
    ]);

    let err = Completions::google()
        .base_url("http://127.0.0.1:1")
        .model("g")
        .send(&mut messages)
        .await
        .unwrap_err();

    assert!(matches!(err, Error::Unsupported(_)));
}
