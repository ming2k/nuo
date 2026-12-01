# Lifecycle and Action Semantics Reference

- Status: Living Reference
- Scope: architecture/lifecycle, server/session, client/actions, runtime/state-machine, tui/spatial
- Deciders: Nuo Architecture Working Group
- Reference ADRs: [ADR-0033](../adr/0033-canonical-server-entity-dual-hosting-postures-and-endpoint-orthogonality.md), [ADR-0034](../adr/0034-deterministic-lifecycle-governance-phased-draining-and-tiered-restart.md), [ADR-0038](../adr/0038-thread-entity-server-ssot-fanout-and-orthogonal-action-lifecycle.md), [ADR-0039](../adr/0039-client-tab-workspace-scene-unification-and-reactive-surface-sync.md), [ADR-0040](../adr/0040-cross-domain-action-matrix-and-polymorphic-tui-spatial-topology.md), [ADR-0043](../adr/0043-thread-domain-nomenclature-unification-compact-tabbar-affordance-and-c-x-namespace-reorganization.md), [ADR-0060](../adr/0060-three-tier-spatial-header-topology-governance-band-and-clean-tab-stack.md), [ADR-0062](../adr/0062-polymorphic-scenebar-projection-sovereign-thread-context-and-consolidated-activity-strip.md)

---

## 1. Architectural Entity Tiers

The Nuo system operates across three orthogonal entity tiers:

```text
┌────────────────────────────────────────────────────────────────────────┐
│                        1. Client Tier (UI/IPC)                         │
│   Terminal 1 (TUI Viewport)    Terminal 2 (TUI Viewport)  Headless CLI │
└───────────────────┬──────────────────┬──────────────────┬──────────────┘
                    │ (Attach/Detach)  │ (Attach/Detach)  │
                    ▼                  ▼                  ▼
┌────────────────────────────────────────────────────────────────────────┐
│                        2. Thread Tier (Logical)                        │
│   Thread A (Multi-instance)              Thread B (Multi-instance)     │
│   - Context, role, transcript            - Autonomous background task  │
└───────────────────┬─────────────────────────────────────┬──────────────┘
                    │                                     │
                    ▼                                     ▼
┌────────────────────────────────────────────────────────────────────────┐
│                      3. Server Tier (Coordinator)                      │
│   - Exclusive SQLite Writer (nuo.db)   - Singleton Dashboard Stream    │
│   - Native Local IPC (server.sock)     - Singleton Settings Manager    │
└────────────────────────────────────────────────────────────────────────┘
```

1. **Client Tier (`Client`)**:
   An ephemeral interactive viewport container. Owns a local collection of `ClientTab` items mounted on demand.
2. **Thread Tier (`Thread`)**:
   A stateful agent dialogue hosted on the server, identified by a UUID. Holds transcript turns, pending tool operations, active subagents, and cognitive state, persisting authoritatively in SQLite (`nuo.db`).
3. **Server Tier (`Server`)**:
   A single-instance coordinator process owning SQLite exclusive writing rights (`nuo.db.owner.lock`), local IPC socket binding (`server.sock`), thread scheduling, and singleton services (`Dashboard`, `Settings`).

---

## 2. Universal Viewport Actions (All Tabs)

These actions govern the client's local tab container and apply uniformly across all mounted viewports:

| Action | Shortcuts / Triggers | Semantics | Side Effects |
| :--- | :--- | :--- | :--- |
| **`NewThread`** | `Alt-t` | Creates a fresh thread and mounts it in a new tab. | Client-local; requests data stream from Server. |
| **`CloseTab`** | `Alt-w` | Closes the active tab view (**pure Detach**). | If closed tab was a thread, it continues in Autonomous Mode. Closing last tab exits client process cleanly. |
| **`DashboardTab`** | `Alt-0` | Mounts or focuses the singleton dashboard tab. | Hub telemetry stream; zero conflict with Readline (ADR-0151). |
| **`SettingsTab`** | `Alt-,` | Mounts or focuses the singleton settings tab. | Client configuration and appearance inspector. |
| **`HelpTab`** | `F1` card `→`, palette “Help” | Mounts or focuses the singleton Help reference tab. | Read-only catalog; no thread state, never the sole tab. |
| **`FocusTab`** | `Alt-1` .. `Alt-9` | Jumps directly to tab at ordinal index. | Repoints Layer 3 content projection instantly. |
| **`ThreadsPicker`** | `Alt-s` (or `/threads`) | Opens the threads picker over the current tab; `/threads <id>` resumes without it. | Client dialog over a Server query; a resume requests a resident attach. |
| **`TabHistory`** | `Alt-[` / `Alt-]` | Symmetric intra-tab back / forward navigation. | Navigates tab activation stack. |

