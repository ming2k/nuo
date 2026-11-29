//! Materializes concrete model routes from the connection store, credentials,
//! and the discovery cache — never from `config.toml`, which holds behavior only.
//!
//! # Why this is its own crate
//!
//! The model routing pipeline (ADR-0081, ADR-0082, ADR-0102: source → mapping → overwrite)
//! is consumed by two peers that sit on *both sides* of a one-way dependency edge — the
//! execution harness and the headless server — while `nuo-server` depends on
//! `nuo-engine`. Neither crate's module tree can host a definition the other
//! links. It is a Layer-2 domain (ADR-0102 `[INV-ROUTING-01]`), not a module of either
//! consumer: dependents import it directly and no crate re-exports it as a path shim.
//!
//! This crate is deliberately free of both presentation crates and any one
//! concrete provider: it reads provider *specs* through `nuo-provider` and
//! never names a `providers/*` crate. Remote model discovery is dispatched
//! through `nuo_provider::fetch_remote_catalog`, whose implementation the
//! composition root supplies (`nuo-provider-catalog`); the pipeline only ever
//! sees the `RemoteCatalogUpdate` that comes back and folds it into the cache
//! that [`Stores`] loads.

// Unit tests assert by panicking: a failed `unwrap`/`expect`/`panic!` *is* the
// test result. `cfg_attr(test, ..)` scopes that exemption to the test build only,
// so the shipped graph stays under the workspace `deny` for these lints.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, unsafe_code)
)]

mod derive;
mod picker;
mod sync;

pub use derive::{
    DerivationInputs, derive_channel, derive_entries, derive_entry, effective_availability,
    effective_availability_with_rules, resolve_credential, route_models,
};
use picker::active_model_id_for_entry;
pub use picker::{
    build_picker_state, build_picker_state_with_rules, channel_model_info, prune_stale_models,
    prune_stale_models_on_disk,
};
pub use sync::{
    ConnectionUpdate, RoutingSyncFailureEntry, RoutingSyncOutcome,
    refresh_connection_models_for_etag, sync_connection_routes, sync_fitted_model_registry,
    sync_remote_routes, sync_remote_routes_streaming,
};

use nuo_persistence::config::{Config, Credentials, RemoteCatalogCache};
use nuo_persistence::connection_usage::ConnectionUsage;
use nuo_persistence::connections::Connections;
use nuo_persistence::model_providers::ModelProviders;
use nuo_persistence::route_settings::RouteSettingsStore;
use nuo_provider::CredentialHost;
use nuo_provider::catalog::ProviderEntry;

#[cfg(test)]
mod tests;

/// The stores the catalog derives from.
///
/// Every field is host-owned state: connections, the discovery cache, route
/// overrides, static credentials, the user's provider declarations, and the
/// credential host dynamic sources read through. This struct is the catalog's
/// single point of I/O — a derivation receives borrowed views of it and resolves
/// nothing on its own (ADR-0081 §1).
pub struct Stores {
    pub connections: Connections,
    pub instances: Connections,
    pub cache: RemoteCatalogCache,
    pub routes: RouteSettingsStore,
    pub creds: Credentials,
    pub providers: ModelProviders,
    pub credentials: CredentialHost,
}

impl Stores {
    pub fn load() -> Self {
        let connections = Connections::load();
        let providers = ModelProviders::load();
        // Populate the provider registry from the declarations we just read:
        // the value that was loaded is the value the registry serves, so the two
        // cannot disagree.
        if let Err(error) = nuo_provider::sync_user_declared_providers(&providers) {
            tracing::warn!(%error, "could not refresh the provider registry");
        }
        Self {
            instances: connections.clone(),
            connections,
            cache: RemoteCatalogCache::load(),
            routes: RouteSettingsStore::load(),
            creds: Credentials::load(),
            providers,
            credentials: credential_host(),
        }
    }

