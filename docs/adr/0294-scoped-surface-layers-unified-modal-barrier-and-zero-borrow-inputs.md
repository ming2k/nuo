---
id: ADR-0294
title: "Scoped Surface Layers, Unified Modal Barrier, Reconciled Leases, and Zero-Borrow Input Surfaces"
status: accepted
date: 2026-12-01
scope: tui/surfaces, tui/input, tui/event-loop, tui/render, tui/ui-primitives, tui/composer
superseded_by: null
negative_knowledge: false
---

# 0294. Scoped Surface Layers, Unified Modal Barrier, Reconciled Leases, and Zero-Borrow Input Surfaces

- **Status:** Accepted
- **Date:** 2026-12-01
- **Amends:** [ADR-0288](0288-a-surface-blocks-only-what-it-is-about.md) (replaces the flat `overlay_stack` + `parked` parking map + `SurfaceLifecycle` queue with structurally scoped surface layers and declarative lease reconciliation; enforces `[INV-SURFACE-11]` on the keyboard as well as pointer and dim; eliminates composer borrowing for `InputInjection`),
  [ADR-0035](0035-domain-scoped-surface-architecture-and-encapsulated-dialog-lifecycle.md) (replaces the single flat `overlay_stack` with three structurally ordered layers and removes the legacy `notice_viewer_open` input bypass),
  [ADR-0247](0247-a-draft-belongs-to-a-thread-and-outlives-every-view-transition.md) (`InputInjection` no longer borrows the composer line at all).

## Context and Problem Statement

ADR-0288 established the right product semantics — a surface blocks only what it is about, thread dialogs travel with their thread, and agent requests belong to the thread that raised them — but implemented them as localized patches on top of the legacy flat-stack machinery. Five structural compromises remained:

### 1. Visual and pointer modality were fixed, but keyboard modality still leaked
`ui.rs` placed `TAB_OVERLAY` (30) below `TAB_STRIP` (32) and `APP_OVERLAY` (34) above it, and `blocked_extent` dimmed the matching rectangle. Yet `input/router.rs::registered_global_action` resolved `SwitchTab` (`Alt+1..9`), `CloseTab` (`Alt+w`), `NewThread` (`Alt+t`), `NavigateDashboard` (`Alt+0`), `NavigateSettings` (`Alt+,`), `OpenSessions` (`Alt+s`), `CommandPalette`, and `TabHistoryBack`/`TabHistoryForward` (`Alt+[`/`Alt+]`) **unconditionally** before any overlay check. Opening an App-modal dialog dimmed and pointer-blocked the TabBar while still letting `Alt+1..9` switch tabs behind it; opening a Thread-modal dialog dimmed and pointer-blocked the SceneBar while still letting `Alt+[`/`Alt+]` navigate scenes behind it.

### 2. Flat `overlay_stack` + `parked` HashMap + `rehome()` splicing
Keeping one flat `Vec<StackEntry>` forced `SurfaceRouter` to maintain a second `parked: HashMap<String, Vec<StackEntry>>` and manually extract/splice `Thread` entries around `App` entries in `rehome()` on every tab transition. Meanwhile `SurfaceRouter` accumulated an imperative `lifecycle: Vec<SurfaceLifecycle>` event queue to notify `App` of conceal/reveal transitions.

### 3. Imperative side-effect pairing across four call sites
`QueueDialog`'s outbox auto-pause (`[INV-OUTBOX-04]`) was imperatively acquired and released across `enter_panel`, `deactivate_dialog`, `on_viewed_session_changed`, and `apply_surface_lifecycle`. Any new exit path risked leaking a paused outbox.

### 4. Composer line borrowing for `InputInjection` (stdin / passwords)
`InputInjection` still borrowed `App::composer.input` via `park_input_draft()` / `restore_input_draft()`, relying on a negative guard (`composer_owns_thread_draft()`) to stop passwords from reaching the draft ledger and delicate conditionals in `sync_input_sheet` to avoid overwriting an arriving thread's draft on tab switch.

### 5. Legacy bypasses, magic z-index collisions, and hardcoded layout geometry
- `Dispatch::notice_viewer_open` persisted as a standalone boolean bypass in `input/router.rs` even though `Notices` has been a first-class `DialogKind::Notices` overlay since ADR-0134.
- `ui.rs` still placed `SettingsCategory`/`SettingsOption`/`SettingsRow` at layer 31 (above `TAB_OVERLAY` 30) and `TrustReview` at layer 60 (above `APP_OVERLAY` 34 and `TAB_STRIP` 32).
- `nuo_ui_primitives::primitives::modal_viewport(frame)` hardcoded stripping row 0 instead of laying out inside the parent layer's actual available `Rect`.

## Architectural Decisions

### 1. Four-way modal consistency (`[INV-MODAL-01]`)
Keyboard, pointer, visual dim, and focus all obey one `ModalBarrier` derived from the active overlay's `DialogScope`:

| Barrier | Active Overlay | SceneHost (`Alt+[`/`]`, scene shortcuts) | WorkspaceShell (`Alt+1..9`, `Alt+w`, `Alt+t`, `Alt+0`, `Alt+,`, `Alt+s`) | System (`Ctrl+C`, `Interrupt`, `CopySelection`, `Alt+o` Notices, `Ctrl+Shift+P` Palette) |
| :--- | :--- | :--- | :--- | :--- |
| `None` | None | Live | Live | Live |
| `TabBody` | `Thread` or `Scene` | **Blocked** | Live | Live |
| `Frame` | `App` | **Blocked** | **Blocked** (except toggling `Threads` closed) | Live |

