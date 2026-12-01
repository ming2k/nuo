//! Workspace-security attestation: the user-level asset domain.
//!
//! The project-domain reload lives in the thread driver (`reload_after_trust`), which is the
//! one implementation every trust decision shares — grant, refuse and revoke differ in what
//! they write, never in what must be rebuilt afterwards. The `/trust` command grammar that
//! used to live here is gone with its spelling (ADR-0290).

/// Build the delivery table for the user plane: what is declared, and the
/// content fingerprint each decision was made against.
///
/// The ledger decides nothing here; it is handed the same `(domain, fingerprint)`
/// pairs the project plane hands itself, so one projection serves both.
fn declared_user_assets(
    config: &nuo_persistence::config::Config,
) -> Vec<(nuo_protocol::UserAsset, nuo_protocol::security::AssetSpec)> {
    let mut out = Vec::new();
    for (name, server_cfg) in &config.mcp {
        // A sandboxed server is governed by its workspace root's trust, not by
        // the user plane; only host-wide executables need a user decision.
        if server_cfg.sandbox_root.is_some() || !server_cfg.enabled {
            continue;
        }
        let asset = nuo_protocol::UserAsset::new(nuo_protocol::UserAssetAxis::Mcp, name.clone());
        let spec = if let Some(url) = &server_cfg.url {
            nuo_protocol::security::AssetSpec::RemoteEndpoint {
                url: url.clone(),
                headers: server_cfg
                    .environment
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            }
        } else {
            nuo_protocol::security::AssetSpec::Process {
                command: server_cfg.command.clone(),
                env: server_cfg
                    .environment
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            }
        };
        out.push((asset, spec));
    }
    out
}

pub(crate) fn compute_user_assets_trust() -> nuo_protocol::WorkspaceTrustState {
    let config = nuo_persistence::config::Config::load();
    let ledger = nuo_persistence::user_assets::UserAssetLedger::load();
    let declared = declared_user_assets(&config);
    let decisions = ledger.decisions().unwrap_or_else(|error| {
        tracing::warn!(%error, "cannot read user asset decisions; failing closed");
        Vec::new()
    });
    let pairs: Vec<(String, String)> = declared
        .iter()
        .map(|(asset, spec)| (asset.domain(), spec.fingerprint()))
        .collect();
    nuo_persistence::workspace_security::aggregate_user_assets(&pairs, &decisions, now_s())
}

pub(crate) fn trust_user_assets() -> Vec<String> {
    decide_user_assets(nuo_persistence::db::workspace_trust::TrustEffect::Granted)
}

pub(crate) fn deny_user_assets() -> Vec<String> {
    decide_user_assets(nuo_persistence::db::workspace_trust::TrustEffect::Denied)
}

/// One granting path for both answers, mirroring the project plane's `decide`.
fn decide_user_assets(effect: nuo_persistence::db::workspace_trust::TrustEffect) -> Vec<String> {
    let config = nuo_persistence::config::Config::load();
    let ledger = nuo_persistence::user_assets::UserAssetLedger::load();
    let mut decided = Vec::new();
    for (asset, spec) in declared_user_assets(&config) {
        let domain = asset.domain();
        match ledger.decide(&asset, &spec, effect) {
            Ok(()) => decided.push(domain),
            Err(error) => tracing::warn!(%error, %domain, "cannot record user asset decision"),
        }
    }
    decided
}

fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
