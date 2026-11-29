---
id: ADR-0270
title: "The Workspace Trust Review Is a Thread Body With a Mandatory Two-Verb Decision"
status: accepted
date: 2026-11-28
scope: presentation/nuo-view, host/nuo, tui/event-loop, tui/trust-review, docs/reference
superseded_by: null
amends:
  - "[ADR-0221](0221-the-trust-gate-is-composed-from-columns-and-bands.md) (the card composition survives; its `ask_user` question model, `answer_to_domains` label mapping, and `Esc skip` footer do not)"
  - "[ADR-0127](0127-workspace-trust-review-obligation-request-lifecycle-and-consistent-refusal.md) §2's pre-attach framing and §4's `PreAttachDecision` (the obligation predicate and the recorded refusal survive; the surface, the request id, and the per-run dismissal latch do not)"
negative_knowledge: true
---

# 0270. The Workspace Trust Review Is a Thread Body With a Mandatory Two-Verb Decision

- **Status**: Accepted
- **Date**: 2026-11-28
- **Amends**: [ADR-0221](0221-the-trust-gate-is-composed-from-columns-and-bands.md), [ADR-0127](0127-workspace-trust-review-obligation-request-lifecycle-and-consistent-refusal.md)
- **Related**: [ADR-0253](0253-one-owner-per-field-thread-instance-and-viewport.md) (thread-resident state), [ADR-0261](0261-unified-two-tier-header-and-single-row-thread-scenebar.md) (the head band), [ADR-0145](0145-composer-and-transcript-are-peer-focus-planes.md) (peer planes)
- **Reference**: [`docs/reference/tui/trust-gate.md`](../reference/tui/trust-gate.md)

---

## Context and Problem Statement

The workspace-trust gate answered one question — *may this workspace's
authored content load?* — and by the time it was measured against the shell that
now exists, it answered it wrong in three independent ways.

### 1. It was an interstitial, and the shell stopped being single-session

The gate painted the whole terminal and the render pass returned early:

```rust
if let Some(pre_attach_state) = app.surfaces.pre_attach.as_ref() {
    crate::shell::pre_attach::draw_pre_attach(f, pre_attach_state, &app.surfaces.theme);
    ui.mount(crate::shell::ui::UiKey::PreAttach, f.area());
    ui.stage_document(std::mem::take(layout_map));
    return true;
}
```

That was defensible while "the workspace is untrusted" could only mean "there is
nothing here yet". It became a defect once the shell grew a tab strip, a scene
bar, and full-screen scenes:

- **The head band was painted over.** The tab strip and scene bar *are* the
  navigation surface; hiding them removes the only visible answer to "where am
  I?" while a user is being asked to authorize a workspace.
- **Global navigation moved the user and not the screen.** `Alt+1..9`, `Alt+w`,
  `Alt+,` and `Alt+0` are resolved *above* the gate's keyboard claim
  (`input/router.rs` §5), so the keys switched tabs — and the gate, mounted
  process-wide, kept covering the frame. The user ended up on another tab,
  looking at the previous tab's black screen.

### 2. It could be dismissed, and dismissal was a decision

Two consecutive implementations made every non-answering key an answer:

| Shape | What it did |
|---|---|
| `Esc` → quit | ended the terminal, which is not an answer to "someone changed AGENTS.md, do you still want it?" |
| `Esc` → `Decline` (and `_ => Cancel` for *every* unbound key) | durably denied every offered asset — an irreversible security decision behind the one gesture every terminal user reads as "close this" |

The footer still said `Esc skip`, which described neither behaviour. And the
catch-all arm meant `j`, `Tab`, `←`, `Backspace` and a stray letter all denied
the workspace silently.

### 3. It was an `ask_user` question, and it was process state

The gate synthesized a `UserQuestionRequest` so the `ask_user` sheet's state
machine could carry the selection, then mapped the returned **display labels**
back to domains (`answer_to_domains`). That imposed three costs:

- a reserved request id, plus two defensive interception arms on the reply path,
  to stop a question no server ever parked from reaching the reply path;
- a second `QuestionModel` shape (`open_closed` + `FreeText::Suppressed`) whose
  only producer was the gate;
- a label→domain map, so the painted string was load-bearing.

The state itself was process-wide (`SurfacesState::pre_attach`,
`UiRuntime::trust_gate_dismissed`), with no notion of which thread or workspace
owed the decision. A decision parked on a background tab was unreachable, and a
tab switch could show another workspace's question.

---

## Decision

### 1. The review is the thread scene's body

`TrustReviewState` lives on `ThreadInstance` (`[INV-TRUST-17]`), alongside the
per-thread `WorkspaceSecuritySnapshot` it is derived from, and the renderer
paints it between the shared head band and the (empty) footer stack — exactly
where the transcript would be. Consequences, all deliberate:

