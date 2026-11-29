//! Authoritative query/update boundary for the singleton web-tool configuration.

use nuo_persistence::config::{Config, Credentials, resolve_web_config};
use nuo_protocol::{
    AgentResponse, SecretString, SharedWebConfig, WebConfigUpdate, WebConfigView,
    WebEndpointRequirement, WebProviderAxis, web_provider_capabilities,
};
use tokio::sync::mpsc;

fn view(config: &Config, shared: &SharedWebConfig) -> WebConfigView {
    let resolved = resolve_web_config(&config.web, &Credentials::load());
    WebConfigView {
        revision: shared.revision(),
        provider: config.web.provider,
        reader: config.web.reader,
        timeout_secs: config.web.timeout_secs,
        searxng_url: config.web.searxng_url.clone(),
        search_credential: resolved.search_credential,
        reader_credential: resolved.reader_credential,
        capabilities: web_provider_capabilities(),
    }
}

pub fn query(
    config: &Config,
    shared: &SharedWebConfig,
    resp_tx: &mpsc::UnboundedSender<AgentResponse>,
) {
    let _ = resp_tx.send(AgentResponse::WebSearchConfigSnapshot(view(config, shared)));
}

fn validate_url(label: &str, value: &str) -> Result<(), String> {
    // Validate through the same URL parser the egress uses, so a value that
    // passes here cannot fail at request time. It accepts only http/https.
    netune::Target::from_url(value)
        .map(|_| ())
        .map_err(|error| format!("Invalid {label}: {error}"))
}

/// Validate the stored endpoint against the provider that currently declares
/// it.
///
/// The check is derived from the capability, never from a provider id, so a
/// second self-hosted vendor is covered the moment it declares
/// `UserSupplied`. An empty slot is *not* an error: the selection is kept and
/// the provider is reported as needing setup.
fn validate_selected_endpoint(web: &nuo_protocol::WebConfig) -> Result<(), String> {
    if web
        .provider
        .capability()
        .is_none_or(|capability| capability.endpoint != WebEndpointRequirement::UserSupplied)
    {
        return Ok(());
    }
    match web.search_endpoint() {
        Some(endpoint) => validate_url("web search endpoint", endpoint),
        None => Ok(()),
    }
}

fn validate_credential_target(axis: WebProviderAxis, provider_id: &str) -> Result<(), String> {
    let known = web_provider_capabilities()
        .into_iter()
        .any(|capability| capability.axis == axis && capability.id == provider_id);
    if known {
        Ok(())
    } else {
        Err(format!(
            "Unsupported {:?} credential target `{provider_id}`; choose an advertised provider",
            axis
        ))
    }
}

