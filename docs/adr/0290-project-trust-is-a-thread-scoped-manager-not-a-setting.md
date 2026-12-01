---
id: ADR-0290
title: "Project Trust Is a Thread-Scoped Manager, Not a Setting"
status: accepted
date: 2026-12-30
scope: protocol/nuo-protocol, server/nuo-server, tui/composer, tui/dialogs, tui/event-loop, view/trust_gate, docs/reference
superseded_by: null
negative_knowledge: true
---

# 0290. Project Trust Is a Thread-Scoped Manager, Not a Setting

- **Status:** Accepted
- **Date:** 2026-12-30
- **Amends:** [ADR-0289](0289-the-composers-top-rung-is-the-session.md) §1's carve-out — `/trust` and
  `/untrust` are deleted rather than reclassified, and the gap ADR-0289 recorded (pre-emptive grant,
  `status`, blanket revoke have no other surface) is closed by a **dialog**, not by a Settings pane.
- **Related:** [ADR-0287](0287-the-composer-serves-the-threads-scope-ladder.md),
  [ADR-0286](0286-a-composer-spelling-names-an-operation-on-the-current-thread.md),
  [ADR-0149](0149-command-error-routing-transcript-purity-and-toast-notification.md) `[INV-CMD-12]`,
  [ADR-0252](0252-one-action-manifest-declared-primitives-and-compositions.md) (`Authority::Surface`)

## Context and Problem Statement

ADR-0289 emptied the composer's project rung (`/skills`, `/mcp`, `/init`) but kept `/trust` and
`/untrust`, because deleting them would have left three capabilities with **no surface at all**:
a pre-emptive grant (before anything is pending), `status` (what is trusted right now), and a
blanket revoke. The trust *review* scene covers only decisions that are already pending, so it
does not stand in for any of the three.

Keeping the spellings was the wrong side of that trade: they are composer spellings for a
question about the *project*, and the same argument that removed `/skills` applies to them. So
the capability had to move first. The question this ADR answers is **where**.

Four facts decide it:

1. **Trust is per-project server state.** `WorkspaceSecurityStore` is keyed by the workspace
   root, and the client already holds each thread's `WorkspaceSecuritySnapshot` — it is part of
   the harness snapshot, so a manager can paint the whole roster with **no query at all**.
2. **The review already owns the vocabulary.** `nuo_view::trust_gate` defines the domain rows,
   the status tokens and the tone ladder; the review scene and the attach banner both read it.
3. **The review is an interrupt.** It mounts when the gate owes a decision, and it cannot be
   dismissed: `Q`/`Esc` are not answers. Browsing trust later is the opposite modality.
4. **The server has one trust verb, and it means "settle a review".**
   `AgentRequest::TrustWorkspace { domains, decision }` grants the listed domains **and refuses
   every other candidate**, because that is what ticking boxes in a review means.

## Decision Drivers

- **A surface must have the same subject as its state.** Trust's subject is the project of the
  thread you are in. A surface whose subject is "the application" cannot host it honestly.
- **A browse surface may not imply decisions.** "Grant `mcp`" from a manager must not refuse a
  pending `skills`; that would be a security inversion produced by a silent side effect.
- **One implementation per effect.** Grant, refuse and revoke differ only in what they *write*;
  what must happen *after* (snapshot, agent posture, project rules, hooks, MCP, skills) is one
  sequence, so it must be one function.
- **Retirement is not a capability cut.** Every removed spelling names the surface that owns its
  capability, and the permission to delete it was buying that surface first.

## Architectural Decisions

### 1. The manager is a session-scoped dialog, not a Settings pane

`DialogKind::WorkspaceTrust` — palette → **Workspace Trust**, no chord (rare and consequential,
like Kill Thread), scoped `DialogScope::Thread` (ADR-0288 renamed the former `Session` scope after its
subject) because its *rows* are this thread's project.

**Why not Settings.** Settings is a global singleton tab with no project identity; a pane whose
contents depended on which thread you entered from would be the exact "which subject owns this
tab" defect that got `/dashboard` and `/settings` out of the composer. Concretely: open Settings
from a workspace-free thread and the pane has no subject at all. Settings also edits declarative
config rows (`client.toml`, `terminal.toml`, web config), while a trust decision is an **audit
act** — a `Deny` is *recorded* and suppresses re-asking until the bytes change. And the
`Authority::Surface` family (Models, Connections, Tools, MCP, Skills) is already all dialogs;
trust would have been the only member living somewhere else.

