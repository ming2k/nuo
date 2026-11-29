use serde_json::Value;
use std::sync::RwLock;

use async_trait::async_trait;
use nuo_protocol::{SharedWebConfig, WebRuntimeConfig};
use nuo_tool::Tool;

use nuo_tool::{BuiltinTool, ToolSchema};
use serde::Deserialize;

use crate::snapshot::{WebSnapshotResult, take_snapshot};

pub const WEB_READER_MAX_TOKENS: usize = 4_000;

#[derive(ToolSchema, Deserialize)]
struct WebReaderArgs {
    #[tool(desc = "HTTP/HTTPS URL to fetch")]
    url: String,
    #[tool(desc = "Return raw content without HTML-to-Markdown conversion (default false)")]
    raw: Option<bool>,
}

struct CachedReader {
    revision: u64,
    api: std::sync::Arc<crate::http::WebHttp>,
    guarded: std::sync::Arc<crate::http::GuardedWebHttp>,
    provider: Box<dyn crate::reader::ReaderProvider>,
}

/// Read a web page URL and extract its clean Markdown content via the configured Reader.
pub struct WebReaderTool {
    config: SharedWebConfig,
    cached: RwLock<Option<CachedReader>>,
}

impl WebReaderTool {
    pub fn new() -> Self {
        Self::with_config(WebRuntimeConfig::default())
    }
    pub fn with_config(config: WebRuntimeConfig) -> Self {
        Self::with_shared_config(SharedWebConfig::new(config))
    }
    pub fn with_shared_config(config: SharedWebConfig) -> Self {
        Self {
            config,
            cached: RwLock::new(None),
        }
    }

    pub fn client(&self) -> std::sync::Arc<crate::http::WebHttp> {
        let (revision, snapshot) = self.config.snapshot();
        self.cached_for(revision, &snapshot).api.clone()
    }

    pub fn guarded_client(&self) -> std::sync::Arc<crate::http::GuardedWebHttp> {
        let (revision, snapshot) = self.config.snapshot();
        self.cached_for(revision, &snapshot).guarded.clone()
    }

    /// The reader selected by the same snapshot that resolved the HTTP clients.
    ///
    /// Returning a snapshot-owned handle (instead of reading the shared config
    /// again at call time) keeps one operation on one revision: a hot update
    /// cannot pair a reader built at revision N+1 with clients built at N.
    pub(crate) fn reader(&self) -> (std::sync::Arc<crate::http::WebHttp>, ReaderHandle) {
        let (revision, snapshot) = self.config.snapshot();
        let cached = self.cached_for(revision, &snapshot);
        (
            cached.api.clone(),
            ReaderHandle {
                provider: cached.provider,
            },
        )
    }

    fn cached_for(&self, revision: u64, snapshot: &WebRuntimeConfig) -> CachedReader {
        {
            let guard = self
                .cached
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(cached) = guard.as_ref()
                && cached.revision == revision
            {
                return CachedReader {
                    revision,
                    api: cached.api.clone(),
                    guarded: cached.guarded.clone(),
                    provider: cached.provider.clone(),
                };
            }
        }
        let api = std::sync::Arc::new(crate::http::WebHttp::new(&snapshot.behavior));
        let guarded = std::sync::Arc::new(crate::http::GuardedWebHttp::new(&snapshot.behavior));
        let provider = crate::reader::build_reader(snapshot);
        *self
            .cached
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(CachedReader {
            revision,
            api: api.clone(),
            guarded: guarded.clone(),
            provider: provider.clone(),
        });
        CachedReader {
            revision,
            api,
            guarded,
            provider,
        }
    }

    pub async fn snapshot(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<WebSnapshotResult, String> {
        let (revision, snapshot) = self.config.snapshot();
        let client = self.cached_for(revision, &snapshot).guarded;
        take_snapshot(&client, url, etag, last_modified).await
    }
}

/// A reader handle paired with the revision that built it.
pub(crate) struct ReaderHandle {
    provider: Box<dyn crate::reader::ReaderProvider>,
}

impl ReaderHandle {
    pub(crate) fn name(&self) -> &'static str {
        self.provider.name()
    }

    pub(crate) fn supports_raw(&self) -> bool {
        self.provider.supports_raw()
    }

    pub(crate) async fn read(
        &self,
        client: &crate::http::WebHttp,
        url: &str,
        raw: bool,
    ) -> Result<crate::reader::ReaderOutput, String> {
        self.provider.read(client, url, raw).await
    }
}

impl Default for WebReaderTool {
    fn default() -> Self {
        Self::new()
    }
}

fn extract_page_title(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(h1) = trimmed.strip_prefix("# ") {
            let title = h1.trim().trim_start_matches('#').trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    let html_title = crate::html::extract_html_title(content);
    if !html_title.is_empty() {
        return Some(html_title);
    }
    None
}

#[async_trait]
impl Tool for WebReaderTool {
    fn name(&self) -> &str {
        BuiltinTool::ReadUrl.as_str()
    }
    fn aliases(&self) -> &'static [&'static str] {
        BuiltinTool::ReadUrl.aliases()
    }
    fn is_available(&self) -> bool {
        crate::readiness::reader_ready(&self.config.get())
    }
    fn description(&self) -> &str {
        "Fetch a URL and return its content as Markdown."
    }
    fn timeout(&self) -> Option<std::time::Duration> {
        Some(crate::tool_timeout(&self.config.get().behavior))
    }

    fn parameters_schema(&self) -> serde_json::Value {
        WebReaderArgs::parameters_schema()
    }
    async fn execute(
        &self,
        _ctx: &nuo_tool::ToolContext,
        arguments: Value,
    ) -> Result<nuo_tool::ToolOutput, nuo_tool::ToolError> {
        let args: WebReaderArgs = serde_json::from_value(arguments)
            .map_err(|e| nuo_tool::ToolError::invalid_args(self.name(), e.to_string()))?;
        let url = &args.url;
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(nuo_tool::ToolError::invalid_args(
                self.name(),
                "URL must start with http:// or https://",
            ));
        }
        crate::ssrf::assert_public_url(url).await?;
        let raw = args.raw.unwrap_or(false);
        let (client, reader) = self.reader();
        if raw && !reader.supports_raw() {
            return Err(nuo_tool::ToolError::invalid_args(
                self.name(),
                format!(
                    "the configured reader (`{}`) cannot return the site's own markup; \
                     `raw` is unsupported. Drop `raw` or select a reader that offers it.",
                    reader.name()
                ),
            ));
        }
        let reader_name = reader.name();
        let output = reader.read(&client, url, raw).await?;
        let body = output.text;
        let domain = crate::ssrf::extract_host(url).unwrap_or_else(|| "web".to_string());
        let title = extract_page_title(&body);
        // `tokens` reports the page's real size so the model knows how much it is
        // *not* seeing; `markdown` is the bounded window. Truncating to the whole
        // budget (not a fraction of it) is what makes the reported ceiling and the
        // delivered text the same number.
        let tokens = nuo_tool::tokenizer::count_tokens(&body);
        let (markdown, truncated) = if tokens > WEB_READER_MAX_TOKENS {
            let (keep, _kept) =
                nuo_tool::tokenizer::truncate_to_tokens(&body, WEB_READER_MAX_TOKENS);
            (keep.to_string(), true)
        } else {
            (body, false)
        };

        Ok(nuo_tool::ToolOutput::WebArticle {
            url: url.to_string(),
            title,
            domain,
            markdown,
            reader: reader_name.to_string(),
            tokens,
            truncated,
        })
    }
}
