mod common;

use anylm::{Embedding, Embeddings, Error};
use common::{MockServer, Reply};
use serde_json::json;

const OPENAI_REPLY: &str = r#"{"object":"list","data":[{"object":"embedding","index":1,"embedding":[0.0,1.0]},{"object":"embedding","index":0,"embedding":[1.0,0.0]}],"model":"m","usage":{"prompt_tokens":4,"total_tokens":4}}"#;

#[tokio::test]
async fn openai_embeddings() {
    let server = MockServer::start(vec![Reply::json(200, OPENAI_REPLY)]).await;

    let data = Embeddings::openai()
        .base_url(&server.url)
        .key("k")
        .model("m")
        .inputs(["a", "b"])
        .send()
        .await
        .unwrap();

    assert_eq!(data.data.len(), 2);
    assert_eq!(data.usage.total_tokens, 4);
    // vectors() restores the input order
    assert_eq!(data.vectors(), vec![&[1.0, 0.0][..], &[0.0, 1.0][..]]);

    let req = server.last();
    assert_eq!(req.path, "/v1/embeddings");
    assert_eq!(req.header("authorization"), Some("Bearer k"));
    assert_eq!(req.body, json!({"model": "m", "input": ["a", "b"]}));
}

#[tokio::test]
async fn search_type_adds_a_prefix_for_local_servers() {
    let server = MockServer::start(vec![Reply::json(200, OPENAI_REPLY)]).await;

    Embeddings::openai()
        .base_url(&server.url)
        .model("nomic")
        .input("hello")
        .query()
        .send()
        .await
        .unwrap();

    assert_eq!(server.last().body["input"], json!(["search_query: hello"]));
}

#[tokio::test]
async fn missing_usage_and_object_do_not_break_parsing() {
    let server = MockServer::start(vec![Reply::json(
        200,
        r#"{"data":[{"embedding":[0.5,0.5]}]}"#,
    )])
    .await;

    let data = Embeddings::openai()
        .base_url(&server.url)
        .model("m")
        .input("x")
        .send()
        .await
        .unwrap();

    assert_eq!(data.data[0].embedding, [0.5, 0.5]);
    assert_eq!(data.usage.total_tokens, 0);
}

#[cfg(feature = "google")]
#[tokio::test]
async fn google_embeddings_use_the_batch_endpoint() {
    let server = MockServer::start(vec![Reply::json(
        200,
        r#"{"embeddings":[{"values":[0.1,0.2]},{"values":[0.3,0.4]}]}"#,
    )])
    .await;

    let data = Embeddings::google()
        .base_url(&server.url)
        .key("k")
        .model("text-embedding-004")
        .inputs(["a", "b"])
        .document()
        .send()
        .await
        .unwrap();

    assert_eq!(data.data.len(), 2);
    assert_eq!(data.data[1].index, 1);
    assert_eq!(data.data[1].embedding, [0.3, 0.4]);

    let req = server.last();
    assert_eq!(req.path, "/v1beta/models/text-embedding-004:batchEmbedContents");
    assert_eq!(req.header("x-goog-api-key"), Some("k"));
    assert_eq!(
        req.body["requests"][0],
        json!({
            "model": "models/text-embedding-004",
            "content": {"parts": [{"text": "a"}]},
            "taskType": "RETRIEVAL_DOCUMENT"
        })
    );
}

#[cfg(feature = "anthropic")]
#[tokio::test]
async fn voyage_like_embeddings_use_input_type() {
    let server = MockServer::start(vec![Reply::json(200, OPENAI_REPLY)]).await;

    Embeddings::anthropic()
        .base_url(&server.url)
        .model("voyage-3")
        .input("a")
        .document()
        .send()
        .await
        .unwrap();

    assert_eq!(server.last().body["input_type"], "document");
}

#[tokio::test]
async fn errors_are_readable() {
    // empty input is rejected without a request
    let err = Embeddings::openai().model("m").send().await.unwrap_err();
    assert!(matches!(err, Error::EmptyInput));

    // HTTP error
    let server = MockServer::start(vec![Reply::json(
        404,
        r#"{"error":{"message":"model 'm' not found","code":"model_not_found"}}"#,
    )])
    .await;
    let err = Embeddings::openai()
        .base_url(&server.url)
        .model("m")
        .input("x")
        .send()
        .await
        .unwrap_err();
    assert_eq!(err.status(), Some(404));
    assert!(err.to_string().contains("not found"));

    // 200 with an error payload
    let server = MockServer::start(vec![Reply::json(200, r#"{"error":"model not loaded"}"#)]).await;
    let err = Embeddings::openai()
        .base_url(&server.url)
        .model("m")
        .input("x")
        .send()
        .await
        .unwrap_err();
    assert!(err.to_string().contains("model not loaded"));

    // garbage
    let server = MockServer::start(vec![Reply::text(200, "<html>hi</html>")]).await;
    let err = Embeddings::openai()
        .base_url(&server.url)
        .model("m")
        .input("x")
        .send()
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InvalidResponse(_)));
}

#[test]
fn cosine_similarity() {
    let e = |v: &[f32]| Embedding {
        embedding: v.to_vec(),
        ..Default::default()
    };

    assert!((e(&[1.0, 0.0]).cosine_similarity(&e(&[1.0, 0.0])) - 1.0).abs() < 1e-6);
    assert!(e(&[1.0, 0.0]).cosine_similarity(&e(&[0.0, 1.0])).abs() < 1e-6);
    assert_eq!(e(&[1.0]).cosine_similarity(&e(&[1.0, 2.0])), 0.0);
    assert_eq!(e(&[0.0, 0.0]).cosine_similarity(&e(&[1.0, 2.0])), 0.0);
}
