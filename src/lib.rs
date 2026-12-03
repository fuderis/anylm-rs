#![doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md"))]

#[cfg(all(feature = "rustls", feature = "native-tls"))]
compile_error!("Features 'rustls' and 'native-tls' cannot be enabled at the same time.");

pub mod error;
pub use error::Error;

mod http;
mod prelude;
pub mod utils;

pub mod options;
pub use options::Options;

pub mod image;
pub use image::Image;

#[cfg(feature = "derive")]
pub use anylm_schema::Schema;

pub mod api;
pub use api::{
    ApiKind, Content, IntoContents, IntoSchema, JsonSchema, JsonSchemaKind, Message, Messages,
    Role, Tool, ToolCall, ToolCallFunction, Visibility,
};

pub mod completions;
pub use completions::{Chunk, Completions, FinishReason, Response, Stream, Usage};

pub mod embeddings;
pub use embeddings::{Embedding, Embeddings, EmbeddingsData, Search};

pub use bytes::{self, Bytes};
pub use reqwest::{self, Proxy};
