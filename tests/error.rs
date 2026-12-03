use anylm::{Error, error::ResponseError};
use serde_json::json;

#[test]
fn openai_error_with_a_string_code_is_parsed() {
    // the code is a STRING here: this payload used to be dropped silently
    let body = r#"{"error":{"message":"Incorrect API key provided","type":"invalid_request_error","param":null,"code":"invalid_api_key"}}"#;
    let err = ResponseError::from_str(body).unwrap();

    assert_eq!(err.error.message, "Incorrect API key provided");
    assert_eq!(err.error.kind.as_deref(), Some("invalid_request_error"));
    assert_eq!(err.error.code.as_deref(), Some("invalid_api_key"));
    assert!(err.to_string().contains("invalid_api_key"));
}

#[test]
fn google_error_with_a_numeric_code_is_parsed() {
    let body = r#"{"error":{"code":400,"message":"API key not valid.","status":"INVALID_ARGUMENT"}}"#;
    let err = ResponseError::from_str(body).unwrap();

    assert_eq!(err.error.code.as_deref(), Some("400"));
    assert_eq!(err.error.kind.as_deref(), Some("INVALID_ARGUMENT"));
}

#[test]
fn anthropic_error_is_parsed() {
    let body = r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
    let err = ResponseError::from_str(body).unwrap();

    assert_eq!(err.error.message, "Overloaded");
    assert_eq!(err.error.kind.as_deref(), Some("overloaded_error"));
}

#[test]
fn simple_error_shapes_are_parsed() {
    assert_eq!(
        ResponseError::from_str(r#"{"error":"model not loaded"}"#).unwrap().error.message,
        "model not loaded"
    );
    assert_eq!(
        ResponseError::from_str(r#"{"message":"rate limited"}"#).unwrap().error.message,
        "rate limited"
    );
}

#[test]
fn successful_payloads_are_not_errors() {
    assert!(ResponseError::from_str(r#"{"choices":[],"message":"x"}"#).is_none());
    assert!(ResponseError::from_str(r#"{"data":[{"embedding":[0.1]}]}"#).is_none());
    assert!(ResponseError::from_str(r#"{"error":null}"#).is_none());
    assert!(ResponseError::from_str("not json").is_none());
    assert!(ResponseError::from_value(&json!([1, 2])).is_none());
}

#[test]
fn error_without_a_message_is_still_readable() {
    let err = ResponseError::from_str(r#"{"error":{"code":500}}"#).unwrap();
    assert!(!err.to_string().trim().is_empty());
}

#[test]
fn http_errors_keep_the_status_and_the_body() {
    let err = Error::from_response(401, r#"{"error":{"message":"bad key","code":"invalid_api_key"}}"#);
    assert_eq!(err.status(), Some(401));
    assert!(err.to_string().contains("bad key"));
    assert!(err.to_string().contains("401"));

    let err = Error::from_response(502, "<html>Bad Gateway</html>");
    assert!(matches!(err, Error::Http { status: 502, .. }));
    assert!(err.to_string().contains("Bad Gateway"));

    let err = Error::from_response(503, "");
    assert!(!err.to_string().is_empty());
}

#[test]
fn retryable_errors() {
    assert!(Error::from_response(429, "{}").is_retryable());
    assert!(Error::from_response(500, "oops").is_retryable());
    assert!(!Error::from_response(400, "oops").is_retryable());
    assert!(!Error::BadRequest.is_retryable());
}

#[test]
fn every_error_has_a_non_empty_message() {
    let errors = [
        Error::ContextOverflowing,
        Error::BadRequest,
        Error::EmptyInput,
        Error::InvalidBase64Url,
        Error::UnsupportedImage("x".into()),
        Error::Unsupported("x".into()),
        Error::Blocked("x".into()),
        Error::EmptyResponse,
        Error::InvalidResponse("x".into()),
        Error::Http { status: 500, body: String::new() },
        Error::Io(std::io::Error::other("disk")),
        Error::Var(std::env::VarError::NotPresent),
    ];

    for e in errors {
        assert!(e.to_string().len() > 5, "{e:?}");
    }
}
