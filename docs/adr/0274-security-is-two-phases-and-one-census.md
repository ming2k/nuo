---
id: ADR-0274
title: "Security Is Two Phases and One Census"
status: accepted
date: 2026-11-28
scope: security/guardrails, security/census, protocol, engine, persistence, host, docs/rfc
superseded_by: null
supersedes: []
amends:
  - "[ADR-0188](0188-guardrails-depend-on-contracts-not-persistence.md) (its `[INV-GUARD-01]` single-edge rule survives; its crate identity and module split do not)"
  - "[ADR-0196](0196-model-paths-are-confined-at-the-engine-gate.md) (the one-gate decision survives; the four superseded guards it left behind are retired in Phase 3)"
negative_knowledge: true
---

# 0274. Security Is Two Phases and One Census

- **Status**: Accepted *(Amended by [ADR-0276](0276-security-model-convergence-occam-and-kiss.md))*
- **Date**: 2026-11-28
- **RFC**: [RFC-0007](../rfc/0007-admission-and-enforcement-one-security-model.md)
- **Amends**: [ADR-0188](0188-guardrails-depend-on-contracts-not-persistence.md), [ADR-0196](0196-model-paths-are-confined-at-the-engine-gate.md)
- **Amended by**: [ADR-0276](0276-security-model-convergence-occam-and-kiss.md) (retires speculative `Subject`/`Posture`/`Incarnation` unification and zero-caller `GrantLedger`; keeps the two-phase boundary, single-statement SQL store, single path authority, two sanitizer sinks, and census)
- **Related**: [ADR-0127](0127-workspace-trust-review-obligation-request-lifecycle-and-consistent-refusal.md), [ADR-0180](0180-single-ownership-of-shared-vocabulary.md), [ADR-0186](0186-state-is-partitioned-and-giants-are-prohibited.md), [ADR-0232](0232-a-classifier-is-only-closed-if-its-members-have-producers.md), [ADR-0270](0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md), [ADR-0178](0178-layered-test-architecture-and-hermetic-e2e-boundary.md)

---

## Context and Problem Statement

RFC-0007 measured the security surface and found thirty defects. They share one
shape: **a policy that is declared but not wired is indistinguishable, in a
diff, from a policy that works.**

- `SecretScrubMiddleware` implements redaction in 104 lines and is invoked by
  nothing.
- `AgentEnvelope::enforce` documents itself as "the **single source of truth**
  for the zero-trust admission decision" and is called only by
  `tests/integration/acp/signature_test.rs`.
- `Tool::path_bound` defaults to `false` and its own doc comment claims "the
  architecture tests assert that every tool declaring a file access also
  declares this". No such test exists anywhere in the tree.
- `Tool::scopes()` has fourteen implementations, eighteen constructions, and
  **zero** call sites.

Each of these is green. Each is idiomatic. Each would pass review. That is the
problem: the failure is not in any file, it is in the *count*, and no artefact
in the repository records a count.

Two structural decisions also compete. ADR-0188 forbids the policy crate from
linking storage, and ADR-0196 centralizes path containment in the engine — but
neither says who owns the *answer*, so admission (may this content enter?) and
enforcement (may this act happen?) are executed out of phase: the engine writes
`.nuo/config.toml` and grants `ExWorkspace` from inside a tool-call handler
(`crates/nuo-engine/src/cognition/agent/execution.rs:1080`), while the
persistence crate runs the trust state machine
(`crates/nuo-persistence/src/workspace_security.rs:331`).

## Architectural Decisions

### 1. Two phases, and the boundary between them is a type

Admission produces a `Posture`; enforcement consumes one. Enforcement may not
produce a posture and may not write project configuration. The only state an
enforcement path may write is a ledger row recording a human decision, and that
row changes behaviour only through the next admission. RFC-0007 §5.1 is the
diagram; §5.7 fixes the lifetime of every grant kind.

### 2. One grant ledger, one decision algebra

