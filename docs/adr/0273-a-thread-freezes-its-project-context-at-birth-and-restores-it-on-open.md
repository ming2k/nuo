---
id: ADR-0273
title: "A Thread's Project Context Is Frozen at Birth and Restored on Open"
status: accepted
date: 2026-12-28
scope: protocol/context, engine/cognition, engine/orchestration, persistence/thread, server/composition, server/handlers, cli
superseded_by: null
supersedes:
  - "the process-wide `PrefixWitness` in `ModelRequestAssembler`"
  - "ADR-0217's three-entry-point claim that prefix drift is answered from the previous request alone"
negative_knowledge: true
---

# 0273. A Thread's Project Context Is Frozen at Birth and Restored on Open

- **Status**: Accepted
- **Date**: 2026-12-28
- **Amends**: [ADR-0217](0217-context-projection-is-inspectable-and-prefix-drift-is-reported.md)
  §2 (drift needs a stated basis), [ADR-0220](0220-the-context-plan-is-a-wire-surface-and-its-dialog-is-a-projection-of-it.md)
  §1 (the plan carries the basis and the epoch)
- **Derives from**: [ADR-0215](0215-context-sources-declare-moment-topic-rank-stability-and-budget.md),
  [RFC-0004](../rfc/0004-context-sources-declaration-budget-and-ownership.md)

## Context and Problem Statement

A thread is a conversation that can be reopened months later. The context its
prompt is assembled from is **not** a property of the running build: `AGENTS.md`,
`.nuo/instructions/**`, and the derived Cargo workspace topology all live on disk
and change under a suspended thread. Three defects followed from treating them as
live values read fresh on every open.

### 1. One conversation saw two different rule sets

`restore_runtime` and `restore_session_runtime` re-read the project rules and
instructions from disk on every open. Turn 1 of a thread was assembled from the
`AGENTS.md` of that day; turn 40, after a `git pull`, was assembled from a
different one — with no epoch, no notice, and nothing in the transcript that could
explain the change. The model's own history described a prompt it was no longer
being given.

The same held for less visible inputs: the workspace topology was re-derived per
`Cargo.toml` mtime, and an untrusted Instructions domain silently composed an
*empty* rules document, so a revoked or expired trust grant removed the project's
rules from a running thread without a single durable record of the removal.

### 2. Prefix drift could not be computed at the moment it mattered

`PrefixWitness` lived on the `Agent`, one per process, keyed by nothing. Two
consequences:

- The master agent outlives `/threads <id>` (it is the same `Arc` for the whole
  server lifetime, by design). The first request of thread B was therefore
  compared against the **last** request of thread A, which is a comparison between
  two unrelated prompts. A `Head` movement — the one signal that catches an impure
  source — could be produced by nothing more than a thread switch.
- A fresh process had an empty witness, so `classify` returned
  `PrefixDrift::None` by construction. The first request of every restarted thread
  — the single request most likely to have changed — reported "unchanged".

### 3. `Head` drift conflated two different facts

ADR-0217 defines `Head` as "a frame or `Frozen` block changed with no route
change", and calls it a defect. That is true when the comparison is the previous
request **in the same process**: nothing legitimately moves a frozen block between
two consecutive turns. It is false when the comparison is a durable baseline: a
new binary composes a new `agent.coding_baseline`, which is the expected
consequence of an upgrade. Without recording *what* the drift was measured
against, an operator cannot tell the two apart, and a warning class that fires on
every upgrade is a warning class everyone learns to ignore.

## Architectural Decisions

### 1. The `Workspace` stability band *is* the frozen set

A thread's frozen project context is exactly the inputs whose
[`Stability`](../reference/lifecycle-and-action-semantics.md) is `Workspace`:
`project_rules`, `project_instructions`, `workspace_topology`. The set is derived
from the declaration, never listed by hand.

`Session` inputs (`/language`, a trust grant) and `Route` inputs (`/model`, the
tool surface) stay live, because changing them *is* the user speaking now.
Freezing them would make a deliberate act invisible until the next `/context
rebase`.

Trust is the sharpest case of this and gets its own invariant
(`[INV-CTXEPOCH-07]`): the baseline records what the project *said*, while the
Instructions trust domain decides whether the project may be read **at all**. A
non-`Trusted` state therefore blanks the frozen band on the next request, exactly
as it blanks the live one — a freeze that outranked `/untrust` would turn a
security act into a request the harness silently ignores.

