pub mod search;
pub use search::Search;

use crate::{api::*, error::ResponseError, http, options::Options, prelude::*, utils};

use std::time::Duration;

/// Embeddings usage info.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub total_tokens: usize,
    #[serde(default)]
    pub prompt_tokens: usize,
}

/// Embeddings response.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EmbeddingsData {
    #[serde(default)]
    pub object: String,
    pub data: Vec<Embedding>,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub usage: Usage,
}

impl EmbeddingsData {
    /// Returns the vectors in the input order.
    pub fn vectors(&self) -> Vec<&[f32]> {
        let mut items: Vec<&Embedding> = self.data.iter().collect();
        items.sort_by_key(|e| e.index);
        items.into_iter().map(|e| e.embedding.as_slice()).collect()
    }
}

/// Embedding chunk.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Embedding {
    #[serde(default)]
    pub object: String,
    #[serde(default)]
    pub index: usize,
    pub embedding: Vec<f32>,
}

impl Embedding {
    /// Cosine similarity with another embedding (`-1.0..=1.0`, `0.0` for mismatched / zero vectors).
    pub fn cosine_similarity(&self, other: &Embedding) -> f32 {
        let (a, b) = (&self.embedding, &other.embedding);
        if a.len() != b.len() || a.is_empty() {
            return 0.0;
        }

        let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();

        if na == 0.0 || nb == 0.0 {
            0.0
        } else {
            dot / (na * nb)
        }
    }
}

/// Embeddings request.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Embeddings {
    /// API version.
    #[serde(skip)]
    pub api_version: Option<String>,
    /// API standard.
    #[serde(skip)]
    pub api_kind: ApiKind,
    /// API authorization key.
    #[serde(skip)]
    pub api_key: Option<String>,
    /// Custom server base URL.
    #[serde(skip)]
    pub base_url: Option<String>,
    /// Proxy tunnel settings.
    #[serde(skip)]
    pub proxy: Option<Proxy>,
    /// Connection timeout.
    #[serde(skip)]
    pub timeout: Duration,
    /// AI model name.
    pub model: String,
    /// Input texts.
    pub input: Vec<String>,
    /// Accept invalid TLS certificates (dangerous! for debugging proxies only).
    #[serde(skip)]
    pub accept_invalid_certs: bool,
    /// Embedding search type optimization.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<Search>,
}

impl Embeddings {
    /// Creates new LM embeddings request.
    pub fn new(kind: ApiKind) -> Self {
        Self {
            api_kind: kind,

            api_version: {
                #[cfg(feature = "anthropic")]
                {
                    if kind.is_anthropic() {
                        Some("2023-06-01".to_string())
                    } else {
                        None
                    }
                }
                #[cfg(not(feature = "anthropic"))]
                {
                    None
                }
            },
            api_key: None,
            base_url: None,
            proxy: None,
            timeout: Duration::from_secs(30),
            model: String::new(),
            input: Vec::new(),
            accept_invalid_certs: false,
            search: None,
        }
    }

    /// Creates new OpenAI embeddings request.
    pub fn openai() -> Self {
        Self::new(ApiKind::OpenAi)
    }

    /// Creates new Anthropic embeddings request.
    #[cfg(feature = "anthropic")]
    pub fn anthropic() -> Self {
        Self::new(ApiKind::Anthropic)
    }

    /// Creates new Google Gemini AI embeddings request.
    #[cfg(feature = "google")]
    pub fn google() -> Self {
        Self::new(ApiKind::Google)
    }

    // --- Builder Methods ---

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

    pub fn input(mut self, input: impl Into<String>) -> Self {
        let val = input.into();
        if !val.is_empty() {
            self.input.push(val);
        }
        self
    }

    pub fn inputs(mut self, inputs: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.input.extend(inputs.into_iter().map(Into::into));
        self
    }

    /// Accepts invalid TLS certificates. **Dangerous**: disables the protection from MITM attacks.
    pub fn danger_accept_invalid_certs(mut self, accept: bool) -> Self {
        self.accept_invalid_certs = accept;
        self
    }

    pub fn search(mut self, search: Search) -> Self {
        self.search = Some(search);
        self
    }

    pub fn document(self) -> Self {
        self.search(Search::Document)
    }

    pub fn query(self) -> Self {
        self.search(Search::Query)
    }

    // --- Dynamic Resolvers ---

    pub fn is_default_base_url(&self) -> bool {
        match self.base_url.as_deref() {
            None => true,
            Some(url) => {
                url.trim_end_matches('/') == self.api_kind.default_host().trim_end_matches('/')
            }
        }
    }

