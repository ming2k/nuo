//! Pluggable web-search backends.
//!
//! Each backend implements the [`SearchProvider`] trait and lives in its own
//! module (`exa`, `parallel`, `duckduckgo`, `searxng`, `tavily`, `bocha`,
//! `serper`, `brave`, `deepseek`). The tool layer ([`crate::WebSearchTool`]) is
//! a thin shell that delegates to the one provider selected in `[web]` via the
//! [`build_provider`] factory. Adding a new backend is one new module plus one
//! match arm in `build_provider`; the tool and the other backends never change.
//!
//! Two shapes coexist on purpose. Backends whose response is structured JSON
//! parse it into [`SearchResult`] so the tool layer can budget entries
//! individually. Backends that answer with a pre-rendered, model-optimized text
//! blob (Exa, Parallel) return [`ProviderOutput::Blob`] and let the same budget
//! apply. The crate-level `rest` module owns the JSON-over-HTTP plumbing every
//! backend shares, and `mcp` owns the `tools/call` dialect the hosted MCP
//! backends share; each vendor's field mapping stays next to its own endpoint.
//!
//! Default backend is the hosted Exa MCP endpoint (`mcp.exa.ai`), used
//! keylessly and anonymously — mirroring the approach taken by other coding
//! agents. Be aware that with the default, search queries are sent to a
//! third-party service; select a different `provider` (e.g. self-hosted
//! `searxng`) in Settings → Web Search, or set it in `agent.toml`'s `[web]`
//! table, if that matters.
use async_trait::async_trait;
use nuo_protocol::{WebRuntimeConfig, WebSearchProvider};

pub mod bocha;
pub mod brave;
pub mod deepseek;
pub mod duckduckgo;
pub mod exa;
pub mod mcp;
pub mod parallel;
pub mod searxng;
pub mod serper;
pub mod tavily;

/// A single search hit. Backends that return structured results (DDG, SearXNG,
/// Tavily, Bocha) parse their responses into this; backends that return a
/// pre-rendered text blob (Exa, Parallel) return it as [`ProviderOutput::Blob`]
/// for the tool layer to budget.
#[derive(Debug, Clone)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

/// What a backend produced for one query.
///
/// The tool layer owns the token budget for both shapes: structured results are
/// budgeted hit-by-hit with titles and URLs never truncated, and a blob is split
/// into hits first so it gets the same treatment. Backends never pre-format for
/// the model, and they never decide how much of an answer fits.
pub enum ProviderOutput {
    /// Parsed, structured hits — preferred: the tool layer can budget each
    /// entry individually and keep every URL it can afford.
    Results(Vec<SearchResult>),
    /// A pre-rendered, model-optimized text blob from the backend (Exa,
    /// Parallel). Split into hits, then budgeted like the structured shape.
    Blob(String),
}

/// The plugin contract. A backend turns a query into either structured hits or a
/// pre-rendered blob; the tool layer owns formatting and budgets.
///
/// An implementation owns its wire shape (endpoint, auth header, request body,
/// response field names) and its parsing. It does not own the client: the tool
/// builds one [`crate::http::WebHttp`] per configuration revision and passes it
/// in, so every backend in a call shares one connection pool and one timeout.
#[async_trait]
pub trait SearchProvider: Send + Sync {
    /// Human-readable label included in the result header, e.g. `"Exa"`.
    fn name(&self) -> &'static str;
    /// Run the search, or return an error describing what went wrong
    /// (surfaced verbatim to the model/user).
    async fn search(
        &self,
        client: &crate::http::WebHttp,
        query: &str,
    ) -> Result<ProviderOutput, String>;
    /// Duplicate the provider. Providers are tiny config-carrying structs
    /// (connection state lives in the shared HTTP handle), so the web
    /// tool's revision-keyed chain cache can hand each call a consistent
    /// chain snapshot even while a config reload swaps the cache.
    fn clone_box(&self) -> Box<dyn SearchProvider>;
}

#[derive(Clone)]
struct DisabledSearchProvider;

#[async_trait]
impl SearchProvider for DisabledSearchProvider {
    fn name(&self) -> &'static str {
        "disabled"
    }
    async fn search(
        &self,
        _client: &crate::http::WebHttp,
        _query: &str,
    ) -> Result<ProviderOutput, String> {
        Err("websearch is disabled in configuration".to_string())
    }
    fn clone_box(&self) -> Box<dyn SearchProvider> {
        Box::new(self.clone())
    }
}

