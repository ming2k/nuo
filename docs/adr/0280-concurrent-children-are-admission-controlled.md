---
id: ADR-0280
title: "Concurrent Children Are Admission-Controlled, and a Declared Limit Must Have an Enforcer"
status: accepted
date: 2026-04-21
scope: protocol/execution_policy, engine/subagent_tool, server/composition
superseded_by: null
supersedes:
  - "`ExecutionPolicy::max_children_budget` — declared at 16/32, read by nothing"
  - "unbounded parallel `spawn_agent` fan-out (the tool declares `ToolAccesses::none()`, so the batch scheduler never serialized it)"
amends: []
negative_knowledge: true
---

# 0280. Concurrent Children Are Admission-Controlled, and a Declared Limit Must Have an Enforcer

- **Status**: Accepted
- **Date**: 2026-04-21
- **Related**: [ADR-0005](0005-unified-binary-and-concentric-runtime-architecture.md), [ADR-0274](0274-security-is-two-phases-and-one-census.md), [ADR-0279](0279-reasoning-depth-default-is-a-framework-rule-not-a-baseline-literal.md)

---

## Context and Problem Statement

`ExecutionPolicy` has carried a delegation budget since the topology was introduced.
`root_default()` declared `16`; `root_developer()` declared `32`; a derived child declared `0`.

**No code read it.** A tree-wide search found the field in exactly three non-test places: the
struct definition, the three constructors, and one predicate
(`can_spawn_subagent`, which only asked `> 0`). Nothing decremented it, incremented it, compared
it to a live count, or refused a dispatch on it. The `16` was a comment with a type.

Three compounding consequences:

1. **The bound did not exist.** An agent could call `spawn_agent` any number of times. Each call
   became a child agent with its own provider round trip, its own session row, its own token
   ledger, and its own cancellation token.
