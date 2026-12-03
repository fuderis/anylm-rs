//! Chat completions for the OpenAI, Anthropic and Google standards.

mod chunk;
mod response;
pub mod sse;
mod stream;

pub use chunk::Chunk;
pub use response::{FinishReason, Response, Usage};
pub use stream::Stream;

mod openai;

#[cfg(feature = "anthropic")]
mod anthropic;

#[cfg(feature = "google")]
mod google;

use crate::{api::*, http, options::Options, prelude::*, utils};

use std::time::Duration;

/// Configuration of LLM API chat completions.
///
/// Build it once, reuse it for any number of requests:
///
/// ```no_run
/// # use anylm::{Completions, Messages};
/// # async fn run() -> Result<(), anylm::Error> {
/// let lm = Completions::openai().base_url("http://127.0.0.1:1234").model("qwen");
///
/// let mut messages = Messages::new().user("Hi!");
/// let response = lm.complete(&mut messages).await?;
/// # Ok(()) }
/// ```
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Completions {
    #[serde(skip)]
    pub api_kind: ApiKind,
    #[serde(skip)]
    pub api_version: Option<String>,
    #[serde(skip)]
    pub api_key: Option<String>,
    #[serde(skip)]
    pub base_url: Option<String>,
    #[serde(skip)]
    pub proxy: Option<Proxy>,
    #[serde(skip)]
    pub timeout: Duration,
    /// Trim the oldest dialog turns when the context exceeds this tokens count.
    #[serde(skip)]
    pub context_limit: Option<usize>,
    /// Accept invalid TLS certificates (dangerous! for debugging proxies only).
    #[serde(skip)]
    pub accept_invalid_certs: bool,
    pub model: String,
    /// Max generated tokens (`<= 0` - no explicit limit).
    pub max_tokens: i32,
    pub temperature: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<JsonSchema>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<Tool>,
}

impl Completions {
    pub fn new(kind: ApiKind) -> Self {
        // Anthropic requires `max_tokens` and an API version, the others work without:
        let (api_version, max_tokens) = match kind {
            #[cfg(feature = "anthropic")]
            ApiKind::Anthropic => (Some("2023-06-01".to_string()), 8192),
            _ => (None, -1),
        };

        Self {
            api_kind: kind,
            api_version,
            api_key: None,
            base_url: None,
            proxy: None,
            timeout: Duration::from_secs(600),
            context_limit: None,
            accept_invalid_certs: false,
            model: String::new(),
            max_tokens,
            temperature: 0.7,
            schema: None,
            tools: Vec::new(),
        }
    }

    /// OpenAI-compatible API: OpenAI, LM Studio, OpenRouter, Cerebras, Perplexity, ...
    pub fn openai() -> Self {
        Self::new(ApiKind::OpenAi)
    }

    /// Anthropic API.
    #[cfg(feature = "anthropic")]
    pub fn anthropic() -> Self {
        Self::new(ApiKind::Anthropic)
    }

