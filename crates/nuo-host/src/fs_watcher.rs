//! Platform-agnostic, kernel-level reactive filesystem watcher (ADR-0278).
//!
//! Uses OS-native notification backends (Linux inotify, macOS FSEvents/kqueue,
//! Windows IOCP/ReadDirectoryChangesW) via [`notify`] with an integrated async
//! debouncing layer to produce high-signal, burst-coalesced filesystem change
//! events.
//!
//! [`FsWatcher`] is a cloneable, thread-safe multiplexed hub backed by a
//! **single** OS kernel watcher instance (one Linux `inotify` fd). Callers
//! register paths exclusively through RAII [`WatchSubscription`] handles
//! created by [`FsWatcher::subscribe`]:
//! - Identical roots share a single kernel watch descriptor via reference
//!   counting (`[INV-WATCH-02]`).
//! - Mode upgrades (`NonRecursive` → `Recursive`) and downgrades
//!   (`Recursive` → `NonRecursive`) are coordinated automatically.
//! - Dropping a [`WatchSubscription`] decrements refcounts and calls `unwatch`
//!   immediately when a path's refcount reaches zero.
//! - [`WatchSubscription::recv`] delivers only events matching that
//!   subscription's registered roots (`[INV-WATCH-04]`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify::{Event, PollWatcher, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::{broadcast, mpsc};

/// Semantic category of a detected filesystem change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FsEventKind {
    /// Files or directories created or modified.
    Modified,
    /// Files or directories deleted.
    Removed,
    /// Any other filesystem event (or a lag-recovery resync).
    Any,
}

/// A debounced, platform-independent filesystem event.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FsEvent {
    /// Unique paths affected by this event batch.
    pub paths: Vec<PathBuf>,
    /// Coarse classification of the batch.
    pub kind: FsEventKind,
}

/// Normalize a watch root so aliases/symlinks share one refcount entry.
fn normalize_watch_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

struct WatchEntry {
    non_recursive_refs: usize,
    recursive_refs: usize,
    active_mode: RecursiveMode,
}

impl WatchEntry {
    fn total_refs(&self) -> usize {
        self.non_recursive_refs + self.recursive_refs
    }
}

struct WatcherState {
    watcher: Box<dyn Watcher + Send>,
    entries: HashMap<PathBuf, WatchEntry>,
}

struct FsWatcherInner {
    state: Mutex<WatcherState>,
    events_tx: broadcast::Sender<FsEvent>,
    debounce_task: tokio::task::JoinHandle<()>,
}

impl FsWatcherInner {
    fn acquire_watch(&self, key: PathBuf, recursive: bool) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let WatcherState { watcher, entries } = &mut *state;
        if let Some(entry) = entries.get_mut(&key) {
            if recursive && entry.active_mode == RecursiveMode::NonRecursive {
                // Explicitly unwatch before re-watching in Recursive mode so
                // every platform backend (inotify/kqueue/FSEvents/IOCP)
                // transitions cleanly without relying on overwrite semantics.
                let _ = watcher.unwatch(&key);
                if let Err(e) = watcher.watch(&key, RecursiveMode::Recursive) {
                    // Best-effort restore the previous NonRecursive watch for
                    // existing subscribers before propagating the error.
                    let _ = watcher.watch(&key, RecursiveMode::NonRecursive);
                    return Err(format!("failed to upgrade watch '{}': {e}", key.display()));
                }
                entry.active_mode = RecursiveMode::Recursive;
            }
            if recursive {
                entry.recursive_refs += 1;
            } else {
                entry.non_recursive_refs += 1;
            }
            return Ok(());
        }

        let mode = if recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        watcher
            .watch(&key, mode)
            .map_err(|e| format!("failed to watch path '{}': {e}", key.display()))?;
        entries.insert(
            key,
            WatchEntry {
                non_recursive_refs: usize::from(!recursive),
                recursive_refs: usize::from(recursive),
                active_mode: mode,
            },
        );
        Ok(())
    }

    fn release_watch(&self, key: &Path, recursive: bool) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let WatcherState { watcher, entries } = &mut *state;
        let Some(entry) = entries.get_mut(key) else {
            return;
        };
        if recursive {
            entry.recursive_refs = entry.recursive_refs.saturating_sub(1);
        } else {
            entry.non_recursive_refs = entry.non_recursive_refs.saturating_sub(1);
        }

        if entry.total_refs() == 0 {
            let _ = watcher.unwatch(key);
            entries.remove(key);
        } else if entry.active_mode == RecursiveMode::Recursive
            && entry.recursive_refs == 0
            && entry.non_recursive_refs > 0
        {
            // Downgrade from recursive to non-recursive to release subdirectory
            // watch descriptors that are no longer needed.
            let _ = watcher.unwatch(key);
            match watcher.watch(key, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    entry.active_mode = RecursiveMode::NonRecursive;
                }
                Err(error) => {
                    tracing::debug!(
                        path = %key.display(),
                        %error,
                        "failed to downgrade watch to non-recursive; removing stale entry"
                    );
                    entries.remove(key);
                }
            }
        }
    }
}

