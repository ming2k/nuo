//! Serper backend — Google's organic results through `google.serper.dev`
//! (requires an API key).
//!
//! Request: `POST /search` with `X-API-KEY` and `{"q", "num"}`.
//! Response: `organic[]` entries carry `title`, `link`, `snippet`.
//!
//! Only the organic block is used. `knowledgeGraph` and `answerBox` are
//! already-answered prose that the tool's structured hit list cannot express,
//! and `peopleAlsoAsk` duplicates the organic retrieval intent — keeping them
//! would spend the token budget on text the model cannot open.

use async_trait::async_trait;
use http::Method;
use nuo_protocol::SERPER_SEARCH_ENDPOINT;
use serde_json::Value;

use super::{ProviderOutput, SearchProvider, SearchResult};
use crate::rest::{self, Call};

pub(crate) struct SerperProvider {
    pub api_key: Option<String>,
}

/// Serper's per-request ceiling; the tool's token budget trims the list later.
const MAX_RESULTS: u8 = 10;

const NAME: &str = "Serper";

#[async_trait]
impl SearchProvider for SerperProvider {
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
            nuo_protocol::WebSearchProvider::Serper,
            self.api_key.as_deref(),
        )?;
        let json = request(SERPER_SEARCH_ENDPOINT, key, query)?
            .send(client, NAME)
            .await?
            .json(NAME)?;
        Ok(ProviderOutput::Results(parse(&json)))
    }
}

/// The exact request Serper expects. Pure, so the wire shape (method, auth
/// header, JSON field names) is testable without a network.
fn request(endpoint: &str, key: &str, query: &str) -> Result<Call, String> {
    Ok(Call {
        method: Method::POST,
        url: endpoint.to_string(),
        headers: rest::api_key_header(
            NAME,
            http::header::HeaderName::from_static("x-api-key"),
            key,
        )?,
        body: serde_json::json!({ "q": query, "num": MAX_RESULTS }),
    })
}

fn parse(json: &Value) -> Vec<SearchResult> {
    json.get("organic")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            super::hit(
                rest::text(item, "title"),
                rest::text(item, "link"),
                rest::text(item, "snippet"),
            )
        })
        .take(MAX_RESULTS as usize)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_a_keyed_post_with_googles_field_names() {
        let call = request("https://serper.invalid/search", "s-1", "rust async")
            .expect("a valid key builds a request");
        assert_eq!(call.method, Method::POST);
        assert_eq!(call.url, "https://serper.invalid/search");
        assert_eq!(call.headers.get("x-api-key").unwrap(), "s-1");
        assert_eq!(call.body["q"], "rust async");
        assert_eq!(call.body["num"], MAX_RESULTS);
    }

    /// An unencodable key must fail here, not become an anonymous request.
    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        let error = request("https://serper.invalid/search", "s\n1", "q")
            .expect_err("CR/LF cannot be a header value");
        assert!(error.contains("Serper"), "{error}");
    }

    #[test]
    fn parse_maps_organic_entries_and_ignores_other_blocks() {
        let json = serde_json::json!({
            "organic": [
                {
                    "title": "Rust async book",
                    "link": "https://rust-lang.github.io/async-book/",
                    "snippet": "Async programming in Rust",
                    "position": 1
                },
                { "title": "no link", "snippet": "dropped: a hit the model cannot open" }
            ],
            "knowledgeGraph": { "title": "Rust", "description": "A language" },
            "answerBox": { "answer": "42" }
        });
        let hits = parse(&json);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Rust async book");
        assert_eq!(hits[0].url, "https://rust-lang.github.io/async-book/");
        assert_eq!(hits[0].snippet, "Async programming in Rust");
    }

    #[test]
    fn parse_tolerates_a_missing_organic_block() {
        assert!(parse(&serde_json::json!({ "credits": 1 })).is_empty());
    }
}
