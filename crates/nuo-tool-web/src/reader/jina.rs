//! Jina Reader backend (`GET https://r.jina.ai/<url>`) — server-side rendering
//! (including JavaScript-heavy SPA pages) plus readability-style main-content
//! extraction, returned as Markdown. Works anonymously with a modest rate
//! limit; an optional `Authorization: Bearer` key raises the quota.
//!
//! Chosen over a local readability port because it needs no DOM crate and
//! handles the SPA case (which `html_to_text` cannot: an unrendered SPA shell
//! strips to near-empty text). The trade — one extra network hop and sending
//! the URL to a third party — is opt-in via `[web] reader = "jina"`.
//!
//! On transport error or HTTP >= 400 from Jina itself we return `Err`; there is
//! no implicit reader fallback. Jina's "Warning: Target URL returned error"
//! lines (it relays the *target's* status) pass through as content, not errors,
//! because the page text is often still useful.

use super::ReaderOutput;
use crate::rest::Call;
use async_trait::async_trait;
use nuo_protocol::JINA_READER_ENDPOINT;

pub(crate) struct JinaReader {
    pub api_key: Option<String>,
}

const NAME: &str = "Jina reader";

#[async_trait]
impl super::ReaderProvider for JinaReader {
    fn name(&self) -> &'static str {
        "jina"
    }

    fn clone_box(&self) -> Box<dyn super::ReaderProvider> {
        Box::new(Self {
            api_key: self.api_key.clone(),
        })
    }

    async fn read(
        &self,
        client: &crate::http::WebHttp,
        url: &str,
        raw: bool,
    ) -> Result<ReaderOutput, String> {
        let text = request(url, self.api_key.as_deref(), raw)?
            .send(client, NAME)
            .await?
            .text(NAME)?;
        Ok(ReaderOutput { text })
    }

    fn supports_raw(&self) -> bool {
        // `X-Return-Format: html` is a real Jina option, so the flag is
        // honoured rather than ignored.
        true
    }
}

/// The exact request Jina expects. Pure, so the target encoding, the optional
/// key, and the `raw` flag's wire meaning are testable without a network.
fn request(url: &str, api_key: Option<&str>, raw: bool) -> Result<Call, String> {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::ACCEPT,
        http::HeaderValue::from_static("text/plain"),
    );
    // `raw=true` asks for the page's own markup instead of the readability
    // extraction, which is the only way to see what the site actually served
    // (a rendered SPA shell, a paywall stub, a challenge page).
    headers.insert(
        http::header::HeaderName::from_static("x-return-format"),
        http::HeaderValue::from_static(if raw { "html" } else { "markdown" }),
    );
    if let Some(key) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
        headers.insert(
            http::header::AUTHORIZATION,
            http::HeaderValue::from_str(&format!("Bearer {key}"))
                .map_err(|_| format!("{NAME} credential is not a valid header value"))?,
        );
    }
    Ok(Call {
        method: http::Method::GET,
        url: format!("{JINA_READER_ENDPOINT}{url}"),
        headers,
        body: serde_json::Value::Null,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_appends_the_target_to_the_reader_prefix() {
        let call = request("https://example.com/a?b=1", None, false).expect("no key needed");
        assert_eq!(call.method, http::Method::GET);
        assert_eq!(
            call.url, "https://r.jina.ai/https://example.com/a?b=1",
            "the target URL must be appended verbatim, query included"
        );
    }

    #[test]
    fn an_optional_key_becomes_a_bearer_header() {
        assert!(
            request("https://e.com", None, false)
                .expect("anonymous use")
                .headers
                .get(http::header::AUTHORIZATION)
                .is_none(),
            "anonymous use must send no Authorization header"
        );
        assert_eq!(
            request("https://e.com", Some("j-1"), false)
                .expect("keyed use")
                .headers
                .get(http::header::AUTHORIZATION)
                .unwrap(),
            "Bearer j-1"
        );
        assert!(
            request("https://e.com", Some("  "), false)
                .expect("blank key")
                .headers
                .get(http::header::AUTHORIZATION)
                .is_none(),
            "a blank key is no key"
        );
    }

    #[test]
    fn an_unencodable_key_is_refused_rather_than_dropped() {
        let error = request("https://e.com", Some("j\n1"), false)
            .expect_err("CR/LF cannot be a header value");
        assert!(error.contains("Jina"), "{error}");
    }

    #[test]
    fn raw_selects_the_pages_own_markup() {
        let extract = request("https://e.com", None, false).expect("request");
        assert_eq!(extract.headers.get("x-return-format").unwrap(), "markdown");
        let raw = request("https://e.com", None, true).expect("request");
        assert_eq!(raw.headers.get("x-return-format").unwrap(), "html");
    }
}