    /// The borrowed view every derivation takes.
    pub fn inputs(&self) -> DerivationInputs<'_> {
        DerivationInputs {
            cache: &self.cache,
            routes: &self.routes,
            creds: &self.creds,
            providers: &self.providers,
            credentials: &self.credentials,
        }
    }
}

/// Where this process keeps OAuth credentials.
///
/// The catalog is application-plane policy (it resolves product state by design)
/// and so is the only place here that names a path. `nuo-server` builds the
/// same host for the server's own flows; the duplication collapses when the
/// catalog moves to the application plane (ADR-0081 §1).
pub(crate) fn credential_host() -> CredentialHost {
    let paths = nuo_host::paths::get();
    CredentialHost::file_backed(paths.auth_file(), paths.state_dir.join("machine_id"))
}

pub fn default_connection_id(config: &Config) -> &str {
    &config.default_connection
}

pub fn default_provider_id(config: &Config) -> &str {
    default_connection_id(config)
}

/// The effective default connection name.
pub fn effective_default_connection_id(config: &Config, stores: &Stores) -> String {
    stores
        .connections
        .effective_default(&config.default_connection)
        .map(|p| p.name.clone())
        .unwrap_or_default()
}

pub fn effective_default_provider_id(config: &Config, stores: &Stores) -> String {
    effective_default_connection_id(config, stores)
}

pub fn build_routes() -> Vec<ProviderEntry> {
    let stores = Stores::load();
    derive_entries(&stores.connections, &stores.inputs())
}

/// Effective provider plus resolved UI/wire tunings produced by routing one
/// concrete `(connection, model, thread_tunings)` selection (ADR-0277).
pub struct ResolvedRouteSelection {
    pub provider: std::sync::Arc<dyn nuo_protocol::Provider>,
    pub effort: Option<String>,
    pub thinking: Option<bool>,
}

pub fn build_provider_for(
    config: &Config,
    id: &str,
) -> Option<std::sync::Arc<dyn nuo_protocol::Provider>> {
    build_provider_for_model(config, id, config.default_model.as_deref(), None)
}

pub fn build_provider_for_model(
    config: &Config,
    connection_id: &str,
    model_id: Option<&str>,
    session_id: Option<&str>,
) -> Option<std::sync::Arc<dyn nuo_protocol::Provider>> {
    build_provider_for_model_with_rules(config, connection_id, model_id, session_id, &[])
}

pub fn build_provider_for_model_with_rules(
    config: &Config,
    connection_id: &str,
    model_id: Option<&str>,
    session_id: Option<&str>,
    rules: &[nuo_protocol::ModelAvailabilityRule],
) -> Option<std::sync::Arc<dyn nuo_protocol::Provider>> {
    build_route_selection_with_rules(config, connection_id, model_id, session_id, rules, None)
        .map(|resolved| resolved.provider)
}

/// Resolve the channel for `(connection_id, model_id)` with optional
/// thread-scoped `tunings_override` overlaid on top of the route defaults,
/// returning the built `Provider` alongside the server-resolved `(effort,
/// thinking)` pair (ADR-0277).
pub fn build_route_selection_with_rules(
    config: &Config,
    connection_id: &str,
    model_id: Option<&str>,
    session_id: Option<&str>,
    rules: &[nuo_protocol::ModelAvailabilityRule],
    tunings_override: Option<&nuo_protocol::TunableSettings>,
) -> Option<ResolvedRouteSelection> {
    let (entry_id, channel) =
        resolve_channel_with_rules(config, connection_id, model_id, rules, tunings_override)?;
    let caps = channel.capabilities();
    let effort = channel
        .effective_effort(&caps)
        .map(|effort| effort.as_str().to_string());
    let thinking = channel.thinking_state(&caps);
    let provider = nuo_provider::build_provider_for_channel(&channel, &entry_id, session_id)?;
    Some(ResolvedRouteSelection {
        provider,
        effort,
        thinking,
    })
}