/// Apply one optimistic patch. Incomplete provider setup is representable:
/// selecting a provider before entering its required token/endpoint persists
/// the selection but leaves the tool unavailable, with readiness exposed in
/// the returned view.
pub async fn update(
    config: &mut Config,
    shared: &SharedWebConfig,
    update: WebConfigUpdate,
    resp_tx: &mpsc::UnboundedSender<AgentResponse>,
) {
    let expected = update.expected_revision;
    if expected != shared.revision() {
        let _ = resp_tx.send(AgentResponse::Error(format!(
            "Web settings changed concurrently (expected revision {expected}, current {}). Refresh and retry.",
            shared.revision()
        )));
        return;
    }

    let changes_behavior = update.provider.is_some()
        || update.reader.is_some()
        || update.timeout_secs.is_some()
        || update.searxng_url.is_some();
    if changes_behavior && update.credential.is_some() {
        let _ = resp_tx.send(AgentResponse::Error(
            "A web update may change behavior or one credential, not both; refresh and send two revisioned updates".into(),
        ));
        return;
    }
    if !changes_behavior && update.credential.is_none() {
        let _ = resp_tx.send(AgentResponse::Error(
            "Empty web configuration update".into(),
        ));
        return;
    }

    if let Some(credential) = update.credential {
        let provider_id = credential.provider_id.trim().to_ascii_lowercase();
        if let Err(error) = validate_credential_target(credential.axis, &provider_id) {
            let _ = resp_tx.send(AgentResponse::Error(error));
            return;
        }
        let mut credentials = Credentials::load();
        let value = credential.value.trim();
        credentials.set_web_credential(
            credential.axis,
            &provider_id,
            (!value.is_empty()).then(|| SecretString::new(value.to_string())),
        );
        if let Err(error) = credentials.save() {
            let _ = resp_tx.send(AgentResponse::Error(format!(
                "Could not save web credential: {error}"
            )));
            return;
        }
        let resolved = resolve_web_config(&config.web, &credentials);
        shared.replace(resolved.runtime);
        let _ = resp_tx.send(AgentResponse::WebSearchConfigUpdated(view(config, shared)));
        return;
    }

    let mut next = config.web.clone();
    if let Some(provider) = update.provider {
        next.provider = provider;
    }
    if let Some(reader) = update.reader {
        next.reader = reader;
    }
    if let Some(timeout) = update.timeout_secs {
        next.timeout_secs = timeout.max(1);
    }
    if let Some(endpoint) = update.searxng_url.as_deref().map(str::trim) {
        if !endpoint.is_empty()
            && let Err(error) = validate_url("web search endpoint", endpoint)
        {
            let _ = resp_tx.send(AgentResponse::Error(error));
            return;
        }
        next.searxng_url = (!endpoint.is_empty()).then(|| endpoint.to_string());
    }

    // Capabilities with user-supplied endpoints remain selected while
    // incomplete; the frontend can therefore guide the user to fill the
    // required field. Validation is per selected provider, not per vendor id:
    // the endpoint belongs to whichever provider declared it.
    if let Err(error) = validate_selected_endpoint(&next) {
        let _ = resp_tx.send(AgentResponse::Error(error));
        return;
    }

    let previous = std::mem::replace(&mut config.web, next);
    if let Err(error) = config.save_preserving_connection_selection() {
        config.web = previous;
        let _ = resp_tx.send(AgentResponse::Error(format!(
            "Could not save `[web]` to agent.toml: {error}"
        )));
        return;
    }

    let resolved = resolve_web_config(&config.web, &Credentials::load());
    shared.replace(resolved.runtime);
    let _ = resp_tx.send(AgentResponse::WebSearchConfigUpdated(view(config, shared)));
}

#[cfg(test)]
#[allow(clippy::await_holding_lock)]
mod tests {
    use super::*;
    use nuo_protocol::{
        AgentResponse, WebCredentialStatus, WebCredentialUpdate, WebReaderProvider,
        WebSearchProvider,
    };

    fn sandbox() -> (nuo_host::paths::TestDirsGuard, tempfile::TempDir) {
        let root = tempfile::tempdir().unwrap();
        let dirs = nuo_host::paths::Dirs {
            config_dir: root.path().join("config"),
            data_dir: root.path().join("data"),
            state_dir: root.path().join("state"),
            cache_dir: root.path().join("cache"),
            runtime_dir: None,
        };
        let guard = nuo_host::paths::TestDirsGuard::install(dirs);
        std::fs::create_dir_all(&nuo_host::paths::get().config_dir).unwrap();
        (guard, root)
    }