**Why not the review scene.** Same model, opposite modality. The review must be answered and
cannot be dismissed; a manager is optional browsing. Sharing the *rendering* (`trust_gate`) and
not the *lifecycle* is what keeps the review's invariant intact.

**Why not the dashboard.** Per-project state in a fleet-level surface would need a project picker
inside it — a selector for a subject the thread already names.

### 2. Two typed requests, because "settle a review" and "edit a row" are different actions

| Request | Scope | Meaning |
| :--- | :--- | :--- |
| `TrustWorkspace { domains, decision }` | the reviewed candidate set | grant these, **refuse the rest** (unchanged, review only) |
| `SetWorkspaceTrust { domain, decision }` | exactly one domain | apply this decision, touch nothing else |
| `RevokeWorkspaceTrust` | the whole workspace | delete every grant and unload |

The middle one exists because reusing `TrustWorkspace` would have made the manager refuse domains
the operator never opened. The server encodes the difference as a **parameter, not an inference**:

```rust
enum TrustMode { Review, Scoped }
```

`handle_trust_workspace` → `apply_trust(.., TrustMode::Review)`;
`handle_set_workspace_trust` → `apply_trust(vec![domain], .., TrustMode::Scoped)`; the
"refuse the unselected candidates" branch runs only in `Review`. One persistence-and-reload
mechanism, one declared difference.

### 3. One reload for all three effects

`reload_after_trust(root: Option<&Path>)` is the only implementation of "re-derive the agent's
posture and the loaded assets": snapshot → `agent.set_workspace_security` → config merge →
additional roots → project rules/instructions → hooks → harness state (suppressed mid-round) →
async MCP/skills reload. Grant, refuse and revoke call it; they differ only in what they wrote.
This replaced two implementations (the driver's inline tail and the slash handler's
`reload_trusted_assets`), which is why the retire below could delete 300 lines of command grammar
without losing a step.

### 4. The vocabulary loses the two spellings

`/trust` and `/untrust` leave `define_builtin_commands!`, with `TrustRoute`, `trust_route`,
`parse_trust_domain` and `reload_trusted_assets`. Typing either one is a `RetiredSlash` whose
guidance names the dialog and its verb.

`PROTOCOL_VERSION` 39 → 40 (two request variants).

### 5. A gate for the class of bug this work kept hitting

Three times in this line of work an action was routed to a family whose handler had no arm for
it, and the only symptom was a key that did nothing: `OpenThreadById`, `OpenWorkspaceTrust`, and
— found by the new gate — **`OpenContextPlan`, which was already broken in `dev`**: `/context`
was classified into the navigation family while its arm lived in the telemetry handler, so the
documented reading opened nothing. `every_surface_opening_action_opens_its_surface` drives each
opening action through the real dispatch and asserts the panel it must produce.

## Normative Invariants Established

- **`[INV-TRUST-23]` A Trust Decision States Its Scope** — a decision that settles a reviewed
  candidate set and one that edits a single domain are different operations with different wire
  verbs; neither may be inferred from the other's payload. Encoded by `TrustMode` and by the two
  request variants; enforced by `grant_and_refuse_address_the_selected_domain_only`,
  `an_absent_domain_sends_nothing` and `revoke_is_workspace_wide`.
- **An Opening Action Opens Its Surface** (extends `[INV-SURFACE-01]`) — every action that opens a
  dialog or panel is driven end to end by `every_surface_opening_action_opens_its_surface`; a
  wrong-family classification fails the build's tests instead of a keystroke.

## Consequences & Trade-offs

- **Positive**: the project rung is now empty *and* nothing was lost. Grant, refuse, `status` and
  revoke all live in one thread-scoped surface that needs no query to paint.
- **Positive**: two and a half trust implementations collapsed into one reload plus one
  persistence path; the driver's inline tail is the only one left.
- **Positive**: `/context` works again — a bug that predates this change and had no test that
  could see it.
- **Negative & incurred**: a TUI operator who typed `/trust status` now types two more keystrokes
  (palette → Workspace Trust). The refusal names both steps.