    pub fn resolve_base_url(&self) -> &str {
        self.base_url
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.api_kind.default_host())
    }

    pub fn resolve_api_key(&self) -> String {
        if let Some(key) = &self.api_key
            && !key.is_empty()
        {
            return key.clone();
        }

        if self.is_default_base_url() {
            if let Some(env_var) = self.api_kind.default_env_var() {
                if let Ok(env_key) = std::env::var(env_var) {
                    return env_key;
                }
            }
        }

        String::new()
    }

    pub(crate) fn build_url(&self) -> String {
        utils::join_url(
            self.resolve_base_url(),
            &self.api_kind.embeddings_path(&self.model),
        )
    }

    /// Builds the request body for the selected API standard.
    pub(crate) fn build_body(&self) -> JsonValue {
        #[cfg(feature = "google")]
        if self.api_kind.is_google() {
            let model = format!("models/{}", self.model.trim_start_matches("models/"));

            let requests: Vec<JsonValue> = self
                .input
                .iter()
                .map(|text| {
                    let mut req = json!({
                        "model": model,
                        "content": { "parts": [{ "text": text }] },
                    });
                    if let Some(search) = self.search {
                        req["taskType"] = json!(search.task_type());
                    }
                    req
                })
                .collect();

            return json!({ "requests": requests });
        }

        #[cfg(feature = "anthropic")]
        if self.api_kind.is_anthropic() {
            // Voyage-like API
            let mut body = json!({ "model": self.model, "input": self.input });
            if let Some(search) = self.search {
                body["input_type"] = json!(search.input_type());
            }
            return body;
        }

        // OpenAI-compatible: the official models know nothing about search types,
        // while `nomic`-like local models expect a text prefix
        let input: Vec<String> = match self.search {
            Some(search) if !self.is_default_base_url() => self
                .input
                .iter()
                .map(|t| format!("{}{}", search.prefix(), t))
                .collect(),
            _ => self.input.clone(),
        };

        json!({ "model": self.model, "input": input })
    }

    /// Parses the server response.
    fn parse_response(&self, value: JsonValue) -> Result<EmbeddingsData, Error> {
        #[cfg(feature = "google")]
        if self.api_kind.is_google() {
            let items = value
                .get("embeddings")
                .and_then(|e| e.as_array())
                .ok_or_else(|| {
                    Error::InvalidResponse("no `embeddings` field in the response".to_string())
                })?;

            let mut data = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                let values = item
                    .get("values")
                    .cloned()
                    .ok_or_else(|| Error::InvalidResponse("embedding has no `values`".to_string()))?;

                data.push(Embedding {
                    object: "embedding".to_string(),
                    index,
                    embedding: json::from_value(values)?,
                });
            }

            return Ok(EmbeddingsData {
                object: "list".to_string(),
                data,
                model: self.model.clone(),
                usage: Usage::default(),
            });
        }

        json::from_value::<EmbeddingsData>(value.clone()).map_err(|e| {
            Error::InvalidResponse(format!(
                "can't parse embeddings ({e}): {}",
                crate::error::truncate(&value.to_string(), 500)
            ))
        })
    }

    /// Sends request to LLM server.
    pub async fn send(&self) -> Result<EmbeddingsData, Error> {
        if self.input.is_empty() {
            return Err(Error::EmptyInput);
        }

        let url = self.build_url();
        let api_key = self.resolve_api_key();
        let body = self.build_body();

        let client = http::client(self.timeout, self.proxy.as_ref(), self.accept_invalid_certs)?;
        let mut request = client.post(&url).json(&body);

        // set api key (local servers work without it)
        if !api_key.is_empty() {
            request = match self.api_kind {
                #[cfg(feature = "google")]
                ApiKind::Google => request.header("x-goog-api-key", api_key),
                // OpenAI and Voyage-like APIs
                _ => request.bearer_auth(api_key),
            };
        }

        let response = request.send().await?;
        let status = response.status();
        let output = response.text().await?;

        // HTTP error with a readable message
        if !status.is_success() {
            return Err(Error::from_response(status.as_u16(), &output));
        }

        let value: JsonValue = json::from_str(&output).map_err(|e| {
            Error::InvalidResponse(format!(
                "response is not a JSON ({e}): {}",
                crate::error::truncate(output.trim(), 500)
            ))
        })?;

        // some servers answer 200 with an error payload
        if let Some(e) = ResponseError::from_value(&value) {
            return Err(Error::ResponseError(e));
        }

        self.parse_response(value)
    }
}

impl TryFrom<Options> for Embeddings {
    type Error = Error;

    fn try_from(ops: Options) -> Result<Self, Error> {
        let mut this = Self::new(ops.kind).model(ops.model);

        if let Some(base_url) = ops.base_url {
            this = this.base_url(base_url);
        }

        if let Some(env_var) = ops.env_var.as_ref() {
            if let Ok(key) = std::env::var(env_var) {
                this = this.key(key);
            }
        }

        if let Some(proxy) = ops.proxy.as_ref() {
            this = this.proxy(Proxy::all(proxy.to_owned())?);
        }

        Ok(this)
    }
}
