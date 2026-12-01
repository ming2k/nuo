---
id: ADR-0288
title: "A Surface Blocks Only What It Is About: App-Modal Dialogs, Tab-Modal Thread Surfaces, and Thread-Bound Agent Requests"
status: accepted
date: 2026-12-01
scope: tui/surfaces, tui/event-loop, tui/render, tui/ui-primitives, tui/composer, tui/interaction-sheets
superseded_by: null
negative_knowledge: true
---

# 0288. A Surface Blocks Only What It Is About

- **Status:** Accepted (amended by [ADR-0294](0294-scoped-surface-layers-unified-modal-barrier-and-zero-borrow-inputs.md))
- **Date:** 2026-12-01
- **Amends:** [ADR-0035](0035-domain-scoped-surface-architecture-and-encapsulated-dialog-lifecycle.md)
  `[INV-SURFACE-02]` (the three scopes are renamed after their subjects — `App`, `Thread`, `Scene` — and
  each now also fixes *what the surface blocks* and *how long it lives*), `[INV-SURFACE-05]` (a thread's
  dialogs are parked with it, not unwound, when its tab is left), and its rejection of per-scene stacks
  (Option 2) — still rejected; this ADR parks per **thread**, behind one live stack;
  [ADR-0247](0247-a-draft-belongs-to-a-thread-and-outlives-every-view-transition.md) `[INV-DRAFT-01]`
  (the stdin prompt joins `↑`/`↓` recall and Ctrl-R search as a borrow of the composer line).
- **Related:** [ADR-0039](0039-client-tab-workspace-scene-unification-and-reactive-surface-sync.md),
  [ADR-0075](0075-orthogonal-workspace-container-topology-and-intra-tab-scene-discipline.md) `[INV-SCENE-04]`,
  [ADR-0091](0091-sovereign-tab-context-isolation-and-tabbar-boundary-purity.md) `[INV-TAB-11]`,
  [ADR-0145](0145-composer-and-transcript-are-peer-focus-planes.md),
  [ADR-0220](0220-the-context-plan-is-a-wire-surface-and-its-dialog-is-a-projection-of-it.md) §6,
  [ADR-0251](0251-multiplexed-thread-sessions-and-resident-per-thread-workspaces.md),
  [ADR-0253](0253-one-owner-per-field-thread-instance-and-viewport.md)

## Context and Problem Statement

ADR-0251 made threads resident and multiplexed: several agents run at once, one per tab, and the
user moves between them. The surfaces that float over a thread were designed before that, for a
client that showed one session. Asking "should a dialog cover the whole screen, and can another tab
have a different one?" exposed that the answer the code gave was neither — and five defects behind it.

### 1. One stack for every tab, so every dialog followed the user

`SurfaceRouter` held one `overlay_stack`. A tab switch (`activate_thread_workspace`) sets the
current and live session ids together, so `on_viewed_session_changed` — the only path that unwound
session-scoped dialogs — never ran on a tab switch. Every open dialog therefore rode along to the next
tab: thread A's context plan, tools list or queue editor sat over thread B, showing A's state. The
queue editor's auto-pause of A's outbox stayed in force while the user worked in B.

### 2. The dim said "blocked"; the keyboard said otherwise

Every overlay dimmed the whole frame, tab strip included, and mounted a pointer barrier at layer 30
— above the tab strip (19/20) — that blocks every point of the viewport. So the mouse could not
reach a tab. But `Alt+1..9`, `Alt+[`/`Alt+]` and `Alt+w` are hard-bound globals resolved *before*
any overlay sees the key (`input/router.rs`), so the keyboard could. The UI drew a block it did not
enforce, and enforced it for one input device only.

### 3. Agent requests belonged to no thread

