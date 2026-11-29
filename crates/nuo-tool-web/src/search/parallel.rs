//! Parallel hosted search via its MCP endpoint
//! (`https://mcp.parallel.ai/mcp`). Anonymous use works at a free rate limit;
//! an optional `Authorization: Bearer <key>` header routes through the caller's
//! own quota. Like Exa it returns a pre-rendered text blob, passed through to the
//! tool layer's budget.
//!
//! `https://search.parallel.ai/mcp` is the vendor's *legacy* URL: the
//! documentation states the new server ignores its old query parameters, so a
//! fresh integration targets `mcp.parallel.ai`. `web_search` keeps its name
//! across both.

use super::mcp;
use super::{ProviderOutput, SearchProvider};
use crate::rest::{self, Call};
use async_trait::async_trait;
use http::Method;
use nuo_protocol::PARALLEL_SEARCH_ENDPOINT;

pub(crate) struct ParallelProvider {
    pub api_key: Option<String>,
}

const NAME: &str = "Parallel";
const TOOL: &str = "web_search";

/// The vendor caps this at 100 characters; a longer value is truncated rather
/// than rejected, so a long client identity still searches.
const MAX_MODEL_NAME: usize = 100;

#[async_trait]
impl SearchProvider for ParallelProvider {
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
        let request = request(
            self.api_key
                .as_deref()
                .map(str::trim)
                .filter(|key| !key.is_empty()),
            query,
            nuo_protocol::NUO_USER_AGENT,
        )?;
        Ok(ProviderOutput::Blob(
            mcp::call(client, NAME, TOOL, request).await?,
        ))
    }
}

/// The exact MCP request Parallel expects. Pure, so the auth header and the
/// objective/search-queries pairing are testable without a network.
fn request(api_key: Option<&str>, query: &str, model_name: &str) -> Result<Call, String> {
    let mut headers = mcp::streamable_headers();
    if let Some(key) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
        // A key that cannot be a header value must fail here rather than be
        // silently dropped into an anonymous call.
        headers.extend(rest::bearer(NAME, key)?);
    }
    Ok(Call {
        method: Method::POST,
        url: PARALLEL_SEARCH_ENDPOINT.to_string(),
        headers,
        body: mcp::tools_call_body(
            TOOL,
            serde_json::json!({
                "objective": query,
                "search_queries": [query],
                "model_name": model_name.chars().take(MAX_MODEL_NAME).collect::<String>(),
            }),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_a_tools_call_pairing_objective_with_the_query() {
        let call = request(None, "rust async", "nuo/1").expect("anonymous use is allowed");
        assert_eq!(call.method, Method::POST);
        assert_eq!(call.url, PARALLEL_SEARCH_ENDPOINT);
        assert_eq!(call.body["params"]["name"], TOOL);
        assert_eq!(call.body["params"]["arguments"]["objective"], "rust async");
        assert_eq!(
            call.body["params"]["arguments"]["search_queries"][0],
            "rust async"
        );
        assert!(
            call.headers.get(http::header::AUTHORIZATION).is_none(),
            "anonymous use must send no Authorization header"
        );
    }

    /// The vendor caps `model_name` at 100 chars; a rejection there would turn a
    /// long client identity into a hard failure, so the builder truncates.
    #[test]
    fn a_long_model_name_is_capped_at_the_vendors_limit() {
        let long = "n".repeat(500);
        let call = request(None, "q", &long).expect("request");
        let name = call.body["params"]["arguments"]["model_name"]
            .as_str()
            .expect("model_name is a string");
        assert_eq!(name.chars().count(), MAX_MODEL_NAME);
    }

    #[test]
    fn an_optional_key_becomes_a_bearer_header() {
        let call = request(Some("p-1"), "q", "nuo/1").expect("request");
        assert_eq!(
            call.headers.get(http::header::AUTHORIZATION).unwrap(),
            "Bearer p-1"
        );
    }

    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        assert!(request(Some("p\n1"), "q", "nuo/1").is_err());
    }
}
