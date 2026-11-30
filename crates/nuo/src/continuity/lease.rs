//! `EntryLease`: which window owns a desk (ADR-0282 §5).
//!
//! Two terminals in one project are a deliberate request for **independent
//! viewports over shared threads**. The server already shares the threads; what
//! must not be shared is the desk. Without arbitration, the second window would
//! either clone the first window's tabs (two identical desks fighting over
//! focus) or overwrite the first window's bench on exit.
//!
//! The arbiter is an OS advisory file lock, not a PID file or a heartbeat:
//!
//! - the kernel releases it when the holder dies, including `kill -9`, so there
//!   is no stale-lease recovery to write and no way to inherit a dead owner;
//! - it is per entry key, so projects never contend with each other;
//! - it lives in the instance directory beside the server's own locks, where
//!   every Nuo process already agrees on path resolution.
//!
//! A window that cannot take the lease is a **secondary** window: it opens
//! clean and leaves the primary's bench alone. It still gets a precise
//! per-window restore across its own `/restart` through the handoff ticket
//! (ADR-0283), which does not depend on the lease.

use std::path::PathBuf;

use super::entry::EntryKey;

/// The outcome of claiming a desk.
#[derive(Debug)]
pub enum LeaseOutcome {
    /// This window owns the desk and may restore and persist its bench.
    Primary(EntryLease),
    /// Another live window owns the desk; open clean and never overwrite it.
    Secondary,
}

/// A held lease. Dropping it releases the desk for the next window.
#[derive(Debug)]
pub struct EntryLease {
    _lock: nuo_host::lock::ProcessLock,
    path: PathBuf,
}

impl EntryLease {
    /// The lock file backing this lease (diagnostics and tests).
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

/// The lease path for `entry`.
///
/// Deliberately *not* under the state directory: this is live runtime
/// coordination, so it belongs in the instance dir beside `server.lock`, where
/// it is discarded with the rest of the ephemeral instance state.
pub fn lease_path(entry: &EntryKey) -> PathBuf {
    nuo_host::paths::get()
        .instance_dir()
        .join(format!("bench-{}.lock", entry.encode()))
}

/// Claim the desk for `entry` without blocking.
///
/// A lock acquisition failure is read as "another window holds it", which is
/// exactly how the server's own spawn lock is read. A failure to *create* the
/// lock file is also treated as secondary: refusing to start a TUI because a
/// state directory is unwritable would be a far worse outcome than a bench that
/// simply is not restored.
pub fn acquire(entry: &EntryKey) -> LeaseOutcome {
    let path = lease_path(entry);
    match nuo_host::lock::ProcessLock::acquire(&path) {
        Ok(lock) => LeaseOutcome::Primary(EntryLease { _lock: lock, path }),
        Err(_) => LeaseOutcome::Secondary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(tag: &str) -> EntryKey {
        EntryKey::Remote {
            bucket: tag.to_string(),
        }
    }

    #[test]
    fn a_desk_has_exactly_one_primary_window() {
        let first = acquire(&entry("lease-test-primary"));
        assert!(matches!(first, LeaseOutcome::Primary(_)));

        // A second claimant while the first is held is secondary.
        let second = acquire(&entry("lease-test-primary"));
        assert!(matches!(second, LeaseOutcome::Secondary));

        // Releasing the first hands the desk to the next claimant.
        drop(first);
        let third = acquire(&entry("lease-test-primary"));
        assert!(matches!(third, LeaseOutcome::Primary(_)));
    }

    #[test]
    fn distinct_entries_never_contend() {
        let a = acquire(&entry("lease-test-a"));
        let b = acquire(&entry("lease-test-b"));
        assert!(matches!(a, LeaseOutcome::Primary(_)));
        assert!(matches!(b, LeaseOutcome::Primary(_)));
    }

    #[test]
    fn the_lease_lives_beside_the_server_locks_not_in_state() {
        let path = lease_path(&entry("lease-test-path"));
        let instance = nuo_host::paths::get().instance_dir();
        assert_eq!(path.parent(), Some(instance.as_path()));
        assert!(
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("bench-remote:")),
            "lease names carry the entry kind so two kinds cannot collide"
        );
    }
}