`interaction.rs` queued permission, question and stdin requests globally, on purpose ("so the modal
always surfaces"). A background thread's permission prompt took over the composer slot of whichever
tab the user was reading. Rejecting it ran `pending_permissions.drain(..)`: every thread's pending
tool calls were rejected, and the request just answered was answered twice (it was still the queue's
front when the drain ran).

### 4. Stdin was persisted as the thread's draft

The input-injection sheet borrows the composer buffer for the typed stdin — for `sudo` and SSH
prompts that is a password (`InputRequest::secret`). `composer_owns_thread_draft()` did not know
the sheet borrowed the line, so the one-second autosave (`park_live_draft`) wrote the stdin text to
the draft ledger under `$XDG_STATE_HOME/nuo/drafts/`, and every view transition did the same.

### 5. Smaller fractures

- `put_active_view` wrote the entity back into "the top entry", whichever that was. The threads
  picker switches tabs from inside its own `handle_input`, while its entity is out of the stack.
- `RetentionPolicy::SessionScoped` behaved exactly like `Retained` (`retire` only tests for
  `Ephemeral`); `App::reset_session_views` had no caller; `StackEntry` cached a copy of the scope it
  could derive.
- Thread dialogs could be opened over a Dashboard or Settings tab, where they belong to a thread the
  user is not looking at and have no tab to travel with.

## Decision Drivers

- **A surface blocks only what it is about.** The established practice (browser tab-modal dialogs and
  site permission prompts; macOS document-modal sheets over app-modal alerts; WAI-ARIA's "inert
  outside a modal dialog") picks the narrowest scope that contains the decision.
- **The dimmed region is the blocked region.** A dimmed control reads as an unavailable one.
- **A background request never takes the foreground.** It waits in its own context and says so.
- **Leaving is not cancelling.** Returning to a context restores what was left there.
- **Mechanisms, not exhortations; Occam.** One live stack, one structural parking point that every
  tab-change path already runs through, no second owner of any fact.

## Architectural Decisions

### 1. A dialog's scope is its subject (`[INV-SURFACE-02]`, revised)

`DialogScope` is renamed after what a dialog is *about*, and the scope fixes everything else:

| Scope | Dialogs | Blocks | Lives |
| :--- | :--- | :--- | :--- |
| `App` | Palette, Threads, Models, Connections, Usage, Quotas, Port, Help, Notices; every provider sheet | the whole frame, tab strip included | across tab switches; stays on top |
| `Thread` | Tools, MCP, Skills, Permissions, Thread stats, Session trace, Context plan, Queue, Session tree | the tab body beneath the tab strip | with its thread: parked when the tab is left, restored when it is re-entered |
| `Scene` | History search (`Scene(Thread)`) | what a thread surface blocks | until its scene or its thread is left — ended through its own close path (§3a) |

`RetentionPolicy` keeps only `Retained` and `Ephemeral`; per-thread retention of a *closed* thread
dialog is the registry's per-session archive (`Dialogs::switch_session`), not a policy.

### 2. Modality is a layer order, an extent and a viewport (`[INV-SURFACE-11]`)

An overlay is a pointer barrier, and a barrier blocks every layer beneath it, so the hit-test layer
*is* the modality rule (`ui::layer`):

```
TAB_OVERLAY 30   thread / scene surface   — blocks the tab body and below
TAB_STRIP   32   Tier 1 tab strip (33: its affordances)
APP_OVERLAY 34   app surface              — blocks everything, the strip included
```

The scene bar (Tier 2) stays at 19/20: it navigates *within* the thread, so a thread surface blocks
it. The recess follows the same rule — `recess_backdrop` now takes the area it dims, and
`blocked_extent` passes the whole frame for an app surface and the rows beneath this frame's tab
strip for a thread surface. Every modal panel lays out in `modal_viewport` (the viewport beneath
row 0), so no panel of any scope can grow over the strip, at any terminal height.

### 3. One live stack; thread overlays park with their thread (`[INV-SURFACE-12]`)

The live `overlay_stack` is what is on screen. Every router method that changes the active tab
(`select_tab`, `next_tab`, `prev_tab`, `open_tab`, `close_tab`, `replace_tab`) ends in
`SurfaceRouter::rehome(departing)`, which, when the thread in view changed:

1. moves `Thread` overlays — entities intact — into `parked[departing]`, or discards them when the
   departing tab itself is gone;
2. switches the registry's per-thread archive to the arriving thread and splices its parked
   overlays back **beneath** the first `App` overlay, which is app-modal and stays the foreground.

`App` overlays are untouched, and so are `Scene` overlays (§3a). Re-selecting the same tab, or Dashboard ⇄ Settings, is a no-op.
Closing an inactive tab discards its parked overlays; `rebase_thread_tab` carries them to the new
identity. Parking is structural: it lives inside the methods every tab change already calls, so the
eleven App-side call sites that switch tabs cannot bypass it.

### 3a. A scene surface is a borrow of the composer line, and ends like one

The one scene surface, Ctrl-R history search, borrows the composer line exactly as `↑`/`↓` recall
does: the buffer holds its query and the user's draft waits in the stash. Its close path
(`deactivate_dialog`) hands the stash back. So it is never ended structurally on a tab switch —
the router leaves it in place — and `App::end_scene_surfaces` ends it through that close path at
the two moments the line is given up: when its scene is left (`deactivate_scene`, which runs before
the router unwinds) and when the composer hand-off changes owner
(`hand_composer_to_current_thread`, *before* the departing draft is parked). Ending it any earlier
or any other way leaves the query in the buffer, and the next park or autosave takes the query for
the thread's draft — the regression `a_tab_switch_during_history_search_keeps_both_drafts` pins,
and a pre-existing form of the same loss on intra-tab scene exits that this also closes.

### 4. What a dialog holds only while shown is released and re-acquired

`rehome` records `SurfaceLifecycle::Concealed(kind)` and `Revealed { kind, thread_id }`; the
per-frame reconcile drains them in order (`apply_surface_lifecycle`):

- **Concealed queue editor** → `release_queue_editor_hold()`: a hidden editor may not hold back its
  thread's outbox (`[INV-OUTBOX-04]`'s ownership rule unchanged — only a pause the editor took is
  released).
- **Revealed queue editor** → `hold_queue_for_editor(thread)`.
- **Revealed thread dialog** → `thread_dialog_refresh(kind, thread)`, sent with `send_intent_to` the
  restored thread. The App's per-thread caches (`session_context`, the context plan, the token report)
  follow the foreground, so a restored dialog is exactly as stale as a freshly opened one, and it
  takes the same request.

Opening a dialog (`enter_panel`) and restoring one go through the same two functions, so the open
path and the restore path cannot drift.

### 5. A thread surface needs a thread in view

`DialogKind::is_available` admits a `Thread` dialog only when the current scene
`belongs_to_thread()` — the one statement of "a scene a thread tab hosts", now shared with
`ClientTab::accepts_scene` (`[INV-SCENE-04]`). The palette no longer offers Tools, MCP, Skills or
the other inspectors over a Dashboard or Settings tab.

### 6. An agent's request belongs to its thread (`[INV-ASK-01]`)

`HumanState`'s three queues become `ThreadAsks<T>`: each request carries the thread id the
translator already had (`QueuePermission`, `QueueQuestion` and `QueueInput` gain `thread_id`).

- The sheets mount the front request of `App::ask_thread()` — the active tab's thread; none on a
  Dashboard or Settings tab.
- A thread's tab is `Attention` whenever `HumanState::owes(thread)`, read from the queues, not from
  the mounted sheet: a background request is exactly the one no sheet shows.
- Rejecting settles **that thread's** batch: the answered request is removed first (no duplicate
  reply), then `drain_thread(owner)`. Every other answer removes its own request by id.