/// Construct exactly the typed backend selected in the resolved snapshot.
/// There is deliberately no unknown-provider or fallback branch.
pub fn build_provider(cfg: &WebRuntimeConfig) -> Box<dyn SearchProvider> {
    let api_key = cfg
        .search_credential
        .as_ref()
        .map(|key| key.expose_secret().to_string());
    match cfg.behavior.provider {
        WebSearchProvider::Disabled => Box::new(DisabledSearchProvider),
        WebSearchProvider::Exa => Box::new(exa::ExaProvider { api_key }),
        WebSearchProvider::Parallel => Box::new(parallel::ParallelProvider { api_key }),
        WebSearchProvider::DuckDuckGo => Box::new(duckduckgo::DdgProvider),
        WebSearchProvider::Searxng => Box::new(searxng::SearxngProvider {
            // Read through the capability-checked accessor so the field is
            // only honoured for a provider that actually declares a
            // user-supplied endpoint.
            url: cfg.behavior.search_endpoint().map(str::to_string),
        }),
        WebSearchProvider::Tavily => Box::new(tavily::TavilyProvider { api_key }),
        WebSearchProvider::Bocha => Box::new(bocha::BochaProvider { api_key }),
        WebSearchProvider::Serper => Box::new(serper::SerperProvider { api_key }),
        WebSearchProvider::Brave => Box::new(brave::BraveProvider { api_key }),
        WebSearchProvider::Deepseek => Box::new(deepseek::DeepseekSearchProvider { api_key }),
    }
}

/// A realistic browser User-Agent, shared by the scraping-style backends.
///
/// One definition for the whole crate: [`crate::client::MOZILLA_UA`].
pub(super) use crate::client::MOZILLA_UA;

/// Build one hit, rejecting entries without a usable URL or title.
///
/// A hit without a URL is not a candidate the model can open, so it is dropped
/// rather than shown as a dead entry the model will try to `read_url` and fail
/// on. Every structured backend funnels its parsed entries through here, so the
/// rule cannot differ per vendor.
pub(super) fn hit(title: &str, url: &str, snippet: &str) -> Option<SearchResult> {
    let url = url.trim();
    let title = title.trim();
    if title.is_empty() || !url.starts_with("http") {
        return None;
    }
    Some(SearchResult {
        title: title.to_string(),
        url: url.to_string(),
        snippet: snippet.trim().to_string(),
    })
}

/// Render structured results under a token budget.
///
/// **Titles and URLs are never truncated** — they are the model's candidate
/// list; losing the tail of the list is strictly worse than a shorter
/// snippet. Snippets are budgeted individually: when the remaining budget is
/// exhausted, later entries degrade to title+URL only, and if even that does
/// not fit, the list is cut with an explicit notice naming the number of
/// dropped hits (so the model knows to narrow the query).
///
/// This replaces the old behaviour where a pre-formatted list was simply
/// chopped at 4 000 tokens — which could cut mid-entry and swallow the URLs
/// of every result after the cut.
pub(crate) fn results_to_hits(results: Vec<SearchResult>) -> (Vec<nuo_tool::WebSearchHit>, bool) {
    let hits = results
        .into_iter()
        .map(|r| {
            let domain = crate::ssrf::extract_host(&r.url).unwrap_or_else(|| "web".to_string());
            nuo_tool::WebSearchHit {
                title: r.title,
                url: r.url,
                domain,
                snippet: r.snippet,
            }
        })
        .collect();
    budget_web_hits(hits)
}

pub(crate) fn blob_to_hits(
    query: &str,
    provider: &str,
    text: &str,
) -> (Vec<nuo_tool::WebSearchHit>, bool) {
    let mut hits = Vec::new();
    for block in text.split("\n\n") {
        let trimmed = block.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(pos) = trimmed.find("http://").or_else(|| trimmed.find("https://")) {
            let rest = &trimmed[pos..];
            let url_end = rest
                .find([' ', '\n', '\t', ')', '"', ']'])
                .unwrap_or(rest.len());
            let url = rest[..url_end]
                .trim_end_matches(['.', ',', ';'])
                .to_string();
            let domain = crate::ssrf::extract_host(&url).unwrap_or_else(|| "web".to_string());
            let before = trimmed[..pos].trim();
            let title = if before.is_empty() {
                format!("{query} hit")
            } else {
                before
                    .lines()
                    .last()
                    .unwrap_or(before)
                    .trim_start_matches([
                        '*', '#', '-', '1', '2', '3', '4', '5', '6', '7', '8', '9', '.', ' ',
                    ])
                    .trim()
                    .to_string()
            };
            let snippet = rest[url_end..].trim().to_string();
            hits.push(nuo_tool::WebSearchHit {
                title: if title.is_empty() { url.clone() } else { title },
                url,
                domain,
                snippet: if snippet.is_empty() {
                    trimmed.to_string()
                } else {
                    snippet
                },
            });
        }
    }
    if hits.is_empty() {
        hits.push(nuo_tool::WebSearchHit {
            title: format!("Search results for '{query}'"),
            url: String::new(),
            domain: provider.to_lowercase(),
            snippet: text.to_string(),
        });
    }
    budget_web_hits(hits)
}

