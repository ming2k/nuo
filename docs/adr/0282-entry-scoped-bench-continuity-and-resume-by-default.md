---
id: ADR-0282
title: "Entry-Scoped Bench Continuity, Resume-by-Default Cold Start, and Read-Only Attach"
status: accepted
date: 2026-06-01
scope: cli, tui, shell/continuity, host/paths, persistence/state
superseded_by: null
supersedes: []
amends:
  - "[ADR-0048](0048-cli-architecture-modernization-resource-symmetry-and-application-observability-topology.md) (bare `nuo` shifts from unconditional fresh-thread creation to `Bench` restoration, with explicit `--new` / `-n` for blank threads)"
  - "[ADR-0061](0061-pure-thread-topology-headless-unified-entry-and-unburdened-cli-architecture.md) (redefines bare `nuo` interactive cold-start target resolution through `EntryKey` -> `Bench`)"
negative_knowledge: true
---

# 0282. Entry-Scoped Bench Continuity, Resume-by-Default Cold Start, and Read-Only Attach

- **Status**: Accepted
- **Date**: 2026-06-01
- **Amends**: [ADR-0048](0048-cli-architecture-modernization-resource-symmetry-and-application-observability-topology.md), [ADR-0061](0061-pure-thread-topology-headless-unified-entry-and-unburdened-cli-architecture.md)
- **Related**: [ADR-0123](0123-attach-failure-typing-stale-tab-retirement-and-identity-addressed-session-rebasing.md), [ADR-0133](0133-attach-readiness-boundary-network-free-handshake-typed-session-phases-and-authoritative-late-hydration.md), [ADR-0247](0247-a-draft-belongs-to-a-thread-and-outlives-every-view-transition.md), [ADR-0253](0253-one-owner-per-field-thread-instance-and-viewport.md), [ADR-0254](0254-orthogonal-thread-role-and-workspace-primitives.md), [ADR-0260](0260-server-lifecycle-contract-session-free-handshake-and-unified-readiness-projection.md), [ADR-0267](0267-causal-link-establishment-and-connected-subscription-reconciliation.md), [ADR-0273](0273-a-thread-freezes-its-project-context-at-birth-and-restores-it-on-open.md), [ADR-0283](0283-protocol-compatibility-window-soft-image-drift-and-in-place-handoff-restart.md)

---

## Context and Problem Statement

Nuo already owns four durable pillars of session resilience:

1. **Server-resident threads**: `nuo-server` outlives individual TUI clients and persists thread history durably.
2. **In-process link survival**: `crates/nuo/src/shell/supervisor.rs` (ADR-0260) keeps `App` alive across link drops, and `reconcile_subscriptions` (ADR-0267) declaratively re-subscribes open tabs when a link returns.
3. **Thread-keyed parked drafts**: `crates/nuo/src/shell/draft_store.rs` (ADR-0247) writes unsent composer text and attachments per `thread_id` under `$XDG_STATE_HOME/nuo/drafts/`.
4. **Crash-residue recovery**: `crates/nuo-server/src/runtime/thread_driver/recovery.rs` detects dangling `InFlight` rounds after server death and synthesizes a deterministic `RetryPoint` alongside a `Terminated` interrupt record.

Despite these four pillars, **any client process exit** — terminal closure, SSH disconnect, laptop reboot, `kill -9`, or a binary upgrade — still destroys the user's working arrangement:

- Bare `nuo` unconditionally enters `TuiMode::Fresh` and requests `ThreadTarget::New` (`crates/nuo/src/shell/runner.rs`).
- The set of open thread tabs and the focused tab are held strictly in process memory and vanish when the TUI exits.
- The user is dropped onto a blank new thread and forced to manually remember, search, and re-open every thread they were working on.

This forces a high cognitive tax on every interruption and breaks flow state, even though the underlying server and journal already kept the work intact.

At the same time, naive "restore everything" schemes introduce two severe architectural hazards:

1. **Terminology and boundary collision with `Workspace`**: in Nuo (ADR-0254, ADR-0273), `Workspace` is a server-owned domain and security boundary (which directory a thread/role is permitted to inspect and mutate, and some roles such as `philosopher` are deliberately workspace-free). Keying client viewport restoration by `Workspace` conflates launch UX with filesystem authorization and strands workspace-free roles.
2. **Unsafe implicit execution**: restoring a thread after a server crash or restart must never silently replay side-effecting agent turns (shell commands, file edits, external API calls, token spend).

---

## Design Philosophy (Occam's Razor & KISS)

**Processes are ephemeral; only the bench is durable.**

Normal exit, terminal crash, SSH drop, and post-upgrade cold start are not four distinct recovery features. They are **one event**: *a previous client process is gone, and a new client process reconciles its viewport from durable state*. Making restoration the single default cold-start path eliminates bespoke crash-recovery state machines and covers every interruption uniformly.

---

## Architectural Decisions

### 1. Strict Nomenclature Separation: `Workspace` vs. `EntryKey` vs. `Bench`

The client continuity layer **never** uses the term `workspace`. Three orthogonal concepts govern continuity:

