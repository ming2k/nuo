# Security Reference

The exact surfaces of the admission-and-enforcement model: where each decision is
made, what it returns, what is recorded, and which automated check stops a change
from quietly removing a gate.

Source of truth for the *rules* is
[ADR-0274](../adr/0274-security-is-two-phases-and-one-census.md),
[ADR-0276](../adr/0276-security-model-convergence-occam-and-kiss.md), and
[RFC-0007](../rfc/0007-admission-and-enforcement-one-security-model.md). This
page is the map; the ADRs are the contract.

---

## 1. Two phases, one vocabulary

| Phase | Question | Owner | Durable record |
| :--- | :--- | :--- | :--- |
| **Admission** | May this project content enter the session at all? | `nuo-protocol::security` (inventory) + `nuo-persistence::workspace_security` (state) | `workspace_trust_grants` |
| **Enforcement** | May this act happen, now? | `nuo-security::permission_policy` + `nuo-security::enforcement` | nothing — decisions are derived per call (session grants live in memory) |

An act is always evaluated against the posture that admission produced. Admission
never answers "may this tool run"; enforcement never answers "may this skill
load".

---

## 2. Crate and module map

| Location | Contents |
| :--- | :--- |
| `crates/nuo-security/src/lib.rs` | crate root, re-exports, the synchronous/no-storage contract |
| `crates/nuo-security/src/permission_policy.rs` | pure synchronous `evaluate_permission(&PolicyContext) -> Verdict` |
| `crates/nuo-security/src/permission_store.rs` | in-memory session grants, durable allow/deny rules, and command admission |
| `crates/nuo-security/src/enforcement/bash.rs` | shell command policy (`Allow` / `Confirm` / `Deny`) |
| `crates/nuo-security/src/enforcement/command.rs` | shell line → segments, safe-subcommand classification |
| `crates/nuo-security/src/enforcement/flow.rs` | `sanitize::text` / `sanitize::output` |
| `crates/nuo-security/src/enforcement/guard.rs` | round-loop guard |
| `crates/nuo-security/src/enforcement/interaction.rs` | whether a human is reachable |
| `crates/nuo-security/src/enforcement/scoped_tools.rs` | per-round tool withdrawal from hooks |
| `crates/nuo-security/src/enforcement/shell.rs` | destructive shell-input patterns |
| `crates/nuo-security/src/enforcement/trajectory.rs` | trajectory fingerprint used by the guard |
| `crates/nuo-protocol/src/execution.rs` | `resolve_contained` — the one path authority |
| `crates/nuo-protocol/src/security.rs` | wire vocabulary & 1:1 asset inventory (`TrustDomain`, `ASSET_SOURCES`, `EXCLUDED_SOURCES`, `WorkspaceTrustState`, `WorkspaceSecuritySnapshot`) |
| `crates/nuo-persistence/src/workspace_security.rs` | digest, stored-row projection, trust state derivation |
| `crates/nuo-persistence/src/db/workspace_trust.rs` | single-statement SQL store (`upsert_grant`, `load_grants`, `delete_workspace`) |
| `crates/nuo-acp/src/routing/router.rs` | the inter-agent boundary (`cross`, `BoundaryEnforcement`) |

**Dependency direction.** `nuo-security` depends on `nuo-tool` and `nuo-protocol`
only. It links no storage and carries no runtime feature, so a gate that wants to
`.await` or open a database does not compile there. This is checked by the
`policy_is_pure` gate, not by convention.

---

## 3. Permission evaluation

`nuo_security::evaluate_permission(&PolicyContext) -> Verdict` is a single,
pure, synchronous function that evaluates five fixed checks in load-bearing
order and returns the first terminal verdict:

