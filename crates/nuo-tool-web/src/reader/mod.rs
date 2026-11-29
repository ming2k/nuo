//! Pluggable page-content backends ("readers") for `read_url` — the depth
//! half of the two-stage research pipeline (websearch = breadth, read_url =
//! depth).
//!
//! A reader turns one URL into clean page text. The module mirrors
//! [`crate::search`]: one vendor per file, one `ReaderProvider` trait, and one
//! `build_reader` factory that maps the configured `[web]` reader axis onto
//! exactly the typed backend the user selected. Adding a vendor is one new
//! module plus one match arm; the tool layer never changes.
//!
//! SSRF note: readers receive only URLs that already passed
//! [`crate::ssrf::assert_public_url`]. Every hosted reader forwards the URL to a
//! third party, so it must never be pointed at private addresses — the
//! pre-check in `read_url` enforces this before any reader runs.
use nuo_protocol::WebRuntimeConfig;

pub mod deepseek;
pub mod firecrawl;
pub mod jina;

/// What a reader produced for one URL.
pub(crate) struct ReaderOutput {
    /// Clean text, ready for the model. For non-HTML content or `raw=true`
    /// this is the body verbatim.
    pub text: String,
}

/// The vendor plugin contract: one URL in, clean page text out.
///
/// Implementations own their wire shape (endpoint, auth header, request body,
/// response field names). The tool layer owns argument parsing, SSRF
/// pre-flight, and the token budget, so a backend never formats for the model
/// and never decides how big a page may be.
#[async_trait::async_trait]
pub(crate) trait ReaderProvider: Send + Sync {
    /// Human-readable label included in the result header, e.g. `"jina"`.
    fn name(&self) -> &'static str;

    /// Fetch `url` and return its extracted text. Errors are surfaced
    /// verbatim to the model/user.
    ///
    /// `raw` asks for the site's own markup instead of the extracted text. A
    /// backend that cannot deliver it must say so via [`Self::supports_raw`]
    /// rather than silently returning the extracted form, which would hand the
    /// model a document labelled differently from what it asked for.
    async fn read(
        &self,
        client: &crate::http::WebHttp,
        url: &str,
        raw: bool,
    ) -> Result<ReaderOutput, String>;

    /// Whether `raw` changes what this backend returns. Defaults to `false`:
    /// most hosted scrapers always answer with extracted text.
    fn supports_raw(&self) -> bool {
        false
    }

    /// Duplicate the provider. Readers are tiny config-carrying structs
    /// (connection state lives in the shared HTTP handle), so the tool's
    /// revision-keyed cache can hand each call a consistent snapshot while a
    /// config reload swaps the cache.
    fn clone_box(&self) -> Box<dyn ReaderProvider>;
}

impl Clone for Box<dyn ReaderProvider> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

#[derive(Clone)]
struct DisabledReader;

#[async_trait::async_trait]
impl ReaderProvider for DisabledReader {
    fn name(&self) -> &'static str {
        "disabled"
    }

    async fn read(
        &self,
        _client: &crate::http::WebHttp,
        _url: &str,
        _raw: bool,
    ) -> Result<ReaderOutput, String> {
        Err("web reader is disabled in configuration".to_string())
    }

    fn clone_box(&self) -> Box<dyn ReaderProvider> {
        Box::new(self.clone())
    }
}

/// Construct exactly the typed backend selected in the resolved snapshot.
/// There is deliberately no unknown-provider or fallback branch.
pub(crate) fn build_reader(cfg: &WebRuntimeConfig) -> Box<dyn ReaderProvider> {
    let api_key = cfg
        .reader_credential
        .as_ref()
        .map(|key| key.expose_secret().to_string());
    match cfg.behavior.reader {
        nuo_protocol::WebReaderProvider::Disabled => Box::new(DisabledReader),
        nuo_protocol::WebReaderProvider::Jina => Box::new(jina::JinaReader { api_key }),
        nuo_protocol::WebReaderProvider::Firecrawl => {
            Box::new(firecrawl::FirecrawlReader { api_key })
        }
        nuo_protocol::WebReaderProvider::Deepseek => {
            Box::new(deepseek::DeepseekFetchReader { api_key })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reader field is an enum now: an unknown name fails at parse time,
    /// so `build_reader` can never receive one.
    fn runtime_from_toml(text: &str) -> WebRuntimeConfig {
        let behavior: nuo_protocol::WebConfig = toml::from_str(text).expect("reader field parses");
        WebRuntimeConfig {
            behavior,
            search_credential: None,
            reader_credential: None,
        }
    }

    #[test]
    fn an_unknown_reader_name_is_rejected_at_parse_time() {
        let error = toml::from_str::<nuo_protocol::WebConfig>("reader = \"totally-bogus\"")
            .expect_err("unknown reader names must not parse");
        assert!(
            error.to_string().contains("unsupported web reader"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn build_reader_disables_when_configured() {
        assert_eq!(
            build_reader(&runtime_from_toml("reader = \"disabled\"")).name(),
            "disabled"
        );
    }

    #[test]
    fn build_reader_selects_every_advertised_vendor_by_name() {
        assert_eq!(
            build_reader(&runtime_from_toml("reader = \"jina\"")).name(),
            "jina"
        );
        assert_eq!(
            build_reader(&runtime_from_toml("reader = \"firecrawl\"")).name(),
            "firecrawl"
        );
        assert_eq!(
            build_reader(&runtime_from_toml("reader = \"deepseek\"")).name(),
            "deepseek"
        );
    }
}
