//! Firecrawl backend (`POST https://api.firecrawl.dev/v2/scrape`) — hosted
//! rendering plus main-content extraction, returned as Markdown. Requires an
//! API key (`Authorization: Bearer fc-…`).
//!
//! Request: `{"url", "formats", "onlyMainContent"}`. Response:
//! `{"success": true, "data": {"markdown": "...", "metadata": {...}}}`.
//!
//! Two statuses are distinct and both are handled here:
//! - Firecrawl's own HTTP status (`401`, `402` quota, `429` rate limit) — the
//!   call did not run. Reported by the private `rest` module.
//! - `data.metadata.statusCode` — Firecrawl ran and the *target* answered
//!   `404`/`403`. That is reported by name instead of surfacing as an empty
//!   document.

use super::ReaderOutput;
use crate::rest::{self, Call};
use async_trait::async_trait;
use nuo_protocol::FIRECRAWL_SCRAPE_ENDPOINT;
use serde_json::Value;

pub(crate) struct FirecrawlReader {
    pub api_key: Option<String>,
}

const NAME: &str = "Firecrawl";

#[async_trait]
impl super::ReaderProvider for FirecrawlReader {
    fn name(&self) -> &'static str {
        "firecrawl"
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
        let key = rest::require_reader_credential(
            nuo_protocol::WebReaderProvider::Firecrawl,
            self.api_key.as_deref(),
        )?;
        let json = request(url, key, raw)?
            .send(client, NAME)
            .await?
            .json(NAME)?;
        let data = json.get("data").ok_or_else(|| {
            format!(
                "{NAME} returned no page data: {}",
                rest::text(&json, "error")
            )
        })?;
        // `raw` selects the site's own HTML instead of the extracted Markdown,
        // the same meaning the flag has for every other reader.
        let fields: &[&str] = if raw { &["rawHtml"] } else { &["markdown"] };
        let text = rest::path(data, fields);
        if text.trim().is_empty() {
            return Err(match target_status(data) {
                Some(status) => {
                    format!(
                        "{NAME} extracted no readable text from {url} (target answered {status})"
                    )
                }
                None => format!("{NAME} extracted no readable text from {url}"),
            });
        }
        Ok(ReaderOutput {
            text: text.to_string(),
        })
    }

    fn supports_raw(&self) -> bool {
        // `formats: ["rawHtml"]` with `onlyMainContent: false`.
        true
    }
}

fn target_status(data: &Value) -> Option<u64> {
    data.get("metadata")
        .and_then(|metadata| metadata.get("statusCode"))
        .and_then(Value::as_u64)
}

/// The exact request Firecrawl expects. Pure, so the body shape is testable
/// without a network.
fn request(url: &str, key: &str, raw: bool) -> Result<Call, String> {
    Ok(Call {
        method: http::Method::POST,
        url: FIRECRAWL_SCRAPE_ENDPOINT.to_string(),
        headers: rest::bearer(NAME, key)?,
        body: serde_json::json!({
            "url": url,
            "formats": if raw { vec!["rawHtml"] } else { vec!["markdown"] },
            "onlyMainContent": !raw,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_asks_for_markdown_main_content_only() {
        let call =
            request("https://example.com/a", "fc-1", false).expect("a valid key builds a request");
        assert_eq!(call.method, http::Method::POST);
        assert_eq!(call.url, "https://api.firecrawl.dev/v2/scrape");
        assert_eq!(
            call.headers.get(http::header::AUTHORIZATION).unwrap(),
            "Bearer fc-1"
        );
        assert_eq!(call.body["url"], "https://example.com/a");
        assert_eq!(call.body["formats"][0], "markdown");
        assert_eq!(call.body["onlyMainContent"], true);
    }

    #[test]
    fn raw_selects_the_pages_own_markup_and_keeps_the_whole_document() {
        let call = request("https://example.com/a", "fc-1", true).expect("request");
        assert_eq!(call.body["formats"][0], "rawHtml");
        assert_eq!(
            call.body["onlyMainContent"], false,
            "a raw fetch must not have its markup reduced to main content"
        );
    }

    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        assert!(request("https://example.com/a", "fc\n1", false).is_err());
    }

    #[test]
    fn the_page_text_lives_under_the_data_envelope() {
        let json = serde_json::json!({
            "success": true,
            "data": {
                "markdown": "# Home\n\nBody",
                "html": "<!DOCTYPE html>",
                "metadata": { "title": "Home - Firecrawl", "statusCode": 200 }
            }
        });
        let data = json.get("data").expect("data");
        assert_eq!(rest::path(data, &["markdown"]), "# Home\n\nBody");
        assert_eq!(target_status(data), Some(200));
    }

    #[test]
    fn a_target_error_status_is_reported_when_no_text_came_back() {
        let json = serde_json::json!({
            "success": true,
            "data": { "markdown": "", "metadata": { "statusCode": 404 } }
        });
        let data = json.get("data").expect("data");
        assert_eq!(rest::path(data, &["markdown"]), "");
        assert_eq!(target_status(data), Some(404));
    }
}