| # | Check | Verdict it can return | Notes |
| :--- | :--- | :--- | :--- |
| 1 | `check_hook` | `Deny` | Honours an already-resolved PreToolUse hook denial; hook `scoped_disables` are applied by the caller before evaluation |
| 2 | `check_disabled` | `Deny` | User-disabled and hook-withdrawn tools |
| 3 | `check_deny` | `Deny` | Declarative `[permissions].deny`; checked once against target and submission scope, never overridable by a prompt |
| 4 | `check_bash` | `Deny` / `Ask` | Complete for `execute_command`; a `Confirm` becomes a one-off `Ask` |
| 5 | `evaluate_broker` | `Allow` / `Ask` | Safe targetless fast-path, declarative/session allow rules, `unattended` auto-approve, or interactive `Ask` |

`Verdict` has three variants:

| Variant | Meaning |
| :--- | :--- |
| `Allow` | The act is authorized |
| `Ask { request, rule }` | Not authorized, but a human may widen it; carries the prompt payload and the rule to persist on `Always` |
| `Deny { output, kind }` | Outside the policy and not askable; `kind` says which door closed (`Hook`, `Disabled`, `Rule`, `CommandPolicy`) |

Evaluation is **pure and synchronous** (`[INV-SEC-12]`). Everything it needs
from I/O — the hook verdict, the preview — is resolved by the caller and handed
in through `PolicyContext`. There is no `.await`, no trait-object dispatch, and
no state mutation inside `evaluate_permission`.

`unattended` (`auto-approve`) converts an `Ask` into `Allow`. It never overrides
a hard denial: hook denies, disabled tools, declarative deny rules, and bash
command-policy denies all still fire. Nor does it persist an allow rule.

Session grants live exclusively in memory (`PermissionStore`). They never
survive process restart and are never inherited across thread resume (ADR-0276).

---

## 4. What a tool may declare

| Tool method | Role |
| :--- | :--- |
| `accesses(arguments)` | What this call touches. The **derivation input** to `path_bound`. |
| `path_bound()` | Whether the engine confines the call's path. Defaults to `!accesses(...).0.is_empty()` — derived, never opt-in (`[INV-SEC-28]`). |
| `scope_target(arguments)` | The locatable target for scope matching: `Path`, `Command`, or `Unspecified`. |
| `permission_submission(arguments)` | Label, description, hazard level, and structured payload. A declaration; never a decision. |
| `risk_profile()` | The tool's ceiling, used for preview/journal classification. |

A tool has **no** method that answers "does policy apply to me?" or that returns
a decision. `permission_submission` always arrives; the chain decides what it
means (`[INV-SEC-24]`, enforced by the `tools_declare_but_do_not_decide` gate).
The tool contract therefore does not name `Verdict`; only the policy crate does.

`ScopeTarget` lives in `nuo-tool` as tool metadata. It is *not* the authority
vocabulary: the tool's declaration is an input to the policy layer, which will
name the subject in its own closed vocabulary (`Subject`, §5.2 of the RFC) once
that type lands.

---

## 5. The trust ledger

### Table

```sql
CREATE TABLE workspace_trust_grants (
    workspace_key TEXT NOT NULL,
    domain        TEXT NOT NULL,
    effect        TEXT NOT NULL CHECK (effect IN ('granted', 'denied')),
    digest        TEXT NOT NULL,
    expires_at_s  INTEGER NOT NULL DEFAULT 0,
    decided_at_s  INTEGER NOT NULL,
    PRIMARY KEY (workspace_key, domain)
);
```

One row per decided `(workspace, domain)`. A granted row may carry a 30-day
re-attestation lease; a denied row carries `0`, because a refusal stands until
the content moves.

### Single-statement SQL surface

`crates/nuo-persistence/src/db/workspace_trust.rs` exposes exactly three
functions:

| Function | Statement |
| :--- | :--- |
| `upsert_grant(...)` | one `UPSERT` |
| `load_grants(...)` | one read-only `SELECT` (`[INV-SEC-21]`) |
| `delete_workspace(...)` | one `DELETE` for a workspace |