- **`Workspace` (unchanged, server/domain authority)**: the directory and confinement boundary bound to a `Thread` / `Role` (ADR-0254, ADR-0273). May be absent (unbound).
- **`EntryKey` (new, client launch-context bucket)**: an opaque, deterministic key computed purely from the client's invocation arguments and `cwd`. It answers *"which door did the user walk through?"*, never *"which files may the agent touch?"*.
- **`Bench` (new, persisted viewport snapshot)**: the minimal set of open thread tabs and active focus left on the desk behind a given `EntryKey`.

### 2. Pure Derivation of `EntryKey`

`EntryKey` is a closed enum derived by a pure function in `crates/nuo` (reusing `nuo_host::paths::{find_project_root, project_bucket_name, bucket_name}`):

```rust
pub enum EntryKey {
    /// Explicit `--remote <endpoint>` invocation; isolated by canonicalized remote endpoint.
    Remote(String),
    /// Explicit `--role <role>` where the resolved role is workspace-free (unbound);
    /// portable across directories so invoking `nuo --role philosopher` from any cwd
    /// returns to the same bench.
    Role(String),
    /// Default local invocation (`nuo` or `nuo --project <dir>`); bucketed by
    /// `project_bucket_name(find_project_root(effective_dir))`.
    Project(String),
}
```

Precedence is fixed and deterministic: `Remote` > unbound `Role` > `Project`.

Because a `Bench` stores only `thread_id` references, a `Project` bench may freely contain tabs of mixed roles (including workspace-free roles opened alongside coding threads). Each restored thread's `Workspace` remains solely governed by its durable server binding (ADR-0273); client restoration never grants or alters workspace confinement.

### 3. Minimal On-Disk Schema: `Bench`

Each `EntryKey` maps 1:1 to a single JSON file under `$XDG_STATE_HOME/nuo/benches/<encoded_entry_key>.json` (mirroring `draft_store.rs` per-entity isolation so distinct projects never contend on a shared file and corruption affects at most one bench):

```json
{
  "schema": 1,
  "open_threads": ["th_01", "th_02", "th_03"],
  "active_thread": "th_02",
  "updated_at": 1760000000
}
```

- **Minimal by construction**: `Bench` stores **only** `schema`, `open_threads` (ordered, deduplicated, bounded), `active_thread`, and `updated_at`. Transcript content lives in the server journal/SQLite; unsent input lives in `draft_store.rs`. Ephemeral UI details (scroll pixel offset, transient popups, search input) are deliberately excluded.
- **Atomic write-through**: updates on tab open, tab close, tab reorder, active-tab switch, and clean exit use atomic `temp + rename` (`nuo_host::fsutil::atomic_write_json`, `0600` permissions).
- **Failure policy**: unreadable, truncated, or unknown-schema `Bench` files log a structured warning and degrade cleanly to a fresh thread. A corrupt `Bench` never blocks startup.

### 4. Resume-by-Default Cold Start and Explicit `--new`

Bare `nuo` breaks cleanly from the legacy `TuiMode::Fresh -> ThreadTarget::New` default:

1. If a one-shot `Handoff` ticket is present (ADR-0283), **consume `Handoff`** unconditionally (1:1 hot-restart restoration).
2. Else if the user supplied an explicit target (`nuo thread open <id>`, `nuo --new` / `-n`, `nuo run`, `nuo --dashboard`, or a positional prompt), **obey the explicit target**.
3. Else (bare `nuo` cold start): compute `EntryKey` and consult active-window arbitration (§5):
   - **No live client holds `EntryKey`** (the primary 90% case): load `Bench` for `EntryKey` and restore `open_threads` with focus on `active_thread`.
   - **A live client already holds `EntryKey`** (deliberate multi-window launch): do **not** clone the primary window's tabs; open a clean fresh thread.

There is no legacy config flag to keep the pre-ADR-0282 "always blank" default. Users who want a blank thread pass `nuo --new` (`-n`) or press `Alt-t` inside the TUI (`/new` was retired as a spelling by [ADR-0286](0286-a-composer-spelling-names-an-operation-on-the-current-thread.md) §1).

### 5. Multi-Window Arbitration: Shared Threads, Independent Viewports

When a user opens two terminals in the same project, they want **independent viewports** over shared server-hosted threads — never synchronized tab bars that fight over focus.

- **Active-window lease**: each primary TUI window acquires a non-blocking OS advisory lock (`ProcessLock`) at `$XDG_RUNTIME_DIR` / instance dir `bench-<entry_key>.lock` (automatically released by the OS kernel on crash or `kill -9`, zero stale-lock cleanup required).
- **Primary window** (holds the lease): restores `Bench` on cold start and persists its tab mutations to `Bench`.
- **Secondary window** (lease already held by another live client): opens clean without cloning `Bench` tabs, and does **not** clobber the primary window's `Bench` file while the primary lease is held. When the primary window exits, a secondary window does not retroactively hijack it, keeping behavior predictable; its own `/restart` still works 1:1 via `Handoff` (ADR-0283).

### 6. Lazy Hydration and Self-Healing Restoration