`Subject` + `Fingerprint` + `GrantScope` replace `ScopeTarget`,
`PermissionScopeKey`, `AssetLocator`, and the dual use of `TrustDomain`. A grant
is one row keyed on `(scope, thread, incarnation, subject, fingerprint)` with a
four-value `Status`; `WorkspaceTrustState` survives as a total *projection* for
the review surface, so ADR-0270's ~19 presentation invariants are untouched.

`Verdict = Allow | Ask | Deny` replaces `PolicyDecision` and `BashVerdict`. The
evaluation order (denial → structural limit → grant match → ask → default) makes
"a denial is never askable" a property of the order rather than a comment inside
one arm.

### 3. A count is a claim, so the count is committed

This is the decision that makes the other ones enforceable.

`crates/nuo-test-support/src/dev/security_topology.rs` computes a census from
the tree; `security-census.txt` is the committed record; the gate fails when the
two disagree **in either direction**, row by row:

```text
INV-SEC-15 | impl ToolMiddleware for | ... with a production caller (Phase 1 deletes the trait) | 2 | - | 0
INV-SEC-11 | enum WorkspaceTrustState  | ... + enum AttestationStatus (Phase 2: one `Status`)      | 2 | - | 1
INV-SEC-29 | Tool::scopes()            | ... call sites (zero readers, zero writers)                | 0 | 0 | 0
```

Three properties follow, and each answers a failure mode that a prose rule
cannot:

- **A fix cannot pass silently.** Moving `impl ToolMiddleware for` from 2 to 0
  fails the gate until the census is re-blessed in the same commit, so the
  number's movement is on the review page rather than in the author's memory.
- **A regression cannot pass silently.** A second `path_bound` override, or a
  new `.scopes()` call site, fails.
- **The distance to done is always visible.** Every row prints `count`,
  `expected`, and `target`. A **debt** row (`expected = -`) records outstanding
  work and names its target; it graduates to **at-target** the moment the tree
  reaches it, at which point any further move is a regression.

The row's identity is a `key` column — the stable symbol being counted, extracted
from the fact's leading backticked token — rather than the prose. Renaming a
fact cannot silently re-point a row at a different count.

### 4. The census found three defects the RFC's own review missed

Writing the census was not bookkeeping. Three rows did not exist in RFC-0007 §1.2
and were found only by counting:

- **`[INV-SEC-33]`** — an unconfined session short-circuits containment
  *before* the canonical (symlink) pass, at two sites
  (`ExecutionEnvironment::resolve_path`, `WorkspaceFsProvider::confined`). So
  `--unconfined` does not merely widen the admitted root set; it disables the
  symlink check as well. The RFC's D4 table noted the missing canonical pass but
  attributed it to implementation drift rather than to the unconfined path.
- **`[INV-SEC-34]`** — the `path_bound` doc comment's claim ("the architecture
  tests assert…") is itself measurable, and it was true of nothing. This is what
  motivated §3's shape: a claim about a test is a countable thing.
