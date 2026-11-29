---
id: ADR-0278
title: "Process-Wide Multiplexed Filesystem Watcher and Structured Session Teardown"
status: accepted
date: 2026-04-20
scope: host/fs_watcher, engine/skills, engine/dynamic, server/composition, server/runtime
superseded_by: null
supersedes:
  - "per-session `FsWatcher` instantiation in skills and MCP config watchers"
  - "fire-and-forget session background tasks ignoring `BootstrapParams::teardown_token`"
amends: []
negative_knowledge: true
---

# 0278. Process-Wide Multiplexed Filesystem Watcher and Structured Session Teardown

- **Status**: Accepted
- **Date**: 2026-04-20
- **Related**: [ADR-0034](0034-deterministic-lifecycle-governance-phased-draining-and-tiered-restart.md), [ADR-0133](0133-attach-readiness-boundary-network-free-handshake-typed-session-phases-and-authoritative-late-hydration.md), [ADR-0251](0251-multiplexed-thread-sessions-and-resident-per-thread-workspaces.md)

---

## Context and Problem Statement

System diagnostics on a long-lived `nuo` server observed the process holding **110 Linux `inotify` instances**, approaching the default per-user kernel limit (`fs.inotify.max_user_instances = 128`). Root-cause analysis identified two compounding architectural defects in session assembly (`crates/nuo-server/src/composition/bootstrap.rs`):

1. **Per-session kernel watcher proliferation**: Every session assembly instantiated two independent `nuo_host::FsWatcher` instances — one in `SkillRegistry::spawn_reactive_watcher` (recursive watches on all discoverable skill directories) and one in `spawn_mcp_config_watcher` (non-recursive watches on user config, workspace root, and `.nuo`). Each `FsWatcher::new` opened a dedicated OS `inotify` instance (`inotify_init1`), a dedicated `notify` OS thread, and a dedicated debounce task.
2. **Unbounded background-task and resource leakage on session teardown**:
   - `Assembler::new` explicitly discarded `BootstrapParams::teardown_token` (`teardown_token: _`) even though `ThreadRegistry` already created and cancelled a per-session `CancellationToken` on kill, idle-reaper suspension, crash eviction, purge, and server drain.
   - Both watcher tasks moved their owned `FsWatcher` into the `tokio::spawn` loop while awaiting `events_rx.recv().await`. Because `events_rx`'s `broadcast::Sender` lived inside the moved `FsWatcher`, the channel could never close and the task could never exit.
   - `nuo_engine::dynamic::spawn_refresh(McpCatalog::new(mcp_runtime.clone()))` spawned an infinite periodic loop holding a strong `Arc<McpRuntime>` with no cancellation hook, preventing `McpRuntime::drop` from ever running after session teardown.
   - Every assembled session therefore permanently leaked 2 `inotify` instances, 2 OS watcher threads, 3 Tokio tasks, and the entire `McpRuntime` — roughly 55 sessions sufficed to accumulate 110 leaked `inotify` instances.

---

## Architectural Decisions

### 1. Single Multiplexed `FsWatcher` Hub with RAII `WatchSubscription`

`nuo_host::FsWatcher` is redesigned as a cloneable, thread-safe multiplexed hub (`Arc<FsWatcherInner>`) backed by **one** OS kernel watcher instance (one `inotify` fd on Linux):

- **No raw watch API on `FsWatcher` (clean break)**: Callers cannot call `watch`/`unwatch` directly on `FsWatcher`. Every watch registration MUST go through an RAII `WatchSubscription` obtained from `FsWatcher::subscribe()`.
- **Reference-counted path table with mode promotion/demotion**: The hub tracks `(non_recursive_refs, recursive_refs, active_mode)` per canonicalized root path:
  - Multiple subscriptions watching the same path share one kernel watch descriptor (`wd`).
  - Adding a `Recursive` reference upgrades an existing `NonRecursive` watch to `Recursive`; dropping the last `Recursive` reference while `NonRecursive` references remain downgrades it back to `NonRecursive`.
  - When a `WatchSubscription` drops, its `Drop` implementation decrements refcounts for every path it registered and immediately calls `unwatch` on any path whose total refcount reaches zero.
  - Repeated `watch()` calls for the same `(path, recursive)` on the same subscription are idempotent.
- **Path-scoped event delivery and lag recovery**: `WatchSubscription::recv()` filters broadcast events to paths matching that subscription's registered roots, preventing cross-session thundering-herd reloads. On `broadcast::RecvError::Lagged`, it emits a resync `FsEventKind::Any` over its watched roots rather than terminating the loop.