```rust
pub struct WorkspaceContextSnapshot {
    pub project_rules: String,
    pub project_instructions: Vec<ScopedInstruction>,
    pub workspace_topology: Option<String>,
}
```

### 2. One baseline per thread, stored as session state

`ThreadContextBaseline` is a `ThreadData` field, so it rides the journal and is
rebuilt by the same replay every other session fact uses. It carries:

| Field | Why |
| :--- | :--- |
| `epoch` | Monotonic. `0` is birth; `/context rebase` appends. |
| `origin` | `Birth` / `Upgrade` / `Rebase`, so a thread that predates this contract is not credited with a birth capture it never had. |
| `snapshot` | The restore payload. |
| `inputs` | SHA-256 per frozen input; the drift comparison reads only these. |
| `prefix_fingerprint`, `route`, `window_tokens`, `instructions_ceiling_tokens` | The prompt identity this epoch produced. |
| `blocks` | Ids, bands, costs, digests — **no rendered text**. |

A durable copy of the prompt is what ADR-0217 Alternative D rejected on
unbounded-growth grounds. A baseline is not that: it is one record per thread
(two after a rebase), each input already bounded by its own source budget (8k /
4k / 1.5k tokens). The frozen *inputs* are the honest substitute, because they are
what a reader can actually restore.

### 3. Assembly reads the freeze; the drift comparison reads the disk

Two functions, two questions, and no flag between them:

| Reader | Question | Cost |
| :--- | :--- | :--- |
| `Agent::context_inputs(tools)` | what does *this request* assemble from | the whole `ContextInputs` |
| `Agent::live_workspace_snapshot()` | what does the *disk* say now | the three frozen inputs |

The first restores the thread's baseline; the second deliberately does not,
because that is the comparison. They live in `agent/context_inputs.rs` together so
"what the workspace says" cannot grow a third reader, and
`load_workspace_context` is the one loader underneath both — there is no second
reader of `AGENTS.md` in the request path.

An earlier draft threaded a `restore_workspace: bool` through one function. It was
replaced: a flag made the two readers one function with two personalities, which is
precisely how the drift comparison came to allocate a full `ContextInputs` (skill
catalog, every selector match, two topology `stat`s) twice per request in order to
discard all but three values.

### 4. The witness is per thread, and the basis is recorded

`ModelRequestAssembler` holds a `HashMap<thread, PrefixWitness>`. Classification
takes the finest available comparison, in this order:

| Witness available | `DriftBasis` | Meaning of a `Head` move |
| :--- | :--- | :--- |
| previous request, same thread | `PreviousRequest` | **defect** |
| the thread's measured baseline | `ThreadBaseline { epoch }` | an upgraded build |
| neither | `None` | no comparison was made |

`PrefixDrift::is_defect` alone can no longer answer "is this a defect": a reader
must call `is_defect_against(&basis)`, which every surface does
(`ContextPlanView::drift_is_defect`, `ContextPlan::drift_is_defect`).

### 5. The kernel captures; the host persists

The `Agent` cannot write durable state. It captures the baseline when the first
request under an epoch is measured, and hands it over through
`take_pending_baseline`. The round's turn-boundary save point drains it, so the
freeze lands on the same durable boundary as the messages it froze the context
for, and a crash before that point simply re-captures identically on the next run.

Writes are narrow by construction:

- `ensure_context_baseline` — writes only when none exists;
- `complete_context_baseline` — writes only when the stored epoch has the same
  number **and** is still unmeasured;
- `set_context_baseline` — the `/context rebase` act, which overwrites and returns
  what it replaced.

### 5b. The forensic record carries the basis

`RequestProjection` gains `drift_basis` and `context_epoch`. A reader re-opening
that archive months later has no process to ask what a `Head` movement was
compared against, so a record that stored the movement and withheld the basis
would report a finding and hide its classification. Both fields default, so
records written before them decode as "not recorded" rather than as a fabricated
comparison.

### 6. A moved project context is a disclosed fact, not a silent adoption

`/context` gains a `Context` row and `ContextPlanView` gains `baseline_drift` +
`epoch`, so a reopened thread shows:

```text
Context epoch 3 — PROJECT RULES MOVED (project_rules)  frozen copy still
        assembled; /context rebase adopts the current files
```

Rule-bearing movement (`project_rules`, `project_instructions`) additionally
raises exactly one `NoticeKind::ContextBaseline` per epoch. Reference data moving
(`workspace_topology`) is shown in the row and never announced: a notice class
taught to fire on architecture summaries is a notice class the operator dismisses.
The latch is the announced epoch number, so a rebase earns its own disclosure if
the files move again.

