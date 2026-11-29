//! Exa hosted search via its MCP endpoint (`https://mcp.exa.ai/mcp`).
//!
//! Works anonymously (no key) with generous rate limits; an optional key routes
//! through the caller's own quota. Returns a pre-rendered, model-optimized text
//! blob, which the tool layer budgets. This is the default backend.
//!
//! The key travels as the `x-api-key` header, never as the documented
//! `?exaApiKey=` query parameter. Both are accepted by the service, but a key in
//! a URL is echoed by every transport error this crate formats ("request to the
//! URL timed out") straight into the model's context, and it lands in proxy logs
//! besides. The header is the same credential with a smaller blast radius.
//! `Authorization: Bearer` is the other documented spelling; `x-api-key` is
//! chosen because it matches the Exa REST API's own header.

use super::mcp;
use super::{ProviderOutput, SearchProvider};
use crate::rest::{self, Call};
use async_trait::async_trait;
use http::Method;
use nuo_protocol::EXA_SEARCH_ENDPOINT;

pub(crate) struct ExaProvider {
    pub api_key: Option<String>,
}

const NAME: &str = "Exa";
const TOOL: &str = "web_search_exa";

/// 5 hits. Measured 10 hits ≈ 14k tokens, which the 4k-token budget would chop
/// to ~28% — losing the URLs of the tail results. 5 keeps the whole list inside
/// the budget.
const MAX_RESULTS: u8 = 5;

#[async_trait]
impl SearchProvider for ExaProvider {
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
        )?;
        Ok(ProviderOutput::Blob(
            mcp::call(client, NAME, TOOL, request).await?,
        ))
    }
}

/// The exact MCP request Exa expects. Pure, so the tool name, the argument
/// shape, and the credential header are testable without a network.
fn request(api_key: Option<&str>, query: &str) -> Result<Call, String> {
    let mut headers = mcp::streamable_headers();
    if let Some(key) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
        headers.extend(rest::api_key_header(
            NAME,
            http::header::HeaderName::from_static("x-api-key"),
            key,
        )?);
    }
    Ok(Call {
        method: Method::POST,
        url: EXA_SEARCH_ENDPOINT.to_string(),
        headers,
        body: mcp::tools_call_body(
            TOOL,
            serde_json::json!({
                "query": query,
                "type": "auto",
                "numResults": MAX_RESULTS,
                "livecrawl": "fallback",
            }),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_a_tools_call_for_the_exa_tool() {
        let call = request(None, "rust async").expect("anonymous use is allowed");
        assert_eq!(call.method, Method::POST);
        assert_eq!(call.url, EXA_SEARCH_ENDPOINT);
        assert_eq!(call.body["method"], "tools/call");
        assert_eq!(call.body["params"]["name"], TOOL);
        assert_eq!(call.body["params"]["arguments"]["query"], "rust async");
        assert_eq!(call.body["params"]["arguments"]["numResults"], MAX_RESULTS);
        assert_eq!(
            call.headers.get(http::header::ACCEPT).unwrap(),
            "application/json, text/event-stream"
        );
    }

    /// The credential must never appear in the URL: this crate formats
    /// transport errors with the URL, so a query-parameter key would be echoed
    /// into the model's context.
    #[test]
    fn the_credential_travels_in_a_header_and_never_in_the_url() {
        let call = request(Some("exa-secret"), "q").expect("keyed use");
        assert_eq!(call.url, EXA_SEARCH_ENDPOINT);
        assert!(!call.url.contains("exa-secret"), "got: {}", call.url);
        assert_eq!(call.headers.get("x-api-key").unwrap(), "exa-secret");
    }

    /// Exa accepts anonymous use, so a keyless request must still be built, and
    /// a blank key must not become an empty header.
    #[test]
    fn a_blank_key_is_treated_as_no_key() {
        for key in [None, Some(""), Some("   ")] {
            let call = request(key, "q").expect("anonymous use");
            assert!(
                call.headers.get("x-api-key").is_none(),
                "a blank key is no key: {key:?}"
            );
        }
    }

    #[test]
    fn an_unencodable_key_fails_to_build_the_request() {
        assert!(
            request(Some("exa\nsecret"), "q").is_err(),
            "CR/LF cannot be a header value"
        );
    }
}