impl Drop for FsWatcherInner {
    fn drop(&mut self) {
        self.debounce_task.abort();
    }
}

/// A cloneable, multiplexed reactive filesystem watcher backed by a single OS
/// kernel watcher instance (ADR-0278 `[INV-WATCH-01]`).
#[derive(Clone)]
pub struct FsWatcher {
    inner: Arc<FsWatcherInner>,
}

impl FsWatcher {
    /// Default debounce window to coalesce rapid sequential filesystem writes
    /// (e.g. atomic editor saves).
    pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(200);

    /// Broadcast channel capacity for coalesced filesystem event batches.
    const BROADCAST_CAPACITY: usize = 128;

    /// Upper bound on distinct paths buffered in a single debounce batch so a
    /// noisy tree (e.g. a build) cannot grow memory without bound.
    const MAX_PENDING_PATHS: usize = 4096;

    /// Maximum wait before flushing a continuously-active debounce batch
    /// (`debounce * MAX_DEBOUNCE_MULTIPLIER`), preventing trailing-edge
    /// starvation under sustained writes.
    const MAX_DEBOUNCE_MULTIPLIER: u32 = 4;

    /// Create a new multiplexed filesystem watcher hub with the specified
    /// debounce interval.
    pub fn new(debounce: Duration) -> Result<Self, String> {
        let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<notify::Result<Event>>();
        let (events_tx, _) = broadcast::channel::<FsEvent>(Self::BROADCAST_CAPACITY);

        let tx = raw_tx.clone();
        let watcher: Box<dyn Watcher + Send> = match RecommendedWatcher::new(
            move |res| {
                let _ = tx.send(res);
            },
            notify::Config::default(),
        ) {
            Ok(w) => Box::new(w),
            Err(e) => {
                tracing::warn!("kernel watcher unavailable ({e}), falling back to poll watcher");
                Box::new(
                    PollWatcher::new(
                        move |res| {
                            let _ = raw_tx.send(res);
                        },
                        notify::Config::default().with_poll_interval(debounce),
                    )
                    .map_err(|err| format!("failed to initialize filesystem watcher: {err}"))?,
                )
            }
        };

        let bcast_tx = events_tx.clone();
        let max_wait = debounce
            .saturating_mul(Self::MAX_DEBOUNCE_MULTIPLIER)
            .max(debounce);
        let debounce_task = tokio::spawn(async move {
            let mut pending_paths: HashSet<PathBuf> = HashSet::new();
            let mut pending_is_removal = false;
            let mut batch_started_at: Option<tokio::time::Instant> = None;
            let mut flush_deadline: Option<tokio::time::Instant> = None;

            let flush = |pending: &mut HashSet<PathBuf>,
                         is_removal: &mut bool,
                         started: &mut Option<tokio::time::Instant>,
                         deadline: &mut Option<tokio::time::Instant>| {
                if pending.is_empty() {
                    return;
                }
                let paths: Vec<PathBuf> = pending.drain().collect();
                let kind = if *is_removal {
                    FsEventKind::Removed
                } else {
                    FsEventKind::Modified
                };
                *is_removal = false;
                *started = None;
                *deadline = None;
                let _ = bcast_tx.send(FsEvent { paths, kind });
            };

            loop {
                let sleep_fut = async {
                    match flush_deadline {
                        Some(deadline) => tokio::time::sleep_until(deadline).await,
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::select! {
                    Some(event_res) = raw_rx.recv() => {
                        if let Ok(event) = event_res {
                            use notify::EventKind;
                            // Pure access/read events (e.g. IN_ACCESS, IN_OPEN, IN_CLOSE_NOWRITE)
                            // must not be interpreted as mutations.
                            if matches!(event.kind, EventKind::Access(_)) {
                                continue;
                            }
                            if matches!(event.kind, EventKind::Remove(_)) {
                                pending_is_removal = true;
                            }
                            for path in event.paths {
                                pending_paths.insert(path);
                            }
                            if !pending_paths.is_empty() {
                                let now = tokio::time::Instant::now();
                                let started = *batch_started_at.get_or_insert(now);
                                let next_deadline = (now + debounce).min(started + max_wait);
                                flush_deadline = Some(next_deadline);
                                if pending_paths.len() >= Self::MAX_PENDING_PATHS
                                    || now >= started + max_wait
                                {
                                    flush(
                                        &mut pending_paths,
                                        &mut pending_is_removal,
                                        &mut batch_started_at,
                                        &mut flush_deadline,
                                    );
                                }
                            }
                        }
                    }
                    () = sleep_fut, if flush_deadline.is_some() => {
                        flush(
                            &mut pending_paths,
                            &mut pending_is_removal,
                            &mut batch_started_at,
                            &mut flush_deadline,
                        );
                    }
                    else => {
                        flush(
                            &mut pending_paths,
                            &mut pending_is_removal,
                            &mut batch_started_at,
                            &mut flush_deadline,
                        );
                        break;
                    }
                }
            }
        });

        Ok(Self {
            inner: Arc::new(FsWatcherInner {
                state: Mutex::new(WatcherState {
                    watcher,
                    entries: HashMap::new(),
                }),
                events_tx,
                debounce_task,
            }),
        })
    }

    /// Open an RAII [`WatchSubscription`] on this hub.
    ///
    /// Every path registered through the returned subscription is automatically
    /// unwatched when the subscription drops (`[INV-WATCH-02]`).
    pub fn subscribe(&self) -> WatchSubscription {
        WatchSubscription {
            inner: Arc::clone(&self.inner),
            watched: HashSet::new(),
            rx: self.inner.events_tx.subscribe(),
        }
    }

    /// Number of distinct kernel-watched root paths currently registered.
    pub fn watched_path_count(&self) -> usize {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .len()
    }

    /// Sum of active watch references across all live [`WatchSubscription`]s.
    pub fn total_ref_count(&self) -> usize {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .values()
            .map(WatchEntry::total_refs)
            .sum()
    }

    /// Check whether `path` currently has at least one active watch on this hub.
    pub fn is_watching<P: AsRef<Path>>(&self, path: P) -> bool {
        let key = normalize_watch_path(path.as_ref());
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .contains_key(&key)
    }
}

/// An RAII handle owning a consumer's watched roots and filtered event stream
/// on a shared [`FsWatcher`] (ADR-0278 `[INV-WATCH-02]`, `[INV-WATCH-04]`).
///
/// Dropping a `WatchSubscription` releases every path it registered; paths
/// whose refcount drops to zero are immediately unwatched at the OS level.
pub struct WatchSubscription {
    inner: Arc<FsWatcherInner>,
    watched: HashSet<(PathBuf, bool)>,
    rx: broadcast::Receiver<FsEvent>,
}

impl WatchSubscription {
    /// Register `path` for watching under this subscription.
    ///
    /// Calling `watch` repeatedly with the same `(path, recursive)` on the same
    /// subscription is idempotent.
    pub fn watch<P: AsRef<Path>>(&mut self, path: P, recursive: bool) -> Result<(), String> {
        let key = normalize_watch_path(path.as_ref());
        if self.watched.contains(&(key.clone(), recursive)) {
            return Ok(());
        }
        self.inner.acquire_watch(key.clone(), recursive)?;
        self.watched.insert((key, recursive));
        Ok(())
    }

    /// Watch `path` only if it currently exists on the filesystem.
    pub fn watch_if_exists<P: AsRef<Path>>(
        &mut self,
        path: P,
        recursive: bool,
    ) -> Result<bool, String> {
        let path = path.as_ref();
        if path.exists() {
            self.watch(path, recursive)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Explicitly remove a previously watched `(path, recursive)` registration
    /// from this subscription.
    pub fn unwatch<P: AsRef<Path>>(&mut self, path: P, recursive: bool) {
        let key = normalize_watch_path(path.as_ref());
        if self.watched.remove(&(key.clone(), recursive)) {
            self.inner.release_watch(&key, recursive);
        }
    }

    /// Check whether this subscription holds a watch on `path` (in either mode).
    pub fn is_watching<P: AsRef<Path>>(&self, path: P) -> bool {
        let key = normalize_watch_path(path.as_ref());
        self.watched.contains(&(key.clone(), false)) || self.watched.contains(&(key, true))
    }

    /// Receive the next debounced [`FsEvent`] matching at least one root
    /// registered on this subscription (`[INV-WATCH-04]`).
    ///
    /// Returns `None` only when the underlying [`FsWatcher`] hub has closed.
    /// Broadcast lag is converted into a synthetic [`FsEventKind::Any`] resync
    /// event covering this subscription's watched roots so consumers never
    /// silently terminate under event bursts.
    pub async fn recv(&mut self) -> Option<FsEvent> {
        loop {
            match self.rx.recv().await {
                Ok(event) => {
                    let matching: Vec<PathBuf> = event
                        .paths
                        .into_iter()
                        .filter(|p| self.matches_path(p))
                        .collect();
                    if !matching.is_empty() {
                        return Some(FsEvent {
                            paths: matching,
                            kind: event.kind,
                        });
                    }
                }
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::debug!(
                        skipped,
                        "fs watcher subscription lagged; emitting resync event"
                    );
                    let roots: Vec<PathBuf> =
                        self.watched.iter().map(|(path, _)| path.clone()).collect();
                    if !roots.is_empty() {
                        return Some(FsEvent {
                            paths: roots,
                            kind: FsEventKind::Any,
                        });
                    }
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    fn matches_path(&self, event_path: &Path) -> bool {
        self.watched.iter().any(|(root, recursive)| {
            if *recursive {
                event_path.starts_with(root)
            } else {
                event_path == root || event_path.parent() == Some(root.as_path())
            }
        })
    }
}

impl Drop for WatchSubscription {
    fn drop(&mut self) {
        for (key, recursive) in self.watched.drain() {
            self.inner.release_watch(&key, recursive);
        }
    }
}

#[cfg(test)]
mod tests;