`/context rebase` is the one act the command carries, declared as a subcommand
whose effect is `Mutation` while the bare form stays `Reading` — the vocabulary
already distinguishes them (ADR-0140).

## Normative Invariants

- **[INV-CTXEPOCH-01] The Frozen Set Is Derived From Stability**: the set of
  frozen inputs is `InputKey::stability() == Stability::Workspace`, and the
  snapshot's digest list names exactly those inputs. A hand-written list is a
  second declaration of stability. Enforced by
  `cognition::context::inputs::tests::the_frozen_half_is_exactly_the_workspace_band`
  and by `FROZEN_INPUT_KEYS`.
- **[INV-CTXEPOCH-02] Assembly Reads The Baseline, Never The Disk**: once a thread
  has a baseline, every request's `Workspace` band comes from it. Enforced by
  `tests::context_baseline::an_installed_baseline_keeps_assembling_its_frozen_rules`
  and by the single-flag `context_inputs_with` seam.
- **[INV-CTXEPOCH-03] Drift Names Its Basis, And A Baseline Head Move Is Not A
  Defect**: `ContextPlan::drift_basis` is mandatory, `is_defect_against` is the
  only defect predicate a reader may use, and a `Head` move against
  `ThreadBaseline` is reported as a build change. Enforced by
  `cognition::model_request::tests::a_build_change_against_a_baseline_is_reported_but_is_not_a_defect`,
  `a_second_thread_never_sees_the_first_threads_witness`, and
  `shell::overlays::context_plan::tests::a_head_drift_against_a_baseline_is_explained_rather_than_accused`.
- **[INV-CTXEPOCH-04] The Kernel Captures, The Host Persists**: no kernel path
  writes durable state; the baseline reaches the journal only through the
  turn-boundary drain. Enforced by the `pending_baseline` hand-over being the only
  kernel-side write, and by `take_pending_baseline` being a take.
- **[INV-CTXEPOCH-05] An Unrecorded Comparison Is Not A Finding**: an absent
  baseline, or one written before digests existed, reports
  `BaselineDrift::None` and never a fabricated "moved"; a thread older than this
  contract is marked `BaselineOrigin::Upgrade`, never `Birth`. Enforced by
  `a_baseline_without_digests_reports_nothing_rather_than_none` and
  `a_missing_baseline_or_unrecorded_digests_report_nothing`.
- **[INV-CTXEPOCH-06] One Disclosure Per Epoch, Rules Only**: the moved-context
  notice fires at most once per epoch number and only when rule-bearing text
  moved. Enforced by
  `tests::context_baseline::a_moved_project_context_is_announced_once_per_epoch`
  and `a_moved_topology_is_reported_but_not_announced`.
- **[INV-CTXEPOCH-07] Trust Outranks The Freeze**: the Instructions trust domain
  is read live on every request, and a state that is not `Trusted` blanks the
  frozen band exactly as it blanks the live one. A baseline records what the
  project *said*; a grant decides whether it may be read at all — so `/untrust`
  or an expired attestation must never be overruled by a snapshot. A revocation
  also reports no baseline drift, because a decision is not a file that moved and
  `/context rebase` would be a remedy with nothing to read. Applied at both
  moments — the loader (`load_workspace_context`) for a fresh read and
  `Agent::set_workspace_security` for content already in memory — from one
  predicate. Enforced by
  `tests::context_baseline::revoking_trust_blanks_the_frozen_rules`.
- **[INV-CTXEPOCH-08] A Subagent Inherits The Epoch And Never Captures One**: the
  baseline cell is shared by handle, so a child assembles the thread's frozen
  project context and a `/context rebase` reaches both; the child's drift witness
  is keyed `<thread>#subagent`, so it cannot overwrite the parent's; and a child
  never captures a baseline, because a delegation is not a thread's birth.
  Enforced by
  `tests::context_baseline::a_subagent_inherits_the_threads_epoch_and_never_captures_one`,
  `a_subagent_never_writes_the_parents_witness`, and
  `opening_a_thread_announces_a_moved_project_context`'s sibling
  `a_subagent_never_captures_a_birth_baseline`.
