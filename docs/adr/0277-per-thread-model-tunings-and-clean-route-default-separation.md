---
id: ADR-0277
title: "Per-Thread Model Tunings and Clean Route-Default Separation"
status: accepted
date: 2026-04-20
scope: protocol/events, protocol/tuning, persistence/thread, model-routing, server/handlers, server/composition, server/transport, tui/shell
superseded_by: null
supersedes:
  - "the `AgentRequest::EditModelReasoning` built-in/custom split"
  - "client-side derivation of active thread effort from the global `ProviderPickerSnapshot`"
amends:
  - "[ADR-0126](0126-provider-owned-model-tunables-closed-shape-vocabulary-over-open-knob-namespace.md) (adds thread-scoped `TunableSettings` overlay on top of route-level defaults)"
negative_knowledge: true
---

# 0277. Per-Thread Model Tunings and Clean Route-Default Separation

- **Status**: Accepted
- **Date**: 2026-04-20
- **Amends**: [ADR-0126](0126-provider-owned-model-tunables-closed-shape-vocabulary-over-open-knob-namespace.md)
- **Related**: [ADR-0049](0049-universal-state-snapshot-protocol-and-isolated-subprocess-worker-architecture.md), [ADR-0251](0251-multiplexed-thread-sessions-and-resident-per-thread-workspaces.md), [ADR-0253](0253-one-owner-per-field-thread-instance-and-viewport.md), [ADR-0273](0273-a-thread-freezes-its-project-context-at-birth-and-restores-it-on-open.md)

---

## Context and Problem Statement

Each thread already pins its own `(connection, model)` pair in `ThreadData::provider_selection` (`provider_pin` in SQLite), allowing concurrent and persisted threads to run different models independently. However, model tuning knobs — most visibly reasoning `effort` and the extended `thinking` switch — remained **exclusively global per `(connection, model)`** in `RouteSettingsStore` (`state:route_settings`).

Three concrete defects followed from this conflation:

1. **Cross-thread interference on shared models**: Adjusting reasoning `effort` in Thread A mutated the global `RouteSettingsStore` entry for `(connection, model)`. Every other live or suspended thread using the same `(connection, model)` inherited that change on rebuild/reopen, breaking thread isolation.
2. **Global picker lookup in the client**: `AgentResponse::ProviderSwitched`, `ThreadSnapshot`, and `StateDelta` carried only `(provider, model)`, omitting the thread's effective `(effort, thinking)`. The TUI therefore derived both the model-bar `◆ {effort}` indicator and per-turn transcript attribution by looking up `(current_provider, current_model)` in the global `ProviderPickerSnapshot`. Even when threads had separate drivers, the presentation layer could not represent two threads running the same model at different effort depths.
3. **Legacy built-in/custom protocol split**: `AgentRequest::EditModelReasoning` survived as a dead-end twin of `AgentRequest::EditConnectionModel` from before built-in and custom connections converged on `RouteSettingsStore`. It omitted `connection` altogether and silently targeted `config.default_connection`, which could write to the wrong connection when editing a non-active model in the flat Models picker.

---

## Architectural Decisions

### 1. Two Orthogonal Tuning Scopes: Route Defaults vs. Thread Pin

- **Route-level defaults (`RouteSettingsStore`, keyed by `(connection_id, model_id)`)** remain the durable home for:
  - Model capability overrides (`capability_overrides`) and prompt-cache preferences (`prompt_cache`), which are properties of the route itself.
  - Default `tunings` (`TunableSettings`) inherited by newly created threads or threads that have not overridden tunings for that route.
- **Thread-level selection (`ProviderSelection` in `nuo-persistence`)** is extended with an open `TunableSettings` overlay:
  ```rust
  pub struct ProviderSelection {
      #[serde(alias = "provider")]
      pub connection: String,
      pub model: Option<String>,
      #[serde(default, skip_serializing_if = "nuo_protocol::TunableSettings::is_empty")]
      pub tunings: nuo_protocol::TunableSettings,
  }
  ```
  Following ADR-0126, `TunableSettings` is the single carrier — no duplicate typed `effort` / `thinking` fields are introduced. Any future provider knob automatically gains per-thread durability.

### 2. Deterministic Overlay and Single Clamp Point

When `nuo-model-routing` materializes a `Channel` for a thread:
1. Base tunings are loaded from `RouteSettingsStore` for `(connection, model)`.
2. Thread-scoped `ProviderSelection::tunings` are overlaid key-by-key via `TunableSettings::overlay` (present keys override route defaults; absent keys fall through).
3. `Channel::effective_effort(&caps)` and `Channel::thinking_state(&caps)` remain the **single clamp and resolution point** shared by wire execution and UI projection.

