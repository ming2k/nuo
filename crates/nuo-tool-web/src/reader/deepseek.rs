//! DeepSeek Fetch backend (`POST https://api.deepseek.com/v1/tools/fetch`) —
//! DeepSeek's own page fetcher, returning the page as Markdown. Requires an API
//! key (`Authorization: Bearer`).
//!
//! Request: `{"url"}`. Response: `{"title": "...", "content": "..."}` where
//! `content` is Markdown. DeepSeek answers with an error status when the target
//! yields no usable content, so a rejected call is a real failure rather than a
//! page with an empty body. The title is prepended as a heading when the
//! Markdown does not already open with it, so `read_url`'s title extraction and
//! the model both see the page identity.

use super::ReaderOutput;
use crate::rest::{self, Call};
use async_trait::async_trait;
use nuo_protocol::DEEPSEEK_FETCH_ENDPOINT;

pub(crate) struct DeepseekFetchReader {
    pub api_key: Option<String>,
}

const NAME: &str = "DeepSeek Fetch";

#[async_trait]
impl super::ReaderProvider for DeepseekFetchReader {
    fn name(&self) -> &'static str {
        "deepseek"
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
        _raw: bool,
    ) -> Result<ReaderOutput, String> {
        let key = rest::require_reader_credential(
            nuo_protocol::WebReaderProvider::Deepseek,
            self.api_key.as_deref(),
        )?;
        let json = request(url, key)?.send(client, NAME).await?.json(NAME)?;
        let content = rest::text(&json, "content");
        if content.trim().is_empty() {
            return Err(format!("{NAME} returned no content for {url}"));
        }
        // The endpoint always answers Markdown; `raw` has no wire meaning, so
        // `supports_raw` is false and the tool refuses the flag before we get
        // here. `with_title` still runs so the page identity survives.
        let text = with_title(rest::text(&json, "title"), content);
        Ok(ReaderOutput { text })
    }
}

/// Prepend `# title` when the fetched Markdown does not already open with that
/// heading. A page that already starts with its own H1 keeps its markup.
fn with_title(title: &str, content: &str) -> String {
    let title = title.trim();
    if title.is_empty() {
        return content.to_string();
    }
    let first_line = content.lines().find(|line| !line.trim().is_empty());
    if first_line.is_some_and(|line| {
        let line = line.trim_start();
        line.starts_with("# ") && line.trim_start_matches('#').trim() == title
    }) {
        return content.to_string();
    }
    format!("# {title}\n\n{content}")
}

/// The exact request DeepSeek expects. Pure, so the body shape is testable
/// without a network.
fn request(url: &str, key: &str) -> Result<Call, String> {
    Ok(Call {
        method: http::Method::POST,
        url: DEEPSEEK_FETCH_ENDPOINT.to_string(),
        headers: rest::bearer(NAME, key)?,
        body: serde_json::json!({ "url": url }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_a_bearer_post_carrying_only_the_url() {
        let call = request("https://example.com/a", "d-1").expect("a valid key builds a request");
        assert_eq!(call.method, http::Method::POST);
        assert_eq!(call.url, "https://api.deepseek.com/v1/tools/fetch");
        assert_eq!(
            call.headers.get(http::header::AUTHORIZATION).unwrap(),
            "Bearer d-1"
        );
        assert_eq!(
            call.body,
            serde_json::json!({ "url": "https://example.com/a" })
        );
    }

    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        assert!(request("https://example.com/a", "d\n1").is_err());
    }

    #[test]
    fn a_missing_heading_is_prepended() {
        assert_eq!(with_title("Doc", "Body"), "# Doc\n\nBody");
    }

    #[test]
    fn an_existing_matching_heading_is_kept_once() {
        assert_eq!(with_title("Doc", "# Doc\n\nBody"), "# Doc\n\nBody");
    }

    #[test]
    fn an_empty_title_leaves_the_body_untouched() {
        assert_eq!(with_title("  ", "Body"), "Body");
    }
}
