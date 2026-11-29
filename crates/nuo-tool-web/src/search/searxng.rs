//! SearXNG backend — queries a self-hosted or trusted instance's JSON API.
//! Keyless and fully under the operator's control, making it the recommended
//! backend for users behind censored networks or who want query privacy.
//!
//! This is the only search vendor whose endpoint the *user* supplies, so the
//! request is built from `[web] searxng_url` rather than a constant. The field
//! is read through the capability-checked accessor, so it is honoured only while
//! a `UserSupplied` provider is selected.

use async_trait::async_trait;
use http::Method;
use serde_json::Value;

use super::{MOZILLA_UA, ProviderOutput, SearchProvider, SearchResult};
use crate::rest::{self, Call};

pub(crate) struct SearxngProvider {
    pub url: Option<String>,
}

/// The instance's own page size; the tool's token budget trims the list later.
const MAX_RESULTS: u8 = 10;

const NAME: &str = "SearXNG";

#[async_trait]
impl SearchProvider for SearxngProvider {
    fn name(&self) -> &'static str {
        NAME
    }

    fn clone_box(&self) -> Box<dyn SearchProvider> {
        Box::new(Self {
            url: self.url.clone(),
        })
    }

    async fn search(
        &self,
        client: &crate::http::WebHttp,
        query: &str,
    ) -> Result<ProviderOutput, String> {
        let base = self
            .url
            .as_deref()
            .map(str::trim)
            .filter(|base| !base.is_empty())
            .ok_or_else(|| {
                format!(
                    "{NAME} is selected as the search provider but no endpoint is configured. \
                     Enter it in Settings → Web Search (a JSON endpoint, e.g. \
                     \"http://localhost:8080/search\")."
                )
            })?;
        let json = request(base, query).send(client, NAME).await?.json(NAME)?;
        Ok(ProviderOutput::Results(parse(&json)))
    }
}

/// The exact request SearXNG expects. Pure, so the query encoding and the
/// JSON-format opt-in are testable without a network.
fn request(base: &str, query: &str) -> Call {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::USER_AGENT,
        http::HeaderValue::from_static(MOZILLA_UA),
    );
    Call {
        method: Method::GET,
        url: crate::http::with_query(
            base,
            &[
                ("q", query),
                // Without this the instance answers HTML, which the JSON
                // decode would reject with a confusing parse error.
                ("format", "json"),
                ("categories", "general"),
                ("pageno", "1"),
            ],
        ),
        headers,
        body: Value::Null,
    }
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
    fn the_request_asks_for_json_from_the_user_supplied_endpoint() {
        let call = request("http://localhost:8080/search", "rust async");
        assert_eq!(call.method, Method::GET);
        assert!(
            call.url.starts_with("http://localhost:8080/search?"),
            "the configured endpoint is the base, not a constant: {}",
            call.url
        );
        for expected in [
            "q=rust+async",
            "format=json",
            "categories=general",
            "pageno=1",
        ] {
            assert!(
                call.url.contains(expected),
                "missing {expected} in {}",
                call.url
            );
        }
    }

    #[test]
    fn parse_maps_title_url_and_content() {
        let json = serde_json::json!({
            "results": [
                {
                    "title": "ShellCheck",
                    "url": "https://github.com/koalaman/shellcheck",
                    "content": "Static analysis tool for shell scripts"
                },
                { "title": "dropped", "content": "no url" }
            ]
        });
        let hits = parse(&json);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "ShellCheck");
        assert_eq!(hits[0].snippet, "Static analysis tool for shell scripts");
    }

    #[test]
    fn parse_tolerates_a_missing_results_block() {
        assert!(parse(&serde_json::json!({})).is_empty());
    }
}
