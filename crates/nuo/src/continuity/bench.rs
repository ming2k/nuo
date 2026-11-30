//! `Bench`: the desk left behind for an entry key (ADR-0282).
//!
//! A bench is intentionally tiny — open thread ids plus the focused one. It is
//! **not** a cache of conversation (the server journal owns that), **not** a
//! copy of unsent input (the draft ledger owns that, ADR-0247), and **not** a
//! UI memory dump (layout geometry depends on terminal size and reflows).
//!
//! # Shape
//!
//! One JSON file per entry key under [`nuo_host::paths::Dirs::benches_dir`],
//! written atomically. One file per desk rather than one merged map, for the
//! same reasons the draft ledger is per thread: independent projects never
//! rewrite each other's entry, deleting a desk is an `unlink` rather than a
//! merge rule, and a truncated file costs exactly one desk.
//!
//! # Failure policy
//!
//! A bench is unsent *view* state, not history. An unreadable, malformed,
//! future-schema, or absent file yields "no bench" and the caller falls back to
//! a fresh thread. Restoring must never be able to block startup.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::entry::EntryKey;

/// The on-disk schema version of a bench file.
pub const BENCH_SCHEMA: u32 = 1;

/// How many open tabs a bench will persist.
///
/// Terminal tab bars beyond this are already unusable, and an unbounded list is
/// a file that grows without a reader. Restoring a truncated bench still beats
/// failing to restore one.
pub const MAX_OPEN_THREADS: usize = 64;

/// The persisted desktop of one entry key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bench {
    /// Schema version; a future number is treated as "no bench" rather than
    /// guessed at.
    #[serde(default = "default_schema")]
    pub schema: u32,
    /// Open thread ids, in tab order, deduplicated and bounded.
    #[serde(default)]
    pub open_threads: Vec<String>,
    /// The focused thread, if it is (or was) one of `open_threads`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_thread: Option<String>,
    /// Wall-clock seconds of the last write, for humans reading the file and
    /// for diagnostics.
    #[serde(default)]
    pub updated_at: u64,
}

fn default_schema() -> u32 {
    BENCH_SCHEMA
}

impl Default for Bench {
    fn default() -> Self {
        Self {
            schema: BENCH_SCHEMA,
            open_threads: Vec::new(),
            active_thread: None,
            updated_at: 0,
        }
    }
}

impl Bench {
    /// Build a bench, normalizing and bounding the tab set.
    pub fn new(open_threads: Vec<String>, active_thread: Option<String>) -> Self {
        let mut bench = Self::default();
        bench.set_tabs(open_threads, active_thread);
        bench
    }

    /// Replace the tab set with `open_threads`, preserving focus when it is
    /// still open and otherwise focusing the first remaining tab.
    ///
    /// Normalization is the only place tab list invariants are established:
    /// deduplicated in first-seen order, bounded by [`MAX_OPEN_THREADS`], and
    /// `active_thread` is always a member (or absent when the desk is empty).
    pub fn set_tabs(&mut self, open_threads: Vec<String>, active_thread: Option<String>) {
        let mut seen = std::collections::BTreeSet::new();
        let mut normalized: Vec<String> = Vec::new();
        for id in open_threads {
            if id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            normalized.push(id);
            if normalized.len() == MAX_OPEN_THREADS {
                break;
            }
        }
        let focus = active_thread.filter(|id| seen.contains(id));
        self.active_thread = focus.or_else(|| normalized.first().cloned());
        self.open_threads = normalized;
    }

    /// The tab that a restore should subscribe first (`[INV-CONT-05]`).
    pub fn focus_target(&self) -> Option<&str> {
        self.active_thread
            .as_deref()
            .or_else(|| self.open_threads.first().map(String::as_str))
    }

    /// Whether the bench names no thread and is therefore not worth restoring.
    pub fn is_empty(&self) -> bool {
        self.open_threads.is_empty()
    }