### 3. Editing Semantics in `AgentRequest::EditConnectionModel`

- **`AgentRequest::EditModelReasoning` is retired (clean break).** All model tuning and capability edits flow through `AgentRequest::EditConnectionModel`.
- `capability_overrides` always persist to `RouteSettingsStore` (route-intrinsic).
- `effort` and `thinking` tunings are scoped by whether `(connection, model)` is the **active route of the target thread**:
  - **Active route of the current thread**: Persisted into the thread's `ProviderSelection::tunings` only; global `RouteSettingsStore::tunings` is left untouched. The thread's live `Provider` is rebuilt immediately and announces its authoritative `(provider, model, effort, thinking)`.
  - **Non-active route**: Persisted into `RouteSettingsStore::tunings` as the route's default for future threads/switches, and `ProviderPicker` is refreshed.
- **Model switch (`switch`)**: Switching a thread to a different `(connection, model)` resets `ProviderSelection::tunings` to empty so the thread inherits the new route's defaults rather than carrying stale knobs across models. Re-selecting the same `(connection, model)` preserves the thread's existing tunings.
- **Session re-application (`reapply_session_selection`)**: Provider rebuild skipping checks not only `(provider_id, model)` equality, but also effective `(effort, thinking)` equality, so switching between two threads on the same model with different effort depths always activates the right provider.

### 4. Authoritative Wire Projection and Per-Thread Client State

- `AgentResponse::ProviderSwitched` carries `thread_id: String` (scoping updates on multiplexed connections per ADR-0251), along with `effort: Option<String>` and `thinking: Option<bool>` as resolved by the server for that thread. `ThreadSnapshot` and `StateDelta` carry the same `(effort, thinking)` pair.
- The TUI stores `current_effort` and `current_thinking` directly on `ThreadInstance` (and `ThreadTranslatorState` in the response translator), honoring ADR-0251 and ADR-0253.
- The model bar (`effective_reasoning_effort`) reads the thread's own `current_effort`, suppressed when `current_thinking == Some(false)` on routes with an explicit thinking switch; transcript turn attribution (`thread_effort_for`) reads the thread's projected `effort` — never the global `ProviderPickerSnapshot`.
- Opening the model editor (`e`) or rendering the Models picker overlays the active thread's `(current_effort, current_thinking)` onto the active `(connection, model)` row so the picker, editor, and model bar never disagree.

---

## Invariants

- `[INV-THREAD-TUNING-01]` Editing `effort` or `thinking` for a thread's active `(connection, model)` writes only to that thread's `ProviderSelection::tunings` and never mutates `RouteSettingsStore::tunings` or any other thread's live provider.
- `[INV-THREAD-TUNING-02]` A thread's persisted `ProviderSelection::tunings` survives server restart and thread resume, restoring the exact effective `effort` and `thinking` on the live `Provider` and in `ThreadSnapshot`.
- `[INV-THREAD-TUNING-03]` The client never derives a thread's active reasoning effort from the global `ProviderPickerSnapshot`; `ThreadInstance::current_effort` (populated from `ProviderSwitched` / `ThreadSnapshot` / `StateDelta`) is the single source of truth.
- `[INV-THREAD-TUNING-04]` `AgentRequest::EditConnectionModel` is the sole wire verb for editing model tunings and capability overrides; `EditModelReasoning` does not exist.

---

## Rejected Alternatives

### 1. Typed `effort` / `thinking` fields on `ProviderSelection`
Adding explicit `effort: Option<Effort>` and `thinking: Option<bool>` fields alongside `TunableSettings` would violate ADR-0126 ("one carrier, one copy"), duplicate knob persistence across two shapes, and force another schema update whenever a provider introduces a new tuning knob. Reusing `TunableSettings` directly keeps the open knob map as the single source of truth.

### 2. Always mutating global `RouteSettingsStore` and copying into threads
Updating `RouteSettingsStore` on every active-thread effort change and expecting other threads to snapshot their old values would still cause silent cross-thread drift for any thread that had not yet pinned a tuning. Scoping active-thread edits strictly to `ProviderSelection::tunings` makes cross-thread isolation structural rather than timing-dependent.

### 3. Retaining `AgentRequest::EditModelReasoning` as a deprecated alias
Keeping `EditModelReasoning` alongside `EditConnectionModel` would preserve an ambiguous, connection-less wire verb that silently depended on `config.default_connection`. Retiring it cleanly and bumping `PROTOCOL_VERSION` eliminates the entire failure mode.

