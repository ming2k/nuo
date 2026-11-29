# Workspace Trust Review (Thread Body) Reference

Factual reference for the workspace-trust review: the surface that answers "may
this workspace's authored content load?", where it sits in the frame, what it is
composed of, and the closed vocabulary it is composed from. The *decisions*
behind it are recorded in
[ADR-0270](../../adr/0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md);
the review obligation, refusal semantics and lifecycle in
[ADR-0127](../../adr/0127-workspace-trust-review-obligation-request-lifecycle-and-consistent-refusal.md);
the card composition it inherits in
[ADR-0221](../../adr/0221-the-trust-gate-is-composed-from-columns-and-bands.md).

This page is cited by `crates/nuo/src/shell/trust_review.rs` and
`crates/nuo-view/src/trust_gate.rs`.

---

## 1. Where it sits

The review is a **thread-scene body**, not an interstitial:

```text
┌──────────────────────────────────────────────────────────┐
│ tab-a   tab-b                                          ? │ ◄ Tier 1 TabBar (live)
├──────────────────────────────────────────────────────────┤
│  DEVELOPER                                ~/projects/nuo │ ◄ Tier 2 SceneBar (live)
├──────────────────────────────────────────────────────────┤
│                                                          │
│              ┌──────────────────────────┐                │
│              │ ~/projects/nuo           │                │
│              │                          │                │
│              │ Workspace trust          │                │
│              │                          │                │
│              │ Content changed on disk  │                │
│              │ since you approved it.   │                │
│              │                          │                │
│              │ [x] .nuo/mcp.json   new  │                │
│              │ [x] Project instructions │                │
│              │                     changed │             │
│              │                          │                │
│              │  Trust selected  Decline all │            │
│              │                          │                │
│              │ Unselected content stays │                │
│              │ off and is not asked …   │                │
│              │                          │                │
│              │ Enter trust  ←→ verb  …  │                │
│              └──────────────────────────┘                │
│                                                          │
└──────────────────────────────────────────────────────────┘
```

- It replaces the thread body (transcript, landing hero) and the footer stack
  (composer, activity strip). The body is `theme.backdrop`; the card is
  `theme.panel()`.
- The **head band above it stays live**. `Alt+1..9`, `Alt+w`, `Alt+,`, `Alt+0`
  and the tab strip keep working: parking an undecided workspace and coming back
  is a real option, and closing the tab is the only way to leave the question
  without answering it. The pending decision is stored on the thread, so coming
  back restores it (`[INV-TRUST-17]`).
- The body is a pointer **barrier**: a click anywhere in it is inert, because
  the answer is a key, never a gesture.

### When it mounts

`nuo_view::trust_gate::needs_review(snapshot)` — the single predicate, delegating
to `WorkspaceSecuritySnapshot::needs_review()` — decides. It is `true` for
`Quarantined`, `Changed` and `Expired`, and `false` for the three settled states
(`Absent`, `Trusted`, `Denied`).

`shell::trust_review::reconcile` reconciles **per thread** on every
`HarnessSnapshot`:

| Snapshot | Mounted | Action |
| :--- | :--- | :--- |
| owes a decision | nothing | mount |
| owes nothing | mounted | retire |
| owes a decision | mounted, offered set moved | re-offer from the snapshot |
| owes the same decision | mounted, decision in flight | leave alone |

There is no process-wide latch: the snapshot is the state. The rule keys on one
chain and has no second opinion — `WorkspaceTrustState::needs_review` →
`domains_needing_review` → `trust_gate::domain_rows` →
`TrustReviewState::mounted` — so "does the gate mount?" and "what rows does it
show?" cannot disagree. The third row is what
makes a partial decision land — the server settles some domains, republishes, and
the surface re-offers the smaller question instead of spinning in `Submitting`
over a question nobody can see any more.

---

## 2. The decision is mandatory and two-verb

`TrustReviewAction` is closed and contains **no dismissal**:

| Action | Key | Effect |
| :--- | :--- | :--- |
| `Up` / `Down` | `↑` `↓` | move the row cursor (multi-asset gates only) |
| `Toggle` | `Space` | tick / untick the pointed-at row (multi-asset gates only) |
| `VerbPrev` / `VerbNext` | `←` `→` (also `Shift-Tab` / `Tab`) | move the decision focus between the two verbs |
| `Submit` | `Enter` | commit the focused verb |