pub(crate) fn budget_web_hits(
    hits: Vec<nuo_tool::WebSearchHit>,
) -> (Vec<nuo_tool::WebSearchHit>, bool) {
    let mut out = Vec::with_capacity(hits.len());
    let mut remaining = MAX_RESULT_TOKENS;
    let mut truncated = false;
    for hit in hits {
        // The always-kept line: title + URL, never truncated. They are the
        // model's candidate list, and a URL cut in half is a dead link.
        let head = format!("{}\n{}", hit.title, hit.url);
        let head_tokens = nuo_tool::tokenizer::count_tokens(&head);
        if head_tokens + OMITTED_MARKER_TOKENS >= remaining {
            // Not even title+URL fits. Drop this and every later entry, and say
            // so: a silent short list reads as "only this many results exist".
            truncated = true;
            break;
        }
        remaining -= head_tokens;
        let snippet_tokens = nuo_tool::tokenizer::count_tokens(&hit.snippet);
        let snippet = if snippet_tokens <= remaining {
            remaining -= snippet_tokens;
            hit.snippet
        } else if remaining > OMITTED_MARKER_TOKENS {
            // Truncate the snippet into what is left rather than dropping it:
            // a cut excerpt still carries the sentence that made this hit
            // relevant, and for a blob backend the snippet *is* the payload.
            let budget = remaining - OMITTED_MARKER_TOKENS;
            let (keep, kept) = nuo_tool::tokenizer::truncate_to_tokens(&hit.snippet, budget);
            remaining = remaining.saturating_sub(kept);
            truncated = true;
            keep.to_string()
        } else {
            remaining = remaining.saturating_sub(OMITTED_MARKER_TOKENS);
            truncated = true;
            "[snippet omitted: result budget exhausted]".to_string()
        };
        out.push(nuo_tool::WebSearchHit {
            title: hit.title,
            url: hit.url,
            domain: hit.domain,
            snippet,
        });
    }
    (out, truncated)
}

/// Token cost reserved for an omission marker, so a marker never pushes the
/// total past [`MAX_RESULT_TOKENS`].
const OMITTED_MARKER_TOKENS: usize = 12;

/// Token budget for one `websearch` result, shared by the structured-hit
/// budgets (`results_to_hits` / `blob_to_hits`).
pub(super) const MAX_RESULT_TOKENS: usize = 4_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_keeps_every_url_it_can_afford_and_reports_truncation() {
        // 30 hits with long snippets: the budget cannot hold them all, so every
        // title+URL that fits must survive (they are the candidate list), and
        // the overflow must be reported rather than silently shortened.
        let hits: Vec<nuo_tool::WebSearchHit> = (0..30)
            .map(|i| nuo_tool::WebSearchHit {
                title: format!("Result number {i} with a title"),
                url: format!("https://example.com/page/{i}"),
                domain: "example.com".to_string(),
                snippet: "filler snippet. ".repeat(60),
            })
            .collect();
        let (out, truncated) = budget_web_hits(hits);
        assert!(truncated, "the budget must report that it engaged");
        assert!(!out.is_empty(), "early hits are never dropped");
        assert!(out[0].url.contains("/page/0"));
        assert!(out[1].url.contains("/page/1"));
        // Every surviving hit keeps a whole URL: a URL cut in half is a dead
        // link, so the budget must never mangle one.
        for hit in &out {
            assert!(
                hit.url.starts_with("https://example.com/page/")
                    && hit
                        .url
                        .rsplit('/')
                        .next()
                        .is_some_and(|n| { n.parse::<usize>().is_ok() }),
                "a surviving hit must keep a whole URL, got {:?}",
                hit.url
            );
        }
        // The last surviving snippet is the one that paid for the next head, so
        // at least one snippet must have been shortened or dropped.
        let shortened = out
            .iter()
            .any(|hit| hit.snippet != "filler snippet. ".repeat(60));
        assert!(
            shortened,
            "the budget must have shortened a snippet to fit the later heads"
        );
        // Total stays inside the budget.
        let total = out
            .iter()
            .map(|hit| {
                nuo_tool::tokenizer::count_tokens(&hit.title)
                    + nuo_tool::tokenizer::count_tokens(&hit.url)
                    + nuo_tool::tokenizer::count_tokens(&hit.snippet)
            })
            .sum::<usize>();
        assert!(
            total <= MAX_RESULT_TOKENS,
            "total tokens = {total} exceeds {MAX_RESULT_TOKENS}"
        );
    }

    #[test]
    fn budget_keeps_a_small_result_set_whole() {
        let hits: Vec<nuo_tool::WebSearchHit> = (0..3)
            .map(|i| nuo_tool::WebSearchHit {
                title: format!("T{i}"),
                url: format!("https://e.com/{i}"),
                domain: "e.com".to_string(),
                snippet: format!("snippet {i}"),
            })
            .collect();
        let (out, truncated) = budget_web_hits(hits);
        assert!(!truncated);
        assert_eq!(out.len(), 3);
        assert_eq!(out[2].snippet, "snippet 2");
    }

    #[test]
    fn an_unknown_provider_name_is_rejected_at_parse_time() {
        let error = toml::from_str::<nuo_protocol::WebConfig>("provider = \"totally-bogus\"")
            .expect_err("unknown providers must not parse");
        assert!(
            error
                .to_string()
                .contains("unsupported web search provider"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn the_default_provider_is_exa() {
        let cfg = nuo_protocol::WebRuntimeConfig::default();
        assert_eq!(build_provider(&cfg).name(), "Exa");
    }
}