    /// Retire thread ids that the server reported as gone (`[INV-CONT-05]`),
    /// returning `true` when the bench changed.
    pub fn retire_gone(&mut self, gone: &[String]) -> bool {
        if gone.is_empty() {
            return false;
        }
        let before = self.open_threads.clone();
        let focus = self.active_thread.clone();
        let kept: Vec<String> = before
            .iter()
            .filter(|id| !gone.iter().any(|g| g == *id))
            .cloned()
            .collect();
        self.set_tabs(kept, focus);
        self.open_threads != before
    }

    /// Whether the file was written by a schema this build understands.
    fn is_current_schema(&self) -> bool {
        self.schema == BENCH_SCHEMA
    }

    /// Stamp `updated_at` with the current wall clock.
    fn stamp(&mut self) {
        self.updated_at = now_secs();
    }
}

/// Read/write access to the per-entry bench files.
#[derive(Debug, Clone)]
pub struct BenchStore {
    root: PathBuf,
}

impl Default for BenchStore {
    fn default() -> Self {
        Self::new(nuo_host::paths::get().benches_dir())
    }
}

impl BenchStore {
    /// A store rooted at an explicit directory (tests, sandboxes).
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The bench file for `entry`.
    pub fn path(&self, entry: &EntryKey) -> PathBuf {
        self.root.join(format!("{}.json", entry.encode()))
    }

    /// Load a bench, or `None` when there is no usable one.
    ///
    /// Every failure mode — missing file, unreadable file, malformed JSON, a
    /// future schema — collapses to `None` with a warning. None of them may
    /// fail a startup.
    pub fn load(&self, entry: &EntryKey) -> Option<Bench> {
        let path = self.path(entry);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "bench unreadable; ignoring");
                return None;
            }
        };
        match serde_json::from_slice::<Bench>(&bytes) {
            Ok(bench) if bench.is_current_schema() => Some(bench),
            Ok(bench) => {
                tracing::warn!(
                    path = %path.display(),
                    schema = bench.schema,
                    "bench schema is not current; ignoring"
                );
                None
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "bench malformed; ignoring");
                None
            }
        }
    }

    /// Persist a bench atomically. Returns the write failure for callers that
    /// want to log it; a bench write must never fail a frame.
    pub fn save(&self, entry: &EntryKey, bench: &mut Bench) -> Result<(), String> {
        bench.schema = BENCH_SCHEMA;
        bench.stamp();
        nuo_host::fsutil::atomic_write_json(&self.path(entry), bench)
    }

    /// Record the current tab set and focus for `entry`.
    ///
    /// An empty tab set deletes the file instead of writing an empty bench: a
    /// closed desk should restore nothing, and leaving a stub around would make
    /// "no bench" indistinguishable from "a desk someone deliberately cleared".
    pub fn record(
        &self,
        entry: &EntryKey,
        open_threads: Vec<String>,
        active_thread: Option<String>,
    ) -> Result<(), String> {
        let mut bench = Bench::new(open_threads, active_thread);
        if bench.is_empty() {
            return self.clear(entry);
        }
        self.save(entry, &mut bench)
    }

    /// Forget the desk for `entry`.
    pub fn clear(&self, entry: &EntryKey) -> Result<(), String> {
        let path = self.path(entry);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("could not remove {}: {error}", path.display())),
        }
    }

    /// Retire the given thread ids from `entry`'s bench, if it has one.
    ///
    /// Called when the server answers `ERR_SESSION_GONE` for a restored tab, so
    /// a desk self-heals instead of offering dead tabs forever.
    pub fn retire(&self, entry: &EntryKey, gone: &[String]) -> Result<(), String> {
        let Some(mut bench) = self.load(entry) else {
            return Ok(());
        };
        if !bench.retire_gone(gone) {
            return Ok(());
        }
        if bench.is_empty() {
            return self.clear(entry);
        }
        self.save(entry, &mut bench)
    }
}