Every other key — `Esc`, `q`, `j`, a stray letter, `Backspace`, `Home`, `PageUp` —
resolves to `InputAction::None`: swallowed, never an answer.

Three chords still resolve above the review, and each is deliberate:

| Chord | Why it survives |
| :--- | :--- |
| `Alt+1..9`, `Alt+[`, `Alt+]`, `Alt+0`, `Alt+,`, `Alt+w`, `Alt+t`, `Alt+o` | navigation. The review is a *body*; parking a workspace and coming back is how a user leaves without answering, and the decision waits on the thread. |
| `F1` / `Alt+h` | Help renders **above** the review and cannot answer it; its own modal policy takes the keyboard while it is up. |
| `Ctrl+C` / the registered quit chord | the operator's force-quit, available on every surface including the startup picker. |

`TrustReviewVerb` is closed, and each verb names the wire decision it commits:

| Verb | Label | `TrustDecision` | Domains |
| :--- | :--- | :--- | :--- |
| `Trust` | `Trust selected` | `Grant` | the ticked rows |
| `Decline` | `Decline all` | `Deny` | every offered row |

A `Trust` commit with nothing ticked is **not** a decision and does not submit:
granting zero assets would ask the server to do nothing and let the review
re-open, and the user has a verb for refusing.

Every offered asset starts ticked. A user who presses `Enter` without reading
gets the content the workspace was authored with, not a silently empty session —
and because the refusal is its own verb, that default can never be mistaken for
one.

---

## 3. Which sections are optional

| Section | Present when |
| :--- | :--- |
| Acceptance banner | `NUO_FORCE_TRUST_REVIEW` mounted the fixture |
| Attestation failure | the last decision could not be persisted |
| Workspace path | the offered set contains `TrustDomain::UserAssets` |
| Headline | always (one line per reason class present) |
| Asset rows | always, unless a decision is in flight |
| Verb band | always, unless a decision is in flight |
| Consequence | unless the terminal is too short |
| Footer | always, unless a decision is in flight |

### Degradation ladder

A `Paragraph` in a too-tall rect clips from the **bottom**, and on this card the
bottom is the footer — so a card that simply overflowed would show a decision
with no visible key to commit it. The card therefore gives things up in a fixed
order, and each rung is a complete attempt (with separators first, then without):

| Rung | Dropped | Why it can go |
| :--- | :--- | :--- |
| 1 | the blank separators | they cost a row each and say nothing the band and the tones do not |
| 2 | the context line | the acceptance banner, the failure cause, the workspace path — none is the decision |
| 3 | the consequence line | it explains an unticked row; the verbs still say what they do |
| 4 | the headline | the rows' own status column still carries the reasons |

**The rows, the two verbs, and the footer never drop.** They are the decision:
what is being granted, which way it goes, and the key that commits it. A body too
short for even that states the geometry (`… does not fit this viewport. Resize
the terminal …`) rather than painting half a decision — the same contract the app
applies to its whole frame, scoped to what this card needs.

Within a rung the card's own vertical padding is yielded before the next rung is
taken, because on a body of exactly the decision's height the padding is all that
is left to give.

---

## 4. The row

| Part | Source | Tone |
| :--- | :--- | :--- |
| selection marker | `ChoiceMarker::Checkbox` | `ok()` when ticked, `dim()` when not, band contrast when pointed at |
| asset name | `TrustDomainView::label` ← `TrustDomain::label` | `fg()`, bold while pointed at |
| status | `TrustStatus::token` | `TrustStatus::tone(&theme)` |

The status is **right-aligned to the band's trailing edge**, so statuses form one
column the eye can scan vertically. When the two fields cannot both fit whole, the
**label yields first** and only then the status: a status is a one-word token from
a closed vocabulary, so a clipped one reads as a *different* status (`new` clipped
to `ne` is not an abbreviation), while a path abbreviates legibly
(`.nuo/config.toml` -> `.nuo/config.t…`) and still names the asset family. The token vocabulary is closed, lowercase, and
unbracketed:

| Status | Token | Tone | Meaning |
| :--- | :--- | :--- | :--- |
| `TrustStatus::Changed` | `changed` | `warn()` | the bytes you approved are not the bytes on disk |
| `TrustStatus::New` | `new` | `muted()` | never reviewed |
| `TrustStatus::Expired` | `expired` | `dim()` | lease lapsed; routine re-attestation |

