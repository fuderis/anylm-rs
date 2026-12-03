mod response;
pub use response::ResponseError;

use std::fmt;

/// The crate error.
///
/// Every variant carries enough context to understand *what* failed and *where*,
/// so a printed error is never empty or cryptic.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// File system error.
    Io(std::io::Error),

    /// Environment variable error (key not found, not unicode, ...).
    Var(std::env::VarError),

    /// JSON serialization / deserialization error.
    Json(Box<serde_json::Error>),

    /// HTTP client error (connection, timeout, TLS, broken stream, ...).
    Reqwest(reqwest::Error),

    /// The dialog does not fit into the context limit even after trimming.
    ContextOverflowing,

    /// The request can't be built: no messages, or the last one is not
    /// a `user`/`tool` message.
    BadRequest,

    /// The embeddings request has no input texts.
    EmptyInput,

    /// The image `base64` url is invalid.
    InvalidBase64Url,

    /// The image has an unsupported format or extension.
    UnsupportedImage(String),

    /// The requested feature is not supported by the selected API standard.
    Unsupported(String),

    /// The API returned a structured error (with the HTTP status when known).
    ResponseError(ResponseError),

    /// The server answered with a non-success HTTP status and an unparsable body.
    Http {
        /// HTTP status code.
        status: u16,
        /// Raw response body (truncated).
        body: String,
    },

    /// The response was blocked by a safety filter.
    Blocked(String),

    /// The server answered, but the response has no meaningful data.
    EmptyResponse,

    /// The server answered with a malformed / unexpected payload.
    InvalidResponse(String),

    /// A line of a messages file can't be parsed.
    InvalidMessagesFile {
        /// 1-based line number.
        line: usize,
        /// Parse error.
        source: Box<serde_json::Error>,
    },

    /// Tool call arguments can't be parsed into the requested type.
    ToolArguments {
        /// Tool (function) name.
        tool: String,
        /// Parse error.
        source: Box<serde_json::Error>,
    },
}

impl Error {
    /// Builds an error from a non-success HTTP response.
    pub fn from_response(status: u16, body: &str) -> Self {
        match ResponseError::from_str(body) {
            Some(mut err) => {
                err.error.status = Some(status);
                Self::ResponseError(err)
            }
            None => Self::Http {
                status,
                body: truncate(body.trim(), 2000),
            },
        }
    }

    /// Returns the HTTP status code (if the error came from an HTTP response).
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Http { status, .. } => Some(*status),
            Self::ResponseError(e) => e.error.status,
            Self::Reqwest(e) => e.status().map(|s| s.as_u16()),
            _ => None,
        }
    }

    /// Returns true if retrying the request later may help
    /// (rate limits, overloaded servers, timeouts, broken connections).
    pub fn is_retryable(&self) -> bool {
        match self.status() {
            Some(code) => code == 408 || code == 409 || code == 429 || code >= 500,
            None => match self {
                Self::Reqwest(e) => e.is_timeout() || e.is_connect() || e.is_body(),
                _ => false,
            },
        }
    }
}

pub(crate) fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::Var(e) => write!(f, "environment variable error: {e}"),
            Self::Json(e) => write!(f, "JSON error: {e}"),
            Self::Reqwest(e) => write!(f, "HTTP client error: {e}"),
            Self::ContextOverflowing => {
                write!(f, "context is overflowing, try deleting old messages")
            }
            Self::BadRequest => write!(
                f,
                "bad request: the dialog must be non-empty and end with a user (or tool) message"
            ),
            Self::EmptyInput => write!(f, "bad request: embeddings input is empty"),
            Self::InvalidBase64Url => write!(f, "base64 encoded string is invalid"),
            Self::UnsupportedImage(s) => write!(f, "unsupported image: {s}"),
            Self::Unsupported(s) => write!(f, "unsupported: {s}"),
            Self::ResponseError(e) => write!(f, "AI-generation error: {e}"),
            Self::Http { status, body } if body.is_empty() => {
                write!(f, "server responded with HTTP {status} and an empty body")
            }
            Self::Http { status, body } => {
                write!(f, "server responded with HTTP {status}: {body}")
            }
            Self::Blocked(s) => write!(f, "response was blocked: {s}"),
            Self::EmptyResponse => write!(f, "server returned an empty response"),
            Self::InvalidResponse(s) => write!(f, "invalid server response: {s}"),
            Self::InvalidMessagesFile { line, source } => {
                write!(f, "invalid messages file, line {line}: {source}")
            }
            Self::ToolArguments { tool, source } => {
                write!(f, "invalid arguments of the tool '{tool}': {source}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Var(e) => Some(e),
            Self::Json(e) => Some(e.as_ref()),
            Self::Reqwest(e) => Some(e),
            Self::ResponseError(e) => Some(e),
            Self::InvalidMessagesFile { source, .. } | Self::ToolArguments { source, .. } => {
                Some(source.as_ref())
            }
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<std::env::VarError> for Error {
    fn from(e: std::env::VarError) -> Self {
        Self::Var(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(Box::new(e))
    }
}

impl From<Box<serde_json::Error>> for Error {
    fn from(e: Box<serde_json::Error>) -> Self {
        Self::Json(e)
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Self::Reqwest(e)
    }
}

impl From<ResponseError> for Error {
    fn from(e: ResponseError) -> Self {
        Self::ResponseError(e)
    }
}
