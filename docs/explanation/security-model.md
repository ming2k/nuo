# The Security Model

Why the security surface is shaped the way it is: two phases instead of one
pipeline, one decision algebra instead of one per caller, and a governance suite
that counts lies instead of promising correctness.

The normative rules are in
[ADR-0274](../adr/0274-security-is-two-phases-and-one-census.md),
[ADR-0276](../adr/0276-security-model-convergence-occam-and-kiss.md), and
[RFC-0007](../rfc/0007-admission-and-enforcement-one-security-model.md). Exact
surfaces are in the [Security Reference](../reference/security.md). This page is
the reasoning.

---

## 1. Two phases, because the questions are different

Most tool-access bugs come from asking one question in the wrong place. "May
this project load a skill?" is not "may this call read a file?". The first is
about **content that arrived on disk**; the second is about **an act that is
about to happen**. They have different lifetimes (a skill is admitted once, a
path is checked per call), different failure modes (stale admission loads
attacker-authored instructions; a missed enforcement check writes outside the
workspace), and different records (admission is durable, enforcement is derived).

So the model names them:

- **Admission** answers whether project content may enter the session. It walks
  an inventory, computes a content digest, consults a ledger, and produces
  `WorkspaceTrustState` for the review surface.
- **Enforcement** answers whether an act may happen. It reads the posture
  admission produced and returns a decision, per call, every time.

The phases meet at exactly one place: the posture. Admission never runs a tool;
enforcement never loads an asset. When those leaked into each other, a
tool-call handler could write `.nuo/config.toml` — granting itself authority as
a side effect of doing its job (`[INV-SEC-10]`).

---

## 2. One decision algebra

Before this model, each gate had its own return type: an `Option<ToolOutput>`
whose `None` meant both "allowed" and "needs a human but I have no channel", a
`bool` whose `false` meant both "denied" and "not applicable", and an enum per
subsystem. The same call could be evaluated twice — once inside the chain, once
outside it to disambiguate the `None` — and prompt the user twice.

`Verdict` fixes that by making the three outcomes disjoint:

- `Allow` — admit;
- `Ask { request, rule }` — a human may widen this, and here is the exact
  question plus the rule to remember;
- `Deny { output, kind }` — reject, with something to show and a typed reason.

Continuation is no longer a variant: a policy with no opinion returns `None`.
"Keep looking" was never a decision, and having it in the answer type meant every
caller had to handle a value that could not happen.

`Ask` carrying its own payload is the important part. When the "needs authority"
answer was a bare `None`, the caller had to reconstruct the question, which meant
re-deriving the scope and re-reading the policy — the second evaluation that
produced the double prompt. An answer that does not carry its question forces the
asker to guess it.

The evaluation order in `evaluate_permission` is fixed and load-bearing: a hook
deny must win before a disabled check, a disabled tool must win before a
declarative deny, and a declarative deny must win before a one-off bash
confirmation or broker allow. That order is pinned by behavioural test
(`evaluation_order_hook_beats_disabled_beats_deny_beats_bash`), because an
ordering property that only exists in a function body is one refactor away from
being reordered silently.

---

## 3. Why policy is synchronous

`nuo-security` has no runtime feature and no `async-trait`. This is a manifest
fact, not a convention: a gate that wants to `.await` fails to compile.

The reason is not performance. An async decision can be **suspended between two
checks**, which means the world can change between "is this denied?" and "is
this granted?" — a time-of-check/time-of-use gap inside the decision itself.
Hooks and bash confirmation genuinely do I/O, so that I/O happens *before* the
chain, and the resolved verdict is handed in. Deciding is then one
uninterruptible read of one posture value.

The same boundary gives the crate its other structural property: it links no
storage. Durable trust grants live in `nuo-persistence::db::workspace_trust`,
and runtime allowlists plug in through `PermissionBackend` at the composition
seam. A `storage → policy` edge would close a cycle through the config structs
that ADR-0188 separated on purpose.

`policy_is_pure` checks both halves — the dependency set is exactly the
allow-list, and production source declares no `async fn`. Adding a runtime is not
a silent convenience; it is an edit to the allow-list, which is a review.

---

## 4. One ledger, one statement at a time

The trust store used to keep a serialized map in `kv_store`. Granting one domain
read the whole map, changed one entry, and wrote the whole map back. The
single-writer actor serialized the *writes* and still lost an *update*: two
grants that interleaved produced one row. The anomaly was not a missing lock; it
was an interface that could express "read the world, change it, write the world".

So `nuo-persistence/src/db/workspace_trust.rs` exposes exactly three single-statement
functions, and none of them hands out a whole scope to mutate:

```text
upsert_grant(...)       one UPSERT
load_grants(...)        one read-only SELECT
delete_workspace(...)   one DELETE
```

There is no `save(state)`. That is stronger than a lock, because the lost-update
shape is no longer expressible — a future caller cannot reintroduce it without
changing the SQL module, which `grant_write_is_one_command` checks directly.

