//! DeepSeek backend — DeepSeek's own search index
//! (`POST /v1/tools/search`, requires an API key).
//!
//! Request: `{"query", "count", "need_content"}` with `Authorization: Bearer`.
//! Response: `results[]` entries carry `title`, `url`, a short `snippet`, a
//! long `summary`, and optional `content`.
//!
//! The model-facing excerpt is `summary` when present, because that is the
//! field written for a downstream model to reason over; `snippet` is the
//! display excerpt and the fallback. `content` (full page text) stays off —
//! `need_content` is sent as `false` so a search call never pays for the body
//! of every hit that `read_url` can fetch on demand.

use async_trait::async_trait;
use http::Method;
use nuo_protocol::DEEPSEEK_SEARCH_ENDPOINT;
use serde_json::Value;

use super::{ProviderOutput, SearchProvider, SearchResult};
use crate::rest::{self, Call};

pub(crate) struct DeepseekSearchProvider {
    pub api_key: Option<String>,
}

/// DeepSeek's documented default and the tool's own ceiling.
const MAX_RESULTS: u8 = 10;

const NAME: &str = "DeepSeek Search";

#[async_trait]
impl SearchProvider for DeepseekSearchProvider {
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
            nuo_protocol::WebSearchProvider::Deepseek,
            self.api_key.as_deref(),
        )?;
        let json = request(DEEPSEEK_SEARCH_ENDPOINT, key, query)?
            .send(client, NAME)
            .await?
            .json(NAME)?;
        Ok(ProviderOutput::Results(parse(&json)))
    }
}

/// The exact request DeepSeek expects. Pure, so the body shape is testable
/// without a network.
fn request(endpoint: &str, key: &str, query: &str) -> Result<Call, String> {
    Ok(Call {
        method: Method::POST,
        url: endpoint.to_string(),
        headers: rest::bearer(NAME, key)?,
        body: serde_json::json!({
            "query": query,
            "count": MAX_RESULTS,
            "need_content": false,
        }),
    })
}

fn parse(json: &Value) -> Vec<SearchResult> {
    json.get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let summary = rest::text(item, "summary");
            let snippet = if summary.is_empty() {
                rest::text(item, "snippet")
            } else {
                summary
            };
            super::hit(rest::text(item, "title"), rest::text(item, "url"), snippet)
        })
        .take(MAX_RESULTS as usize)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_a_bearer_post_that_does_not_pay_for_page_bodies() {
        let call = request("https://deepseek.invalid/v1/tools/search", "d-1", "V4")
            .expect("a valid key builds a request");
        assert_eq!(call.method, Method::POST);
        assert_eq!(
            call.headers.get(http::header::AUTHORIZATION).unwrap(),
            "Bearer d-1"
        );
        assert_eq!(call.body["query"], "V4");
        assert_eq!(call.body["count"], MAX_RESULTS);
        assert_eq!(
            call.body["need_content"], false,
            "a search must not fetch every hit's body; read_url does that on demand"
        );
    }

    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        assert!(request("https://deepseek.invalid/", "d\n1", "q").is_err());
    }

    #[test]
    fn parse_prefers_summary_over_snippet() {
        let json = serde_json::json!({
            "results": [{
                "rerank_score": 2.4,
                "title": "DeepSeek V4 model released",
                "url": "https://example.com/deepseek-v4",
                "snippet": "Display excerpt.",
                "summary": "DeepSeek has released the V4 model with tool calling and long context.",
                "content": "",
                "site_name": "Example News",
                "authority": 3
            }]
        });
        let hits = parse(&json);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "DeepSeek V4 model released");
        assert!(hits[0].snippet.starts_with("DeepSeek has released"));
    }

    #[test]
    fn parse_falls_back_to_snippet_when_summary_is_absent() {
        let json = serde_json::json!({
            "results": [{ "title": "T", "url": "https://e.com/a", "snippet": "short" }]
        });
        assert_eq!(parse(&json)[0].snippet, "short");
    }

    #[test]
    fn parse_returns_nothing_for_an_empty_result_set() {
        assert!(parse(&serde_json::json!({ "results": [] })).is_empty());
    }
}
