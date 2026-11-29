//! Durable workspace trust for project-supplied assets and configurations.
//!
//! Governs whether project-authored skills, MCP servers, hooks, and rules are
//! trusted to load for a given workspace.
//!
//! Trust is strictly content-bound via per-domain SHA-256 digests.
//! If project assets change (e.g. via git pull/checkout), trust drops back to
//! Quarantined until explicitly reviewed again.
use nuo_host::paths;
use nuo_protocol::{TrustDomain, WorkspaceSecuritySnapshot, WorkspaceTrustState};

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Project the stored decision and the current content into the presentation
/// state the review surface paints.
///
/// Total over the four row states plus the two presence cases, and the **only**
/// definition of that projection (`[INV-SEC-11]`: one status derivation).
fn trust_state(
    current: Option<&str>,
    stored: Option<&crate::db::workspace_trust::StoredTrustGrant>,
    now_s: u64,
) -> WorkspaceTrustState {
    use crate::db::workspace_trust::TrustEffect;
    let Some(current) = current else {
        // No content on disk: there is nothing to decide, whatever was recorded.
        return WorkspaceTrustState::Absent;
    };
    let Some(stored) = stored else {
        return WorkspaceTrustState::Quarantined;
    };
    if stored.digest != current {
        return WorkspaceTrustState::Changed;
    }
    match stored.effect {
        TrustEffect::Denied => WorkspaceTrustState::Denied,
        TrustEffect::Granted => {
            if stored.expires_at_s > 0 && now_s > stored.expires_at_s {
                WorkspaceTrustState::Expired
            } else {
                WorkspaceTrustState::Trusted
            }
        }
    }
}

/// Durable store for workspace trust decisions.
#[derive(Debug)]
pub struct WorkspaceSecurityStore {
    db_path: PathBuf,
    /// The single-writer actor bound to [`Self::db_path`]: the
    /// process-wide handle for the unified `nuo.db`, or a store-private one
    /// for a path-pinned (test / tooling) instance. Either way mutations are
    /// serialized and a caller never opens its own connection.
    handle: crate::db::PersistenceHandle,
}

impl WorkspaceSecurityStore {
    pub fn load() -> Self {
        Self::for_path(paths::get().db_file())
    }

    /// Open a store bound to an explicit `nuo.db`.
    ///
    /// The path is a database path, and the name says so. It used to silently
    /// rewrite a `.json` path to `.db` (`[INV-SEC-21]`'s sibling defect): a
    /// caller that named a JSON file got a database it did not ask for, which is
    /// how the retired JSON import survived as long as it did.
    pub fn load_from(db_path: PathBuf) -> Self {
        Self::for_path(db_path)
    }

    fn for_path(db_path: PathBuf) -> Self {
        let handle = if db_path == paths::get().db_file() {
            crate::db::get_persistence_handle()
        } else {
            crate::db::PersistenceHandle::spawn(db_path.clone(), None)
        };
        Self { db_path, handle }
    }

    /// Compute the current, content-aware trust state for a workspace.
    ///
    /// One `SELECT` for the decisions and one digest per domain for the content.
    /// The read never writes (`[INV-SEC-21]`).
    pub fn snapshot(&self, workspace: &Path) -> WorkspaceSecuritySnapshot {
        let root = workspace_identity(workspace);
        let key = canonical_string(&root);
        let grants = self
            .handle
            .load_workspace_trust_grants_blocking(&key)
            .unwrap_or_else(|error| {
                tracing::warn!(
                    %error,
                    path = %self.db_path.display(),
                    "workspace security state is unreadable; failing closed"
                );
                Vec::new()
            });
        let now_s = unix_now_s();

        let state_for = |domain: TrustDomain| match domain_digest(&root, domain) {
            Ok(current) => trust_state(
                current.as_deref(),
                grants.iter().find(|row| row.domain == domain.as_str()),
                now_s,
            ),
            Err(error) => {
                tracing::warn!(
                    %error,
                    workspace = %root.display(),
                    domain = domain.as_str(),
                    "cannot attest project asset domain; quarantining it"
                );
                // A recorded decision for this domain, on content we cannot read,
                // is `Changed`: the user must look again. No decision at all is
                // `Quarantined`.
                if grants.iter().any(|row| row.domain == domain.as_str()) {
                    WorkspaceTrustState::Changed
                } else {
                    WorkspaceTrustState::Quarantined
                }
            }
        };

        WorkspaceSecuritySnapshot {
            root: key,
            mcp: state_for(TrustDomain::Mcp),
            skills: state_for(TrustDomain::Skills),
            hooks: state_for(TrustDomain::Hooks),
            instructions: state_for(TrustDomain::Instructions),
            ex_workspace: state_for(TrustDomain::ExWorkspace),
            user_assets: WorkspaceTrustState::Absent,
        }
    }