Two planes share the table. A workspace asset and a user asset answer the same
question and differ only in the scope key, so they are the same row shape. A
second table would be a second place for the status derivation to drift.

---

## 5. One path authority

Path containment was re-derived in several guards. Each copy looked correct and
each had a different edge case: one canonicalized before checking, one checked
with a string prefix, one treated `is_confined() == false` as "skip the check
entirely". The last is the dangerous one, because it is an `||` that reads like
an optimisation and behaves like an off switch (`[INV-SEC-33]`).

`resolve_contained` now owns the algorithm: reject null bytes and absolute
escapes, lexically normalize, canonicalize the deepest existing ancestor, require
containment. Confinement is a **parameter that widens the root set**, never a
branch that skips the check. Every guard delegates; the consumers are counted so
a second implementation is visible, and the authority itself is counted so a
deletion is visible too.

---

## 6. Two sinks, not a middleware

`SecretScrubMiddleware` implemented the redaction policy correctly and was called
by nothing. It was an `#[async_trait]` seam the dispatch pipeline never invoked,
so a tool that printed an API key put it in the transcript. The tests passed
because they called the middleware directly.

The fix was not to wire the middleware; it was to ask where bytes actually leave
the process. There are two: the transcript row and the streamed frame. Both now
call `sanitize`, and the spool file is written from bytes derived from the
already-scrubbed value. The pattern table lives in the policy crate because
"which vendors count as credentials" is a policy decision, and the census pins
the call-site count at exactly two — so a third sink is a diff, not a discovery.

This is the general shape of the model's hardest lesson: *a correct implementation
with no caller is worse than a missing one*, because it certifies itself in
tests and lies in production.

---

## 7. Tools declare, the chain decides

A tool used to answer whether policy applied to it:
`if !hazard.requires_permission() { return None }`. That is the tool exempting
itself. It reads like an optimisation and it means the component being governed
owns the decision about whether it is governed (`[INV-SEC-24]`).

Now the declaration always arrives and the chain decides. `path_bound` follows
the same rule: it is derived from `accesses`, not opted into. A tool that
declares file access and forgets the flag gets the gate **on**, because
forgetting a safety declaration must fail closed (`[INV-SEC-28]`).

The concrete consequence worth stating: `unattended` (auto-approve) cannot widen
anything. It converts a missing-authority *question* into an approval; it never
overrides a hard denial. A permission model where the autonomous mode can grant
what the attended mode refuses is a model that will be run unattended for the
wrong reasons.

---

## 8. The census counts lies, not correctness

`security-census.txt` records exact counts of shapes that were "implemented and
unwired": middleware impls, sanitizer call sites, bypass expressions, dead
traits. Zero means every counted lie was either satisfied or deleted.

**Zero does not mean the architecture is correct.** It means no *enumerable*
contradiction remains. A rule like "every outbound door validates egress" is not a
count; it is a rule, and it needs a different instrument. That is why the
governance suite has two halves:

- the **census** counts a population and fails when the number moves in either
  direction — a deleted call site is a regression, and a new duplicate is drift;
- the **§13 gates** state which shape is allowed and report a sentence when it is
  not.

Both report an observation count. A scan that sees nothing must not pass: a
renamed module would otherwise silently disable the check. "A scan that sees
nothing certifies nothing" is a rule about the checks themselves.

The checks are deliberately bounded (ADR-0276): ten mechanically decidable gates
plus the 22-row census. Parser-heavy static analysis is out of scope — Rust's
type system, visibility boundaries, and targeted integration tests carry the
rest.

A gate states its own strength: `asserts` says what it inspects, and `limits`
says which clause it does **not** cover. The hazard-producer scan is textual
and says so; the inventory scan reads `.nuo/...` literals but not a path
assembled with `join`, and says so. The failure message prints both lines. The
exact populations live in the census, where a number moving is the signal. An
approximate check that claimed exactness would be worse than none: it teaches a
reviewer to trust a green line.

The inventory gate is worth calling out because it is the one that finds *new*
surfaces rather than regressions. It reads every `.nuo/` literal in shipped code
and requires it to be recorded; a loader that starts reading `.nuo/widgets`
tomorrow fails the build until someone writes down that the surface exists. That
is how `.nuo/commands` stopped being described in six doc comments while nothing
read it, how `.nuo/themes` was moved to the user plane (parallel to `.nuo/roles`
in ADR-0254), and how the scaffold (`nuo init`, formerly `/init`) stopped creating an unread
`.nuo/agents` directory.

---

## 9. Converged boundaries (ADR-0276)

By design, this model stops at real security boundaries rather than pursuing
speculative unification:

- **No upfront `Subject`/`Posture` wire god-struct**: permission evaluation is
  one pure function (`evaluate_permission`) over `PolicyContext`. New
  capability boundaries are added only when a concrete consumer demands them.
- **Session grants live in memory**: because session grants are never inherited
  across thread resume or process restart, keeping them in `PermissionStore`
  enforces their lifetime by construction without a SQLite schema migration.
