//! User-plane external assets: the second half of the one trust ledger
//! (ADR-0274 `[INV-SEC-11]`).
//!
//! ## What this module replaced
//!
//! A user-level MCP server, a global hook, a role-scoped skill — each is an
//! external executable the *user* authored, so each needs a human decision
//! before it runs. That decision used to live in a second, parallel ledger
//! (`AssetAttestationLedger`) with its own key space
//! (`attestation:loc:<locator>`), its own six-variant status enum
//! (`AttestationStatus`), its own expiry constant, and its own `SessionEphemeral`
//! grant kind that nothing ever wrote.
//!
//! Two ledgers for one question is what made
//! `handlers_slash::security_ops::compute_user_assets_trust` necessary: it walked
//! the user's MCP config, asked the second ledger per server, and *derived* a
//! `WorkspaceTrustState` by counting rows into four buckets. A state machine
//! reading another state machine's output is not a design, it is the seam where
//! the two disagree.
//!
//! Now the user plane is the one ledger, keyed `workspace_key = 'user'`. The
//! asset's `AssetSpec` fingerprint is the `digest`, exactly as a project asset's
//! content digest is — same column, same comparison, same three outcomes
//! (`Trusted` / `Changed` / `Expired`), one projection.
//!
//! ## What it deliberately does not do
//!
//! It does not decide. `decisions()` returns the raw stored rows; the
//! *projection* into presentation states lives in one place
//! (`crate::workspace_security::project_user_asset`), so there is no second
//! answer to "is this trusted?" that can drift from the first.

use crate::db::PersistenceHandle;
use crate::db::workspace_trust::{GRANT_LEASE_TTL_SECS, StoredTrustGrant, TrustEffect};
use nuo_protocol::security::{AssetSpec, UserAsset, UserAssetAxis};

/// The ledger scope key for the user plane.
///
/// One constant, so a `'user'` string literal cannot grow a sibling spelling and
/// silently create a second namespace inside the one table.
pub const USER_SCOPE_KEY: &str = "user";

/// The `domain` column for one user asset: `<axis>:<name>`.
///
/// Encoding the axis rather than only the name keeps an MCP server and a skill
/// that happen to share a name distinct, which is the same collision
/// `AssetLocator` avoided by having six variants. Here the axis is data instead
/// of a variant, so the table does not grow a column per asset kind.
#[must_use]
pub fn asset_domain(axis: UserAssetAxis, name: &str) -> String {
    format!("{}:{name}", axis.as_str())
}

/// Durable store for user-plane asset decisions.
#[derive(Debug, Clone)]
pub struct UserAssetLedger {
    handle: PersistenceHandle,
}

impl UserAssetLedger {
    pub fn load() -> Self {
        Self {
            handle: crate::db::get_persistence_handle(),
        }
    }

    pub fn for_handle(handle: PersistenceHandle) -> Self {
        Self { handle }
    }

    /// Read every user-plane decision. One `SELECT`, never a write
    /// (`[INV-SEC-21]`).
    pub fn decisions(&self) -> Result<Vec<StoredTrustGrant>, String> {
        self.handle
            .load_workspace_trust_grants_blocking(USER_SCOPE_KEY)
            .map_err(|error| format!("cannot read user asset decisions: {error}"))
    }

    /// Record one decision, in one statement.
    ///
    /// A grant carries the 30-day re-attestation lease; a refusal carries none,
    /// because a refusal stands until the asset's `AssetSpec` changes. That is
    /// the same rule the project plane follows, read from the same constant.
    pub fn decide(
        &self,
        asset: &UserAsset,
        spec: &AssetSpec,
        effect: TrustEffect,
    ) -> Result<(), String> {
        let expires_at_s = match effect {
            TrustEffect::Granted => now_s().saturating_add(GRANT_LEASE_TTL_SECS),
            TrustEffect::Denied => 0,
        };
        self.handle
            .upsert_workspace_trust_grant_blocking(
                USER_SCOPE_KEY.to_string(),
                asset_domain(asset.axis, &asset.name),
                effect,
                spec.fingerprint(),
                expires_at_s,
            )
            .map_err(|error| format!("cannot record user asset decision: {error}"))
    }
}

fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuo_protocol::security::AssetSpec;
    use std::collections::BTreeMap;

    fn ledger() -> UserAssetLedger {
        let dir = tempfile::tempdir().expect("tempdir");
        // The handle outlives the tempdir only for the test's duration.
        let handle = PersistenceHandle::spawn(dir.path().join("assets.db"), None);
        std::mem::forget(dir);
        UserAssetLedger::for_handle(handle)
    }

    fn server(name: &str) -> UserAsset {
        UserAsset {
            axis: UserAssetAxis::Mcp,
            name: name.to_string(),
        }
    }

    fn spec(command: Vec<&str>) -> AssetSpec {
        AssetSpec::Process {
            command: command.into_iter().map(str::to_string).collect(),
            env: BTreeMap::new(),
        }
    }

    /// Zero implicit trust: an undecided asset has no row at all, so every
    /// consumer projects it as `Quarantined`.
    #[test]
    fn an_undecided_asset_has_no_row() {
        let ledger = ledger();
        assert!(ledger.decisions().expect("read").is_empty());
    }

    #[test]
    fn a_grant_and_its_fingerprint_round_trip_through_the_one_table() {
        let ledger = ledger();
        let asset = server("sqlite_audit");
        let spec = spec(vec!["uvx", "mcp-server-sqlite"]);

        ledger
            .decide(&asset, &spec, TrustEffect::Granted)
            .expect("grant");

        let rows = ledger.decisions().expect("read");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].domain, "mcp:sqlite_audit");
        assert_eq!(rows[0].effect, TrustEffect::Granted);
        assert_eq!(rows[0].digest, spec.fingerprint());
        assert!(
            rows[0].expires_at_s > 0,
            "a grant must carry the re-attestation lease"
        );
    }

    #[test]
    fn a_refusal_carries_no_lease_because_it_stands_until_the_spec_moves() {
        let ledger = ledger();
        let asset = server("hands");
        let spec = spec(vec!["deno", "run"]);

        ledger
            .decide(&asset, &spec, TrustEffect::Denied)
            .expect("deny");

        let rows = ledger.decisions().expect("read");
        assert_eq!(rows[0].effect, TrustEffect::Denied);
        assert_eq!(
            rows[0].expires_at_s, 0,
            "a refusal has no expiry; only new content re-opens it"
        );
    }

    #[test]
    fn two_axes_with_the_same_name_are_distinct_rows() {
        let ledger = ledger();
        let spec = spec(vec!["tool"]);
        ledger
            .decide(
                &UserAsset {
                    axis: UserAssetAxis::Mcp,
                    name: "shared".into(),
                },
                &spec,
                TrustEffect::Granted,
            )
            .expect("mcp");
        ledger
            .decide(
                &UserAsset {
                    axis: UserAssetAxis::Skill,
                    name: "shared".into(),
                },
                &spec,
                TrustEffect::Denied,
            )
            .expect("skill");

        let rows = ledger.decisions().expect("read");
        assert_eq!(rows.len(), 2, "the axis is part of the identity");
        assert!(rows.iter().any(|r| r.domain == "mcp:shared"));
        assert!(rows.iter().any(|r| r.domain == "skill:shared"));
    }

    /// `[INV-SEC-31]`: repeated decisions on one asset replace each other, and
    /// a decision on a *different* asset is never collateral damage.
    #[test]
    fn re_deciding_one_asset_leaves_its_siblings_alone() {
        let ledger = ledger();
        let a = server("a");
        let b = server("b");
        ledger
            .decide(&a, &spec(vec!["a"]), TrustEffect::Granted)
            .expect("grant a");
        ledger
            .decide(&b, &spec(vec!["b"]), TrustEffect::Granted)
            .expect("grant b");
        ledger
            .decide(&a, &spec(vec!["a", "--v2"]), TrustEffect::Denied)
            .expect("re-decide a");

        let rows = ledger.decisions().expect("read");
        assert_eq!(rows.len(), 2);
        let a = rows.iter().find(|r| r.domain == "mcp:a").expect("a");
        let b = rows.iter().find(|r| r.domain == "mcp:b").expect("b");
        assert_eq!(a.effect, TrustEffect::Denied);
        assert_eq!(b.effect, TrustEffect::Granted);
    }
}