Brackets are forbidden here: `[ROLE]` is the badge slot and `[N queued]` the count
slot (`docs/reference/tui/visual-language.md` §3), so a bracketed status is
misread as one of those.

---

## 5. The footer

| Key | Label | Present when |
| :--- | :--- | :--- |
| `Enter` | the focused verb's own word (`trust` / `decline`) | always (primary) |
| `←→` | `verb` | always |
| `↑↓` | `move` | more than one row offered |
| `Space` | `toggle` | more than one row offered |

There is no exit key. What an unticked row means is stated by the consequence line
directly above the footer, so the keys only have to name the act.

The confirm key names the verb it will commit, so the footer cannot promise a
grant while the refusal verb is focused.

A **single-asset gate is not multi-select**: `Space` is not advertised for one
row, and the state machine refuses the toggle too — otherwise a stray `Space`
would untick the only asset and the next `Enter` would do nothing at all.

---

## 6. The model

`TrustReviewState` is plain data plus one pure transition
(`apply(action) -> Option<TrustReviewOutcome>`):

- `rows: Vec<TrustDomainView>` — captured at mount, index-paired with `ticked`;
- `ticked: Vec<bool>` — parallel to `rows`;
- `highlight: usize`, `verb: TrustReviewVerb` — the cursor and the decision focus;
- `phase: Review | Submitting`, `attestation_error: Option<String>`;
- `root: String` — tilde-shortened, painted only when the decision crosses the
  project boundary.

`TrustReviewOutcome { decision, domains }` is the one shape that reaches the
wire. The direction of the decision and the assets it names travel together, so
a refusal can never be read as a grant.

While `Submitting`, every action is inert. The snapshot is the authority on
whether the decision took; a failed persistence arrives as
`AppMutation::TrustReviewAttestationError`, which resumes the decision with the
cause on screen.

---

## 7. Invariants

| Invariant | Meaning | Enforced by |
| :--- | :--- | :--- |
| `[INV-TRUST-10]` | A painted status is a value; no consumer parses a label | `trust_gate::tests::the_label_is_the_plain_asset_name`, `snapshot_tests::trust_review::the_painted_card_carries_no_status_syntax_in_the_asset_name` |
| `[INV-TRUST-12]` | Sections separated by area; statuses share a column | `the_painted_card_separates_sections_by_area_not_by_a_rule`, `the_painted_card_aligns_statuses_into_one_column` |
| `[INV-TRUST-13]` | A footer advertises only keys that exist | `the_painted_card_advertises_only_keys_that_exist` |
| `[INV-TRUST-17]` | The review is thread-resident: a tab switch parks it, and a settled snapshot retires it | `tests::trust_review::a_background_tab_keeps_its_own_review_and_the_foreground_does_not_borrow_it` |
| `[INV-TRUST-18]` | A review cannot be dismissed, only answered — no key maps to a refusal | `input::tests::trust_review_owns_its_keys_and_swallows_everything_else`, `trust_review::tests::there_is_no_action_that_dismisses_without_deciding`, `snapshot_tests::trust_review::the_painted_card_offers_no_key_that_leaves_without_deciding` |
| `[INV-TRUST-19]` | The review paints beneath the head band, never over it | `shell::event_loop::render::draw_stage_surface` draws it as a body; the global `Alt+…` chords are resolved above the review's keyboard claim |
| `[INV-TRUST-20]` | The card never clips its rows, verbs, or footer; below that it states the geometry | `snapshot_tests::trust_review::the_card_never_clips_its_own_footer_or_rows_at_the_smallest_body`, `a_body_too_short_for_the_decision_states_the_geometry_instead_of_painting_half` |
| `[INV-TRUST-21]` | No affordance advertises a legend this surface does not have (no `F1 more`) | `snapshot_tests::trust_review::a_narrow_card_never_advertises_a_legend_this_surface_does_not_have` |
| `[INV-TRUST-22]` | Every cue is visible on a palette with no color or luminance ladder | `the_verb_band_survives_a_palette_with_no_color_ladder`, `the_row_cursor_survives_a_palette_with_no_luminance_ladder` |

---

## 8. Acceptance fixture

`NUO_FORCE_TRUST_REVIEW=1` (or `true`/`yes`/`on`) mounts a synthesized review on
the initial thread, with every domain awaiting review, so the full six-row
composition can be inspected without preparing a workspace. The card paints an
extra banner naming the env var, because a decision there persists against the
real workspace.