- The head band stays **live and visible**. The tab strip and scene bar are the
  frame's navigation surface on every other body; a decision surface is not a
  reason to remove it.
- Global navigation chords keep working: `Alt+1..9` / `Alt+w` / `Alt+,` move the
  user between tabs and scenes, and the review is still there when they come
  back. Parking is not answering.
- There is no process-wide latch. `trust_review::reconcile` reconciles one
  thread at a time (`[INV-TRUST-17]`): owes a decision → mount; owes nothing →
  retire; owes a *different* decision than the mounted one → re-offer from the
  snapshot (a partial grant settles some domains and leaves others owing, and the
  rows must describe the question that is actually open); decision in flight over
  the same rows → leave alone. The rule keys on `TrustReviewState::mounted`
  alone — one chain from `WorkspaceTrustState::needs_review` to the rows, with no
  second `needs_review()` opinion beside it, because two total definitions of one
  obligation is the exact drift ADR-0127 was written to stop. The snapshot is the state, so a settled workspace can never
  leave a review up, a parked one can never be lost, and a partial decision can
  never leave the surface spinning.
- The footer stack is empty, so there is no composer behind the decision to fall
  through to, and the body is a pointer barrier: a click is not an answer.

### 2. The decision is mandatory, and stated as a closed type

`TrustReviewAction` has navigation, toggling, verb focus and one commit. It has
no `Cancel`, no `Skip`, no dismissal — so no key *can* be routed to one. The
router maps only the review's own keys and returns `InputAction::None` for
everything else (`[INV-TRUST-18]`).

The only ways out that are not answers are the ones that were already global, and
they all keep their meaning: `Alt+1..9` / `Alt+w` / `Alt+,` park the review by
leaving the thread (it is still owed when the tab is viewed again), `F1` / `Alt+h`
open the read-only Help dialog *above* it, and the registered quit chord remains
the operator's escape hatch on every surface.

### 3. The answer is a verb over assets, not an option list

`TrustReviewVerb` is closed (`Trust selected` / `Decline all`) and each verb names
the wire `TrustDecision` it commits, so a refusal can never travel in a field that
means "grant". `TrustReviewOutcome { decision, domains }` is the only shape that
reaches the control plane.

The `ask_user` borrow is gone with the label mapping, the reserved request id, the
reply-path interceptions and the `open_closed` constructor. `QuestionModel` has
one shape again: the AI-authored open question, which is the only thing that
actually asks one.

### 4. The scene capability is declared once

The review is a body, and "which scenes *are* a body under the chrome" used to be
a literal set — `Dashboard | Settings | CommandLog | Diff` — written out at seven
call sites. A seventh scene could be added and still inherit a composer measured
behind it, because the enum had no answer to give. `SceneKind` now declares
`is_chat_pane()` (and `SceneKind::ALL`) once, and every one of those call sites
asks it: which body the transcript pass draws, whether the composer keeps height
(the review is a second reason to answer no), whether the hint bar exists, and
whether ↑/↓ page a scene's own body or walk a chat list.

The predicate it replaces — `is_reading_scene` — was dead code whose doc claimed
the same job while naming a different, narrower set. A predicate nobody reads is
not a capability; it is a label, and it was already wrong.

### 5. Naming

| Old | New | Why |
|---|---|---|
| `PreAttachState` | `TrustReviewState` | it is not "before attach"; `Changed` gates mid-session |
| `PreAttachDecision` | `TrustReviewOutcome` | the surface resolves the answer; the shell only carries it |
| `NUO_FORCE_PRE_ATTACH` | `NUO_FORCE_TRUST_REVIEW` | the fixture mounts on the thread, which is where the review lives |
| `UiKey::PreAttach` | `UiKey::TrustReview` | — |
| `InputAction::PreAttach*` | `InputAction::TrustReview*` | the Cancel variant is gone |
| `AppMutation::PreAttach` | (deleted) | the harness snapshot already carries the posture |
| `AppMutation::PreAttachAttestationError` | `TrustReviewAttestationError { thread_id, message }` | a failure must resume *that* thread's decision |
| `nuo_view::trust_gate::gate_request` | `needs_review` + `domain_rows` | there is no question request to build |

`nuo_view::trust_gate` keeps the presentation vocabulary it owns — `TrustStatus`,
`TrustDomainView`, `GATE_TITLE`, `GATE_CONSEQUENCE`, `headline` — and loses the
request synthesis, the answer mapping, and `TRUST_GATE_REQUEST_ID`.

---

## Alternatives considered

### Alternative A: keep the full-screen interstitial, make `Esc` inert

- **Why considered**: The smallest possible change; the composition was already
  reviewed and the card was already correct.
