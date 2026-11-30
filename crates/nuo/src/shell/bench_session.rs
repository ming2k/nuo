//! The bench session: one window's live relationship to its desk (ADR-0282).
//!
//! The `Bench` on disk is the durable record; this is the in-process mirror
//! that decides *when* to write it. Keeping the decision here rather than at
//! each tab mutation site is what makes the feature cheap: every mutation path
//! (user tab action, server-driven mount, restored tab retirement) already
//! funnels through one frame boundary, so one comparison there catches them
//! all.
//!
//! # Write policy
//!
//! - A **secondary** window never writes. Its desk belongs to the primary
//!   window (`[INV-CONT-04]`), and a second writer would clobber the primary's
//!   tab set with its own.
//! - A **primary** window writes only when the tab signature actually changed,
//!   so a scroll or a keystroke never turns into a file write.
//! - A non-thread view (dashboard, settings) does not erase a real desk.
//! - A failure is logged and retried on the next change; it never fails a
//!   frame.

use crate::continuity::{BenchStore, EntryKey, LeaseOutcome};

/// What a window knows about its own desk.
#[derive(Debug, Default)]
pub struct BenchSession {
    /// The entry this window belongs to, once the launch context is resolved.
    entry: Option<EntryKey>,
    /// Whether this window may persist the desk.
    primary: bool,
    /// The store, present only for a primary window.
    store: Option<BenchStore>,
    /// The last signature written (or adopted from a restore), so unchanged
    /// frames are free.
    last: Option<(Vec<String>, Option<String>)>,
}

impl BenchSession {
    /// A session that never persists anything.
    ///
    /// Used by dashboard/settings launches, tests, and any process without a
    /// resolved entry: no desk, no writes.
    pub fn detached() -> Self {
        Self::default()
    }

    /// Bind this window to `entry`.
    ///
    /// Only a primary lease may write; the lease outcome is the sole caller
    /// that answers it.
    pub fn attach(entry: EntryKey, outcome: &LeaseOutcome) -> Self {
        match outcome {
            LeaseOutcome::Primary(_) => Self::with_store(entry, BenchStore::default(), true),
            LeaseOutcome::Secondary => Self {
                entry: Some(entry),
                primary: false,
                store: None,
                last: None,
            },
        }
    }

    /// Bind to explicit components (tests and sandboxes).
    pub fn with_store(entry: EntryKey, store: BenchStore, primary: bool) -> Self {
        Self {
            entry: Some(entry),
            primary,
            store: primary.then_some(store),
            last: None,
        }
    }

    /// Whether this window writes the desk.
    pub fn is_primary(&self) -> bool {
        self.primary
    }

    /// The entry this window belongs to.
    pub fn entry(&self) -> Option<&EntryKey> {
        self.entry.as_ref()
    }

    /// Adopt a signature that was just restored, so the first frame after a
    /// restore is not mistaken for a change and rewritten.
    pub fn adopt(&mut self, open: Vec<String>, active: Option<String>) {
        self.last = Some((open, active));
    }

    /// Persist the desk when the tab signature has changed.
    pub fn sync(&mut self, signature: (Vec<String>, Option<String>)) {
        let (Some(store), Some(entry)) = (self.store.as_ref(), self.entry.as_ref()) else {
            return;
        };
        let (open, active) = signature;
        if open.is_empty() {
            // No thread tabs in this viewport (dashboard, settings, or a view
            // whose thread tabs were all dropped). Never infer "the user cleared
            // their desk" from that: a bench is cleaned by explicit retirement
            // (`[INV-CONT-05]`), and a stale entry self-heals on restore.
            return;
        }
        if self
            .last
            .as_ref()
            .is_some_and(|(last_open, last_active)| *last_open == open && *last_active == active)
        {
            return;
        }
        if let Err(error) = store.record(entry, open.clone(), active.clone()) {
            tracing::warn!(%error, "could not persist the bench; will retry on the next change");
            return;
        }
        self.last = Some((open, active));
    }

