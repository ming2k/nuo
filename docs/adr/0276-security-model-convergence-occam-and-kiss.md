---
id: ADR-0276
title: "Security Model Convergence: Occam's Razor and KISS Over Speculative Unification"
status: accepted
date: 2026-12-20
scope: security, protocol, engine, persistence, tui, governance, docs/rfc
superseded_by: null
supersedes: []
amends:
  - "[ADR-0274](0274-security-is-two-phases-and-one-census.md) (retains the two-phase boundary, single-statement SQL trust store, single path authority, two sanitizer sinks, and census; retires the speculative `Subject`/`Posture`/`Incarnation` unification and zero-caller `GrantLedger` port)"
negative_knowledge: true
---

# 0276. Security Model Convergence: Occam's Razor and KISS Over Speculative Unification

- **Status**: Accepted
- **Date**: 2026-12-20
- **Amends**: [ADR-0274](0274-security-is-two-phases-and-one-census.md)
- **Related**: [RFC-0007](../rfc/0007-admission-and-enforcement-one-security-model.md), [ADR-0188](0188-guardrails-depend-on-contracts-not-persistence.md), [ADR-0232](0232-a-classifier-is-only-closed-if-its-members-have-producers.md), [ADR-0254](0254-orthogonal-thread-role-and-workspace-primitives.md)

---

## Context and Problem Statement

RFC-0007 and ADR-0274 successfully eliminated a class of real security defects:
two-phase separation (admission vs. enforcement), the synchronous three-value
`Verdict`, single path authority (`resolve_contained`), two wired sanitizer
sinks, single-statement SQL writes to `workspace_trust_grants`, and a
table-driven asset inventory.

An architectural audit against Occam's Razor ("do not multiply entities beyond
necessity") and KISS revealed that the *scaffolding* and *remaining work plan*
had drifted from fixing real vulnerabilities into speculative unification:

1. **Zero-caller abstraction (`GrantLedger` / `SqliteGrantLedger`)**:
   `nuo-security/src/ledger.rs` and `nuo-engine/src/runtime/grant_ledger.rs`
   existed solely to satisfy unit tests and a governance check, while production
   code (`workspace_security.rs`, `user_assets.rs`) continued writing
   `workspace_trust_grants` directly via `PersistenceHandle`. This violated the
   model's own maxim: *a correct implementation with no caller is worse than a
   missing one*.
2. **Redundant domain enum (`AssetDomain` vs. `TrustDomain`)**:
   `nuo-protocol/src/security.rs` maintained both `AssetDomain` (8 variants) and
   `TrustDomain` (6 variants) with a many-to-one mapping, solely because
   `RuleFiles`/`Instructions` were split and `.nuo/themes` had no trust gate.
3. **Un-gated project theme loading (`.nuo/themes` / `themes/`)**:
   The TUI loaded project-local theme TOML files without admission review,
   despite themes being user presentation preferences (identical in plane to
   user roles in ADR-0254).
4. **Over-engineered policy chain (`PermissionChain`)**:
   Five fixed, load-bearing security checks were wrapped in a `PermissionPolicy`
   trait, five zero-sized structs, and a `Vec<Box<dyn PermissionPolicy>>`
   re-allocated on every tool call. `HookPolicy::evaluate` also performed state
   mutation (`apply_scoped_disables`) inside a supposedly pure decision, and
   `DenyPolicy` + `BrokerPolicy` queried `is_denied` twice.
5. **Speculative remaining roadmap (RFC-0007 W1, W3, W4)**:
   - **W4**: Persisting ephemeral `Session` grants into SQLite with a new
     `threads.incarnation` column (DB v13) even though the product decision is
     *resume never inherits session grants*.
   - **W1**: Upfront introduction of a 7-variant `Subject` enum and a 13-field
     `Posture` god-struct pushed over the wire (`PROTOCOL_VERSION` 38) before
     most variants have real consumers.
   - **W3**: Building a Rust AST/call-graph analyzer to implement six remaining
     §13 static-analysis gates (`UNDECIDED_GATES`) on top of ~1,700 lines of
     governance scanners.

---

## Architectural Decisions

### 1. Delete `GrantLedger` and `SqliteGrantLedger`; enforce `[INV-SEC-31]` on the real SQL module