- A question left with its thread keeps the user's in-progress answer, parked by request id
  (`parked_questions`).
- An input sheet unmounted because its thread was **left** does not restore its stash: the tab
  hand-off already parked that thread's draft and installed the arriving one, and restoring would
  overwrite it. Only an **answered** request hands the buffer back.

### 7. Stdin is never a draft (`[INV-ASK-02]`)

`composer_owns_thread_draft()` is false while the input-injection sheet is mounted. The draft is
the stash the sheet parked when it mounted; autosave and every transition park that, never the
buffer.

### 8. An entity returns to its own entry

`put_active_view` addresses the entry by the entity's kind: the vacated entry in the live stack,
else the vacated entry in a parked stack, else the live entry holding a render-time clone. An entity
whose entry ended while it was out ends the way its scope would have.

## Normative Invariants Established

- **`[INV-SURFACE-11]` A Surface Blocks Only What It Is About** — an app surface blocks and dims the
  whole frame; a thread or scene surface blocks and dims only the tab body, and the tab strip stays
  live above it; no modal panel covers the tab strip. Enforced by
  `a_thread_surface_leaves_the_tab_strip_live_and_an_app_surface_blocks_it` and the scene-gallery
  overlay snapshots.
- **`[INV-SURFACE-12]` Thread Surfaces Travel With Their Thread** — leaving a tab parks its thread
  surfaces intact and restores them on return beneath any app surface; a scene surface ends through
  its own close path before the departing draft is parked; app surfaces live on; a closed tab takes its parked surfaces with it; a parked surface holds no effect,
  and a restored one re-fetches for its own thread. Enforced by
  `a_thread_dialog_parks_with_its_thread_and_returns_with_it`,
  `an_app_dialog_lives_across_tab_switches_and_stays_on_top`,
  `a_scene_dialog_is_left_to_the_composer_hand_off`,
  `a_tab_switch_during_history_search_keeps_both_drafts`,
  `closing_a_tab_discards_its_parked_dialogs`, `rebasing_a_tab_carries_its_parked_dialogs`,
  `a_taken_entity_returns_to_its_own_entry_after_the_tab_changed`,
  `a_parked_queue_editor_releases_its_hold_and_retakes_it_on_return`, and
  `a_restored_thread_dialog_refetches_its_projection_for_its_own_thread`.
