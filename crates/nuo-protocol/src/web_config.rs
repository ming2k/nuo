//! Canonical configuration contract for the two web-tool axes.
//!
//! Search and reader are deliberately finite provider selections, not user-created
//! connection instances. Persisted behavior contains no credentials; the runtime
//! receives a resolved snapshot with at most one credential per axis.

use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::secret::SecretString;

pub const EXA_SEARCH_ENDPOINT: &str = "https://mcp.exa.ai/mcp";
/// Parallel's current hosted MCP endpoint. `search.parallel.ai/mcp` is the
/// documented *legacy* URL and the vendor states the new server ignores its old
/// query parameters, so a fresh integration belongs on this one.
pub const PARALLEL_SEARCH_ENDPOINT: &str = "https://mcp.parallel.ai/mcp";
pub const DUCKDUCKGO_LITE_ENDPOINT: &str = "https://lite.duckduckgo.com/lite/";
pub const DUCKDUCKGO_HTML_ENDPOINT: &str = "https://html.duckduckgo.com/html/";
pub const TAVILY_SEARCH_ENDPOINT: &str = "https://api.tavily.com/search";
pub const BOCHA_SEARCH_ENDPOINT: &str = "https://api.bochaai.com/v1/web-search";
pub const SERPER_SEARCH_ENDPOINT: &str = "https://google.serper.dev/search";
pub const BRAVE_SEARCH_ENDPOINT: &str = "https://api.search.brave.com/res/v1/web/search";
pub const DEEPSEEK_SEARCH_ENDPOINT: &str = "https://api.deepseek.com/v1/tools/search";
pub const DEEPSEEK_FETCH_ENDPOINT: &str = "https://api.deepseek.com/v1/tools/fetch";
pub const JINA_READER_ENDPOINT: &str = "https://r.jina.ai/";
pub const FIRECRAWL_SCRAPE_ENDPOINT: &str = "https://api.firecrawl.dev/v2/scrape";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WebProviderAxis {
    Search,
    Reader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WebCredentialRequirement {
    None,
    Optional,
    Required,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WebCredentialStatus {
    NotRequired,
    Environment,
    Stored,
    OptionalMissing,
    RequiredMissing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WebEndpointRequirement {
    Fixed,
    UserSupplied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebProviderCapability {
    pub axis: WebProviderAxis,
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub credential: WebCredentialRequirement,
    pub endpoint: WebEndpointRequirement,
    pub default_endpoint: Option<String>,
    pub default_env_var: Option<String>,
}

macro_rules! provider_enum {
    ($name:ident { $($variant:ident => $id:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const fn id(self) -> &'static str {
                match self { $(Self::$variant => $id),+ }
            }
            pub const fn as_str(&self) -> &'static str { (*self).id() }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(self.id()) }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where S: Serializer { serializer.serialize_str(self.id()) }
        }
    };
}

provider_enum!(WebSearchProvider {
    Disabled => "disabled",
    Exa => "exa",
    Parallel => "parallel",
    DuckDuckGo => "duckduckgo",
    Searxng => "searxng",
    Tavily => "tavily",
    Bocha => "bocha",
    Serper => "serper",
    Brave => "brave",
    Deepseek => "deepseek",
});

impl FromStr for WebSearchProvider {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "disabled" => Ok(Self::Disabled),
            "exa" => Ok(Self::Exa),
            "parallel" => Ok(Self::Parallel),
            "duckduckgo" => Ok(Self::DuckDuckGo),
            "searxng" => Ok(Self::Searxng),
            "tavily" => Ok(Self::Tavily),
            "bocha" => Ok(Self::Bocha),
            "serper" => Ok(Self::Serper),
            "brave" => Ok(Self::Brave),
            "deepseek" => Ok(Self::Deepseek),
            other => Err(format!("unsupported web search provider `{other}`")),
        }
    }
}

impl WebSearchProvider {
    /// Parse canonical IDs plus historical config/connection spellings.
    /// Runtime serde and wire requests intentionally use strict `FromStr`.
    pub fn parse_legacy(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" => Ok(Self::Disabled),
            "exa-default" => Ok(Self::Exa),
            "parallel-default" => Ok(Self::Parallel),
            "ddg" | "duckduckgo-default" => Ok(Self::DuckDuckGo),
            "searxng-default" => Ok(Self::Searxng),
            "tavily-default" => Ok(Self::Tavily),
            "bocha-default" => Ok(Self::Bocha),
            "serper-default" | "google-serper" => Ok(Self::Serper),
            "brave-search" | "brave-default" => Ok(Self::Brave),
            "deepseek-search" | "deepseek-default" => Ok(Self::Deepseek),
            _ => value.parse(),
        }
    }
}

impl<'de> Deserialize<'de> for WebSearchProvider {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

provider_enum!(WebReaderProvider {
    Disabled => "disabled",
    Jina => "jina",
    Firecrawl => "firecrawl",
    Deepseek => "deepseek",
});

impl FromStr for WebReaderProvider {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "disabled" => Ok(Self::Disabled),
            "jina" => Ok(Self::Jina),
            "firecrawl" => Ok(Self::Firecrawl),
            "deepseek" => Ok(Self::Deepseek),
            other => Err(format!("unsupported web reader provider `{other}`")),
        }
    }
}