    #[test]
    fn capability_catalog_has_no_phantom_reader() {
        let readers: Vec<_> = web_provider_capabilities()
            .into_iter()
            .filter(|capability| capability.axis == WebProviderAxis::Reader)
            .map(|capability| capability.id)
            .collect();
        assert_eq!(
            readers,
            [
                WebReaderProvider::Jina.id(),
                WebReaderProvider::Firecrawl.id(),
                WebReaderProvider::Deepseek.id(),
            ]
        );
        assert!(WebSearchProvider::Exa.capability().is_some());
        // Every advertised provider must be buildable: a fixed endpoint is the
        // vendor's own, and a user-supplied one is the user's to fill in. What
        // must never happen is advertising a provider with neither.
        for capability in web_provider_capabilities() {
            match capability.endpoint {
                WebEndpointRequirement::Fixed => assert!(
                    capability.default_endpoint.is_some(),
                    "{} advertises a fixed endpoint but names none",
                    capability.id
                ),
                WebEndpointRequirement::UserSupplied => assert!(
                    capability.default_endpoint.is_none(),
                    "{} must not ship a default for a user-supplied endpoint",
                    capability.id
                ),
            }
        }
    }

    #[tokio::test]
    async fn selection_then_credential_hot_applies_one_revision_at_a_time() {
        let (_sandbox, _root) = sandbox();
        let mut config = Config::default();
        let shared =
            SharedWebConfig::new(resolve_web_config(&config.web, &Credentials::default()).runtime);
        let (tx, mut rx) = mpsc::unbounded_channel();

        update(
            &mut config,
            &shared,
            WebConfigUpdate {
                expected_revision: 0,
                provider: Some(WebSearchProvider::Tavily),
                ..Default::default()
            },
            &tx,
        )
        .await;
        let AgentResponse::WebSearchConfigUpdated(first) = rx.recv().await.unwrap() else {
            panic!("expected update response");
        };
        assert_eq!(first.revision, 1);
        assert_eq!(first.provider, WebSearchProvider::Tavily);
        assert_eq!(
            first.search_credential,
            WebCredentialStatus::RequiredMissing
        );
        assert!(shared.get().search_credential.is_none());

        update(
            &mut config,
            &shared,
            WebConfigUpdate {
                expected_revision: 1,
                credential: Some(WebCredentialUpdate {
                    axis: WebProviderAxis::Search,
                    provider_id: "tavily".into(),
                    value: "tvly-secret".into(),
                }),
                ..Default::default()
            },
            &tx,
        )
        .await;
        let AgentResponse::WebSearchConfigUpdated(second) = rx.recv().await.unwrap() else {
            panic!("expected credential update response");
        };
        assert_eq!(second.revision, 2);
        assert_eq!(second.search_credential, WebCredentialStatus::Stored);
        assert_eq!(
            shared
                .get()
                .search_credential
                .as_ref()
                .map(SecretString::expose_secret),
            Some("tvly-secret")
        );
        assert!(
            !serde_json::to_string(&second)
                .unwrap()
                .contains("tvly-secret")
        );
    }

    #[tokio::test]
    async fn stale_revision_cannot_overwrite_authoritative_state() {
        let (_sandbox, _root) = sandbox();
        let mut config = Config::default();
        let shared =
            SharedWebConfig::new(resolve_web_config(&config.web, &Credentials::default()).runtime);
        shared.replace(shared.get());
        let (tx, mut rx) = mpsc::unbounded_channel();
        update(
            &mut config,
            &shared,
            WebConfigUpdate {
                expected_revision: 0,
                provider: Some(WebSearchProvider::Bocha),
                ..Default::default()
            },
            &tx,
        )
        .await;
        assert!(matches!(rx.recv().await, Some(AgentResponse::Error(_))));
        assert_eq!(config.web.provider, WebSearchProvider::Exa);
    }