    /// Trust one concrete project asset domain.
    pub fn trust_domain(&self, workspace: &Path, domain: TrustDomain) -> Result<bool, String> {
        Ok(!self.trust_domains(workspace, &[domain])?.is_empty())
    }

    /// Trust every present domain in `domains`.
    ///
    /// **One statement per domain.** Digests are computed first, and if any
    /// domain cannot be attested then no decision is recorded at all — the
    /// all-or-nothing property the caller relied on, now expressed as "we did
    /// not start writing" rather than "we rewrote the whole map once".
    pub fn trust_domains(
        &self,
        workspace: &Path,
        domains: &[TrustDomain],
    ) -> Result<Vec<TrustDomain>, String> {
        self.decide(
            workspace,
            domains,
            crate::db::workspace_trust::TrustEffect::Granted,
        )
    }

    /// Explicitly deny and record the human rejection for project asset domains.
    /// Prevents repeated trust gate nagging unless the content changes on disk.
    pub fn deny_domains(
        &self,
        workspace: &Path,
        domains: &[TrustDomain],
    ) -> Result<Vec<TrustDomain>, String> {
        self.decide(
            workspace,
            domains,
            crate::db::workspace_trust::TrustEffect::Denied,
        )
    }

    /// The one granting path. Both verbs differ only in the effect they record.
    fn decide(
        &self,
        workspace: &Path,
        domains: &[TrustDomain],
        effect: crate::db::workspace_trust::TrustEffect,
    ) -> Result<Vec<TrustDomain>, String> {
        use crate::db::workspace_trust::TrustEffect;

        let root = workspace_identity(workspace);
        let key = canonical_string(&root);

        // Attest everything first: a domain we cannot digest aborts the whole
        // decision before a single row is written.
        let mut decided = Vec::new();
        for &domain in domains {
            if let Some(digest) = domain_digest(&root, domain)? {
                decided.push((domain, digest));
            }
        }
        if decided.is_empty() {
            return Ok(Vec::new());
        }

        let now_s = unix_now_s();
        // A refusal has no lease: it stands until the content moves. A grant
        // carries the 30-day re-attestation deadline (RFC-0007 §7.3).
        let expires_at_s = match effect {
            TrustEffect::Granted => {
                now_s.saturating_add(crate::db::workspace_trust::GRANT_LEASE_TTL_SECS)
            }
            TrustEffect::Denied => 0,
        };

        for (domain, digest) in &decided {
            self.handle
                .upsert_workspace_trust_grant_blocking(
                    key.clone(),
                    domain.as_str().to_string(),
                    effect,
                    digest.clone(),
                    expires_at_s,
                )
                .map_err(|e| format!("cannot record workspace trust decision: {e}"))?;
        }
        Ok(decided.into_iter().map(|(domain, _)| domain).collect())
    }

    /// Revoke every project asset decision for a workspace. One statement.
    pub fn revoke_workspace(&self, workspace: &Path) -> Result<bool, String> {
        let key = canonical_string(&workspace_identity(workspace));
        self.handle
            .delete_workspace_trust_grants_blocking(key)
            .map_err(|e| format!("cannot revoke workspace trust: {e}"))
    }
}