- **[INV-CTXEPOCH-09] Only A Dispatch Commits**: `AssemblyPurpose::Dispatch`
  records the measurement, advances the witness, and may capture a baseline;
  `Observe` does none of the three. Estimation (which runs on the blocking pool
  and races the real dispatch on a fresh thread), `/debug preview`, and the
  payload-relief / overflow-compaction re-projections are observations. Enforced
  by `tests::context_baseline::an_observation_does_not_capture_or_advance`.

## Consequences & Trade-offs

- **Positive**: a reopened thread assembles the prompt its transcript describes;
  prefix drift is meaningful across a restart and across a thread switch; a binary
  upgrade is no longer indistinguishable from an impure source; a moved `AGENTS.md`
  is one durable, in-band disclosure with a named remedy; an untrusted or expired
  Instructions grant can no longer silently empty a running thread's rules,
  because the frozen copy is what the request reads.
- **Negative & Incurred Costs**: `ThreadData` grows by one bounded record; a
  thread that wants the repository's newest rules must say so (`/context rebase`),
  which is friction by design; the `Workspace` band's live values are read on
  every request only to compute the drift comparison (three file reads, already
  mtime-cached for the topology and now the sole reader of the rule files); a
  thread created before this contract reports `first-recorded` rather than a true
  birth baseline, so its earliest epoch is honest but not original.
- **Neutral**: no new crate, no new process, no schema migration — the baseline is
  a `#[serde(default)]` field on the session row, so a pre-contract thread loads
  with `None`, which is exactly the state `[INV-CTXEPOCH-05]` describes.

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Pin the whole rendered prompt per epoch

- **Why considered**: Maximum fidelity: restoring would be a byte copy.
- **Why rejected**: ADR-0217 Alternative D already rejected a durable copy of the
  prompt on unbounded-growth grounds, and that reasoning does not weaken by moving
  the copy from per-request to per-epoch. The frozen inputs are bounded by their
  own budgets and are what a reader can actually restore; the rendered prompt is a
  pure function of them plus the live half.

### Alternative B — Always re-read the disk; announce the difference instead

- **Why considered**: No new durable state, no rebase verb, no restore path.
- **Why rejected**: It keeps the defect. The thread would still assemble a
  different prompt after a `git pull`, and the announcement would be an
  explanation of a *fait accompli* the model already read. Consistency is the
  requirement; disclosure alone is not a weaker version of it.

### Alternative C — Keep one process-wide witness and reset it on thread switch

- **Why considered**: Smallest diff: one `forget()` call.
- **Why rejected**: It fixes the thread-switch confusion but not the restart
  hole, and it leaves the `Head`-is-always-a-defect conflation intact. The witness
  and the baseline answer different questions — "did the prompt move during this
  process" and "does this thread still have the context it started with" — and
  merging them into one value is how a routine upgrade came to look like a defect.

### Alternative D — Store the baseline as a transcript fact

- **Why considered**: Would make the epoch visible in the replayable transcript.
- **Why rejected**: It is not conversation. A `SystemNotice` row would enter the
  model window and be sent on every subsequent request; a hidden injection would
  ride the projection. The baseline is *session* state — the same tier as the role
  manifest and the provider pin — and a transcript fact is the one tier it must not
  occupy.

### Alternative E — Freeze the whole `ContextInputs`

- **Why considered**: One field instead of a derived set.
- **Why rejected**: It would freeze `/language` and `/model` decisions, making a
  user's explicit act invisible until the next rebase. The stability band already
  states which values change *without anyone deciding*; those are the ones a
  baseline pins.

## Links

- [ADR-0215](0215-context-sources-declare-moment-topic-rank-stability-and-budget.md)
- [ADR-0217](0217-context-projection-is-inspectable-and-prefix-drift-is-reported.md)
- [ADR-0220](0220-the-context-plan-is-a-wire-surface-and-its-dialog-is-a-projection-of-it.md)
- [RFC-0004](../rfc/0004-context-sources-declaration-budget-and-ownership.md)
- [Context Engineering](../explanation/context-engineering.md)
- `crates/nuo-protocol/src/context/epoch.rs` — the baseline and drift vocabulary
- `crates/nuo-engine/src/cognition/model_request/mod.rs` — `PlanRequest`, the
  per-thread witness, and `AssemblyPurpose`
- `crates/nuo-engine/src/cognition/agent/baseline.rs` — capture, install, disclose
- `crates/nuo-engine/src/cognition/agent/context_inputs.rs` — the two readers of
  the frozen band
- `crates/nuo-engine/src/cognition/context/workspace.rs` — the one workspace loader
