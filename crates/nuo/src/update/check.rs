//! Rate-limited background release check (ADR-0284 `[INV-UPD-07]`).
//!
//! An interactive client may ask "is there a newer Nuo?" once a day. That is
//! the *entire* scope of this module: it never downloads, never installs, and
//! never blocks. Three constraints make it safe to run at startup:
//!
//! - **Off the critical path.** [`spawn`] returns immediately; the result lands
//!   in the cache file for whoever looks later.
//! - **Silent on failure.** Offline, captive portal, DNS failure, a manifest
//!   the pipeline has not published yet — all of them are "no news", not an
//!   error the user has to dismiss.
//! - **Opt-out by context.** A dev build, a headless run, and CI must not phone
//!   home, so those never even spawn the task.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// How long a recorded check stays fresh.
pub const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// The environment variable that disables the check outright.
pub const DISABLE_ENV: &str = "NUO_NO_UPDATE_CHECK";

/// The cached outcome of the most recent check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRecord {
    /// Seconds since the Unix epoch when the check ran.
    pub checked_at: u64,
    /// The newest version the manifest advertised at that moment.
    pub latest: String,
    /// The version that performed the check.
    pub current: String,
}

impl CheckRecord {
    /// Whether `latest` is newer than `current`.
    pub fn update_available(&self) -> bool {
        match (
            semver_like(&self.latest),
            semver_like(&self.current),
        ) {
            (Some(latest), Some(current)) => latest > current,
            _ => self.latest.trim() != self.current.trim(),
        }
    }

    /// Whether this record is still inside [`CHECK_INTERVAL`].
    pub fn is_fresh(&self, now: u64) -> bool {
        now.saturating_sub(self.checked_at) < CHECK_INTERVAL.as_secs()
    }
}

/// Parse a version tuple for comparison.
fn semver_like(raw: &str) -> Option<(u64, u64, u64)> {
    let core = raw.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next().unwrap_or(core);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

/// Load the cached record, if any.
pub fn load(path: &Path) -> Option<CheckRecord> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Persist a record. Best-effort: a cache that cannot be written is not an
/// error worth reporting.
pub fn store(path: &Path, record: &CheckRecord) {
    if let Err(error) = nuo_host::fsutil::atomic_write_json(path, record) {
        tracing::debug!(%error, "could not persist the update check cache");
    }
}

/// Whether this process should perform a background check at all.
///
/// Disabled for dev builds (`NUO_DEV`), when the user opted out, and when
/// stdout is not a terminal (headless runs and CI). A check is a courtesy, and
/// a courtesy that runs in a pipeline is a nuisance.
pub fn enabled() -> bool {
    if std::env::var_os(DISABLE_ENV).is_some() {
        return false;
    }
    if std::env::var("NUO_DEV").map(|v| v != "0").unwrap_or(false) {
        return false;
    }
    if cfg!(debug_assertions) && std::env::var("NUO_DEV").is_err() {
        return false;
    }
    use std::io::IsTerminal;
    std::io::stdout().is_terminal()
}

/// Spawn a background check if one is due.
///
/// Returns the cached record immediately when it is still fresh, so a caller
/// can render a "new version available" affordance without waiting on the
/// network.
pub fn spawn(cache_path: &Path) -> Option<CheckRecord> {
    let cached = load(cache_path);
    if !enabled() {
        return cached;
    }
    let now = now_secs();
    if cached.as_ref().is_some_and(|record| record.is_fresh(now)) {
        return cached;
    }

    let path = cache_path.to_path_buf();
    tokio::spawn(async move {
        let manifest_url = super::manifest::ReleaseManifest::endpoint();
        let Ok(manifest) = super::fetch_manifest(&manifest_url).await else {
            // No news is not an error: offline and unpublished are the same
            // outcome for a courtesy check.
            return;
        };
        let record = CheckRecord {
            checked_at: now_secs(),
            latest: manifest.version_trimmed().to_string(),
            current: env!("CARGO_PKG_VERSION").to_string(),
        };
        store(&path, &record);
    });

    cached
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_round_trips_and_compares_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-check.json");
        let record = CheckRecord {
            checked_at: 1_000,
            latest: "v0.0.109".into(),
            current: "0.0.108".into(),
        };
        store(&path, &record);
        assert_eq!(load(&path), Some(record.clone()));
        assert!(record.update_available());

        let same = CheckRecord {
            latest: "0.0.108".into(),
            current: "0.0.108".into(),
            ..record.clone()
        };
        assert!(!same.update_available());

        let older = CheckRecord {
            latest: "0.0.107".into(),
            current: "0.0.108".into(),
            ..record
        };
        assert!(!older.update_available());
    }

    #[test]
    fn freshness_is_bounded_by_the_check_interval() {
        let record = CheckRecord {
            checked_at: 10_000,
            latest: "1.0.0".into(),
            current: "1.0.0".into(),
        };
        assert!(record.is_fresh(10_000));
        assert!(record.is_fresh(10_000 + CHECK_INTERVAL.as_secs() - 1));
        assert!(!record.is_fresh(10_000 + CHECK_INTERVAL.as_secs()));
        // A clock that jumped backwards does not make a record stale forever.
        assert!(record.is_fresh(9_000));
    }

    #[test]
    fn a_missing_or_corrupt_cache_is_simply_no_news() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nope.json");
        assert_eq!(load(&path), None);

        std::fs::write(&path, b"{ not json").unwrap();
        assert_eq!(load(&path), None);
    }

    #[test]
    fn unparseable_versions_fall_back_to_inequality() {
        let record = CheckRecord {
            checked_at: 0,
            latest: "nightly".into(),
            current: "0.0.108".into(),
        };
        assert!(record.update_available());
    }
}