/// Resolve the effective `(effort, thinking)` pair for `(connection_id,
/// model_id)` with optional thread-scoped `tunings_override`, without
/// constructing a live `Provider` (ADR-0277).
pub fn resolve_effective_tunings(
    config: &Config,
    connection_id: &str,
    model_id: Option<&str>,
    tunings_override: Option<&nuo_protocol::TunableSettings>,
) -> (Option<String>, Option<bool>) {
    let Some((_, channel)) =
        resolve_channel_with_rules(config, connection_id, model_id, &[], tunings_override)
    else {
        return (None, None);
    };
    let caps = channel.capabilities();
    let effort = channel
        .effective_effort(&caps)
        .map(|effort| effort.as_str().to_string());
    let thinking = channel.thinking_state(&caps);
    (effort, thinking)
}

fn resolve_channel_with_rules(
    config: &Config,
    connection_id: &str,
    model_id: Option<&str>,
    rules: &[nuo_protocol::ModelAvailabilityRule],
    tunings_override: Option<&nuo_protocol::TunableSettings>,
) -> Option<(String, nuo_provider::catalog::Channel)> {
    let stores = Stores::load();
    let entry = derive_entries(&stores.connections, &stores.inputs())
        .into_iter()
        .find(|e| e.id == connection_id)?;
    let wanted = model_id.or(config.default_model.as_deref());
    let connection = stores.connections.get(connection_id);
    // The single server-side availability gate (ADR-0068
    // `[INV-AVAIL-06]`). A route for a model the account may not run is never
    // built, so no client is the only refusal site: TUI, web, server protocol,
    // and session restore all inherit it. `effective_availability` applies the
    // user's sovereign override, so an injected model still resolves.
    let usable = |channel: &&nuo_provider::catalog::Channel| {
        let (availability, overridden) = connection.map_or(
            (nuo_protocol::Availability::usable(), false),
            |connection| {
                derive::effective_availability_with_rules(
                    connection,
                    &channel.model,
                    channel.remote.as_ref(),
                    &stores.providers,
                    rules,
                )
            },
        );
        if !availability.usable {
            tracing::warn!(
                connection = %entry.id,
                model = %channel.model,
                status = availability.display_status().unwrap_or("disabled"),
                reason = availability.reason.as_deref().unwrap_or(""),
                "refusing to route a model the provider declared unavailable",
            );
        }
        let _ = overridden;
        availability.usable
    };
    // An explicitly requested model that is declared unavailable is refused
    // rather than silently swapped for another; an unrequested connection falls
    // through to the first model that *is* available, so a catalogue whose head
    // happens to be locked still yields a runnable default.
    let channel = match wanted.and_then(|m| entry.channel_for_model(m)) {
        Some(channel) => usable(&channel).then_some(channel),
        None => entry
            .channels
            .iter()
            .find(usable)
            .or_else(|| entry.default_channel()),
    }?;
    let mut channel = channel.clone();
    if let Some(overrides) = tunings_override
        && !overrides.is_empty()
    {
        channel.tunings.overlay_in_place(overrides);
    }
    Some((entry.id, channel))
}

pub fn resolved_model_name(config: &Config, id: &str) -> Option<String> {
    resolved_model_name_inner(config, id, &ConnectionUsage::default())
}

pub fn resolved_model_name_with_usage(
    config: &Config,
    id: &str,
    usage: &ConnectionUsage,
) -> Option<String> {
    resolved_model_name_inner(config, id, usage)
}

fn resolved_model_name_inner(config: &Config, id: &str, usage: &ConnectionUsage) -> Option<String> {
    build_routes()
        .iter()
        .find(|e| e.id == id)
        .and_then(|entry| active_model_id_for_entry(config, entry, usage))
}

pub fn models_for_connection(_config: &Config, connection_id: &str) -> Vec<String> {
    build_routes()
        .iter()
        .find(|e| e.id == connection_id)
        .map(|entry| entry.channels.iter().map(|c| c.model.clone()).collect())
        .unwrap_or_default()
}

pub fn models_for_provider(config: &Config, provider_id: &str) -> Vec<String> {
    models_for_connection(config, provider_id)
}