- **`[INV-ASK-01]` An Agent's Request Belongs to Its Thread** — a permission, question or stdin
  request surfaces only in its own thread's tab; elsewhere it marks that tab `Attention`; answering
  or rejecting settles only that thread's requests. Enforced by
  `a_background_threads_request_marks_its_tab_and_never_takes_the_foreground`,
  `rejecting_settles_only_the_viewed_threads_batch`,
  `a_question_answer_in_progress_survives_leaving_its_tab`, and
  `leaving_a_tab_with_a_stdin_prompt_keeps_the_arriving_threads_draft`.
- **`[INV-ASK-02]` Stdin Is Never a Draft** — text typed into the stdin prompt is never parked,
  autosaved or persisted as the thread's draft. Enforced by
  `stdin_typed_into_a_prompt_is_never_parked_as_the_draft`.

## Consequences & Trade-offs

- **Positive**: several threads can each have their own dialog open, and switching between them is
  free and lossless; the dim now tells the truth; a background agent can no longer take the user's
  composer or have its tool calls rejected by an answer meant for another thread; a password typed
  into a stdin prompt no longer reaches the disk.
- **Positive**: two fixes fell out for free — an app dialog over the Settings scene now blocks the
  settings rows (they sat at layer 31, above the old overlay barrier at 30), and the reject path no
  longer answers the same request twice.
- **Negative & incurred**: modal panels are centered in the viewport beneath row 0 rather than the
  whole frame — half a row lower. The overlay gallery snapshots move accordingly.
- **Negative & incurred**: thread inspectors are no longer reachable from a Dashboard or Settings
  tab. Going to the thread's tab first is one chord; a dialog about a thread the user cannot see was
  the defect.
- **Negative & incurred**: parked dialogs and in-progress question answers live in memory. A
  restart restores tabs and drafts (ADR-0247), not open dialogs. The agent's requests themselves are
  server state and are re-delivered on attach; only the half-typed answer is lost.
- **Neutral**: the permission sheet's view state (details expanded, scroll) resets when its thread is
  re-entered. It is a few keystrokes of disclosure, not input.

## Discarded Alternatives & Negative Knowledge

### Alternative A — Close app dialogs on every tab switch (quick-pick semantics)

Considered first, because a VS Code quick pick closes when focus leaves it. Rejected: an app dialog
is about the client, so the tab is not its context, and closing it is a loss with no subject to
justify it. Mechanically it was worse too: closing with the App's hooks must happen *before* the
tab changes (§B), across eleven call sites, and the threads picker switches tabs from inside its own
input handler while its entity is out of the stack — the eager close would have dismissed the very
dialog performing the switch.

### Alternative B — Reconcile the whole stack once per frame

A per-frame pass comparing "the tab the stack belongs to" with the active tab would have needed no
call-site discipline at all. Rejected because a deferred close runs after the composer hand-off:
`deactivate_dialog(HistorySearch)` restores a stash the hand-off has already cleared, installing an
empty draft over the arriving thread's. Parking itself is safe to do structurally at the switch;
only effects are deferred (§4), and those are order-independent of the composer.

The first cut of §3 ended scene surfaces structurally inside `rehome`, which is the mirror image of
the same mistake: too *early* rather than too late. The router dropped the search while its query
still sat in the buffer, and the hand-off then parked the query as the departing thread's draft.
The order that is correct is fixed by the composer, not the router (§3a).

### Alternative C — Per-scene stacks (ADR-0035 Option 2)