- **Negative & incurred**: a headless or web client has no manager and no spelling, so
  pre-emptive grant / status / blanket revoke are TUI-only until those clients render the
  surface. They were already surface-shaped (the slash handler's `status` was a text rendering of
  the same snapshot), so the honest state is "this is a surface, one client has it".
- **Neutral**: the review scene is untouched, including its own grant/deny path and the
  "refuse the rest" rule.

## Discarded Alternatives & Negative Knowledge

### Alternative A — A "Project" pane inside Settings

- **Why considered**: Settings is where an operator looks for "the switches"; one more section is
  cheap, and it needs no new dialog plumbing.
- **Why rejected**: Settings is a **global singleton**; trust is **per-project**. A pane whose
  rows depend on the thread you happened to enter from makes the tab's subject ambiguous — the
  exact defect ADR-0287 removed `/dashboard`/`/settings` from the composer for. A workspace-free
  thread has no project to show, so the pane would need an empty state *and* a project picker,
  which is a selector for something the thread already names.

### Alternative B — Reuse `TrustWorkspace` for the manager's verbs

- **Why considered**: one verb, no protocol change beyond revoke.
- **Why rejected**: it grants the named domains **and refuses the rest of the candidate set**.
  From a manager row that is a silent refusal of a decision the operator never saw — a security
  inversion produced by a payload shape. Two actions, two names.

### Alternative C — Keep `/trust` and `/untrust` and add the dialog as a second surface

- **Why considered**: zero risk to muscle memory, and the dialog would still be discoverable.
- **Why rejected**: that is the duplicate-spelling shape every earlier ADR removed — the composer
  would still answer a project question, and `a_retired_spelling_is_not_admitted_by_the_dispatcher`
  would have to grow an exception. Two surfaces for one capability is fine; two *vocabularies*
  is not.

### Alternative D — Extend the review scene into a manager

- **Why considered**: same rows, same verbs, same data; one surface instead of two.
- **Why rejected**: the review's invariant is that it is answered, never dismissed. A scene that
  is sometimes mandatory and sometimes browsable breaks the property frontends rely on (it is
  what makes `Esc`/`Q` refusal-safe). Sharing `trust_gate`'s rendering gives the same coherence
  without touching that contract.

## Implementation

| # | Step | Invariant / gate |
| :--- | :--- | :--- |
| 1 | `AgentRequest::SetWorkspaceTrust` + `RevokeWorkspaceTrust`; `PROTOCOL_VERSION` 40 | `[INV-TRUST-23]` |
| 2 | `apply_trust(.., TrustMode)` + `reload_after_trust(root)` — one persistence/reload path for grant, refuse, revoke | `grant_and_refuse_address_the_selected_domain_only` |
| 3 | `DialogKind::WorkspaceTrust` (session scope) + `nuo_view::trust_gate::domain_standing`/`TrustStanding` — one roster for the manager, `domain_rows` still the review's filter | `the_manager_shows_every_domain_the_gate_can_ask_about`, `every_wire_state_has_one_standing_and_one_token` |
| 4 | `g` / `d` / `r` verbs → the two typed requests; `Absent` rows send nothing | `an_absent_domain_sends_nothing`, `revoke_is_workspace_wide` |
| 5 | `/trust`, `/untrust` deleted from the dispatcher with `TrustRoute` and `reload_trusted_assets`; two `Retired` rows name the dialog | `retired_lifecycle_spellings_are_not_admitted`, `a_refusal_names_its_replacement` |
| 6 | Surface-action table gate; fixes `OpenContextPlan`'s misclassification | `every_surface_opening_action_opens_its_surface` |

Verification:

```bash
cargo nextest run --workspace --profile unit
cargo nextest run --workspace --profile integration
cargo nextest run -p nuo-tests --profile e2e
cargo clippy --workspace --all-targets
```

## Links

- Amends: [ADR-0289](0289-the-composers-top-rung-is-the-session.md) §1
- Applies: [ADR-0252](0252-one-action-manifest-declared-primitives-and-compositions.md) (`Authority::Surface`),
  [ADR-0149](0149-command-error-routing-transcript-purity-and-toast-notification.md) `[INV-CMD-12]`
- Reference: `crates/nuo/src/shell/overlays/workspace_trust.rs`,
  `crates/nuo-view/src/trust_gate.rs`, `docs/reference/commands.md`
