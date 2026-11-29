//! Tavily backend — hosted search REST API (requires an API key). A reliable
//! drop-in for users who want a key-based hosted backend rather than the
//! anonymous Exa/Parallel MCP endpoints.
//!
//! Request: `POST /search` with `Authorization: Bearer`. Response:
//! `results[]` entries carry `title`, `url`, `content`.

use async_trait::async_trait;
use http::Method;
use nuo_protocol::TAVILY_SEARCH_ENDPOINT;
use serde_json::Value;

use super::{ProviderOutput, SearchProvider, SearchResult};
use crate::rest::{self, Call};

pub(crate) struct TavilyProvider {
    pub api_key: Option<String>,
}

/// Tavily's documented `max_results` ceiling used by this tool.
const MAX_RESULTS: u8 = 10;

const NAME: &str = "Tavily";

#[async_trait]
impl SearchProvider for TavilyProvider {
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
            nuo_protocol::WebSearchProvider::Tavily,
            self.api_key.as_deref(),
        )?;
        let json = request(TAVILY_SEARCH_ENDPOINT, key, query)?
            .send(client, NAME)
            .await?
            .json(NAME)?;
        Ok(ProviderOutput::Results(parse(&json)))
    }
}

/// The exact request Tavily expects. Pure, so the auth header and body are
/// testable without a network.
fn request(endpoint: &str, key: &str, query: &str) -> Result<Call, String> {
    Ok(Call {
        method: Method::POST,
        url: endpoint.to_string(),
        headers: rest::bearer(NAME, key)?,
        body: serde_json::json!({
            "query": query,
            "search_depth": "advanced",
            "include_answer": false,
            "max_results": MAX_RESULTS,
        }),
    })
}

fn parse(json: &Value) -> Vec<SearchResult> {
    json.get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            super::hit(
                rest::text(item, "title"),
                rest::text(item, "url"),
                rest::text(item, "content"),
            )
        })
        .take(MAX_RESULTS as usize)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_a_bearer_post_asking_for_full_snippets() {
        let call = request("https://tavily.invalid/search", "tvly-1", "q")
            .expect("a valid key builds a request");
        assert_eq!(call.method, Method::POST);
        assert_eq!(
            call.headers.get(http::header::AUTHORIZATION).unwrap(),
            "Bearer tvly-1"
        );
        assert_eq!(call.body["query"], "q");
        assert_eq!(call.body["max_results"], MAX_RESULTS);
        assert_eq!(
            call.body["include_answer"], false,
            "the tool owns formatting; a generated answer would bypass the hit budget"
        );
    }

    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        assert!(request("https://tavily.invalid/", "tvly\n1", "q").is_err());
    }

    #[test]
    fn parse_maps_title_url_and_content() {
        let json = serde_json::json!({
            "query": "q",
            "results": [{
                "title": "Nuo",
                "url": "https://example.com/nuo",
                "content": "A cognitive agent runtime",
                "score": 0.9
            }]
        });
        let hits = parse(&json);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet, "A cognitive agent runtime");
    }

    #[test]
    fn parse_rejects_an_entry_without_a_url() {
        let json = serde_json::json!({ "results": [{ "title": "x", "content": "y" }] });
        assert!(parse(&json).is_empty());
    }
}