    /// Retire thread ids the server reported as gone.
    ///
    /// Called when a restore finds a dead thread, so the desk self-heals rather
    /// than offering a dead tab forever (`[INV-CONT-05]`).
    pub fn retire(&mut self, gone: &[String]) {
        let (Some(store), Some(entry)) = (self.store.as_ref(), self.entry.as_ref()) else {
            return;
        };
        if let Err(error) = store.retire(entry, gone) {
            tracing::warn!(%error, "could not retire restored threads from the bench");
            return;
        }
        if let Some((open, active)) = self.last.take() {
            let kept: Vec<String> = open
                .into_iter()
                .filter(|id| !gone.iter().any(|gone| gone == id))
                .collect();
            self.last = Some((kept, active.filter(|id| gone.iter().all(|gone| gone != id))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, BenchStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = BenchStore::new(dir.path().to_path_buf());
        (dir, store)
    }

    fn entry(tag: &str) -> EntryKey {
        EntryKey::Project {
            bucket: tag.to_string(),
        }
    }

    fn signature(ids: &[&str], active: Option<&str>) -> (Vec<String>, Option<String>) {
        (
            ids.iter().map(|id| id.to_string()).collect(),
            active.map(str::to_string),
        )
    }

    #[test]
    fn a_secondary_window_never_writes_the_desk() {
        let (_dir, store) = store();
        let mut session = BenchSession::with_store(entry("desk-secondary"), store.clone(), false);
        session.sync(signature(&["th_1"], Some("th_1")));
        assert!(store.load(&entry("desk-secondary")).is_none());
        assert!(!session.is_primary());
    }

    #[test]
    fn an_unchanged_desk_is_never_rewritten() {
        let (_dir, store) = store();
        let mut session = BenchSession::with_store(entry("desk-idempotent"), store.clone(), true);
        session.sync(signature(&["th_1", "th_2"], Some("th_2")));
        let first = store.load(&entry("desk-idempotent")).unwrap();
        // A second identical frame must be a no-op, not another write; the
        // timestamp is the observable difference.
        session.sync(signature(&["th_1", "th_2"], Some("th_2")));
        let second = store.load(&entry("desk-idempotent")).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn changing_tabs_updates_the_desk() {
        let (_dir, store) = store();
        let mut session = BenchSession::with_store(entry("desk-change"), store.clone(), true);
        session.sync(signature(&["th_1"], Some("th_1")));
        session.sync(signature(&["th_1", "th_2"], Some("th_2")));
        let bench = store.load(&entry("desk-change")).unwrap();
        assert_eq!(bench.open_threads, vec!["th_1", "th_2"]);
        assert_eq!(bench.focus_target(), Some("th_2"));
    }

    #[test]
    fn a_non_thread_view_does_not_erase_a_real_desk() {
        let (_dir, store) = store();
        let mut session = BenchSession::with_store(entry("desk-view"), store.clone(), true);
        session.sync(signature(&["th_1"], Some("th_1")));
        // Dashboard / settings: no thread ids at all.
        session.sync(signature(&[], None));
        assert!(
            store.load(&entry("desk-view")).is_some(),
            "opening the dashboard must not forget the user's threads"
        );
    }

    #[test]
    fn retiring_gone_threads_heals_the_desk() {
        let (_dir, store) = store();
        let mut session = BenchSession::with_store(entry("desk-retire"), store.clone(), true);
        session.sync(signature(&["th_1", "th_2"], None));
        session.retire(&["th_1".to_string()]);
        let bench = store.load(&entry("desk-retire")).unwrap();
        assert_eq!(bench.open_threads, vec!["th_2"]);
    }

    #[test]
    fn adopting_a_restored_signature_avoids_a_redundant_write() {
        let (_dir, store) = store();
        let mut session = BenchSession::with_store(entry("desk-adopt"), store.clone(), true);
        session.adopt(vec!["th_1".to_string()], Some("th_1".to_string()));
        session.sync(signature(&["th_1"], Some("th_1")));
        assert!(
            store.load(&entry("desk-adopt")).is_none(),
            "restoring the same desk must not write it back"
        );
    }

    #[test]
    fn a_detached_session_is_inert() {
        let mut session = BenchSession::detached();
        session.sync(signature(&["th_1"], Some("th_1")));
        session.retire(&["th_1".to_string()]);
        assert!(session.entry().is_none());
        assert!(!session.is_primary());
    }
}