2. **The batch scheduler could not help.** `spawn_agent` does not override
   [`Tool::accesses`](../../crates/nuo-tool/src/lib.rs), so it inherits `ToolAccesses::none()` —
   documented as "freely parallelizable, never conflicts with anything". This is *correct*:
   independent research children genuinely do not conflict. But it means the resource scheduler
   (ADR-0279's sibling concern: `ToolScheduler` arbitrates by declared *file* access) was
   structurally incapable of bounding them. Fan-out was bounded only by how many tool calls a
   model chose to emit in one assistant message.
3. **The name said two things.** The doc comment read "concurrently **or in total**" — a phrase
   that specifies neither limit. Even a future implementer would have had to guess which one was
   meant. An unimplemented field with an ambiguous unit is the shape that survives review.

The failure mode is the one ADR-0274 counts: **a policy that is declared but not wired is a defect,
not a default.** A declared limit is worse than no limit, because it is what a reviewer reads
instead of looking for the real one.

---

## Architectural Decisions

### 1. The limit is *concurrent in flight*, and the field says so

`max_children_budget` is renamed `max_concurrent_children`. The unit is now unambiguous and is
stated where the number is:

- `root_default()` → `16`
- `root_developer()` → `32`
- a derived child → `0` (a child may not spawn grandchildren; see ADR-0005's one-tier delegation)

"Concurrent in flight" and not "in total" because a total cap would make a long agentic session
fail permanently after sixteen subagents — a bound that turns into an outage. Concurrency is the
resource that actually needs bounding (provider rate limits, child sessions, memory), and a
completed child returns its slot.

### 2. Enforcement is a semaphore, and it *waits* rather than rejecting

The subagent tool holds a `tokio::sync::Semaphore` sized from the policy at bind time
(`bind_execution_policy`, the single place the policy enters the tool). A dispatch acquires a
permit before building a child and releases it when that child settles.

**A semaphore, not a counter, because the correct behaviour under contention is to wait.** A model
that fans eight `spawn_agent` calls into one batch cannot act on a "too many children" error: it
has no retry-later mechanism inside that turn, so a rejection converts a scheduling problem into
a task failure and burns a round to discover it. A permit queue simply runs them
`max_concurrent_children` at a time and returns every result. Waiting is also cancellation-safe:
an interrupted turn drops the pending acquire future, which releases nothing it did not hold.

### 3. The permit is an RAII guard, not a paired release call

`ChildAdmission` owns an `OwnedSemaphorePermit` and releases on `Drop`. The alternative — an
`acquire()`/`release()` pair keyed to the existing `release_child_call` — was rejected because
`release_child_call` is already a manual pairing, and a manual pairing leaks a slot the first time
a new exit path is added (an early `return`, a `?`, a dropped future on abort). The guard makes
"released exactly once" a property of the type system rather than of reviewer diligence.

This matters concretely here: the synchronous path, the `run_subagent_outcome` path, and the
**background** path are three distinct exits. The background path moves its permit **into the
detached task**, so a background child holds its slot until it actually finishes — otherwise
`background: true` would be an unbounded escape from the gate.

### 4. Binding the policy sizes the gate, so the two can never disagree

`bind_execution_policy` builds the semaphore from `policy.max_concurrent_children` in the same
statement that stores the policy. There is no second place that re-derives the number, so "what
the policy declares" and "what is enforced" cannot drift. A zero budget installs **no** gate,
because `can_spawn_subagent()` already refuses every dispatch at that value — a zero-permit
semaphore would be a second, contradictory answer to the same question.

### 5. No policy bound means no gate

Tests and the bare `call` paths drive the tool without a session policy. `None` leaves admission
ungated, preserving pre-existing behaviour for callers that never had a policy to respect. This is
a deliberate boundary: the gate enforces *a declared* limit, it does not invent one.

---

## Invariants

- **`[INV-DELEG-01]` A Declared Limit Has an Enforcer**: `max_concurrent_children` is enforced by
  the subagent tool's admission semaphore. A value in the policy that no code reads is a defect
  (ADR-0274's class), not configuration.
- **`[INV-DELEG-02]` Concurrent, Not Cumulative**: the bound applies to children *currently
  running*. A settled child returns its permit; a session may spawn any number of children over
  its life, `max_concurrent_children` at a time.
- **`[INV-DELEG-03]` One Gate, Sized From One Source**: the semaphore's permits are derived from
  the policy at bind time and nowhere else. A zero budget installs no semaphore because
  `can_spawn_subagent()` already rejects.
- **`[INV-DELEG-04]` Every Exit Releases Exactly Once**: admission is an RAII guard. Normal
  completion, an error arm, a cancelled child, and a dropped future all release; a background
  dispatch holds its permit inside the detached task.

---

## Rejected Alternatives

### 1. Reject the call when the budget is exhausted
Simplest to implement (a counter plus an early `Err`), and wrong for an agent harness: the model
cannot distinguish "you are over budget" from "this task is impossible", and has no in-turn way to
wait. It converts a scheduling property into a user-visible failure and costs a round to discover.
Waiting produces the same bound with strictly better outcomes.

### 2. Declare `ToolAccesses::all()` on `spawn_agent` so the batch scheduler serializes it
Serializes children completely — the opposite of the intent, and it would also block unrelated
tools in the same batch. The scheduler arbitrates *file/resource* conflicts; a policy limit is a
different concern on a different axis. Keeping them separate is why the semaphore lives in the tool
rather than in `ToolScheduler`.

### 3. Keep `max_children_budget` and just start reading it
The field named two different limits. Implementing a reader against an ambiguous unit would have
hard-coded one reading into behaviour with no record of the choice. Renaming is part of the fix:
the compliance a future contributor reads is the doc comment on the field they are about to touch.

### 4. Enforce "in total" by decrementing a budget
Turns a long session into a permanent failure after N subagents, and makes the limit's effect
depend on session age — untestable to reason about and hostile to exactly the long-horizon work
subagents exist for.

---

## Negative Knowledge

- **An unenforced policy field is worse than an absent one.** The absent field prompts "where is
  the limit?"; the present-but-unread field *answers* that question incorrectly. `16` and `32`
  were read by reviewers as bounds for as long as they existed.
- **The batch scheduler is not a global rate limiter.** `ToolAccesses::none()` is the right
  declaration for independent children, and it means the scheduler will never throttle them. Any
  global bound must be enforced by the tool that owns the resource, not inferred from a scheduler
  that was never asked about it.
- **"Concurrently or in total" specifies nothing.** A limit whose unit admits two readings is
  unimplemented in practice, because implementing it requires a decision the field declined to
  make.