/// Seconds since the Unix epoch, saturating at 0 before it.
pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> EntryKey {
        EntryKey::Project {
            bucket: "0123456789abcdef".into(),
        }
    }

    fn store() -> (tempfile::TempDir, BenchStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = BenchStore::new(dir.path().to_path_buf());
        (dir, store)
    }

    #[test]
    fn tabs_are_deduplicated_bounded_and_focus_is_always_a_member() {
        let mut bench = Bench::new(
            vec!["a".into(), "b".into(), "a".into(), String::new()],
            Some("b".into()),
        );
        assert_eq!(bench.open_threads, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(bench.active_thread.as_deref(), Some("b"));

        // Focus on a non-member falls back to the first tab, never to a phantom.
        bench.set_tabs(vec!["x".into(), "y".into()], Some("ghost".into()));
        assert_eq!(bench.active_thread.as_deref(), Some("x"));

        // An empty desk has no focus at all.
        bench.set_tabs(Vec::new(), Some("x".into()));
        assert!(bench.is_empty());
        assert_eq!(bench.active_thread, None);

        // The tab list is bounded.
        let many: Vec<String> = (0..MAX_OPEN_THREADS + 20)
            .map(|i| format!("t{i}"))
            .collect();
        bench.set_tabs(many, None);
        assert_eq!(bench.open_threads.len(), MAX_OPEN_THREADS);
    }

    #[test]
    fn a_bench_round_trips_through_disk() {
        let (_dir, store) = store();
        store
            .record(
                &entry(),
                vec!["th_1".into(), "th_2".into()],
                Some("th_2".into()),
            )
            .unwrap();
        let loaded = store.load(&entry()).expect("bench should load");
        assert_eq!(loaded.open_threads, vec!["th_1", "th_2"]);
        assert_eq!(loaded.focus_target(), Some("th_2"));
        assert!(loaded.updated_at > 0);
    }

    #[test]
    fn recording_an_empty_desk_deletes_it_rather_than_writing_a_stub() {
        let (_dir, store) = store();
        store.record(&entry(), vec!["th_1".into()], None).unwrap();
        assert!(store.path(&entry()).exists());
        store.record(&entry(), Vec::new(), None).unwrap();
        assert!(!store.path(&entry()).exists());
        assert!(store.load(&entry()).is_none());
    }

    #[test]
    fn corrupt_or_future_benches_degrade_to_no_bench_instead_of_failing() {
        let (_dir, store) = store();
        let path = store.path(&entry());

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ this is not json").unwrap();
        assert!(store.load(&entry()).is_none(), "malformed must not panic");

        std::fs::write(
            &path,
            br#"{"schema": 999, "open_threads": ["x"], "active_thread": "x"}"#,
        )
        .unwrap();
        assert!(
            store.load(&entry()).is_none(),
            "a future schema must not be guessed at"
        );

        std::fs::remove_file(&path).unwrap();
        assert!(store.load(&entry()).is_none(), "absent is not an error");
    }

    #[test]
    fn gone_threads_are_retired_and_focus_moves_on() {
        let (_dir, store) = store();
        store
            .record(
                &entry(),
                vec!["th_1".into(), "th_2".into(), "th_3".into()],
                Some("th_2".into()),
            )
            .unwrap();

        store.retire(&entry(), &["th_2".to_string()]).unwrap();
        let loaded = store.load(&entry()).unwrap();
        assert_eq!(loaded.open_threads, vec!["th_1", "th_3"]);
        assert_eq!(
            loaded.focus_target(),
            Some("th_1"),
            "focus must move to a surviving tab rather than dangle"
        );
    }

    #[test]
    fn retiring_every_tab_clears_the_bench() {
        let (_dir, store) = store();
        store.record(&entry(), vec!["th_1".into()], None).unwrap();
        store.retire(&entry(), &["th_1".to_string()]).unwrap();
        assert!(store.load(&entry()).is_none());
    }

    #[test]
    fn entries_persist_to_distinct_files() {
        let (_dir, store) = store();
        let other = EntryKey::Project {
            bucket: "fedcba9876543210".into(),
        };
        store.record(&entry(), vec!["a".into()], None).unwrap();
        store.record(&other, vec!["b".into()], None).unwrap();
        assert_eq!(store.load(&entry()).unwrap().open_threads, vec!["a"]);
        assert_eq!(store.load(&other).unwrap().open_threads, vec!["b"]);
    }
}