Still rejected, for ADR-0035's reasons: one grid, one cursor, and app dialogs would be duplicated per
scene. Scenes are drill-in depth inside one tab; binding a dialog to one would close the context plan
whenever the user opened a subagent and came back. The thread, not the scene, is the subject.

### Alternative D — Keep the full-frame dim, raise only the tab strip's layer

Makes the strip clickable under every dialog while it still looks disabled. Rejected by the driver
"the dimmed region is the blocked region"; and an app dialog then loses its app-modality.

### Alternative E — Keep agent requests global, add a tab badge

The badge alone would not stop a background thread's prompt from mounting over the viewed thread,
nor stop Reject from settling other threads' calls. Binding the request to its thread is what makes
the badge true.

### Alternative F — Thread an explicit area through every modal draw function

Correct but wide: nine thread-dialog draw functions, about twenty geometry call sites. The geometry
helpers already read the frame in one place; routing them through `modal_viewport` keeps every panel
off the strip — app panels included — with three lines.

## Implementation

| # | Step | Invariant / gate |
| :--- | :--- | :--- |
| 1 | `DialogScope::{App, Thread, Scene}`; `OverlaySurface::scope`; `StackEntry` drops its cached scope; `RetentionPolicy::SessionScoped` deleted; `unwind_session` → `unwind_thread` (identity change only); dead `reset_session_views` deleted | `scope_matrix_assigns_exactly_one_domain_per_dialog`, `retention_policies_follow_scope` |
| 2 | `SceneKind::belongs_to_thread`, shared by `accepts_scene` and `is_available` | `availability_gates_by_scope`, `a_thread_dialog_is_refused_without_a_thread_in_view` |
| 3 | `SurfaceRouter::{parked, lifecycle, rehome, discard_parked, take_lifecycle, parked_dialogs}`; every tab-changing method ends in `rehome`; `rebase_thread_tab` carries parked entries | `[INV-SURFACE-12]` router tests |
| 4 | `put_active_view` addresses its own entry | `a_taken_entity_returns_to_its_own_entry_after_the_tab_changed` |
| 4a | `App::end_scene_surfaces`, called from `deactivate_scene` and the composer hand-off; `SurfaceRouter::{scene_dialogs, dismiss_dialog}` | `a_tab_switch_during_history_search_keeps_both_drafts` |
| 5 | `App::{hold_queue_for_editor, release_queue_editor_hold, thread_dialog_refresh}` shared by `enter_panel`, `deactivate_dialog`, `on_viewed_session_changed` and `apply_surface_lifecycle` | `a_parked_queue_editor_…`, `a_restored_thread_dialog_…` |
| 6 | `ui::layer::{TAB_OVERLAY, TAB_STRIP, APP_OVERLAY}`; tab strip split from the scene bar | `a_thread_surface_leaves_the_tab_strip_live_and_an_app_surface_blocks_it` |
| 7 | `recess_backdrop(frame, area, …)`; `blocked_extent`; `modal_viewport` for every modal geometry helper | overlay gallery snapshots |
| 8 | `app::asks::ThreadAsks`; `thread_id` on the three queue mutations; `App::ask_thread`; `HumanState::{owes, parked_questions}`; sheet sync split per kind; answer paths remove by id and drain per thread; tab `Attention` from the queues; the tab projection loses its dead `viewed_session_id` parameter | `[INV-ASK-01]` tests, `asks::tests` |
| 9 | `composer_owns_thread_draft` is false under the stdin sheet | `stdin_typed_into_a_prompt_is_never_parked_as_the_draft` |

Verification:

```bash
cargo check --workspace --all-targets
cargo test -p nuo --lib
cargo test -p nuo-tests --test integration
cargo clippy --workspace --all-targets
```

## Links

- Amends: [ADR-0035](0035-domain-scoped-surface-architecture-and-encapsulated-dialog-lifecycle.md)
  `[INV-SURFACE-02]`, `[INV-SURFACE-05]`;
  [ADR-0247](0247-a-draft-belongs-to-a-thread-and-outlives-every-view-transition.md) `[INV-DRAFT-01]`
- Reference: `docs/reference/tui/modals.md` §1, `docs/reference/tui/interaction.md` §3 and §5
- Code: `crates/nuo/src/shell/surfaces/mod.rs`, `crates/nuo/src/shell/app/asks.rs`,
  `crates/nuo/src/shell/event_loop/sync.rs`, `crates/nuo/src/shell/ui.rs`