### 2. Server-Scoped Shared Hub Owned by `ThreadRegistry`

- `ThreadRegistry` owns one lazily-initialized `FsWatcher` (`shared_fs_watcher`) for the entire server process and passes it into `BootstrapParams::shared_fs_watcher` on every hosted session assembly.
- Regardless of how many concurrent or sequential sessions a `nuo` server hosts, the process holds **at most one** OS `inotify` instance.
- In-process/one-shot callers and tests that pass `shared_fs_watcher: None` receive a single session-scoped `FsWatcher` shared between that session's watchers and dropped deterministically when the session ends.

### 3. Structured Session Background Teardown via `CancellationToken` + `DropGuard`

- `Assembler::new` binds a session child token (`session_cancel`) derived from `BootstrapParams::teardown_token` (or a fresh token when `None`) and owns its `DropGuard` (`teardown_guard`).
- `Assembler::finish` moves `teardown_guard` into `SessionContext` -> `DriverCtx`. If assembly fails or times out midway, or when `ThreadDriver` exits/drops, or when `ThreadRegistry` cancels the session token, `session_cancel` fires immediately.
- Every session-scoped background task spawned during assembly MUST select on `session_cancel.cancelled()`:
  - `SkillRegistry::spawn_reactive_watcher(fs_watcher, cancel)` (replaces the zero-arg signature; also eliminates the redundant duplicate startup `remote_registry.reload()` spawn in `wire_skills`).
  - `spawn_mcp_config_watcher(mcp_runtime, workspace_root, workspace_security, resp_tx, session_id, fs_watcher, cancel)`.
  - `nuo_engine::dynamic::spawn_refresh(catalog, cancel)` (replaces the un-cancellable signature).
  - The initial background `mcp_runtime.refresh_all()` task.
- When `session_cancel` fires, every task exits promptly, dropping its `WatchSubscription` (releasing kernel watches) and its `Arc<McpRuntime>` (allowing `McpRuntime::drop` to tear down MCP child processes).

---

## Invariants

- **`[INV-WATCH-01]` Single Kernel Watcher Per Server**: A hosted `ThreadRegistry` opens at most one `FsWatcher` (one OS `inotify` instance on Linux) across all concurrent and sequential sessions for the lifetime of the server.
- **`[INV-WATCH-02]` RAII Refcounted Watch Ownership**: Every filesystem watch is owned by a `WatchSubscription`; dropping the subscription decrements path refcounts and unwatches any path whose refcount reaches zero. Direct unguarded `watch`/`unwatch` methods do not exist on `FsWatcher`.
- **`[INV-WATCH-03]` Bounded Session Background Tasks**: Every background task spawned during session assembly (`assemble_with_store`) is bound to the session's `teardown_token` (with `DropGuard` fallback on `Assembler` / `ThreadDriver`). Cancelling or dropping a session terminates all its watchers and refresh loops without leaking `WatchSubscription`s or `Arc<McpRuntime>` handles.
- **`[INV-WATCH-04]` Cross-Session Event Isolation**: A `WatchSubscription` delivers only events whose paths fall under its own registered roots; mutations in an unrelated session's workspace do not wake other sessions' watchers.

---

## Rejected Alternatives

### 1. Only wiring `teardown_token` without multiplexing `FsWatcher`
Wiring `teardown_token` alone would stop the unbounded leak across sequential sessions, but N concurrent hosted sessions would still open `2 * N` `inotify` instances and `2 * N` OS watcher threads, duplicating kernel watches on shared user directories (`~/.local/share/nuo/skills`, `~/.config/nuo`). Multiplexing onto one hub caps the server at 1 `inotify` instance regardless of concurrency.

### 2. Process-global `OnceLock<FsWatcher>` singleton in `nuo-host`
A static `OnceLock<FsWatcher>` spawns its debounce task on whichever Tokio runtime first touches it. In multi-test binaries where each `#[tokio::test]` creates and tears down its own runtime, a global singleton's debounce task would die after the first test finishes, breaking subsequent tests. Passing `FsWatcher` from `ThreadRegistry` (just like `shared_config` and `shared_provider_usage`) keeps tests completely hermetic while still guaranteeing a single instance per server process.

### 3. Keeping legacy un-cancellable `spawn_reactive_watcher()` and `spawn_refresh()` alongside new variants
Retaining un-cancellable wrappers would leave footguns in the public crate API where any caller could reintroduce eternal background tasks. Breaking the signatures cleanly forces every caller to supply a `CancellationToken` (and `&FsWatcher` for the reactive skills watcher).
