use crate::prelude::*;

/// Embedding search optimization.
#[derive(Debug, Display, Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
pub enum Search {
    /// Uses for save context.
    #[display(fmt = "search_document")]
    #[serde(rename = "search_document")]
    Document,
    /// Uses for search context.
    #[display(fmt = "search_query")]
    #[serde(rename = "search_query")]
    Query,
}

impl Search {
    /// Text prefix used by `nomic`-like models (`search_document: ...`).
    pub fn prefix(&self) -> &'static str {
        match self {
            Self::Document => "search_document: ",
            Self::Query => "search_query: ",
        }
    }

    /// `input_type` value (Voyage-like APIs).
    pub fn input_type(&self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Query => "query",
        }
    }

    /// `taskType` value (Google Gemini).
    pub fn task_type(&self) -> &'static str {
        match self {
            Self::Document => "RETRIEVAL_DOCUMENT",
            Self::Query => "RETRIEVAL_QUERY",
        }
    }
}
