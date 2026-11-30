---
id: ADR-0283
title: "Protocol Compatibility Window, Soft Image Drift, and In-Place Handoff Restart"
status: accepted
date: 2026-06-01
scope: protocol/version, transport/lifecycle, server/lifecycle, tui/restart
superseded_by: null
supersedes: []
amends:
  - "[ADR-0021](0021-daemon-image-content-identity-and-idle-self-heal.md) (retires hard connection refusal on same-protocol busy image drift; replaces it with soft advisory drift while preserving content-digest authority and idle-gated server self-heal)"
  - "[ADR-0034](0034-deterministic-lifecycle-governance-phased-draining-and-tiered-restart.md) (adds client-side in-place `Handoff` + `exec` hot restart as the client counterpart to server tiered draining)"
negative_knowledge: true
---

# 0283. Protocol Compatibility Window, Soft Image Drift, and In-Place Handoff Restart

- **Status**: Accepted
- **Date**: 2026-06-01
- **Amends**: [ADR-0021](0021-daemon-image-content-identity-and-idle-self-heal.md), [ADR-0034](0034-deterministic-lifecycle-governance-phased-draining-and-tiered-restart.md)
- **Related**: [ADR-0005](0005-unified-binary-and-concentric-runtime-architecture.md), [ADR-0136](0136-wire-drift-is-a-frame-not-a-disconnect.md), [ADR-0224](0224-bounded-reachability-failure-keepalive-and-owned-client-websocket.md), [ADR-0247](0247-a-draft-belongs-to-a-thread-and-outlives-every-view-transition.md), [ADR-0260](0260-server-lifecycle-contract-session-free-handshake-and-unified-readiness-projection.md), [ADR-0272](0272-help-is-a-contextual-card-first-progressive-disclosure-two-views-and-the-middle-dot-ban.md), [ADR-0282](0282-entry-scoped-bench-continuity-and-resume-by-default.md), [ADR-0284](0284-self-updating-client-three-phase-upgrade-and-package-manager-boundary.md)

---

## Context and Problem Statement

Nuo ships as a single unified binary (`nuo`) acting as both TUI client and detached per-user `nuo-server` (ADR-0005). When the on-disk `nuo` binary is replaced — either by `nuo update` (ADR-0284) or by a local `cargo build` — two continuity failures occur today:

1. **False-hard refusal on compatible upgrades**: `crates/nuo-protocol/src/version.rs` and `crates/nuo/src/transport/lifecycle.rs` (`versions_compatible`) collapse two fundamentally different facts into a single boolean refusal:
   - **Wire protocol incompatibility** (`info.protocol != PROTOCOL_VERSION`): client and server literally cannot decode each other's frames.
   - **Binary/image drift** (`info.image_digest` or `CARGO_PKG_VERSION` differs while `protocol` matches): client and server speak the exact same wire protocol, yet the busy server is running an older executable image.

   Treating same-protocol image drift as a hard connection failure breaks every new client window opened after an upgrade while another window has an active turn, forcing the user to abort work and manually run `nuo server stop`.

2. **No seamless way to activate a new binary inside a live TUI**: even after a new binary is installed on disk, applying it requires exiting the TUI back to the shell, potentially losing terminal/tmux focus, and manually re-launching `nuo`. In multi-window sessions, a simple cold restart cannot distinguish which secondary window held which private tab set.

---

## Architectural Decisions

### 1. Clean Break: Three-Valued `ServerCompatibility` Verdict