There is no `save(state)` and no `load_for_update`. Read-modify-write is the
lost-update shape; removing the ability to express it is stronger than adding a
lock (`[INV-SEC-31]`). The function set is checked directly by
`grant_write_is_one_command`.

### Inventory and domains

`TrustDomain` is the single admission vocabulary (`mcp`, `skills`, `hooks`,
`instructions`, `ex-workspace`, `user-assets`). `/trust` and `/untrust` accept
these names; `/trust status` reports the projection.

What each domain *covers* is data, 1:1 with `TrustDomain::ALL`, in
`nuo_protocol::security`:

| Table | Role |
| :--- | :--- |
| `ASSET_SOURCES` | one `AssetSource` per `TrustDomain`: project-relative paths plus an optional `Projection` into `.nuo/config.toml` |
| `EXCLUDED_SOURCES` | every project path the build deliberately does not read (including `.nuo/roles`, `.nuo/themes`, `.nuo/commands`, `.nuo/agents`), with the reason |
| `domain_paths(domain)` | the paths a trust domain digests |
| `config_projection_key(domain)` | the `.nuo/config.toml` table a domain digests, or `None` |

`UserAssets` declares `Projection::UserPlane` (the XDG directory, not the
workspace) and `ExWorkspace` declares `Projection::ConfigTable("workspace")`,
so an entry with no file paths still says how its content is represented. A
domain entry with neither paths nor a projection is rejected by
`exclusions_are_recorded`.

### Presentation states

`trust_state` in `nuo-persistence/src/workspace_security.rs` is the **only**
derivation of `WorkspaceTrustState`:

| State | Meaning |
| :--- | :--- |
| `Absent` | No content on disk; nothing to decide |
| `Quarantined` | Content exists, no decision recorded |
| `Changed` | Recorded digest ≠ current content (a `git pull` or edit) |
| `Trusted` | Granted, digest matches, lease not expired |
| `Expired` | Granted, digest matches, lease lapsed |
| `Denied` | A human refused this content |

No consumer derives a state by counting or by re-reading the table.

---

## 6. Path authority

`nuo_protocol::execution::resolve_contained(raw, roots, confined)` is the one
implementation of lexical + canonical containment. Every guard delegates to it:

1. reject null bytes and absolute escapes before touching the filesystem;
2. lexically normalize `.` / `..`;
3. canonicalize the deepest existing ancestor and require containment.

Confinement is a **parameter that widens the root set**, never a `||` that skips
the check (`[INV-SEC-33]`). The implicit roots (temp, global skills) are admitted
by `admits_temp_path` / `admits_skills_path` inside the authority, not re-derived
by callers (`[INV-SEC-35]`).

---

## 7. Flow: two sinks

`sanitize::text` (streamed chunk) and `sanitize::output` (`ToolOutput`) are the
only two call sites in `nuo-engine`, and both are counted. The spool writer takes
bytes derived from the already-scrubbed value, so a tool that echoes
`sk-proj-…` leaks into neither the transcript, nor the stream frame, nor the
spool file (`[INV-SEC-15]`).

Vendor patterns live in `nuo-security::enforcement::flow` — policy owns the
patterns; the engine owns the sinks.

---

## 8. Inter-agent boundary

`nuo-acp`'s router calls `BoundaryEnforcement` at exactly one crossing site
(`[INV-SEC-19]`). A `Local` hand-off stays in-process and is exempt; a `Remote`
hand-off is signature-checked regardless of the `collaboration` feature flag.
The `.enforce(` call-site count is pinned by the census.

---

## 9. Mechanical checks

Two complementary suites, both runnable from `crates/nuo-test-support` alone:

| Suite | What it asserts | Location |
| :--- | :--- | :--- |
| **Census** | exact counts of declared-vs-wired shapes; any move in either direction fails | `dev/security_topology.rs`, record in `dev/security-census.txt` |
| **§13 gates** | rules that hold or not — dependency set, single authority, port verb set, one direction of hazard derivation, recorded exclusions, and so on | `dev/security_gates.rs` |

