//! Readiness: whether a configured web tool can actually run.
//!
//! Availability is *derived from the vendor's declared capability*, never from
//! a per-vendor `match` in each tool. A backend becomes available exactly when
//! the capability says its inputs are satisfied:
//!
//! - `CredentialRequirement::Required` needs a resolved credential;
//!   `Optional` and `None` do not.
//! - `EndpointRequirement::UserSupplied` needs a configured endpoint; `Fixed`
//!   does not.
//!
//! Two consequences worth naming. A provider selected before its credential is
//! entered stays *selected* but unavailable, so the settings panel can guide the
//! user to fill the field rather than silently reverting the choice. And a new
//! vendor needs no readiness code at all — declaring its capability is the whole
//! wiring, which is why `WebSearchTool` and `WebReaderTool` can share one rule.

use nuo_protocol::{
    WebCredentialRequirement, WebEndpointRequirement, WebProviderCapability, WebRuntimeConfig,
};

/// Whether the configured search backend can run.
pub(crate) fn search_ready(cfg: &WebRuntimeConfig) -> bool {
    let Some(capability) = cfg.behavior.provider.capability() else {
        // `disabled` declares no capability.
        return false;
    };
    ready(
        &capability,
        cfg.search_credential.is_some(),
        cfg.behavior.search_endpoint(),
    )
}

/// Whether the configured reader backend can run.
pub(crate) fn reader_ready(cfg: &WebRuntimeConfig) -> bool {
    let Some(capability) = cfg.behavior.reader.capability() else {
        return false;
    };
    ready(&capability, cfg.reader_credential.is_some(), None)
}

fn ready(
    capability: &WebProviderCapability,
    credential_present: bool,
    endpoint: Option<&str>,
) -> bool {
    let credential_ok = match capability.credential {
        WebCredentialRequirement::Required => credential_present,
        WebCredentialRequirement::Optional | WebCredentialRequirement::None => true,
    };
    let endpoint_ok = match capability.endpoint {
        WebEndpointRequirement::UserSupplied => {
            endpoint.is_some_and(|value| !value.trim().is_empty())
        }
        WebEndpointRequirement::Fixed => true,
    };
    credential_ok && endpoint_ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuo_protocol::{SecretString, WebReaderProvider, WebSearchProvider};

    fn config(provider: WebSearchProvider, reader: WebReaderProvider) -> WebRuntimeConfig {
        WebRuntimeConfig {
            behavior: nuo_protocol::WebConfig {
                provider,
                reader,
                ..nuo_protocol::WebConfig::default()
            },
            ..WebRuntimeConfig::default()
        }
    }

    #[test]
    fn a_keyless_provider_is_ready_without_credentials() {
        assert!(search_ready(&config(
            WebSearchProvider::Exa,
            WebReaderProvider::Disabled
        )));
        assert!(search_ready(&config(
            WebSearchProvider::DuckDuckGo,
            WebReaderProvider::Disabled
        )));
    }

    #[test]
    fn a_credentialed_provider_tracks_its_credential() {
        let mut cfg = config(WebSearchProvider::Serper, WebReaderProvider::Disabled);
        assert!(!search_ready(&cfg));
        cfg.search_credential = Some(SecretString::new("serper-key"));
        assert!(search_ready(&cfg));
    }

    #[test]
    fn a_user_supplied_endpoint_tracks_the_endpoint_field() {
        let mut cfg = config(WebSearchProvider::Searxng, WebReaderProvider::Disabled);
        assert!(!search_ready(&cfg));
        cfg.behavior.searxng_url = Some("   ".to_string());
        assert!(!search_ready(&cfg), "a blank endpoint is not configured");
        cfg.behavior.searxng_url = Some("http://localhost:8080/search".to_string());
        assert!(search_ready(&cfg));
    }

    #[test]
    fn disabled_is_never_ready_on_either_axis() {
        assert!(!search_ready(&config(
            WebSearchProvider::Disabled,
            WebReaderProvider::Disabled
        )));
        assert!(!reader_ready(&config(
            WebSearchProvider::Exa,
            WebReaderProvider::Disabled
        )));
    }

    #[test]
    fn reader_readiness_follows_the_vendor_capability() {
        // Jina's credential is optional; the hosted scrapers require one.
        assert!(reader_ready(&config(
            WebSearchProvider::Exa,
            WebReaderProvider::Jina
        )));
        for reader in [WebReaderProvider::Firecrawl, WebReaderProvider::Deepseek] {
            let mut cfg = config(WebSearchProvider::Exa, reader);
            assert!(!reader_ready(&cfg), "{reader} must require a credential");
            cfg.reader_credential = Some(SecretString::new("k"));
            assert!(reader_ready(&cfg));
        }
    }
}