`crates/nuo-security/src/ledger.rs` and
`crates/nuo-engine/src/runtime/grant_ledger.rs` are deleted. Single-statement
persistence (`upsert_grant`, `load_grants`, `delete_workspace`) is enforced
directly on `crates/nuo-persistence/src/db/workspace_trust.rs` by the
`grant_write_is_one_command` governance gate.

### 2. Replace `PermissionChain` with a single pure function `evaluate_permission`

`trait PermissionPolicy`, `PermissionChain`, `default_chain()`, and the five
policy ZSTs are deleted. `nuo_security::evaluate_permission(&PolicyContext) -> Verdict`
evaluates the fixed order (`hook → disabled → deny → bash-policy → broker`)
with zero heap allocation, zero dynamic dispatch, a single centralized deny
check, and zero side effects. Applying hook `scoped_disables` is performed
explicitly by the caller (`Agent::execute_tool`) before evaluation.

### 3. Themes are user-plane only; retire `AssetDomain`

Project-local `.nuo/themes` and `themes/` discovery is removed from
`crates/nuo/src/shell/config.rs`; custom themes load exclusively from
`$XDG_CONFIG_HOME/nuo/themes` (parallel to ADR-0254 for `.nuo/roles`).
`.nuo/themes` is recorded in `EXCLUDED_SOURCES`.

With every admitted surface mapped 1:1 to a trust decision, the redundant
`AssetDomain` enum is deleted. `ASSET_SOURCES` is keyed directly by
`TrustDomain` (6 entries, 1:1 with `TrustDomain::ALL`).

### 4. Session grants stay in memory; cancel `threads.incarnation` / DB v13 (W4)

Because session grants never survive process restart and are never inherited
across thread resume, storing them in memory (`PermissionStore`) satisfies the
lifetime invariant by construction with zero schema migration, zero stale rows,
and zero persistence complexity.

### 5. Retire upfront `Subject`/`Posture` wire unification (W1) and parser-based gates (W3)

- **W1**: Do not build a speculative 7-variant `Subject` or 13-field wire
  `Posture`. Evolve capability narrowing incrementally when a concrete consumer
  (e.g., subagent ceiling enforcement) requires it.
- **W3**: Freeze `security_gates.rs` at the ten mechanically decidable checks
  and remove `UNDECIDED_GATES`. Rely on Rust's type system, visibility, and
  focused integration tests (such as `snapshot_is_read_only_and_never_writes_grants`
  for `[INV-SEC-21]`) rather than maintaining a custom Rust static analyzer.

---

## Consequences & Trade-offs

- **Positive**: Removes ~600 lines of dead or speculative abstractions
  (`ledger.rs`, `grant_ledger.rs`, `AssetDomain`, `PermissionChain` boilerplate,
  `UNDECIDED_GATES`), eliminates per-tool-call heap allocation in permission
  evaluation, closes the `.nuo/themes` un-gated project read surface, and
  prevents an unnecessary DB v13 migration and 27-file wire protocol churn.
- **Positive**: Every remaining security primitive has a real production caller;
  every governance check inspects real production code.
- **Negative & Incurred Costs**: Repositories that placed custom themes in
  `.nuo/themes` or `themes/` must move them to `$XDG_CONFIG_HOME/nuo/themes`.
  If a future feature needs durable cross-process session grants, a dedicated
  ADR will design it for that concrete requirement.

---

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Wire `workspace_security.rs` through `GrantLedger`
Rejected. `workspace_security.rs` lives in `nuo-persistence`, which cannot
depend on `nuo-security` without introducing a crate cycle (ADR-0188). Moving
all of admission out of `nuo-persistence` just to justify the trait would
create churn with zero security benefit.

### Alternative B — Gate `.nuo/themes` with a seventh `TrustDomain::Themes`
Rejected. Adding a trust-review prompt for terminal color palettes adds user
friction for a pure user-plane preference. Following ADR-0254 (user-plane only)
is simpler and safer.

### Alternative C — Persist session grants in SQLite keyed by `(thread_id, incarnation)`
Rejected. Persisting ephemeral state that must be discarded on resume/restart
adds a DB migration, extra schema columns, and garbage-collection surface to
emulate what RAM already provides for free.