- **Why rejected**: It fixes half the defect. The frame early-return is what
  makes the head band and the global navigation chords dishonest, and no keyboard
  policy can repair a screen that is not the tab it claims to be.

### Alternative B: an overlay modal (dimmed backdrop over the live frame)

- **Why considered**: Reuses the overlay stack, the modal keyboard policy, and the
  dim pass; a modal is the canonical "answer me" affordance.
- **Why rejected**: An overlay is *above* the frame, including the head band, and
  its keyboard policy is `Modal` — which is the mechanism that let a
  dismissal-shaped verb exist in the first place. A mandatory decision is better
  expressed by what the body *is* than by a policy flag on a modal.

### Alternative C: keep `QuestionModel` and add a third verb

- **Why considered**: Reuses a tested state machine and its multi-select
  semantics.
- **Why rejected**: A question's answer is a subset of its options; this answer is
  a grant/refusal over a set, and one of the two answers (refuse all) is not an
  option at all. Encoding it as an option would mean the refusal row is a domain,
  which is exactly the inversion `TrustDomain` exists to prevent. The MVU purity
  that made the borrow attractive is cheap to reproduce: `TrustReviewState::apply`
  is pure and has no I/O.

### Alternative D: keep the process-wide latch, keyed by thread id

- **Why considered**: Least invasive; the latch already existed.
- **Why rejected**: It is a second source of truth beside the snapshot, and the
  two disagree exactly when they matter — the window between a decision and the
  server's republish. Residency plus "the snapshot is the state" removes the class
  of bug rather than narrowing it.

---

## Consequences

- **Positive**: The head band, the tab strip, and every global navigation chord
  keep working while a decision pends; a pending decision is thread-resident and
  survives tab switches; no key can deny a workspace by accident; the reply path
  has no gate special case; `QuestionModel` has one shape; the trust posture has
  one owner per thread (ADR-0253).
- **Positive**: `Esc` is no longer advertised anywhere on the surface, and the
  painted footer names the verb the confirm key will commit.
- **Negative**: A user who expects "close the dialog with Esc" gets an inert key.
  The card invests the row that used to hold `Esc skip` in naming both verbs and
  the key that walks between them, so the way out is visible without being
  dismissible.
- **Negative**: The review cannot be accepted in one keystroke for a *refusal* —
  it takes `→` then `Enter`. That is the point: a refusal is a decision, and the
  default (Enter on the pre-focused `Trust` verb) is the one a user who reads
  nothing should get.

---

## Invariants

- **`[INV-TRUST-17]` Thread-resident review**: the review is mounted on, retired
  from, and left alone by the *thread's own* `HarnessSnapshot`; there is no
  process-wide dismissal latch, and the mount decision has exactly one chain of
  authority. Enforced by `trust_review::reconcile::tests::*`.
  Enforced by `tests::trust_review::a_background_tab_keeps_its_own_review_and_the_foreground_does_not_borrow_it`.
- **`[INV-TRUST-18]` No dismissal**: no key and no action maps to a refusal other
  than the explicit `Decline` verb, and every unbound key is inert.
  Enforced by `input::tests::trust_review_owns_its_keys_and_swallows_everything_else`,
  `trust_review::tests::there_is_no_action_that_dismisses_without_deciding`, and
  `snapshot_tests::trust_review::the_painted_card_offers_no_key_that_leaves_without_deciding`.
- **`[INV-TRUST-19]` Body, not frame**: the review paints beneath the head band
  and never over it, so the tab strip and the global navigation chords stay
  truthful.
- **`[INV-TRUST-20]` The decision is never clipped**: the card degrades by
  dropping separators, then context, then the consequence, then the headline —
  never the rows, the verbs, or the footer. Below that it states the geometry
  instead of painting half a decision.
  Enforced by `snapshot_tests::trust_review::the_card_never_clips_its_own_footer_or_rows_at_the_smallest_body`
  and `a_body_too_short_for_the_decision_states_the_geometry_instead_of_painting_half`.
- **`[INV-TRUST-21]` No affordance advertises a legend this surface does not
  have**: the footer drops its lowest-ranked key rather than painting `F1 more`,
  because `F1` here is the global Help dialog, which cannot name or commit this
  decision. Enforced by
  `snapshot_tests::trust_review::a_narrow_card_never_advertises_a_legend_this_surface_does_not_have`.
- **`[INV-TRUST-22]` Every cue survives a colorless palette**: the focused verb
  and the row cursor degrade to reverse video when the palette has no fill or no
  luminance ladder, rather than painting `Reset` on `Reset` and leaving weight
  alone to distinguish them. Enforced by
  `the_verb_band_survives_a_palette_with_no_color_ladder` and
  `the_row_cursor_survives_a_palette_with_no_luminance_ladder`.