The integration-tier entry points are
`tests/integration/governance/architecture_firewall.rs::test_inv_security_topology_census`
and `::test_rfc0007_section13_gates`.

### Running them

```bash
# inner loop (1.5 s)
cargo nextest run -p nuo-test-support

# integration tier
cargo nextest run -p nuo-tests --profile integration -E 'test(governance)'
```

### Changing a count

A count moving is a review, not a chore:

```bash
cargo nextest run -p nuo-tests --profile integration \
  -E 'test(governance::architecture_firewall::bless_security_census)' --run-ignored only
```

Then explain every changed line of `security-census.txt` in the commit message.
Deleting a call site and deleting a duplicate both move a number; the reviewer
has to know which happened.

---

## 10. Invariant index

| Invariant | Enforced by |
| :--- | :--- |
| `[INV-SEC-10]` no handler writes configuration | census: `.nuo/config.toml` write sites, `add_project_additional_root` |
| `[INV-SEC-11]` one trust vocabulary, one statement per mutation | census + `one_ledger` gate |
| `[INV-SEC-12]` policy is synchronous | `policy_is_pure` gate (manifest set + zero `async fn`) |
| `[INV-SEC-14]` one path authority | `one_path_authority` gate |
| `[INV-SEC-15]` two sanitizer sinks | `sanitizer_sinks_are_exactly_two` gate |
| `[INV-SEC-18]` inventory, exclusions, one import path | `exclusions_are_recorded`, `no_second_import_path` gates |
| `[INV-SEC-19]` one boundary crossing site | census: `.enforce(` |
| `[INV-SEC-24]` tools declare, never decide | `tools_declare_but_do_not_decide` gate |
| `[INV-SEC-28]` path gate derived from `accesses` | `declarations_are_enforced` gate |
| `[INV-SEC-29]` no dead process-kill descriptors | census: `ProcessKillSpec`, `Tool::scopes()` |
| `[INV-SEC-30]` hazard derivation has one direction | `hazard_has_one_direction` gate |
| `[INV-SEC-31]` the ledger has no read-modify-write | `grant_write_is_one_command` gate |
| `[INV-SEC-33]` confinement never short-circuits | `one_path_authority` gate |
| `[INV-SEC-34]` no test claim without a test | census: `the architecture tests assert` |
| `[INV-SEC-35]` containment policy lives in the authority | census: `admits_*_path(` |

### The ten implemented §13 gates

`policy_is_pure`, `one_ledger`, `one_path_authority`,
`sanitizer_sinks_are_exactly_two`, `tools_declare_but_do_not_decide`,
`declarations_are_enforced`, `hazard_has_one_direction`,
`exclusions_are_recorded`, `no_second_import_path`, `grant_write_is_one_command`.

### What the ten do not claim

A partial gate names its gap in `Gate::limits`, and the gap is printed with the
failure — a green line should not teach a reviewer to stop reading:

| Gate | Not asserted |
| :--- | :--- |
| `one_ledger` | that no consumer derives a trust state by counting |
| `one_path_authority` | that `canonicalize` appears in one non-test file; display/config/diagnostic canonicalization is legitimate |
| `sanitizer_sinks_are_exactly_two` | that `Message::tool_result` is constructed in one function |
| `declarations_are_enforced` | that every `Tool` trait method has a non-test caller (D25) |
| `hazard_has_one_direction` | the producer scan is textual; a variant produced through a helper is not seen |
| `exclusions_are_recorded` | paths assembled as `Path::new(".nuo").join(...)` are not seen; only `.nuo/...` literals are |
| `grant_write_is_one_command` | does not re-check `read_state_for_update`; the census pins it at zero |

### Scope of mechanical checks (ADR-0276)

These ten gates plus the 22-row census are the converged mechanical governance
set. Parser-heavy static analysis (call-graph / AST / cross-crate field
tracking) is deliberately not built; the Rust type system, module visibility,
and targeted integration tests cover the remaining properties.