Retire the legacy binary `versions_compatible(info, image_current) -> bool` gate and replace it with an explicit three-valued contract in `nuo-protocol::version`:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerCompatibility {
    /// Wire protocol matches and the running server image matches the installed binary.
    Current,
    /// Wire protocol matches, so frames are fully interoperable, but the running
    /// server image or product version differs from the installed binary.
    SoftDrift {
        reason: DriftReason,
    },
    /// Wire protocol is outside this client's supported window; frames cannot be
    /// exchanged safely.
    ProtocolIncompatible {
        client_protocol: u32,
        server_protocol: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriftReason {
    /// Same product version, different executable content digest (dev rebuild).
    RebuiltImage,
    /// Different product version within the same wire protocol window (upgrade).
    VersionSkew,
}
```

Behavioral rules:

- **`Current`**: connect normally.
- **`SoftDrift`**:
  1. **Idle server**: reuse ADR-0021's idle-gated self-heal (`[INV-IMG-03]`, `[INV-IMG-05]`) — now covering **both** `RebuiltImage` and `VersionSkew` — to drain and replace the idle server automatically before connecting.
  2. **Busy server**: **admit the connection without error**. Project a non-intrusive status pill in TUI chrome indicating an upgrade is ready to activate via `/restart` (strictly adhering to ADR-0272's middle-dot ban, e.g., `update ready (/restart)`). Never sever active turns or refuse new windows.
- **`ProtocolIncompatible`**:
  1. **Idle server**: drain and replace automatically via the canonical stop pipeline.
  2. **Busy server**: refuse connection with a clear diagnostic naming the protocol mismatch, active session count, and the exact remediation (`nuo server restart`).

### 2. One-Shot Private `Handoff` Ticket

To support 1:1 in-place hot restart for **any** TUI window — primary or secondary, local or remote — without colliding with `Bench` (ADR-0282) or leaking state into CLI arguments, introduce a one-shot `Handoff` ticket:

- **Storage**: `$XDG_STATE_HOME/nuo/handoffs/handoff-<pid>-<random>.json` written atomically with `0600` permissions; its path is passed to the replacement process via a single private environment variable `NUO_HANDOFF_FILE`.
- **Schema**:
  ```json
  {
    "schema": 1,
    "entry_key": "project:a1b2c3d4e5f60708",
    "open_threads": ["th_01", "th_02"],
    "active_thread": "th_02",
    "remote": null,
    "created_at_ms": 1760000000000
  }
  ```
- **One-shot & bounded**: on startup, the new process reads `NUO_HANDOFF_FILE`, immediately unlinks the file, unsets `NUO_HANDOFF_FILE` from its environment (so child tools never inherit it), and ignores any ticket older than 60 seconds. Orphaned handoff files older than 5 minutes are swept opportunistically on startup.
- **Precedence**: `Handoff` always takes priority over `Bench` and active-window lock checks for restoring that exact window's tabs.

### 3. Explicit In-Place Hot Restart (`/restart`)

Hot restart is **always user-triggered** (via `/restart` in the TUI or explicit confirmation in the `/update` dialog). The client never silently restarts itself while the user is typing, reading output, or reviewing a permission prompt.

Execution sequence for `/restart`:

1. **Flush durable state**: flush the live `Draft` via `draft_store.rs` (ADR-0247), flush `Bench` if this window holds the primary `EntryKey` lease, and write the one-shot `Handoff` ticket.
2. **Coordinate local server activation (best-effort, non-destructive)**:
   - If connected to a local server in `SoftDrift` (or `ProtocolIncompatible` on disk) and the server has **zero active rounds** across all clients: issue the canonical budget-aware `stop` (ADR-0034) so the newly exec'd client immediately spawns the updated server image.
   - If another client or background tab has an **active in-flight round**: **do not kill the server**. Only the invoking client upgrades in place, re-attaches under `SoftDrift`, and continues observing the live round; the server will upgrade once idle or upon explicit `nuo server restart`.
3. **Clean terminal handoff**: restore terminal raw mode and alt-screen cleanly (`session_guard.restore()`).
4. **In-place image replacement**:
   - **Unix (Linux / macOS)**: resolve the current installed `nuo` binary path and invoke `std::os::unix::process::CommandExt::exec` with `NUO_HANDOFF_FILE` set, preserving the exact PID, TTY, tmux pane, and shell job without returning to the parent shell.
   - **Windows**: spawn the installed `nuo.exe` inheriting stdio and `NUO_HANDOFF_FILE`, wait or hand off console attachment cleanly, and exit the old process.

### Normative Invariants Established

- **`[INV-HANDOFF-01]` Protocol compatibility dominates image equality**: a server whose wire `protocol` matches `PROTOCOL_VERSION` MUST NOT be refused solely because its `image_digest` or `CARGO_PKG_VERSION` differs; drift MUST degrade to `ServerCompatibility::SoftDrift` when the server is busy.
- **`[INV-HANDOFF-02]` Idle self-heal covers version skew**: idle-gated server replacement (ADR-0021 `[INV-IMG-03]`) MUST apply identically to both `DriftReason::RebuiltImage` and `DriftReason::VersionSkew` (and idle `ProtocolIncompatible`), always through the canonical budget-aware `stop` pipeline.
- **`[INV-HANDOFF-03]` User-sovereign activation**: a running TUI client MUST NEVER silently self-restart on detecting an updated binary; transitioning from `Installed` to `Activated` MUST be triggered explicitly by the user (`/restart` or `/update` confirmation).
- **`[INV-HANDOFF-04]` One-shot private `Handoff`**: `Handoff` files MUST be written atomically with `0600` permissions, unlinked immediately upon consumption, stripped from the child environment (`NUO_HANDOFF_FILE`), and rejected if older than 60 seconds.
- **`[INV-HANDOFF-05]` Zero-loss pre-exec flush**: `/restart` MUST flush the active `Draft`, primary `Bench` (if held), and `Handoff` ticket and restore terminal state before invoking `exec`.
- **`[INV-HANDOFF-06]` Non-destructive server coordination**: `/restart` MUST NOT terminate a local server that has active in-flight rounds; it upgrades the client process alone and leaves active server work undisturbed.

---

## Consequences & Trade-offs

- **Positive**:
  - Upgrading `nuo` while working never causes sudden connection refusals in other terminals.
  - `/restart` feels like a browser page refresh — terminal windows, tmux splits, tabs, focus, and unsent drafts survive intact.
  - Multi-window restarts never collide or clobber each other's tabs because each window carries its own private `Handoff`.
- **Negative & Incurred Costs**:
  - A protocol-breaking upgrade (`PROTOCOL_VERSION` bump) still requires the old server to drain before the new client can attach; this is an intentional correctness boundary rather than a flaw.
  - On Windows, lacking POSIX `exec`, hot restart incurs a brief child-process handoff rather than same-PID replacement.

---

## Discarded Alternatives (Negative Knowledge)

1. **Keeping hard refusal on busy image drift (pre-ADR-0283 behavior)**: rejected because it turns every `nuo update` into an immediate outage for any newly opened terminal while another terminal is running an agent turn.
2. **Automatic silent client restart when a new binary lands**: rejected as hostile UX — interrupts typing, dismisses permission prompts, and startles users mid-thought.
3. **Smuggling tab lists through CLI flags during `exec`**: rejected because CLI flags leak sensitive thread/project identifiers into `/proc/<pid>/cmdline` (`ps aux`) and bloat the public CLI surface.
4. **Maintaining multi-version wire translation proxies in `nuo-server`**: rejected under KISS and Occam's Razor — wire protocol bumps are infrequent, and idle/guided drain handles breaking bumps cleanly without doubling codec maintenance.