    #[tokio::test]
    async fn mixed_behavior_and_credential_patch_is_rejected_atomically() {
        let (_sandbox, _root) = sandbox();
        let mut config = Config::default();
        let shared =
            SharedWebConfig::new(resolve_web_config(&config.web, &Credentials::default()).runtime);
        let (tx, mut rx) = mpsc::unbounded_channel();

        update(
            &mut config,
            &shared,
            WebConfigUpdate {
                expected_revision: 0,
                provider: Some(WebSearchProvider::Tavily),
                credential: Some(WebCredentialUpdate {
                    axis: WebProviderAxis::Search,
                    provider_id: "tavily".into(),
                    value: "must-not-persist".into(),
                }),
                ..Default::default()
            },
            &tx,
        )
        .await;

        assert!(matches!(rx.recv().await, Some(AgentResponse::Error(_))));
        assert_eq!(config.web.provider, WebSearchProvider::Exa);
        assert_eq!(shared.revision(), 0);
        assert!(
            Credentials::load()
                .web_credential(WebProviderAxis::Search, "tavily")
                .is_none()
        );
    }

    /// Every vendor the panel can select must be persistable and hot-applied
    /// through the same patch path — this is the server half of "is it wired?",
    /// covering both axes and the vendors added after the original two.
    #[tokio::test]
    async fn every_advertised_vendor_selection_persists_and_hot_applies() {
        let (_sandbox, _root) = sandbox();

        for capability in web_provider_capabilities() {
            let mut config = Config::default();
            let shared = SharedWebConfig::new(
                resolve_web_config(&config.web, &Credentials::default()).runtime,
            );
            let (tx, mut rx) = mpsc::unbounded_channel();

            let update_patch = match capability.axis {
                WebProviderAxis::Search => WebConfigUpdate {
                    expected_revision: 0,
                    provider: Some(capability.id.parse().expect("advertised search id parses")),
                    ..Default::default()
                },
                WebProviderAxis::Reader => WebConfigUpdate {
                    expected_revision: 0,
                    reader: Some(capability.id.parse().expect("advertised reader id parses")),
                    ..Default::default()
                },
            };
            update(&mut config, &shared, update_patch, &tx).await;

            let AgentResponse::WebSearchConfigUpdated(view) = rx.recv().await.unwrap() else {
                panic!("{} must be accepted as a selection", capability.id);
            };
            assert_eq!(view.revision, 1, "{} advanced the revision", capability.id);
            assert_eq!(shared.revision(), 1);
            match capability.axis {
                WebProviderAxis::Search => assert_eq!(view.provider.id(), capability.id),
                WebProviderAxis::Reader => assert_eq!(view.reader.id(), capability.id),
            }
            // The selection is durable: the resolved runtime the tools consume
            // names the same vendor the panel reported.
            match capability.axis {
                WebProviderAxis::Search => {
                    assert_eq!(shared.get().behavior.provider.id(), capability.id)
                }
                WebProviderAxis::Reader => {
                    assert_eq!(shared.get().behavior.reader.id(), capability.id)
                }
            }
        }
    }

    /// A credential for an unadvertised vendor is refused: the credential
    /// store is keyed by provider id, so an unknown id would otherwise create a
    /// secret no vendor can ever resolve.
    #[tokio::test]
    async fn a_credential_for_an_unadvertised_vendor_is_refused() {
        let (_sandbox, _root) = sandbox();
        let mut config = Config::default();
        let shared =
            SharedWebConfig::new(resolve_web_config(&config.web, &Credentials::default()).runtime);
        let (tx, mut rx) = mpsc::unbounded_channel();

        update(
            &mut config,
            &shared,
            WebConfigUpdate {
                expected_revision: 0,
                credential: Some(WebCredentialUpdate {
                    axis: WebProviderAxis::Search,
                    provider_id: "not-a-vendor".into(),
                    value: "k".into(),
                }),
                ..Default::default()
            },
            &tx,
        )
        .await;

        let AgentResponse::Error(message) = rx.recv().await.unwrap() else {
            panic!("an unknown credential target must be refused");
        };
        assert!(message.contains("not-a-vendor"), "{message}");
        assert_eq!(
            shared.revision(),
            0,
            "a refusal must not advance the revision"
        );
        assert!(
            Credentials::load()
                .web_credential(WebProviderAxis::Search, "not-a-vendor")
                .is_none()
        );
    }
}