fn workspace_identity(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn canonical_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn unix_now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn domain_digest(workspace: &Path, domain: TrustDomain) -> Result<Option<String>, String> {
    if domain == TrustDomain::UserAssets {
        return Ok(None);
    }
    let mut files = Vec::new();
    // The inventory is one table, in `nuo-protocol`, so the digest and the
    // governance check cannot disagree about what a domain covers. A local
    // `match` here is how the loader and the digest drifted once already.
    for relative in nuo_protocol::domain_paths(domain) {
        let entry_path = workspace.join(relative);
        collect_asset_files(workspace, &entry_path, &mut files)?;
    }

    // The projection key is inventory data, so this digest cannot disagree
    // with `ASSET_SOURCES` about which domains touch the shared config file.
    let config_projection = match nuo_protocol::config_projection_key(domain) {
        Some(key) => project_config_projection(workspace, key)?,
        None => None,
    };

    if files.is_empty() && config_projection.is_none() {
        return Ok(None);
    }
    compute_files_digest(files, config_projection)
}

fn compute_files_digest(
    mut files: Vec<(String, PathBuf)>,
    config_projection: Option<Vec<u8>>,
) -> Result<Option<String>, String> {
    files.sort();
    let mut hasher = Sha256::new();
    for (rel, abs) in files {
        hasher.update(rel.as_bytes());
        hasher.update([0]);
        let meta = std::fs::symlink_metadata(&abs).map_err(|error| {
            format!(
                "cannot inspect project asset path '{}': {error}",
                abs.display()
            )
        })?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "workspace asset path '{}' is a symlink; symlinked asset content cannot be trusted",
                abs.display()
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = meta.permissions().mode();
            // Normalize permissions using git convention: only the executable bit matters (100755 vs 100644).
            // This prevents spurious trust invalidation from local umask differences or editor atomic renames.
            let is_exec = (mode & 0o111) != 0;
            let normalized_mode: u32 = if is_exec { 0o100755 } else { 0o100644 };
            hasher.update(normalized_mode.to_le_bytes());
            hasher.update([0]);
        }
        let bytes = std::fs::read(&abs).map_err(|error| {
            format!(
                "cannot read project asset file content '{}': {error}",
                abs.display()
            )
        })?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update([0]);
        hasher.update(&bytes);
        hasher.update([0xff]);
    }
    if let Some(bytes) = config_projection {
        hasher.update(b".nuo/config.toml#projection");
        hasher.update([0]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update([0]);
        hasher.update(bytes);
        hasher.update([0xff]);
    }
    Ok(Some(format!("{:x}", hasher.finalize())))
}

/// Serialize only one project-config table into the domain digest. This keeps
/// a hook-only edit from invalidating an MCP grant (and vice versa) even though
/// both declarations share `.nuo/config.toml`.
fn project_config_projection(workspace: &Path, key: &str) -> Result<Option<Vec<u8>>, String> {
    let path = workspace.join(nuo_protocol::PROJECT_CONFIG_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "cannot read project configuration '{}': {error}",
                path.display()
            ));
        }
    };
    let parsed = toml::from_str::<toml::Value>(&text).map_err(|error| {
        format!(
            "cannot attest project configuration '{}': {error}",
            path.display()
        )
    })?;
    let Some(value) = parsed.get(key) else {
        return Ok(None);
    };
    serde_json::to_vec(value)
        .map(Some)
        .map_err(|error| format!("cannot serialize project [{key}] contribution: {error}"))
}

