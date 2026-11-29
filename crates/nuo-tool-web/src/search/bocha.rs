//! Bocha backend — hosted AI search REST API (requires an API key). Directly
//! reachable from mainland China networks (unlike Exa/Parallel/Tavily), which
//! makes it a useful key-based provider when proxy access is unavailable.
//!
//! Request: `POST /v1/web-search` with `Authorization: Bearer` and
//! `summary: true` so each hit carries a model-facing excerpt. Response:
//! `data.webPages.value[]` entries carry `name`, `url`, `summary`.

use async_trait::async_trait;
use http::Method;
use nuo_protocol::BOCHA_SEARCH_ENDPOINT;
use serde_json::Value;

use super::{ProviderOutput, SearchProvider, SearchResult};
use crate::rest::{self, Call};

pub(crate) struct BochaProvider {
    pub api_key: Option<String>,
}

/// Bocha's documented `count` ceiling used by this tool.
const MAX_RESULTS: u8 = 10;

const NAME: &str = "Bocha";

#[async_trait]
impl SearchProvider for BochaProvider {
    fn name(&self) -> &'static str {
        NAME
    }

    fn clone_box(&self) -> Box<dyn SearchProvider> {
        Box::new(Self {
            api_key: self.api_key.clone(),
        })
    }

    async fn search(
        &self,
        client: &crate::http::WebHttp,
        query: &str,
    ) -> Result<ProviderOutput, String> {
        let key = rest::require_search_credential(
            nuo_protocol::WebSearchProvider::Bocha,
            self.api_key.as_deref(),
        )?;
        let json = request(BOCHA_SEARCH_ENDPOINT, key, query)?
            .send(client, NAME)
            .await?
            .json(NAME)?;
        Ok(ProviderOutput::Results(parse(&json)))
    }
}

/// The exact request Bocha expects. Pure, so the auth header and body are
/// testable without a network.
fn request(endpoint: &str, key: &str, query: &str) -> Result<Call, String> {
    Ok(Call {
        method: Method::POST,
        url: endpoint.to_string(),
        headers: rest::bearer(NAME, key)?,
        body: serde_json::json!({
            "query": query,
            "summary": true,
            "freshness": "noLimit",
            "count": MAX_RESULTS,
        }),
    })
}

fn parse(json: &Value) -> Vec<SearchResult> {
    json.get("data")
        .and_then(|data| data.get("webPages"))
        .and_then(|web| web.get("value"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            super::hit(
                rest::text(item, "name"),
                rest::text(item, "url"),
                rest::text(item, "summary"),
            )
        })
        .take(MAX_RESULTS as usize)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_a_bearer_post_asking_for_summaries() {
        let call = request("https://bocha.invalid/v1/web-search", "b-1", "q")
            .expect("a valid key builds a request");
        assert_eq!(call.method, Method::POST);
        assert_eq!(
            call.headers.get(http::header::AUTHORIZATION).unwrap(),
            "Bearer b-1"
        );
        assert_eq!(call.body["summary"], true);
        assert_eq!(call.body["count"], MAX_RESULTS);
    }

    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        assert!(request("https://bocha.invalid/", "b\n1", "q").is_err());
    }

    #[test]
    fn parse_maps_name_url_summary() {
        let json = serde_json::json!({
            "data": {
                "webPages": {
                    "value": [{
                        "name": "Reqwest docs",
                        "url": "https://docs.rs/reqwest",
                        "summary": "An ergonomic HTTP client",
                        "siteName": "docs.rs",
                        "datePublished": "2026-01-01"
                    }]
                }
            }
        });
        let hits = parse(&json);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Reqwest docs");
        assert_eq!(hits[0].url, "https://docs.rs/reqwest");
        assert_eq!(hits[0].snippet, "An ergonomic HTTP client");
    }

    #[test]
    fn parse_rejects_missing_url_or_title() {
        let json = serde_json::json!({
            "data": { "webPages": { "value": [
                { "name": "x" },
                { "url": "https://e.com" }
            ] } }
        });
        assert!(parse(&json).is_empty());
    }
}