---

## 3. Domain-Specific Action Matrix

Operations tailored to specific session and coordinator domains:

| Domain | Action | Triggers | Semantics & Lifecycle Behavior |
| :--- | :--- | :--- | :--- |
| **`Thread`**<br>*(Multi-instance)* | **`Prompt`**<br>**`Steer`**<br>**`Interrupt`**<br>**`Fork`**<br>**`Kill`** | `Enter`<br>`Ctrl+Enter`<br>`Esc Esc` / `Ctrl+C`<br>`/fork`<br>`/kill` | - Dispatches prompt + attachments into agent round.<br>- Injects high-priority turn into running loop.<br>- Cancels active tool/stream; preserves context and stays attached.<br>- Creates divergent child branch from current node or specified round/turn boundary (ADR-0058).<br>- Explicitly terminates thread driver and closes tab. |
| **`Dashboard`**<br>*(Singleton Hub)* | **`SubscribeFeed`**<br>**`PauseFeed`**<br>**`Filter`**<br>**`InspectTask`**<br>**`KillJob`** | Auto on focus<br>`Space` / Scroll<br>Type query<br>`Enter` on row<br>`x` on job | - Subscribes to server broadcast bus for real-time cluster telemetry.<br>- Freezes auto-scroll to inspect historical lines.<br>- Filters visible list by status or keyword.<br>- Mounts selected thread as a new thread tab.<br>- Halts an orphaned background service process. |
| **`Settings`**<br>*(Singleton Hub)* | **`Mutate`**<br>**`Commit`**<br>**`Probe`**<br>**`Reload`**<br>**`Reset`** | Edit fields<br>`Enter`<br>`p`<br>`nuo server reload`<br>`/reset` | - Modifies provider, credentials, MCP, or theme options.<br>- Submits mutation to Server SSOT; Server writes and fans out update.<br>- Tests provider connection or probes MCP server live.<br>- Hot re-reads configuration files without dropping connections.<br>- Restores field or section to default values. |
| **`Server`**<br>*(Daemon Host)* | **`Shutdown`**<br>**`Restart`**<br>**`Takeover`** | `nuo server stop`<br>`nuo server restart`<br>Boot collision | - 3-stage graceful drain; closes connections; exits with 0.<br>- Phased restart; connected clients auto-reconnect.<br>- Forcibly terminates conflicting PID pinning sockets/locks. |

---

## 4. TUI Spatial Layout and Chrome Hierarchy

The terminal viewport is structured into three sovereign vertical zones: the Uniform Two-Tier Top Chrome (the TabBar / SceneBar tiers), the Polymorphic Content Body (with transient `StickyAnchor`), and the Bounded Bottom Chrome (the ActivityStrip / Composer / ModelBar footer stack), per [ADR-0040](../adr/0040-cross-domain-action-matrix-and-polymorphic-tui-spatial-topology.md), [ADR-0043](../adr/0043-thread-domain-nomenclature-unification-compact-tabbar-affordance-and-c-x-namespace-reorganization.md), [ADR-0060](../adr/0060-three-tier-spatial-header-topology-governance-band-and-clean-tab-stack.md), [ADR-0062](../adr/0062-polymorphic-scenebar-projection-sovereign-thread-context-and-consolidated-activity-strip.md), and [ADR-0261](../adr/0261-unified-two-tier-header-and-single-row-thread-scenebar.md).

The authoritative band composition, ASCII layout, row heights, design tokens, modal sizing, and input pipeline live in the dedicated [Terminal UI Reference](tui/index.md).