- **`[INV-SEC-35]`** — four superseded path guards (`resolve_path`, `confined`,
  `candidate`, and the middleware's delegation) coexist with the one authority
  they were supposed to be replaced by. Stacking guards is not defence in depth;
  it is four chances to disagree, and a census distinguishes "one authority plus
  three dead guards" from "four authorities".

### 5. What this ADR does *not* decide

The crate topology (`nuo-security` → `nuo-security`), the phase-by-phase work
plan, and the wire change all remain RFC-0007's, to be ratified incrementally as
each phase lands. This ADR binds the three decisions that a change to any phase
must respect: the phase boundary, the one ledger, and the census.

## Invariants

- **[INV-SEC-14]** **One path authority.** Exactly one function admits a caller-supplied string into a filesystem path (`fn admit_model_path`); a guard it supersedes is retired in the same change that lands its replacement, never stacked.
- **[INV-SEC-15]** **A policy that is declared is wired.** An enforcement implementation whose call-site count is zero is a defect, reported by the census.
- **[INV-SEC-29]** **A declared capability has a consumer.** `Tool::scopes()` and `ProcessKillSpec` each have zero readers; both are debt rows targeting zero.
- **[INV-SEC-30]** **No wire field without a reader.** `PermissionRequest::hazard` is produced on every prompt and read by no presentation code.
- **[INV-SEC-32]** **A count is a claim.** Every security rule whose satisfaction is a number is recorded in `security-census.txt` with both the current count and the required count; the gate fails when either moves. A rule with no row is not enforced.
- **[INV-SEC-33]** **Unconfined is not unchecked.** Turning confinement off widens the admitted root set; it must not skip the canonical (symlink) pass.
- **[INV-SEC-34]** **No claim without a test.** A comment asserting that an architecture test exists must name a test the census knows about.
- **[INV-SEC-35]** **Superseded guards are retired, not stacked.** Four dead path guards beside one authority is not defence in depth.

## Consequences & Trade-offs

- **Positive**: the three defects above are now visible and owned. Every future
  remediation moves a number that a reviewer sees. The gate is ~1.4s, reads only
  Rust source, and cannot be satisfied by a rename — the row identity is a
  symbol key, not prose.
- **Positive**: `[INV-SEC-32]` generalizes past this subsystem. The same shape
  (compute → commit → fail on either-direction drift) is now available for any
  rule whose satisfaction is countable, which is most architectural rules that
  are not currently enforced by the type system.
- **Negative & Incurred Costs**: a legitimate fix fails the gate until the census
  is re-blessed. That is the intended cost — the bless is one command, and it
  puts the number's movement into the diff. A contributor who does not know
  about it will hit a red gate with a message that names the command.
- **Negative & Incurred Costs**: fifteen rows is a maintenance surface. A new
  security mechanism that wants a count must add a row, and a row whose subject
  is deleted must be deleted with it or the row-count check fires. This is
  deliberate: a census that grows without bound is a census nobody reads, so
  rows are per-invariant, not per-defect.

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Grep assertions inside the existing governance tests
Rejected. A bare `assert!(count == 0)` has no committed record, so it reports
drift only in the *direction the assertion was written for* and says nothing
about what the number was last reviewed at. It also cannot express debt (a
count that is correct at 2 today and must reach 0), so a remediation and a
regression look identical.

### Alternative B — A `deny.toml`-style policy file with no computed side
Rejected. A declared list with no derivation is a second source of truth: the
list says 2 and the tree says 3, and nothing notices. The census's whole value
is that the *derivation* is the source and the file is only the committed
expectation.

### Alternative C — Fail only on an increase (monotone ratchet)
Considered and rejected for the enforced rows. A ratchet lets a fix land
silently, so the number that is supposed to reach zero can reach zero without
anyone noticing it did — which is exactly when the *next* reader needs to know
the rule is now real. Debt rows use the opposite affordance (they never fail on
today's number) but still print the target, so both directions are covered by
one mechanism instead of two.

### Alternative D — Record counts in the RFC and review them by eye
Rejected. This is what RFC-0007 §1.2 already did, and it is why three of its
defects were wrong or missing until the numbers were computed. Prose is not a
mechanism ([`invariants.md`](../dev/standards/invariants.md) §1).

### Alternative E — Count `impl` blocks instead of call sites
Rejected for `[INV-SEC-15]`. Two impls exist and both are dead; counting impls
would report 2 and hide that the *shape* of the defect is "implemented, never
invoked". The census counts impls minus invocations, which is the same number
today but moves correctly the moment either side changes.

## Links

- [RFC-0007](../rfc/0007-admission-and-enforcement-one-security-model.md)
- [ADR-0188](0188-guardrails-depend-on-contracts-not-persistence.md)
- [ADR-0196](0196-model-paths-are-confined-at-the-engine-gate.md)
- [ADR-0232](0232-a-classifier-is-only-closed-if-its-members-have-producers.md)
- [ADR-0270](0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md)
- [docs/dev/standards/invariants.md](../dev/standards/invariants.md)