fn collect_asset_files(
    root: &Path,
    current: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let meta = match std::fs::symlink_metadata(current) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "cannot inspect project asset path '{}': {error}",
                current.display()
            ));
        }
    };
    if meta.file_type().is_symlink() {
        return Err(format!(
            "workspace asset path '{}' is a symlink; symlinked asset content cannot be trusted",
            current.display()
        ));
    }
    if meta.is_file() {
        let rel = current
            .strip_prefix(root)
            .map_err(|error| {
                format!(
                    "project asset path '{}' escaped root '{}': {error}",
                    current.display(),
                    root.display()
                )
            })?
            .to_string_lossy()
            .to_string();
        out.push((rel, current.to_path_buf()));
        return Ok(());
    }
    if meta.is_dir() {
        if let Some(name) = current.file_name().and_then(|s| s.to_str())
            && matches!(
                name,
                ".git"
                    | "node_modules"
                    | ".venv"
                    | "venv"
                    | "target"
                    | "__pycache__"
                    | ".pytest_cache"
            )
        {
            return Ok(());
        }
        let entries = std::fs::read_dir(current).map_err(|error| {
            format!(
                "cannot read project asset directory '{}': {error}",
                current.display()
            )
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                format!(
                    "cannot read project asset directory entry in '{}': {error}",
                    current.display()
                )
            })?;
            collect_asset_files(root, &entry.path(), out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

/// Project one user-plane decision into the presentation state the review
/// surface paints (`[INV-SEC-11]`: one projection, not a second state machine).
///
/// A user asset's *content* is its `AssetSpec` fingerprint, so `stored.digest`
/// and the caller-supplied `fingerprint` compare exactly as a project domain's
/// digest and its files compare. That is the whole reason the two planes share
/// one table: same column, same comparison, same outcomes.
#[must_use]
pub fn project_user_asset(
    stored: Option<&crate::db::workspace_trust::StoredTrustGrant>,
    fingerprint: &str,
    now_s: u64,
) -> WorkspaceTrustState {
    trust_state(Some(fingerprint), stored, now_s)
}

/// Fold every user-plane decision into one state for the snapshot's
/// `user_assets` column.
///
/// One asset awaiting review makes the plane await review: the user is being
/// asked about *this plane*, and answering about the ones already settled does
/// not discharge the question. `Absent` when there is nothing declared.
///
/// This replaces `compute_user_assets_trust`, which walked the config, asked the
/// second ledger per server, and derived a state from four `usize` counters. A
/// count-based derivation cannot distinguish "one asset changed" from "one asset
/// is quarantined and another is changed"; this function can, because it reads
/// the decisions instead of tallying them.
#[must_use]
pub fn aggregate_user_assets(
    declared: &[(String, String)],
    decisions: &[crate::db::workspace_trust::StoredTrustGrant],
    now_s: u64,
) -> WorkspaceTrustState {
    if declared.is_empty() {
        return WorkspaceTrustState::Absent;
    }
    let mut worst = WorkspaceTrustState::Trusted;
    for (domain, fingerprint) in declared {
        let stored = decisions.iter().find(|row| &row.domain == domain);
        let state = project_user_asset(stored, fingerprint, now_s);
        // Escalation order: a decision about *different* content outranks a
        // lapsed lease, which outranks an undecided asset, which outranks a
        // refusal. `Denied` is the least urgent because it is settled.
        worst = match (worst, state) {
            (WorkspaceTrustState::Changed, _) | (_, WorkspaceTrustState::Changed) => {
                WorkspaceTrustState::Changed
            }
            (WorkspaceTrustState::Expired, _) | (_, WorkspaceTrustState::Expired) => {
                WorkspaceTrustState::Expired
            }
            (WorkspaceTrustState::Quarantined, _) | (_, WorkspaceTrustState::Quarantined) => {
                WorkspaceTrustState::Quarantined
            }
            (WorkspaceTrustState::Denied, _) | (_, WorkspaceTrustState::Denied) => {
                WorkspaceTrustState::Denied
            }
            _ => WorkspaceTrustState::Trusted,
        };
    }
    worst
}

#[cfg(test)]
mod user_plane_tests {
    use super::*;
    use crate::db::workspace_trust::{StoredTrustGrant, TrustEffect};

    fn row(domain: &str, effect: TrustEffect, digest: &str, expires_at_s: u64) -> StoredTrustGrant {
        StoredTrustGrant {
            domain: domain.to_string(),
            effect,
            digest: digest.to_string(),
            expires_at_s,
            decided_at_s: 1,
        }
    }

    #[test]
    fn an_undecided_asset_is_quarantined_not_absent() {
        assert_eq!(
            project_user_asset(None, "fp", 100),
            WorkspaceTrustState::Quarantined
        );
    }

    #[test]
    fn a_matching_grant_is_trusted_and_a_moved_content_is_changed() {
        let granted = row("mcp:a", TrustEffect::Granted, "fp1", 10_000);
        assert_eq!(
            project_user_asset(Some(&granted), "fp1", 100),
            WorkspaceTrustState::Trusted
        );
        assert_eq!(
            project_user_asset(Some(&granted), "fp2", 100),
            WorkspaceTrustState::Changed,
            "a decision for different content does not transfer"
        );
    }

    #[test]
    fn a_lapsed_lease_is_expired_and_a_refusal_never_lapses() {
        let stale = row("mcp:a", TrustEffect::Granted, "fp1", 200);
        assert_eq!(
            project_user_asset(Some(&stale), "fp1", 300),
            WorkspaceTrustState::Expired
        );
        let refused = row("mcp:a", TrustEffect::Denied, "fp1", 0);
        assert_eq!(
            project_user_asset(Some(&refused), "fp1", 999_999),
            WorkspaceTrustState::Denied,
            "a refusal has no lease to lapse"
        );
    }

    #[test]
    fn one_asset_awaiting_review_makes_the_whole_plane_await_review() {
        let decisions = vec![
            row("mcp:fine", TrustEffect::Granted, "fp-fine", 10_000),
            row("mcp:moved", TrustEffect::Granted, "old", 10_000),
        ];
        let declared = vec![
            ("mcp:fine".to_string(), "fp-fine".to_string()),
            ("mcp:moved".to_string(), "new".to_string()),
        ];
        assert_eq!(
            aggregate_user_assets(&declared, &decisions, 100),
            WorkspaceTrustState::Changed
        );
    }

    #[test]
    fn changed_outranks_quarantined_which_outranks_denied() {
        let declared = vec![
            ("mcp:a".to_string(), "a".to_string()),
            ("mcp:b".to_string(), "b".to_string()),
        ];
        // `a` changed, `b` never decided.
        let decisions = vec![row("mcp:a", TrustEffect::Granted, "other", 10_000)];
        assert_eq!(
            aggregate_user_assets(&declared, &decisions, 100),
            WorkspaceTrustState::Changed
        );
        // `a` never decided, `b` refused.
        let decisions = vec![row("mcp:b", TrustEffect::Denied, "b", 0)];
        assert_eq!(
            aggregate_user_assets(&declared, &decisions, 100),
            WorkspaceTrustState::Quarantined
        );
    }

    #[test]
    fn no_declared_asset_is_absent() {
        assert_eq!(
            aggregate_user_assets(&[], &[], 100),
            WorkspaceTrustState::Absent
        );
    }

    #[test]
    fn snapshot_is_read_only_and_never_writes_grants() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ws = dir.path().join("project");
        std::fs::create_dir_all(ws.join(".nuo/skills")).unwrap();
        std::fs::write(ws.join("AGENTS.md"), "# rules").unwrap();
        std::fs::write(ws.join(".nuo/skills/demo.md"), "# skill").unwrap();

        let db_path = dir.path().join("trust.db");
        let store = WorkspaceSecurityStore::load_from(db_path.clone());
        let snap = store.snapshot(&ws);
        assert_eq!(snap.instructions, WorkspaceTrustState::Quarantined);
        assert_eq!(snap.skills, WorkspaceTrustState::Quarantined);

        let rows = store
            .handle
            .load_workspace_trust_grants_blocking(&canonical_string(&ws))
            .expect("load grants");
        assert!(
            rows.is_empty(),
            "reading workspace trust snapshot must not persist any grant rows ([INV-SEC-21])"
        );
    }
}