- **O(1) first frame**: on `Bench` restore, the client mounts all `open_threads` as lightweight tab placeholders in the TabBar, immediately subscribes to `active_thread` first (ADR-0133), and hydrates background tabs lazily after the active thread reaches ready (or immediately on tab switch).
- **Self-healing retirement**: if a restored `thread_id` returns `ERR_SESSION_GONE` (ADR-0123), the client silently retires that stale tab and updates `Bench`. If every thread in `Bench` is gone, the client falls back to `ThreadTarget::New` seamlessly.

### 7. Read-Only Attach: Execution Safety Boundary

Restoring a `Bench` is strictly a **view-layer subscription (Read-Only Attach)**. It never triggers turn execution:

- **Server survived** (client crash, terminal close, SSH drop): any in-flight round continued running on `nuo-server` uninterrupted. Re-attaching transparently rejoins the live event stream (or displays the completed result).
- **Server restarted or crashed**: `nuo-server` **never** auto-replays interrupted rounds. `crates/nuo-server/src/runtime/thread_driver/recovery.rs` marks the round `Terminated` and publishes a `RetryPoint`. The restored client displays the interrupted boundary, preserves the user's parked `Draft` (ADR-0247), and offers an explicit one-action `/retry` affordance.

### Normative Invariants Established

- **`[INV-CONT-01]` Nomenclature orthogonality**: client continuity types, paths, and modules MUST use `EntryKey` and `Bench` and MUST NOT overload `Workspace` for client launch bucketing.
- **`[INV-CONT-02]` Pure `EntryKey` derivation**: `EntryKey` MUST be derived solely from CLI launch arguments and `cwd` (precedence: `Remote > unbound Role > Project`) with zero server round-trips and zero dependency on thread-level `Workspace` grants.
- **`[INV-CONT-03]` Minimal per-entry `Bench` isolation**: each `EntryKey` MUST persist to its own atomic JSON file containing only `{ schema, open_threads, active_thread, updated_at }`; a corrupt or missing `Bench` MUST degrade to a fresh thread without failing startup.
- **`[INV-CONT-04]` Kernel-reclaimed multi-window arbitration**: active-window ownership for an `EntryKey` MUST use an OS-reclaimed advisory file lock so process crashes never leave stale locks; a secondary window MUST NOT clone or overwrite an active primary window's `Bench`.
- **`[INV-CONT-05]` Active-first lazy hydration**: restoring a multi-tab `Bench` MUST subscribe `active_thread` before background tabs and MUST retire `ERR_SESSION_GONE` tabs automatically without aborting startup.
- **`[INV-CONT-06]` Read-Only Attach safety**: restoring a `Bench` or `Handoff` MUST NEVER automatically dispatch a `Prompt`, `FollowUp`, or `/retry` turn; resuming a server-interrupted round MUST require explicit user action against `RetryPoint`.
- **`[INV-CONT-07]` Resume-by-default with explicit `--new`**: bare `nuo` MUST restore `Bench` when eligible; creating a blank thread on launch MUST be expressed explicitly via `--new` / `-n`.

---

## Consequences & Trade-offs

- **Positive**:
  - Terminal closure, SSH drops, crashes, and cold restarts all converge on one deterministic restoration path with zero user hunting through `/threads`.
  - Unbound roles (`philosopher`, etc.) gain cross-directory continuity without inventing fake workspaces.
  - Multi-window workflows stay completely isolated and predictable without tab-bar fighting.
  - Zero risk of unintended side effects or token spend after server restarts.
- **Negative & Incurred Costs**:
  - Bare `nuo` no longer opens an empty thread when a prior bench exists (clean break from pre-ADR-0282 muscle memory; mitigated by `-n` / `--new` and in-TUI `/new`).
  - If two terminals in the same project both crash simultaneously and the user reopens only one, only the primary window's `Bench` is restored automatically; the secondary window's threads remain safely accessible via `/threads` and Dashboard.

---

## Discarded Alternatives (Negative Knowledge)

1. **Keying restoration by raw `cwd`**: rejected because running `nuo` from a subdirectory (`repo/crates/nuo/`) fragments the user's bench into disconnected buckets for the same project.
2. **Restoring all historical threads across all workspaces into one client**: rejected because it explodes tab count, memory, and cognitive load; SQLite is the history archive, while `Bench` is strictly the active desk.
3. **Synchronizing tab bars across multiple live clients in the same project**: rejected because opening a second terminal in the same repository explicitly signals intent for an independent parallel viewport; shared tab state causes focus and tab-close collisions.
4. **Conflating `EntryKey` with `Workspace`**: rejected because `Workspace` is a server-enforced filesystem capability that some roles intentionally lack (ADR-0254).
5. **Auto-replaying interrupted turns after server restart**: rejected as unsafe — agent turns mutate files, run shell commands, and incur model spend; external repository state may have changed during downtime, and `recovery.rs` already provides an exact `RetryPoint` for explicit `/retry`.
6. **Persisting full UI memory state (scroll offsets, collapsed blocks, modal stacks) in `Bench`**: rejected under Occam's Razor — layout geometry depends on terminal dimensions and reflow, creating brittle serialization coupling for minimal user value.