    /// Google Gemini API.
    #[cfg(feature = "google")]
    pub fn google() -> Self {
        Self::new(ApiKind::Google)
    }

    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.api_version = Some(version.into());
        self
    }

    pub fn read_key(self, env_var: &str) -> Result<Self, Error> {
        let key = std::env::var(env_var)?;
        Ok(self.key(key))
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        let key_str = key.into();
        if !key_str.is_empty() {
            self.api_key = Some(key_str);
        }
        self
    }

    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        let url_str = url.into();
        if !url_str.is_empty() {
            self.base_url = Some(url_str);
        }
        self
    }

    pub fn proxy(mut self, proxy: Proxy) -> Self {
        self.proxy = Some(proxy);
        self
    }

    pub fn timeout(mut self, dur: Duration) -> Self {
        self.timeout = dur;
        self
    }

    pub fn timeout_secs(mut self, secs: u64) -> Self {
        self.timeout = Duration::from_secs(secs);
        self
    }

    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout = Duration::from_millis(ms);
        self
    }

    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = model.into();
        self
    }

    pub fn temperature(mut self, temperature: f32) -> Self {
        self.temperature = temperature;
        self
    }

    pub fn max_tokens(mut self, count: i32) -> Self {
        self.max_tokens = count;
        self
    }

    /// Automatically trims the oldest dialog turns when the context exceeds `tokens`.
    pub fn context_limit(mut self, tokens: usize) -> Self {
        self.context_limit = Some(tokens);
        self
    }

    /// Accepts invalid TLS certificates. **Dangerous**: disables the protection from MITM attacks.
    pub fn danger_accept_invalid_certs(mut self, accept: bool) -> Self {
        self.accept_invalid_certs = accept;
        self
    }

    pub fn schema(mut self, schema: JsonSchema) -> Self {
        self.schema = Some(schema);
        self
    }

    pub fn tools(mut self, tools: Vec<Tool>) -> Self {
        self.tools.extend(tools);
        self
    }

    pub fn tool(mut self, tool: Tool) -> Self {
        self.tools.push(tool);
        self
    }

    /// Checks whether the provider's default `base_url` is used.
    pub fn is_default_base_url(&self) -> bool {
        match self.base_url.as_deref() {
            None => true,
            Some(url) => {
                url.trim_end_matches('/') == self.api_kind.default_host().trim_end_matches('/')
            }
        }
    }

    /// Returns resolved `base_url` (or default if not specified).
    pub fn resolve_base_url(&self) -> &str {
        self.base_url
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.api_kind.default_host())
    }

    /// Returns API key from the explicit field or default env var (if `base_url` is default).
    pub fn resolve_api_key(&self) -> String {
        if let Some(key) = &self.api_key
            && !key.is_empty()
        {
            return key.clone();
        }

        if self.is_default_base_url()
            && let Some(env_var) = self.api_kind.default_env_var()
            && let Ok(env_key) = std::env::var(env_var)
        {
            return env_key;
        }

        String::new()
    }

    /// Sends the dialog and returns the response stream.
    ///
    /// The answer is appended to `messages` when the stream is over.
    pub async fn send<'a>(&self, messages: &'a mut Messages) -> Result<Stream<'a>, Error> {
        self.prepare(messages)?;

        match self.api_kind {
            ApiKind::OpenAi => openai::send(self, messages).await,
            #[cfg(feature = "anthropic")]
            ApiKind::Anthropic => anthropic::send(self, messages).await,
            #[cfg(feature = "google")]
            ApiKind::Google => google::send(self, messages).await,
        }
    }

    /// Sends the dialog and collects the whole response.
    pub async fn complete(&self, messages: &mut Messages) -> Result<Response, Error> {
        self.send(messages).await?.collect().await
    }

    /// Validates the dialog and trims it to the context limit.
    fn prepare(&self, messages: &mut Messages) -> Result<(), Error> {
        let ready = matches!(
            messages.sendable().last(),
            Some(m) if m.role.is_user() || m.role.is_tool()
        );

        if !ready {
            return Err(Error::BadRequest);
        }

        if let Some(limit) = self.context_limit {
            messages.trim_to_tokens(limit)?;
        }

        Ok(())
    }

    fn client(&self) -> Result<reqwest::Client, Error> {
        http::client(self.timeout, self.proxy.as_ref(), self.accept_invalid_certs)
    }

    fn url(&self) -> String {
        utils::join_url(
            self.resolve_base_url(),
            &self.api_kind.completions_path(&self.model),
        )
    }
}

impl TryFrom<Options> for Completions {
    type Error = Error;

    fn try_from(ops: Options) -> Result<Self, Error> {
        let mut this = Self::new(ops.kind).model(ops.model);

        // unset values keep the provider defaults:
        if let Some(max_tokens) = ops.max_tokens {
            this = this.max_tokens(max_tokens);
        }
        if let Some(temperature) = ops.temperature {
            this = this.temperature(temperature);
        }
        if let Some(limit) = ops.context_limit {
            this = this.context_limit(limit);
        }
        if let Some(base_url) = ops.base_url {
            this = this.base_url(base_url);
        }

        if let Some(env_var) = ops.env_var.as_ref()
            && let Ok(key) = std::env::var(env_var)
        {
            this = this.key(key);
        }

        if let Some(proxy) = ops.proxy.as_ref() {
            this = this.proxy(Proxy::all(proxy.to_owned())?);
        }

        Ok(this)
    }
}