`Dispatch::notice_viewer_open` is deleted. `DialogKind::Notices` is dispatched as an ordinary `OverlaySurface::Dialog(DialogKind::Notices)`.

### 2. Structurally scoped surface layers (`[INV-SURFACE-13]`)
`SurfaceRouter` replaces `overlay_stack` + `parked` with three structurally ordered layers:
- `app_overlays: Vec<StackEntry>` — AppModalLayer (always topmost; survives tab switches).
- `thread_overlays: HashMap<String, Vec<StackEntry>>` — per-thread ThreadModalLayer (keyed by thread id; switching tabs is an O(1) lookup with zero entry movement or splicing; closing a tab removes its key and discards its entries; rebasing a tab moves its key). A small `detached_thread_overlays: Vec<StackEntry>` serves bare no-tab test harnesses.
- `scene_overlays: Vec<StackEntry>` — SceneModalLayer (sits below `thread_overlays`).

The effective z-order is `scene_overlays < active_thread_overlays < app_overlays` by construction. `SurfaceRouter::rehome()` is deleted; tab switches only sync the scene and switch the retained dialog archive (`dialogs.switch_session`).

### 3. Declarative side-effect lease reconciliation (`[INV-SURFACE-14]`)
`SurfaceLifecycle` and `SurfaceRouter::lifecycle` / `take_lifecycle()` are deleted. `SurfaceRouter` is pure UI state.

`reconcile_surface_leases(app)` runs in `sync_request_surfaces` and reconciles external effects from the live surface tree:
- **Queue outbox hold lease**: derives `desired_hold = active_thread_id` iff `DialogKind::Queue` is currently visible in the active thread's layer, and diffs it against `app.session.queue_exit_session`, releasing stale holds and acquiring new ones automatically.
- **Thread dialog refresh**: diffs the currently visible `(thread_id, Vec<DialogKind>)` against `last_visible_thread_dialogs` and issues `thread_dialog_refresh(kind, &thread_id)` for any newly revealed thread dialog when switching back to a tab.

### 4. Zero-borrow dedicated input buffers (`[INV-INPUT-01]`)
- `HumanState` owns a dedicated `stdin_input: String` and `stdin_cursor: usize` (zeroized on clear/submit/cancel). `InputInjection` reads, edits (`EditBuffer::InputInjection`), pastes, renders, and submits exclusively from `HumanState::stdin_input`. `park_input_draft()` and `restore_input_draft()` are deleted.
- `HistorySearchDialog` owns a dedicated `query: TextInput` (cleared on dismissal). `HistorySearch` reads, edits (`EditBuffer::HistorySearch`), pastes, renders, and filters exclusively from `HistorySearchDialog::query`. `App::end_scene_surfaces()` is deleted, `scene_overlays` unwinds structurally in `SurfaceRouter::on_tab_changed()`, and `apply_modal_field_paste` routes pastes directly to `ModelsDialog::query`, `ConnectionsDialog::query`, and `HistorySearchDialog::query` without touching `ComposerState::input`.
- `App::composer.input` is never touched by either surface, making it structurally impossible for secrets or search queries to corrupt or overwrite thread drafts.

### 5. Structural layer bands & top-down layout area (`[INV-SURFACE-15]`, `[INV-SURFACE-16]`)
- `ui::layer` establishes non-overlapping bands: `SCENE_BASE` (including `TRUST_REVIEW = 15`, `SETTINGS_ITEM = 16`) < `SCENE_BAR` (19..20) < `COMPLETION` (21..22) < `TAB_BACKDROP` (29) < `TAB_OVERLAY` (30) < `TAB_STRIP` (32..33) < `APP_BACKDROP` (34) < `APP_OVERLAY` (35..36) < `APP_SUBOVERLAY` (37) < `TOAST` (50).
- `nuo_ui_primitives::primitives` exposes `modal_area_in`, `content_modal_probe_in`, and `content_modal_area_in` taking an explicit `available: Rect`. `render.rs` computes the authoritative viewport once from the mounted `TabBar` clip and passes it down to `DialogView::render(frame, available, ctx)`.

## Normative Invariants Established

- **`[INV-MODAL-01]` Four-Way Modal Consistency** — visual dim, pointer barrier, keyboard routing, and focus agree on `ModalBarrier::{None, TabBody, Frame}`.
- **`[INV-SURFACE-13]` Structurally Scoped Surface Layers** — `App`, `Thread`, and `Scene` overlays live in separate typed layers; switching tabs never copies or splices overlay entries.
- **`[INV-SURFACE-14]` Declarative Lease Reconciliation** — external holds held by visible overlays (queue auto-pause) are reconciled from live tree visibility, never from imperative open/close/park/restore event queues.
- **`[INV-INPUT-01]` Zero-Borrow Stdin Buffer** — `InputInjection` owns its own input buffer and never touches `ComposerState::input` or `stashed_draft`.
- **`[INV-SURFACE-15]` Non-Overlapping Layer Bands** — scene bodies (`TrustReview`, `SettingsRow`) always sit below `TAB_OVERLAY`, `TAB_STRIP`, and `APP_OVERLAY`.
- **`[INV-SURFACE-16]` Top-Down Overlay Viewport** — modal layout derives from the parent layer's passed `Rect`, matching the dimmed/blocked extent.
