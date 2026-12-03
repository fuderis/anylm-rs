use anylm::{ApiKind, Completions, Options};

#[test]
fn options_keep_provider_defaults_when_unset() {
    let c = Completions::try_from(Options::openai().model("m")).unwrap();
    assert_eq!(c.model, "m");
    assert_eq!(c.max_tokens, -1); // "unlimited", not a magic 8096
    assert!(c.context_limit.is_none());

    let c = Completions::try_from(
        Options::openai()
            .model("m")
            .max_tokens(100)
            .temperature(0.1)
            .context_limit(4000)
            .base_url("http://localhost:1234"),
    )
    .unwrap();
    assert_eq!(c.max_tokens, 100);
    assert_eq!(c.temperature, 0.1);
    assert_eq!(c.context_limit, Some(4000));
    assert_eq!(c.base_url.as_deref(), Some("http://localhost:1234"));
}

#[test]
fn default_hosts_have_no_version_prefix() {
    // the version lives in the endpoint path; otherwise urls become `/v1/v1/...`
    let c = Completions::new(ApiKind::OpenAi);
    assert_eq!(c.build_url_for_test(), "https://api.openai.com/v1/chat/completions");
}

trait UrlForTest {
    fn build_url_for_test(&self) -> String;
}

impl UrlForTest for Completions {
    fn build_url_for_test(&self) -> String {
        anylm::utils::join_url(self.resolve_base_url(), &self.api_kind.completions_path(&self.model))
    }
}

#[test]
fn join_url_does_not_duplicate_the_version() {
    use anylm::utils::join_url;

    assert_eq!(join_url("http://h", "v1/x"), "http://h/v1/x");
    assert_eq!(join_url("http://h/", "v1/x"), "http://h/v1/x");
    assert_eq!(join_url("http://h/v1", "v1/x"), "http://h/v1/x");
    assert_eq!(join_url("http://h/v1/", "v1/x"), "http://h/v1/x");
    assert_eq!(join_url("http://h/api", "v1/x"), "http://h/api/v1/x");
    assert_eq!(join_url("http://h/v1beta", "v1beta/models/m:go?alt=sse"), "http://h/v1beta/models/m:go?alt=sse");
}
