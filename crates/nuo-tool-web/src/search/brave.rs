//! Brave Search backend — the independent Brave index
//! (`GET /res/v1/web/search`, requires an API key).
//!
//! Request: `?q=&count=` with `X-Subscription-Token` and
//! `Accept: application/json`. Response: `web.results[]` entries carry `title`,
//! `url`, `description`. Brave caps `count` at 20 and may deliver fewer, which
//! the parser tolerates.

use async_trait::async_trait;
use http::Method;
use nuo_protocol::BRAVE_SEARCH_ENDPOINT;
use serde_json::Value;

use super::{ProviderOutput, SearchProvider, SearchResult};
use crate::rest::{self, Call};

pub(crate) struct BraveProvider {
    pub api_key: Option<String>,
}

/// Brave's documented `count` range is 1..=20; ask for the tool's own ceiling.
const MAX_RESULTS: u8 = 10;

const NAME: &str = "Brave Search";

#[async_trait]
impl SearchProvider for BraveProvider {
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
            nuo_protocol::WebSearchProvider::Brave,
            self.api_key.as_deref(),
        )?;
        let json = request(BRAVE_SEARCH_ENDPOINT, key, query)?
            .send(client, NAME)
            .await?
            .json(NAME)?;
        Ok(ProviderOutput::Results(parse(&json)))
    }
}

/// The exact request Brave expects. Pure, so the query encoding and the auth
/// header are testable without a network.
fn request(endpoint: &str, key: &str, query: &str) -> Result<Call, String> {
    let mut headers = rest::api_key_header(
        NAME,
        http::header::HeaderName::from_static("x-subscription-token"),
        key,
    )?;
    headers.insert(
        http::header::ACCEPT,
        http::HeaderValue::from_static("application/json"),
    );
    Ok(Call {
        method: Method::GET,
        url: crate::http::with_query(
            endpoint,
            &[("q", query), ("count", &MAX_RESULTS.to_string())],
        ),
        headers,
        body: Value::Null,
    })
}

fn parse(json: &Value) -> Vec<SearchResult> {
    json.get("web")
        .and_then(|web| web.get("results"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            super::hit(
                rest::text(item, "title"),
                rest::text(item, "url"),
                rest::text(item, "description"),
            )
        })
        .take(MAX_RESULTS as usize)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_a_keyed_get_with_an_encoded_query() {
        let call = request(
            "https://brave.invalid/res/v1/web/search",
            "b-1",
            "rust & tokio",
        )
        .expect("a valid key builds a request");
        assert_eq!(call.method, Method::GET);
        assert_eq!(
            call.url,
            "https://brave.invalid/res/v1/web/search?q=rust+%26+tokio&count=10"
        );
        assert_eq!(call.headers.get("x-subscription-token").unwrap(), "b-1");
        assert_eq!(call.headers.get("accept").unwrap(), "application/json");
    }

    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        assert!(
            request("https://brave.invalid/", "b\n1", "q").is_err(),
            "CR/LF cannot be a header value"
        );
    }

    #[test]
    fn parse_maps_web_results_and_ignores_other_verticals() {
        let json = serde_json::json!({
            "web": {
                "results": [
                    {
                        "title": "Nuo",
                        "url": "https://example.com/nuo",
                        "description": "A cognitive agent runtime",
                        "age": "2 days ago"
                    },
                    { "title": "dropped", "description": "no url" }
                ]
            },
            "news": { "results": [ { "title": "ignored", "url": "https://news.example/" } ] }
        });
        let hits = parse(&json);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "https://example.com/nuo");
        assert_eq!(hits[0].snippet, "A cognitive agent runtime");
    }

    #[test]
    fn parse_tolerates_a_missing_web_block() {
        assert!(parse(&serde_json::json!({ "query": { "original": "x" } })).is_empty());
    }
}
