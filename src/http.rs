//! The HTTP client settings shared by completions and embeddings.

use crate::{Error, Proxy};
use std::time::Duration;

/// Builds the HTTP client.
pub(crate) fn client(
    timeout: Duration,
    proxy: Option<&Proxy>,
    accept_invalid_certs: bool,
) -> Result<reqwest::Client, Error> {
    let mut builder = reqwest::Client::builder().timeout(timeout);

    if let Some(proxy) = proxy {
        builder = builder.proxy(proxy.clone());
    }

    if accept_invalid_certs {
        builder = builder.danger_accept_invalid_certs(true);
    }

    Ok(builder.build()?)
}

/// Returns the response if the status is a success, otherwise turns it into a readable
/// error (with the message that the server sent).
pub(crate) async fn check(response: reqwest::Response) -> Result<reqwest::Response, Error> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }

    let body = response.text().await.unwrap_or_default();
    Err(Error::from_response(status.as_u16(), &body))
}
