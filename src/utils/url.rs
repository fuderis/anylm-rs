/// Joins a base URL and an endpoint path.
///
/// Avoids duplicating the version segment, so both `https://api.openai.com` and
/// `https://api.openai.com/v1` work with the `v1/chat/completions` path.
pub fn join_url(host: &str, path: &str) -> String {
    let host = host.trim_end_matches('/');
    let path = path.trim_start_matches('/');

    let first = path.split('/').next().unwrap_or("");
    let is_version = first.len() > 1
        && first.starts_with('v')
        && first[1..].chars().next().is_some_and(|c| c.is_ascii_digit());

    let path = if is_version && host.ends_with(&format!("/{first}")) {
        path[first.len()..].trim_start_matches('/')
    } else {
        path
    };

    format!("{host}/{path}")
}

/// Splits a `data:<mime>;base64,<data>` url into `(mime, data)`.
pub fn parse_data_url(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let mime = meta.split(';').next().filter(|m| !m.is_empty())?;
    Some((mime, data))
}

/// Returns true if the string is an `http(s)` url.
pub fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}