impl WebReaderProvider {
    /// Parse canonical IDs plus historical config/connection spellings.
    /// `builtin` was once advertised by a UI but never existed at runtime.
    pub fn parse_legacy(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" | "builtin" => Ok(Self::Disabled),
            "jina-default" | "jina-reader" => Ok(Self::Jina),
            "firecrawl-scrape" | "firecrawl-default" => Ok(Self::Firecrawl),
            "deepseek-fetch" | "deepseek-default" => Ok(Self::Deepseek),
            _ => value.parse(),
        }
    }
}

impl<'de> Deserialize<'de> for WebReaderProvider {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

impl WebSearchProvider {
    pub fn capability(self) -> Option<WebProviderCapability> {
        let (display_name, description, credential, endpoint, default_endpoint, env) = match self {
            Self::Disabled => return None,
            Self::Exa => (
                "Exa",
                "Hosted semantic search",
                WebCredentialRequirement::Optional,
                WebEndpointRequirement::Fixed,
                Some(EXA_SEARCH_ENDPOINT),
                Some("EXA_API_KEY"),
            ),
            Self::Parallel => (
                "Parallel",
                "Hosted agent search",
                WebCredentialRequirement::Optional,
                WebEndpointRequirement::Fixed,
                Some(PARALLEL_SEARCH_ENDPOINT),
                Some("PARALLEL_API_KEY"),
            ),
            Self::DuckDuckGo => (
                "DuckDuckGo",
                "Keyless HTML search",
                WebCredentialRequirement::None,
                WebEndpointRequirement::Fixed,
                Some(DUCKDUCKGO_LITE_ENDPOINT),
                None,
            ),
            Self::Searxng => (
                "SearXNG",
                "Self-hosted privacy metasearch",
                WebCredentialRequirement::None,
                WebEndpointRequirement::UserSupplied,
                None,
                None,
            ),
            Self::Tavily => (
                "Tavily",
                "Hosted search for agents",
                WebCredentialRequirement::Required,
                WebEndpointRequirement::Fixed,
                Some(TAVILY_SEARCH_ENDPOINT),
                Some("TAVILY_API_KEY"),
            ),
            Self::Bocha => (
                "Bocha",
                "Hosted AI search",
                WebCredentialRequirement::Required,
                WebEndpointRequirement::Fixed,
                Some(BOCHA_SEARCH_ENDPOINT),
                Some("BOCHA_API_KEY"),
            ),
            Self::Serper => (
                "Serper",
                "Google SERP API",
                WebCredentialRequirement::Required,
                WebEndpointRequirement::Fixed,
                Some(SERPER_SEARCH_ENDPOINT),
                Some("SERPER_API_KEY"),
            ),
            Self::Brave => (
                "Brave Search",
                "Independent web index",
                WebCredentialRequirement::Required,
                WebEndpointRequirement::Fixed,
                Some(BRAVE_SEARCH_ENDPOINT),
                Some("BRAVE_SEARCH_API_KEY"),
            ),
            Self::Deepseek => (
                "DeepSeek Search",
                "DeepSeek web index with summaries",
                WebCredentialRequirement::Required,
                WebEndpointRequirement::Fixed,
                Some(DEEPSEEK_SEARCH_ENDPOINT),
                Some("DEEPSEEK_API_KEY"),
            ),
        };
        Some(WebProviderCapability {
            axis: WebProviderAxis::Search,
            id: self.id().into(),
            display_name: display_name.into(),
            description: description.into(),
            credential,
            endpoint,
            default_endpoint: default_endpoint.map(Into::into),
            default_env_var: env.map(Into::into),
        })
    }
}

impl WebReaderProvider {
    pub fn capability(self) -> Option<WebProviderCapability> {
        match self {
            Self::Disabled => None,
            Self::Jina => Some(WebProviderCapability {
                axis: WebProviderAxis::Reader,
                id: self.id().into(),
                display_name: "Jina Reader".into(),
                description: "Rendered page extraction to Markdown".into(),
                credential: WebCredentialRequirement::Optional,
                endpoint: WebEndpointRequirement::Fixed,
                default_endpoint: Some(JINA_READER_ENDPOINT.into()),
                default_env_var: Some("JINA_API_KEY".into()),
            }),
            Self::Firecrawl => Some(WebProviderCapability {
                axis: WebProviderAxis::Reader,
                id: self.id().into(),
                display_name: "Firecrawl".into(),
                description: "Hosted scrape with JavaScript rendering".into(),
                credential: WebCredentialRequirement::Required,
                endpoint: WebEndpointRequirement::Fixed,
                default_endpoint: Some(FIRECRAWL_SCRAPE_ENDPOINT.into()),
                default_env_var: Some("FIRECRAWL_API_KEY".into()),
            }),
            Self::Deepseek => Some(WebProviderCapability {
                axis: WebProviderAxis::Reader,
                id: self.id().into(),
                display_name: "DeepSeek Fetch".into(),
                description: "DeepSeek page fetch as Markdown".into(),
                credential: WebCredentialRequirement::Required,
                endpoint: WebEndpointRequirement::Fixed,
                default_endpoint: Some(DEEPSEEK_FETCH_ENDPOINT.into()),
                default_env_var: Some("DEEPSEEK_API_KEY".into()),
            }),
        }
    }
}

pub fn web_provider_capabilities() -> Vec<WebProviderCapability> {
    [
        WebSearchProvider::Exa,
        WebSearchProvider::Parallel,
        WebSearchProvider::DuckDuckGo,
        WebSearchProvider::Searxng,
        WebSearchProvider::Tavily,
        WebSearchProvider::Bocha,
        WebSearchProvider::Serper,
        WebSearchProvider::Brave,
        WebSearchProvider::Deepseek,
    ]
    .into_iter()
    .filter_map(WebSearchProvider::capability)
    .chain(
        [
            WebReaderProvider::Jina,
            WebReaderProvider::Firecrawl,
            WebReaderProvider::Deepseek,
        ]
        .into_iter()
        .filter_map(WebReaderProvider::capability),
    )
    .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebConfig {
    pub provider: WebSearchProvider,
    pub reader: WebReaderProvider,
    pub timeout_secs: u64,
    /// The endpoint of a search provider that requires a user-supplied base
    /// URL. Today SearXNG is the only such provider, so the field keeps its
    /// historical name (it is both the on-disk and the wire spelling); logic
    /// reads it through [`WebConfig::search_endpoint`] rather than by provider
    /// id, so a second self-hosted provider only has to declare
    /// [`WebEndpointRequirement::UserSupplied`] to be wired up.
    pub searxng_url: Option<String>,
}

impl WebConfig {
    /// The user-supplied search endpoint, when the selected provider declares
    /// one. `None` for providers with a fixed endpoint or when the field is
    /// blank — a whitespace-only value is "not configured", not "configured".
    pub fn search_endpoint(&self) -> Option<&str> {
        if self.provider.capability()?.endpoint != WebEndpointRequirement::UserSupplied {
            return None;
        }
        self.searxng_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            provider: WebSearchProvider::Exa,
            reader: WebReaderProvider::Disabled,
            timeout_secs: 20,
            searxng_url: None,
        }
    }
}

/// Backward compatibility alias for [`WebConfig`].
pub type WebSearchConfig = WebConfig;

#[derive(Clone, Default)]
pub struct WebRuntimeConfig {
    pub behavior: WebConfig,
    pub search_credential: Option<SecretString>,
    pub reader_credential: Option<SecretString>,
}

impl fmt::Debug for WebRuntimeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebRuntimeConfig")
            .field("behavior", &self.behavior)
            .field(
                "search_credential",
                &self.search_credential.as_ref().map(|_| "[redacted]"),
            )
            .field(
                "reader_credential",
                &self.reader_credential.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct SharedWebConfig(Arc<RwLock<VersionedWebConfig>>);

#[derive(Debug, Clone)]
struct VersionedWebConfig {
    revision: u64,
    config: WebRuntimeConfig,
}

impl SharedWebConfig {
    pub fn new(initial: WebRuntimeConfig) -> Self {
        Self(Arc::new(RwLock::new(VersionedWebConfig {
            revision: 0,
            config: initial,
        })))
    }

    pub fn replace(&self, config: WebRuntimeConfig) -> u64 {
        let mut state = self
            .0
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.revision = state.revision.saturating_add(1);
        state.config = config;
        state.revision
    }

    pub fn snapshot(&self) -> (u64, WebRuntimeConfig) {
        let state = self
            .0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (state.revision, state.config.clone())
    }

    pub fn revision(&self) -> u64 {
        self.snapshot().0
    }
    pub fn get(&self) -> WebRuntimeConfig {
        self.snapshot().1
    }
}

impl Default for SharedWebConfig {
    fn default() -> Self {
        Self::new(WebRuntimeConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_aliases_are_canonicalized() {
        assert_eq!(
            WebSearchProvider::parse_legacy("ddg").unwrap(),
            WebSearchProvider::DuckDuckGo
        );
        assert_eq!(
            WebReaderProvider::parse_legacy("builtin").unwrap(),
            WebReaderProvider::Disabled
        );
        assert!(toml::from_str::<WebConfig>("reader = 'builtin'").is_err());
    }

    #[test]
    fn the_search_endpoint_is_read_through_the_capability_not_the_provider_id() {
        // A fixed-endpoint provider ignores a leftover stored value: the field
        // belongs to the provider that declares it, not to `[web]` generally.
        let mut config = WebConfig {
            provider: WebSearchProvider::Exa,
            searxng_url: Some("http://localhost:8080/search".to_string()),
            ..WebConfig::default()
        };
        assert_eq!(config.search_endpoint(), None);

        config.provider = WebSearchProvider::Searxng;
        assert_eq!(
            config.search_endpoint(),
            Some("http://localhost:8080/search")
        );

        config.searxng_url = Some("   ".to_string());
        assert_eq!(config.search_endpoint(), None, "blank is not configured");
    }

    /// The field's historical name is the on-disk contract: an `agent.toml`
    /// written by an older build keeps loading, and only the selected provider
    /// that declares a user-supplied endpoint may read it.
    #[test]
    fn the_endpoint_field_keeps_its_on_disk_spelling() {
        let parsed: WebConfig =
            toml::from_str("provider = 'searxng'\nsearxng_url = 'http://a/search'")
                .expect("legacy key parses");
        assert_eq!(parsed.search_endpoint(), Some("http://a/search"));

        let ignored: WebConfig =
            toml::from_str("provider = 'exa'\nsearxng_url = 'http://a/search'")
                .expect("an unused endpoint still parses");
        assert_eq!(ignored.search_endpoint(), None);
    }

    #[test]
    fn only_implemented_reader_is_advertised() {
        let readers: Vec<_> = web_provider_capabilities()
            .into_iter()
            .filter(|capability| capability.axis == WebProviderAxis::Reader)
            .map(|capability| capability.id)
            .collect();
        assert_eq!(readers, ["jina", "firecrawl", "deepseek"]);
    }

    /// Every advertised provider is nameable on the wire and back: the dropdown
    /// builds its items from `id()`, and `FromStr` is what a saved config round
    /// trips through, so the two can never drift.
    #[test]
    fn every_advertised_capability_round_trips_through_its_id() {
        assert!(!web_provider_capabilities().is_empty());
        for capability in web_provider_capabilities() {
            match capability.axis {
                WebProviderAxis::Search => {
                    let parsed: WebSearchProvider =
                        capability.id.parse().expect("search id parses");
                    assert_eq!(parsed.id(), capability.id);
                    assert!(parsed.capability().is_some());
                }
                WebProviderAxis::Reader => {
                    let parsed: WebReaderProvider =
                        capability.id.parse().expect("reader id parses");
                    assert_eq!(parsed.id(), capability.id);
                    assert!(parsed.capability().is_some());
                }
            }
            assert!(
                !capability.display_name.trim().is_empty()
                    && !capability.description.trim().is_empty(),
                "{} must be presentable in the settings panel",
                capability.id
            );
        }
    }

    /// A credentialed search provider declares the env var its key is read
    /// from, so `resolve_web_config` and the settings panel agree on where the
    /// key comes from.
    #[test]
    fn every_credentialed_provider_declares_an_env_var() {
        for capability in web_provider_capabilities() {
            if capability.credential == WebCredentialRequirement::None {
                assert_eq!(
                    capability.default_env_var, None,
                    "{} requires no credential, so it must not advertise one",
                    capability.id
                );
                continue;
            }
            assert!(
                capability.default_env_var.is_some(),
                "{} requires a credential but names no env var",
                capability.id
            );
        }
    }

    #[test]
    fn capability_endpoints_share_the_runtime_constants() {
        assert_eq!(
            WebSearchProvider::Exa
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(EXA_SEARCH_ENDPOINT)
        );
        assert_eq!(
            WebSearchProvider::Parallel
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(PARALLEL_SEARCH_ENDPOINT)
        );
        assert_eq!(
            WebSearchProvider::Bocha
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(BOCHA_SEARCH_ENDPOINT)
        );
        assert_eq!(
            WebSearchProvider::Serper
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(SERPER_SEARCH_ENDPOINT)
        );
        assert_eq!(
            WebSearchProvider::Brave
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(BRAVE_SEARCH_ENDPOINT)
        );
        assert_eq!(
            WebSearchProvider::Deepseek
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(DEEPSEEK_SEARCH_ENDPOINT)
        );
        assert_eq!(
            WebReaderProvider::Jina
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(JINA_READER_ENDPOINT)
        );
        assert_eq!(
            WebReaderProvider::Firecrawl
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(FIRECRAWL_SCRAPE_ENDPOINT)
        );
        assert_eq!(
            WebReaderProvider::Deepseek
                .capability()
                .unwrap()
                .default_endpoint
                .as_deref(),
            Some(DEEPSEEK_FETCH_ENDPOINT)
        );
    }

    /// An unknown id is refused at parse time, so `build_provider` /
    /// `build_reader` never see a vendor they cannot construct.
    #[test]
    fn unknown_provider_ids_are_refused_by_parse() {
        assert!("serperx".parse::<WebSearchProvider>().is_err());
        assert!("firecrawl-v1".parse::<WebReaderProvider>().is_err());
        assert_eq!(
            "brave-search".parse::<WebSearchProvider>().unwrap_err(),
            "unsupported web search provider `brave-search`"
        );
        assert_eq!(
            WebSearchProvider::parse_legacy("brave-search").unwrap(),
            WebSearchProvider::Brave
        );
        assert_eq!(
            WebReaderProvider::parse_legacy("deepseek-fetch").unwrap(),
            WebReaderProvider::Deepseek
        );
    }

    #[test]
    fn shared_config_revision_advances_on_replace() {
        let shared = SharedWebConfig::default();
        assert_eq!(shared.revision(), 0);
        assert_eq!(shared.replace(shared.get()), 1);
    }
}
