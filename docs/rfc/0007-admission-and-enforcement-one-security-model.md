# RFC-0007: Admission and Enforcement — One Security Model, One Ledger, One Gate

- **Status:** Converged (see [ADR-0276](../adr/0276-security-model-convergence-occam-and-kiss.md) — core fixes landed; speculative `Subject`/`Posture`, SQLite `Incarnation`, and parser-based gates retired)
- **Revision:** 1
- **Date:** 2026-12-20
- **Related:** [ADR-0100](../adr/0100-cognitive-runtime-consolidation-and-governance-layer-inversion.md)
  (governance is a separate crate from the ReAct loop),
  [ADR-0188](../adr/0188-guardrails-depend-on-contracts-not-persistence.md)
  (a policy crate may not link storage),
  [ADR-0180](../adr/0180-single-ownership-of-shared-vocabulary.md) (one owner
  per vocabulary), [ADR-0183](../adr/0183-composition-root-owns-capability-linkage.md)
  (the composition root links capabilities),
  [ADR-0184](../adr/0184-server-is-the-application-core.md) (the server is the
  application core), [ADR-0196](../adr/0196-model-paths-are-confined-at-the-engine-gate.md)
  (model paths are confined at one gate),
  [ADR-0197](../adr/0197-permission-denial-is-an-observation.md) (denial is an
  observation), [ADR-0195](../adr/0195-shell-tool-access-is-command-aware.md)
  (shell access is command-aware),
  [ADR-0212](../adr/0212-shell-aware-command-permissions-and-role-scoped-sqlite-store.md)
  (role-scoped permission rows in `nuo.db`),
  [ADR-0127](../adr/0127-workspace-trust-review-obligation-request-lifecycle-and-consistent-refusal.md)
  and [ADR-0221](../adr/0221-the-trust-gate-is-composed-from-columns-and-bands.md)
  and [ADR-0270](../adr/0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md)
  (the trust review surface, which this RFC preserves untouched),
  [ADR-0232](../adr/0232-a-classifier-is-only-closed-if-its-members-have-producers.md)
  (a classifier is closed only if every member has a producer),
  [ADR-0257](../adr/0257-read-boundary-hardening-virtual-path-confinement-and-modular-dispatch.md)
  (virtual-path confinement), [ADR-0032](../adr/0032-relocation-of-credentials-to-state-store-and-dotfiles-secret-leaks-prevention.md)
  (the `[INV-SEC-01..03]` secret-storage firewall),
  [ADR-0269](../adr/0269-workspace-crate-identity-nuo-prefix-for-every-library-crate.md)
  (crate identity), [RFC-0004](0004-context-sources-declaration-budget-and-ownership.md)
  (the declaration-and-ownership method this RFC applies to security)
- **Supersedes:** the trust-plane duality of
  `WorkspaceTrustState`/`WorkspaceSecurityStore` versus
  `AttestationStatus`/`AssetAttestationLedger`; the `nuo-security` crate
  identity (renamed below) and its internals split; `ToolMiddleware` as a middleware
  seam; the four independent path-confinement implementations and the fifth
  non-confining path join; `TrustDomain::ALL` and the six-named-field
  `WorkspaceSecuritySnapshot`; `Tool::scopes()`/`ToolScope` and
  `ProcessKillSpec` (deleted); `Tool::path_bound()`'s `false` default (inverted);
  `HazardLevel::requires_permission` and `RiskProfile::from(HazardLevel)`
- **Proposed invariant namespace:** `[INV-SEC-1x]` onward. `[INV-SEC-01..03]`
  stay owned by ADR-0032 and are not reused. §4 is the proposal; the normative
  wording lands in the ratifying ADR, which is the tag's only definition site
  ([`invariants.md`](../dev/standards/invariants.md) §5)

---

## 0. Recommendation (TL;DR)

Security today is not one subsystem. It is seven crates each holding a
different *part* of one idea, one question answered five times in five
incompatible ways, and a trust model split across two independent state
machines.

Introduce two axes and exactly one of each shared primitive:

1. **Two phases, named.** Every security mechanism answers a question in
   exactly one of two phases, and never in both:
   - **Admission** — *may this project-supplied thing enter the session at
     all?* Answered once per content digest, before it is loaded, cached, and
     re-answered when the bytes move.
   - **Enforcement** — *may this act happen right now?* Answered per act, from
     a live, already-admitted posture.

   Today the two are executed out of phase: the engine writes
   `.nuo/config.toml` and grants `ExWorkspace` from inside a tool-call gate
   (`crates/nuo-engine/src/cognition/agent/execution.rs:1080`), and the
   persistence crate runs the trust state machine
   (`crates/nuo-persistence/src/workspace_security.rs:331`).

2. **One decision algebra.** `Verdict = Allow | Ask | Deny`. There is no
   other decision type in either phase. `PermissionChain` stays and becomes a
   synchronous fold; the *asking* leaves the chain, because asking is I/O and
   deciding is not.

3. **One ledger.** A grant is a row keyed by
   `(scope, subject, fingerprint)` with one four-value status
   (`Absent | Granted | Refused | Stale`), and one statement per write, so a
   lost update is unrepresentable rather than unlikely. Project-asset trust is
   the same row with `Subject::Asset(domain)` and a content digest as its
   fingerprint. The two stores, the two status enums, and the hand-written
   stitching between them are deleted.

4. **One path authority.** `nuo_security::enforcement::path::PathAuthority`
   is the only function in the workspace that turns a model-supplied string
   into a real path. The four confinement implementations — and the fifth
   "resolver" that is `Path::join` and confines nothing, which is the one the
   filesystem tools actually call — are deleted, and the survivor carries the
   canonical pass that two of them are missing.

5. **One posture value.** `Posture` is the whole answer to "what may this
   agent do right now": admitted roots, capabilities, denials, confinement,
   unattended, human reachability. A child agent's posture is
   `parent.posture.narrow(child_policy)`, a total function with a proven subset
   relation, instead of a `Mutex<Option<Arc<Mutex<Snapshot>>>>` inherited by
   reference (`crates/nuo-engine/src/cognition/interop/subagent_tool/tool/mod.rs:57`).

6. **One enforcement point per axis, and a gate that proves it.** Path
   authority has exactly one call site; output sanitization has one definition
   and two call sites, both counted and both named; a manifest test proves the
   policy crate links neither storage nor an async runtime, because a policy
   that can `.await` can deadlock. Where a number is not one, the number is
   measured and asserted — "one" asserted over a path that has three is how the
   current sanitizer came to be invoked by none of them.

7. **A declaration is enforced or deleted.** The tree currently ships a
   `Tool::scopes()` with zero readers, a `path_bound()` whose enforcement test
   is claimed and absent, a `ProcessKillSpec` no code consumes, and a lossy
   `From` impl with no call sites. Every one of them is a statement a reader
   will believe. Delete them, invert their defaults, or render them — but do
   not leave a claim the build does not keep.

The core rule:

> **Every security decision names its phase, its subject, its scope, and its
> fingerprint — or it is not a decision, it is a default.**

---

## 1. Motivation

### 1.1 What exists

Security in this repository is genuinely sophisticated. It is also
distributed by accident rather than by design:

| Crate | Holds | Comments |
| :--- | :--- | :--- |
| `nuo-protocol` | `WorkspaceTrustState`, `TrustDomain`, `WorkspaceSecuritySnapshot`, `AssetSpec`, `AssetLocator`, `AttestationStatus`, `PROJECT_RULE_FILES`, `PROJECT_INSTRUCTION_PATHS`, `SharedAdditionalRoots`, `SharedConfinement`, `ExecutionPolicy`, `ToolPolicy`, `TrustDecision` | Four overlapping authority vocabularies plus two status enums |
| `nuo-persistence` | `WorkspaceSecurityStore` (inventory scan + SHA-256 + state machine + SQLite), `AssetAttestationLedger` (fingerprint + lease + SQLite), `db/permissions` (rule rows), `fs_privacy` (owner-only modes) | A storage crate deciding policy |
| `nuo-security` (renamed by §6) | `PermissionChain`, `PermissionStore`, `BashPolicy`, `command_parse`, `shell_input`, `ScopedToolDisable`, **and** `guard`/`trajectory_guard` | Safety and cognitive-loop reliability in one namespace |
| `nuo-engine` | `PermissionBackend` SQLite bridge, `WorkspaceJailMiddleware`, `SecretScrubMiddleware`, `WorkspaceFsProvider`, `admit_model_path`, cross-workspace approval workflow, nested-rules injection | The policy layer, re-implemented at the enforcement site |
| `nuo-host` | Bubblewrap sandbox, process supervision, private-file modes, fs watcher, **and** a `pub use nuo_protocol::security` alias | Mechanisms plus a second name for someone else's vocabulary |
| `nuo-server` | MCP attestation/trust verifiers, hook sandboxing, `/trust` grammar, asset reload, trust watcher, user-asset stitching | Composition, which is correct, mixed with policy, which is not |
| `nuo-tool-web` | `ssrf.rs`: a complete, hardened egress policy (FakeIP handling, DNS-rebinding closure, redirect-hop validation) | The best egress policy in the tree, reachable from one tool leaf |

Nothing here is sloppy work. Each piece was correct when written, in the file
that happened to be open. What is missing is the frame that says which piece
owns which question — so the same question got answered five times, and two of
the answers are wrong.

### 1.2 Thirty verified defects

Every item below is reproducible from the tree at the time of writing.

**D1 — Two trust planes, two status enums, one hand-written bridge.**
`WorkspaceTrustState` (`crates/nuo-protocol/src/security.rs:13`) is
`Absent | Quarantined | Trusted | Denied | Changed | Expired`.
`AttestationStatus` (`:449`) is
`Quarantined | Trusted | SessionEphemeral | Denied | Changed | Expired` — no
`Absent`, plus a variant the other lacks. They are backed by two independent
stores with different key spaces (`crates/nuo-persistence/src/workspace_security.rs`
keys by workspace + domain name; `crates/nuo-persistence/src/asset_attestation.rs`
keys by `AssetLocator::to_key_string`) and different expiry models
(`expires_at_s` per domain map versus `ATTESTATION_LEASE_TTL_SECS` per row).
They are reconciled by counting:
`nuo-server/src/handlers/handlers_slash/security_ops.rs:68`
(`compute_user_assets_trust`) walks the user's MCP config, calls `ledger.status`
per server, and *numerically* derives a `WorkspaceTrustState` from four
counters. Two state machines, one of which is a `match` on the other's output.

**D2 — The storage crate runs the policy state machine.**
`crates/nuo-persistence/src/workspace_security.rs` owns, in one file: the
domain→path inventory (`domain_paths`), the tree walk and symlink refusal
(`collect_asset_files`), the digest construction including executable-bit
normalization (`compute_files_digest`, `:396`), the per-domain TOML projection
that keeps a hook edit from invalidating an MCP grant
(`project_config_projection`, `:453`), the lease arithmetic, **and** the
five-branch decision function `trust_state`. A policy crate cannot link storage
([ADR-0188](../adr/0188-guardrails-depend-on-contracts-not-persistence.md));
the inverse — storage deciding policy — is not forbidden by any invariant and
so it happened.

**D3 — Admission is recomputed instead of projected.**
`WorkspaceSecurityStore::snapshot()` re-reads SQLite and re-hashes the whole
asset tree on every call, and it is called from the skill discovery path
(`crates/nuo-engine/src/cognition/skills/discovery.rs:65`), the skill read path
(`cognition/skills/tools.rs:85`), every project hook firing
(`crates/nuo-server/src/runtime/hooks.rs:83`), the skills host
(`crates/nuo-server/src/composition/skills_host.rs:50`), the MCP trust verifier
(`composition/bootstrap.rs:932`), and the watcher. There is no admission
snapshot, no epoch, and no cache: a workspace with 400 skill files re-hashes
them on every hook invocation.

**D4 — Five path-composition implementations: four confine, one does not, one
never runs.**

| Site | Lexical | Canonical (symlink) | Confinement bypass | Temp/skills admission |
| :--- | :--- | :--- | :--- | :--- |
| `ExecutionEnvironment::resolve_path` (`crates/nuo-protocol/src/execution.rs:254`) | yes | **no** | yes | yes |
| `admit_model_path` (`cognition/agent/execution.rs:21`) | yes | yes | no (caller) | yes |
| `WorkspaceFsProvider::confined` (`runtime/execution/local.rs:278`) | no (canonicalizes ancestors) | yes | yes | yes |
| `WorkspaceJailMiddleware` (`runtime/execution/middleware/jail.rs:12`) | delegates to `resolve_path` | **no** | — | — |
| `SystemToolContext::resolve_path` (`crates/nuo-tool-fs/src/lib.rs:126`) | **none** | **none** | n/a | n/a |

The fourth is dead code — no execution pipeline constructs a
`dyn ToolMiddleware` anywhere in the workspace; only the unit test at
`runtime/execution/tests.rs:163` does. The fifth is not confinement at all: it
is `Path::join`. The filesystem tools call the fifth
(`crates/nuo-tool-fs/src/lib.rs:324`, `:369`, `:520`, and the raw `std::fs`
calls inside `write_file`/`edit_text`), so **the only thing confining a
filesystem tool today is the engine gate at `cognition/agent/execution.rs:1208`.**
The `FsProvider` confinement layer that
[ADR-0196](../adr/0196-model-paths-are-confined-at-the-engine-gate.md) describes
is on a different path from the tools it describes — and that ADR's title names
the situation accurately without anyone noticing that the alternative it
rejected ("make each tool canonicalize its own paths: five implementations, five
chances to forget") is the state the tools are in.

**D5 — The output-sanitization seam does not run.**
`SecretScrubMiddleware` (`runtime/execution/middleware/scrub.rs:61`) implements
`ToolMiddleware` and is never invoked: `rg "dyn ToolMiddleware"` over the
workspace returns nothing outside tests. A tool that echoes `sk-proj-…` puts it
in the transcript and in the next request, unredacted. `crates/nuo-tool/src/residency.rs:30`
documents this middleware as the channel that redacts secrets *in flight*,
which makes the documentation false in the shipped build. The scrubber's regex
set is also the only redaction surface in the tree, so "tokens are redacted
before they reach the model" is currently an unsupported claim.

**D6 — The engine performs admission from inside enforcement.**
`persist_cross_workspace_root` (`cognition/agent/execution.rs:1080`) writes
`[workspace].additional_roots` into `.nuo/config.toml` and then calls
`WorkspaceSecurityStore::trust_domain(ExWorkspace)`, *from within a tool-call
approval handler* (`:1046`, reached from `:1208`). Enforcement mutated the
admission record and the project configuration file. Reading the phase rule in
§5.1 makes this a single-sentence violation; today nothing states the rule, so
nothing catches it. The whole approval workflow — candidate resolution
(`CrossWorkspaceCandidate`), repository-marker sniffing for a suggested root
(`PROJECT_ROOT_MARKERS`, `:97`), the prompt payload, the session/once/always
persistence decision — lives in the cognitive runtime rather than in the
security layer or the composition root.

**D7 — Six authority vocabularies with no stated precedence.** `ScopeTarget`
(`crates/nuo-tool/src/scope.rs:38`), `RiskProfile`
(`crates/nuo-tool/src/risk.rs:9`), `HazardLevel` and `HazardTier`
(`crates/nuo-tool/src/hazard.rs:10`, `:71`), `ToolPolicy`
(`crates/nuo-protocol/src/subagent.rs:49`), `ExecutionPolicy`
(`crates/nuo-protocol/src/execution_policy.rs:58`), and
`PermissionScopeKind` (`crates/nuo-persistence/src/db/permissions.rs:10`).
Nothing states which one wins when they disagree, so each consumer picks.
`HazardTier` has zero consumers outside its own definition and re-export — a
closed taxonomy whose members have no producers
([ADR-0232](../adr/0232-a-classifier-is-only-closed-if-its-members-have-producers.md)).

**D8 — `SessionEphemeral` has no producer.** `AttestationStatus::SessionEphemeral`
is written by nothing (`rg SessionEphemeral` finds the enum, its `is_trusted`
arm, its `as_str` arm, and one read arm in `security_ops.rs:100`). The type
promises a session-scoped grant the system cannot record. The same gap in the
project plane is visible at the CLI: `crates/nuo/src/shell/headless.rs:483`
offers `[s]ession` for cross-workspace access, and the engine implements it as
`admit_additional_workspace_root` — an in-memory set with no ledger entry, so
"D6" above has a second consequence: the session grant is invisible to the
trust surface.

**D9 — `quarantine_asset` has zero callers.** The ledger can record a
quarantine that nothing ever records.

**D10 — The trust surface is an enumeration of six inputs, and the tree's
own account of which inputs exist is wrong in both directions.** `TrustDomain`
(`crates/nuo-protocol/src/security.rs:85`) lists six domains (`:103`). Measured against
what the shipped build actually reads, the set is both too small and, in the
docs, too large:

| Project-supplied surface | What the shipped build does | Trust domain |
| :--- | :--- | :--- |
| `.nuo/themes/**`, `themes/**` | **reads and parses** — `crates/nuo/src/shell/config.rs:53`, `:128`, reached from `shell/mod.rs:516` and `shell/app/surfaces.rs:949`; parsed by `ThemeFile` (`crates/nuo-ui-primitives/src/color_scheme.rs:203`) | **none** |
| `.nuo/session.json`, `.nuo/sessions/` | reads — product-written state (`crates/nuo-host/src/paths.rs:579-617`) | none (correctly excluded, but nowhere *stated*) |
| `.nuo/commands/*.md` | **nothing reads it.** Five doc comments across three files promise a "markdown-template path" — `crates/nuo-server/src/handlers/slash_handler.rs:13`, `:20`, `:86`, `crates/nuo-server/src/runtime/thread_driver/driver/mod.rs:78`, `crates/nuo-server/src/product/project.rs:27` — and a plain comment at `composition/bootstrap.rs:835` says the tree "injects" prompt text. The registry is constructed empty (`bootstrap.rs:1263`), the unknown-command fallback is `record_unknown_command` (`handlers_slash/commands/misc.rs:276`), and no loader exists anywhere in the workspace | none, and **no loader** |
| `.nuo/roles.toml` | **nothing reads it.** [ADR-0254](../adr/0254-orthogonal-thread-role-and-workspace-primitives.md) deleted workspace-local role loading outright ("`RolesConfig::load_for_workspace` is deleted"); `rg load_for_workspace` over `crates/` is empty. `crates/nuo-engine/src/runtime/host.rs:13` still documents `RoleCatalog` as resolving "`roles.toml` **and workspace overrides**", and `:17` as "merging workspace overrides" | none (and no reader) |
| `.nuo/agents/` | `/init` scaffolds it (`crates/nuo-server/src/product/project.rs:182`) | none (and no reader) |

So the failure is not one of omission. It is that **the tree documents two
project-owned surfaces no code reads, scaffolds a third, and loads a fourth with
no gate at all.** The `commands` case is
[ADR-0232](../adr/0232-a-classifier-is-only-closed-if-its-members-have-producers.md)
applied to prose rather than to an enum: a documented capability with no
producer is not a gap, it is a false statement the next reader will build on.
`agent_role.rs:196`'s claim that agent roles are "completely decoupled from
external mutable `roles.toml` files" sits in the same tree as `host.rs:13`'s
opposite claim, and `project.rs:4` lists `commands` among the directories
`/init` materializes while `:182` creates `skills`, `agents`, and
`instructions` and never `commands`.

An admission table that only lists what *is* loaded cannot express any of this.
It needs a second half — what is deliberately not loaded, and why — which is
where `EXCLUDED_SOURCES` comes from (§5.3).

Whether a theme or a project command *deserves* a domain is a decision this RFC
makes explicitly (§7.2). Leaving the surface undeclared is not a decision; and
documenting a surface that no code reads is worse than both, because it means
the next implementor cannot tell a deliberate exclusion from an unfinished
feature.

**D11 — Egress policy exists once, in a tool leaf.** `crates/nuo-tool-web/src/ssrf.rs`
is the most careful security code in the repository: it validates resolved
addresses at the DNS seam to close rebinding, covers legacy `inet_aton`
spellings, and carries a documented FakeIP carve-out. It is reachable only from
`nuo-tool-web` (`reader_tool.rs:203`, `http.rs:66`). The MCP HTTP transport
builds a plain `netune::Client` (`crates/nuo-server/src/runtime/mcp/client.rs:586`)
with no egress policy at all — a project-supplied `url` in `.nuo/mcp.json` is an
egress target the SSRF guard never sees, once that domain is trusted.

**D12 — No single decision type.** `PolicyDecision`
(`crates/nuo-security/src/permission_policy.rs:128`:
`Pass | Approve | Deny | MissingAuthority`), `TrustDecision`
(`crates/nuo-protocol/src/events/request.rs:18`: `Grant | Deny`),
`WorkspaceTrustState` (six values), `BashVerdict` (`Allow | Confirm | Deny`), and
`HumanChannelPosture` (`Interactive | Autonomous`) each encode "may I?" in a
different shape. A caller that wants to answer "is this allowed?" must know
which of five vocabularies applies where.

**D13 — The policy crate is split by accident, not by principle.**
`nuo-security` holds `bash_policy`, `command_parse`, `permission_policy`,
`permission_store`, `scoped_tools`, `shell_input` — and also `guard` and
`trajectory_guard` (`lib.rs:11-19`), which detect a model repeating itself.
Loop detection is cognitive reliability; it has no adversary. Meanwhile the
secret scrubber, the path jail, and the confinement handle live in `nuo-engine`,
and the URL policy lives in `nuo-tool-web`. There is no rule that says what
belongs in the policy crate, so every module landed wherever its caller was.

**D14 — `nuo-host` re-exports another crate's security vocabulary.**
`crates/nuo-host/src/lib.rs:39-44` does `pub use nuo_protocol::{security, …}`
and re-exports `PROJECT_RULE_FILES`, `TrustDomain`,
`WorkspaceSecuritySnapshot`, and friends. [ADR-0141](../adr/0141-agents-md-is-user-owned-workspace-input-not-repository-documentation.md)
cites `nuo_host::security::PROJECT_RULE_FILES` as the authority. Two importable
paths, one definition — precisely the shape
[ADR-0180](../adr/0180-single-ownership-of-shared-vocabulary.md) forbids, and
the topology gate at `tests/integration/governance/architecture_convergence.rs:394`
does not catch it because both paths are named imports.

**D15 — The admitted posture is copied, not derived, and carries no epoch.**
A `WorkspaceSecuritySnapshot` is stored in the shell
(`crates/nuo/src/shell/app/workspaces.rs:104`), in the agent behind a mutex
(`cognition/agent/substate.rs:137`), in every `HarnessSnapshot`
(`orchestration/harness_state.rs:18`), and handed to subagents as
`Mutex<Option<Arc<Mutex<Snapshot>>>>`
(`cognition/interop/subagent_tool/tool/mod.rs:57`). Four owners, no version
number, and no invalidation path: a child holding a `Trusted` snapshot keeps
holding it after the parent's watcher has demoted the domain to `Changed`.

**D16 — A read path mutates disk, and a retired file format survives in it.**
`WorkspaceSecurityStore::load_from` silently rewrites a `.json` path to `.db`
(`workspace_security.rs:112-119`), and `read_state` performs a one-shot legacy
JSON import *inside a read* (`:288-304`), deleting the source file. A read is
not a migration. [ADR-0212](../adr/0212-shell-aware-command-permissions-and-role-scoped-sqlite-store.md)
already retired exactly this pattern for permission rules; the security store
did not follow.

**D17 — One truth, two constants.**
`PROJECT_RULE_FILES` (`security.rs:154`) is the exact prefix of
`PROJECT_INSTRUCTION_PATHS` (`:165`). The loader binds to the first
(`crates/nuo-server/src/product/project.rs:23`), the digest to the second
(`workspace_security.rs:30`). Two names for one list is one name too many.

**D18 — The domain set is a struct, so the model cannot grow.** A
`WorkspaceSecuritySnapshot` is six named fields (`security.rs:174-195`), and
`TrustDomain::ALL` is `[Self; 6]`. Adding a domain is a breaking change at every
construction site — there are already ~25 struct literals in tests alone
(`nuo/src/shell/snapshot_tests/trust_review.rs:16`,
`nuo-view/src/trust_gate/tests.rs:9`, …) — plus a wire bump. The domain list is
therefore structurally frozen at the six that happened to exist when the struct
was written, which is why D10's surfaces were never added.

**D19 — No value answers "what may this agent do right now".** A caller that
wants an honest answer must consult `ExecutionPolicy`, `SharedConfinement`,
`unattended`, `HumanChannelPosture`, `WorkspaceSecuritySnapshot`, and
`PermissionStore` — six independent reads, no composition rule, no way to prove
that a child's authority is a subset of its parent's.

**D20 — No mechanical gate guards the security topology.** Of the ten gate
modules in `tests/integration/governance/`, none is about security. The only
security-related assertion in the whole governance suite is
`architecture_convergence.rs:308` (`nuo-security` has no persistence edge).
D1, D4, D5, D6, D14, and D18 are all violations of rules that were never
written down, and each would have been caught by a ten-line scan.

**D21 — A tool answers a policy question about itself.**
`Tool::permission_submission` (`crates/nuo-tool/src/lib.rs:312`) opens with
`if !self.hazard_level().requires_permission() { return None; }`, and
`HazardLevel::requires_permission` (`hazard.rs:28`) is
`!matches!(self, Self::Safe)`. The tool therefore decides whether it enters the
permission path at all, so the policy layer — the thing ADR-0196 and ADR-0212
went to the trouble of centralizing — only ever sees the calls a tool chose to
submit. The *declaration* (`hazard_level()`) belongs to the tool; the *decision*
does not. This is `[INV-SEC-24]` violated by the crate the policy layer reads
from, which is why the invariant is worth stating in a policy crate rather than
enforcing ad hoc at each consumer.

**D22 — A session grant's lifetime is an accident of its container.**
`PermissionStore.session` is an in-memory `HashSet`
(`crates/nuo-security/src/permission_store.rs:61`), and
`AssetAttestationLedger` offers a `SessionEphemeral` status that nothing writes
(D8). Nothing in the tree, in an ADR, or in a doc comment says whether a
session-scoped grant survives `--resume`, a server restart, or a lazy attach to
an evicted thread; the answer is decided by whether a field happens to be a
`HashSet`, and a future "persist the permission store" change would silently
convert every session grant into a durable one. An undefined lifetime is a
security defect even when the current behaviour is the safe one, because
nothing defends it.

**D23 — Sanitization has three sinks but the obvious reading covers only
one.** Tool output leaves the process three ways; the naive "sanitize at
`record_tool_result`" covers one of them, and only if applied at the right
point:

| Sink | Path today | Covered by sanitizing `ToolOutput` at `record_tool_result` entry? |
| :--- | :--- | :--- |
| Transcript row | `ToolResultRecord` → `Message::tool_result` | yes |
| Spool file | `format_tool_result_message` → `write_spool_file` (`cognition/agent/rounds/tools.rs:415`, `:505`, `:578`) | yes — it formats *from* the `ToolOutput`, so sanitizing the value before formatting covers the bytes |
| Streamed chunk | `ToolStreamSink` → `AgentEvent::ToolStream` (`cognition/agent/execution.rs:205`) → `RoundEvent::ToolStream` (`orchestration/relay.rs:132`), class `Dialogue` (`events/round.rs:357`) | **no** — it is emitted by the running tool, before any result exists |

So the honest count is **two call sites for one definition**, not one and not
three. Getting this wrong in either direction is the defect: "one call site"
leaves the stream leaking, and "three call sites" would put a second
sanitization inside `format_tool_result_message` where it would double-scrub an
already-clean value and drift from the first. §8.5 states the corrected shape.

Worse, the stream is the sink where a leak is *guaranteed* rather than
occasional: `push_tool_stream` (`nuo-view/src/model/document/message/tools.rs:302`)
accumulates chunks into a live `ToolOutput::Shell`, and the shell view is the one
place a user watches a command run. A command that echoes a token publishes it
before the terminal result exists.

**D24 — The hazard vocabulary is larger than the hazard model, and the extra
names hide a lossy inverse.** In production, `hazard_level()` is never declared
independently: the default is `HazardLevel::from(self.risk_profile())`
(`crates/nuo-tool/src/lib.rs:297`) and no shipped tool overrides it — only tests
do (`crates/nuo-security/src/permission_policy/tests.rs:471`, `:495`). So
`HazardLevel` is a pure function of `RiskProfile`, which means:

- `HazardLevel::ProcessLifecycle` (`hazard.rs:20`) has **no producer** in the
  shipped build: no shipped tool declares it and no `RiskProfile` maps onto it.
  It exists only to be matched (`hazard.rs:88`) and labelled (`:33`) — a branch
  and a string for a class nothing can produce. ADR-0232 again, and D7's
  `HazardTier` is the same defect one level up;
- `RiskProfile::from(HazardLevel)` (`hazard.rs:56`) is a **lossy inverse** with
  zero call sites, and it cannot be made correct: `ProcessLifecycle` →
  `Destructive` → `FileModification` does not return. A second direction that
  no one calls and that cannot round-trip is not a convenience, it is an
  invitation for the next implementor to "fix" the discrepancy by editing the
  map — which would silently reclassify every `Destructive` tool as
  `ArbitraryExecution`.

The two declarations do not currently disagree, because only one direction is
read. The defect is that the second direction exists, is wrong, and is
unreachable — so nothing will ever tell you which of the three mappings to trust.

**D25 — `ToolScope` is 14 declarations and 18 constructions with zero
readers.** `Tool::scopes()` (`crates/nuo-tool/src/lib.rs:154`) is documented as
"Declared operational scopes for dynamic tool assembly and stage gating"
(`scope.rs:5`: "for stage-gated assembly and security scoping"). Measured:
fourteen `fn scopes` declarations, eighteen `ToolScope::…` constructions, **zero
call sites** (`.scopes()` appears nowhere in the workspace), and no
`ToolScope::` value ever appears in a `match` or a comparison. The stage gate
the doc names does not exist. This is
[ADR-0232](../adr/0232-a-classifier-is-only-closed-if-its-members-have-producers.md)
in its purest form, and it is more dangerous than `HazardTier` (D7) because
`scopes()` is a *defaulted trait method*: every new tool inherits a declaration
that nothing reads, so a reader reasonably concludes the toolset is
stage-gated.

**D26 — The workspace path gate is opt-in, defaults to off, and its claimed
enforcement test does not exist.** `Tool::path_bound()` defaults to `false`
(`crates/nuo-tool/src/lib.rs:251`), and the engine consults it as
`if self.is_confined() && tool.path_bound() && …`
(`cognition/agent/execution.rs:1206`). Its doc comment states:

> the architecture tests assert that every tool declaring a file access also
> declares this.

There is no such test. `path_bound` appears in exactly one unit test file
(`crates/nuo-engine/src/tests/permissions.rs:337`) and only on a hand-written mock;
no test in `tests/`, `crates/nuo-test-support/`, or the governance suite
mentions it at all. So a new filesystem tool that declares
`accesses() = write_file(…)` and forgets `path_bound()` gets **no** path gate,
and the only thing standing between it and `read /etc/passwd` is that D4's fifth
resolver (`SystemToolContext::resolve_path`) is `Path::join`. The declared
capability is enforced; the declaration is not, and the doc asserts the
opposite of both facts.

**D27 — A permission-prompt field is hardcoded false behind a comment that
says it is propagated.** `BrokerPolicy` builds the prompt with
`let elevation = false;` (`crates/nuo-security/src/permission_policy.rs:470`)
under the comment "so retain the elevation bit from the declarative scope". It
does not retain anything. The consequence is not cosmetic: the TUI maps
`0 if request.elevation => PermissionDecision::Session`
(`crates/nuo/src/shell/event_loop/actions/modals.rs:821`) — for an elevation
prompt the primary option is *session-wide*, and for everything else it is
*once*. The only producer of `elevation: true` is the cross-workspace path
(`cognition/agent/execution.rs:1008`), so today the field happens to be right by
having one honest producer and one site that cannot set it. A comment claiming
propagation where there is a literal is how the next person "restores" it and
silently widens the default answer of every ordinary permission prompt from
`Once` to `Session`.

**D28 — The trust ledger's grant path is a lost-update read-modify-write.**
`WorkspaceSecurityStore` holds no lock — there is no `Mutex`, no `RwLock`, and
no transaction in the file — and `trust_domains` / `deny_domains` /
`revoke_workspace` each do `read_state_for_update()` → mutate a `BTreeMap` →
`persist()` (`workspace_security.rs:206-217`, `:240-249`, `:256-261`). `persist`
is `set_json_blocking("state:workspace_security", …)`, a whole-value overwrite
through the single-writer actor (`db/handle.rs:663`), so two concurrent grants
serialize the *writes* and lose one of the *updates*. The store's own doc
comment claims the opposite — "Digests are computed before the state lock is
taken" (`:181`) — for a lock that does not exist.
[ADR-0212](../adr/0212-shell-aware-command-permissions-and-role-scoped-sqlite-store.md)
fixed exactly this for permission rules ("multi-thread concurrent approvals no
longer overwrite each other", §Consequences) and the security store, which is
the *more* dangerous of the two, kept the pattern.

**D29 — Two permission-prompt fields are produced and never read.**
`PermissionRequest::hazard` (`crates/nuo-tool/src/events.rs:276`) is populated
on every broker prompt (`nuo-security/src/permission_policy.rs:479`,
`cognition/agent/execution.rs:1011`) and read by no presentation code: the
permission overlay (`crates/nuo/src/shell/overlays/permission.rs`) consumes
`elevation`, `one_off`, `suggested_scope`, `scope`, `label`, `origin`, and
`arguments`, never `hazard` — and `grep '\.hazard' crates/nuo/src
crates/nuo-view/src` finds only a test fixture. `ProcessKillSpec`
(`nuo-tool/src/hazard.rs:101`) is the same shape one level deeper: it is
constructed with a fabricated `process_group_killable: true` and
`pkill_target: "pkill -f '<first word>'"` (`nuo-server/src/runtime/hooks.rs:67`)
and consumed by nothing outside tests, so the "emergency termination descriptor"
the type promises has never terminated anything.

Neither field is wrong to *exist* — a prompt showing the hazard class and a
cancellation path for a hung command are both defensible features. The defect is
that the tree pays for both in every payload and every review, and neither
statement is true: a reader of `PermissionRequest` concludes the UI shows a
hazard badge, and a reader of `ProcessKillSpec` concludes a hung hook can be
reaped. Delete them, or render them; do not leave a wire field whose only
consumer is the type that constructs it.

**D30 — The inter-agent boundary has a complete zero-trust implementation that
no production path calls.** `AgentEnvelope::enforce`
(`crates/nuo-acp/src/signature.rs:210`) is documented as "the **single source of
truth** for the zero-trust admission decision; a runtime must call it rather
than re-implementing the policy", and it is implemented well — permissive-vs-
strict enforcement, clock-skew bounds, anti-replay nonces, canonical
serialization. Its only call sites are `tests/integration/acp/signature_test.rs`
(six of them). `AgentRouter::route` (`crates/nuo-acp/src/routing/router.rs:137`),
which is the one place an envelope crosses from one agent to another or leaves
for a remote gateway, evaluates a `RoutingPolicy` and delivers — it never
consults a signature. So the shipped build accepts unsigned inter-agent
envelopes at exactly the boundary
[ADR-0002](../adr/0002-canonical-agent-coordination-protocol-acp.md)
`[INV-ACP-02]` says must reject them ("Messages crossing agent or process
boundaries must be enveloped and signed. Unsigned payloads are rejected at the
transport boundary"), while `docs/dev/subsystems.md:62` advertises "tamper-evident
HMAC signature envelopes".

Two details make this the same disease as D5 rather than a missing feature:

- the enforcement policy is a **defaulted** value (`SignatureEnforcement::Permissive`,
  `signature.rs:20`) and the `collaboration` Cargo feature that would wire it
  (`nuo-server/Cargo.toml:69`) is declared and referenced by two `#[cfg]` blocks
  (`runtime/registry/resolution.rs:486`, `:502`) but enabled by no profile — so
  the whole lane is dormant while reading as shipped;
- the trait objects (`EnvelopeSigner`, `EnvelopeVerifier`, `HmacSigner`) have
  **zero production construction sites**: `HmacSigner` is built only in tests.

This is the one defect in this RFC that is a *wiring* gap rather than a
*policy* gap, and it is included because §8.3's egress table would otherwise
claim completeness over the one door with the strongest claim and the weakest
guarantee.

### 1.3 Why this cannot be fixed piecemeal

Four separate attempts to fix these one at a time have already happened, and
the evidence is in the tree:

1. **ADR-0188** freed the policy crate from storage, and its own rationale
   ("a policy crate linking rusqlite for path strings is a misrepresented
   boundary") applies verbatim to D2 — storage running the policy state
   machine. The rule was written one-directionally, so the inverse survived.
2. **ADR-0196** centralized path confinement at the engine gate. Its Negative
   Knowledge section rejects "wire `WorkspaceJailMiddleware` around every tool"
   because "the middleware trait has no executor". That observation was correct
   and was acted on by *leaving the middleware dead* rather than deleting it, so
   the tree still contains an enforcement seam a reader will believe in (D4,
   D5).
3. **ADR-0212** moved permission rules to role-scoped SQLite rows and deleted
   `permissions.json`, including its auto-migration. The security store kept its
   `.json` shim (D16) because the ADR scoped itself to permissions.
4. **ADR-0127/0221/0270** built a beautiful, heavily-tested review surface on
   top of `needs_review`. It works. It also froze the domain list (D18),
   because the surface and the model were designed together and the model's
   growth path was never part of the design.

The pattern is consistent: each fix was correct within its scope, and no scope
was defined. A fifth point fix will produce a sixth.

Three more observations make the point that this is not a backlog of
independent bugs:

1. **The same defect recurs at four different scales.** "A classification with
   no producer" appears as a contained enum (`HazardTier`, D7), a trait method
   (`ToolScope`, D25), a status variant (`SessionEphemeral`, D8), and a
   documented project surface (`.nuo/commands`, D10). Fixing one is not a fix;
   the rule has to be stated once and enforced by a scan
   (`[INV-SEC-17]`, `[INV-SEC-22]`).
2. **The same pattern of "declared but not enforced" recurs in the enforcement
   path itself.** `path_bound()` is a declaration whose enforcement test is
   claimed and absent (D26); `HazardLevel::requires_permission` is a decision
   that belongs to policy but lives on the tool (D21); `elevation` is a field
   whose producer was replaced by a literal under a comment saying otherwise
   (D27). Each is one line; together they mean the enforcement path's own
   declarations cannot be trusted.
3. **The most dangerous store is the one that got the least attention.** The
   security ledger has a lost-update grant path (D28) while the *less* dangerous
   permission store was rewritten to fix exactly that. Two stores, one lesson,
   applied once.

That is why §6 declares the ownership, §4 states the rules, and §13 makes the
counts exact: a subsystem this size cannot be repaired by finding the next bug,
because the next bug has the same shape as the last five.

---

## 2. Goals and Non-Goals

### Goals

- **G1.** One named frame: two phases (Admission, Enforcement) crossed with a
  closed set of domains, such that any new security mechanism has exactly one
  obvious place to live.
- **G2.** One decision algebra (`Verdict`) and one ledger whose rows serve both
  phases.
- **G3.** Exactly one implementation of each enforcement primitive — path
  composition, command parsing, egress validation, output sanitization — with a
  mechanical proof of that count. Where an exit genuinely repeats (sanitization
  leaves the process three ways, §8.5), the count is stated and asserted
  exactly, not waved through as "one".
- **G4.** Policy evaluation is synchronous and I/O-free between phases, so a
  decision can never hold a lock across an `.await`, and every decision is
  unit-testable without a runtime, a database, or a filesystem.
- **G5.** The admitted posture is a value with an epoch, derived once per
  change, and narrowing to a child is a total function with a proven subset
  relation.
- **G6.** Every project-supplied surface is either an `AssetDomain` or is
  explicitly excluded with a recorded reason (D10), and no doc comment claims a
  reader the build does not have.
- **G7.** The trust review surface keeps its current behaviour and its ~19
  invariants. This RFC reorganizes what feeds it, not what it draws.
- **G8.** A governance suite makes D1, D4, D5, D6, D14, and D18 unrepeatable.
- **G9.** Every grant kind has a stated lifetime. `Invocation`, `Session`,
  `Workspace`, and `User` each answer "how long, keyed on what, and does it
  survive a resume" in one place (§5.7), rather than inheriting an answer from
  which container the value happens to live in (D22).
- **G10.** No declaration outlives its enforcement. A capability a tool, a
  protocol type, or a trait method declares either gates a decision in the
  policy crate or is deleted; the count is mechanical (`[INV-SEC-29]`,
  `[INV-SEC-30]`). See §8.6 for the six per-field decisions this implies.

### Non-Goals

- **N1.** No new user-facing capability. The product surface is unchanged
  except where this RFC *adds* domains that were silently unconditional
  (D10) or removes a grant kind that never worked (D8 becomes a real session
  grant instead).
- **N2.** No sandbox redesign. Bubblewrap/Job-Object containment, process
  supervision, and owner-only file modes are mechanisms and stay in
  `nuo-host` unchanged.
- **N3.** No change to the review surface's composition, verbs, keys, or
  thread residency ([ADR-0270](../adr/0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md)).
- **N4.** No compatibility shim for the retired stores. See §11: this is a
  clean break with one re-trust.
- **N5.** No OS-level capability work (seccomp profiles, SELinux, Landlock
  beyond what Bubblewrap already applies). Landlock is a plausible future
  mechanism inside `nuo-host`; naming it here is not scheduling it.
- **N6.** No new ACP feature. D30 wires an enforcement that is already
  implemented to a boundary that already exists; the `collaboration` lane's
  *capability* (does the shipped build include it, and under what UX) is
  unchanged and out of scope.
- **N7.** No multi-user or remote-tenant authorization model. The threat model
  remains "one user, one host, project content that arrives by clone".

---

## 3. Principles

### 3.1 Ask the phase question first

Before writing a line of security code, name the phase. If the answer is
"both", the design is wrong and will produce D6. There is no primitive that
belongs to both phases; there are only primitives that are *shared* between
them — the ledger, the `Verdict`, and the `Subject` vocabulary. Sharing a
vocabulary is not sharing a phase.

### 3.2 A default is not a decision

"Project hooks load because nothing stopped them" is a default. Every reachable
security behaviour must be traceable to a named declaration: a `TrustDomain`, a
`PathAuthority` rule, a `PermissionRule`, or a `BashPolicy` entry. A path of
least resistance that quietly admits content is a defect even when the content
happens to be harmless.

### 3.3 One definition, one call site, one test

This repository already enforces "one owner per vocabulary"
([ADR-0180](../adr/0180-single-ownership-of-shared-vocabulary.md)). For security
it must go further: one *definition* per enforcement primitive, and a call-site
census that is **stated, counted, and kept**. Most primitives have exactly one
call site, because a second one is where the check gets skipped. Where an exit
genuinely exists more than once — sanitization leaves the process three ways
(D23) — the number is part of the design, goes in the invariant, and is asserted
as an exact count. "One call site" asserted over a path that has three is how
the current middleware came to be invoked by none of them.

### 3.4 Monotonic narrowing

Authority composes downward only. A child agent's capability set is a subset of
its parent's; a session's set is a subset of the durable grant set; a request
under `Autonomous` posture is a subset of what an interactive session could
approve. Narrowing is a total function, and subset-ness is asserted, not
assumed. This is the only composition rule the system needs, and having it
makes D19 answerable.

### 3.5 Fail closed, and say which door closed

Every denial carries a typed reason naming the phase, the subject, and the
remedy. `[INV-SEC-13]` makes the reason a required field rather than a
convention: an error path with no `DenialReason` does not compile. A denial the
user cannot act on is indistinguishable from a bug
([ADR-0197](../adr/0197-permission-denial-is-an-observation.md)).

### 3.6 Policy is synchronous

Deciding never awaits. Asking is a caller's job. The current chain is `async`
(`permission_policy.rs:232`) only because a human-confirmation branch lives
inside it, which is how policy acquired an I/O dependency it does not want. A
synchronous evaluator can be called from a `spawn_blocking` worker, from a
`Drop`, or from a test with no runtime — and it can never deadlock.

### 3.7 The gate proves itself

Every rule in §4 is paired with a mechanism in §13. A rule with no mechanism is
an aspiration ([`invariants.md`](../dev/standards/invariants.md) §1), and this
RFC does not propose any.

---

## 4. Proposed Normative Invariants

Proposed wording; the ratifying ADR owns the definitions. Tags `[INV-SEC-01..03]`
belong to [ADR-0032](../adr/0032-relocation-of-credentials-to-state-store-and-dotfiles-secret-leaks-prevention.md)
and are not reused.

| Tag | Rule | Mechanism (§13) |
| :--- | :--- | :--- |
| `[INV-SEC-10]` | **Two phases, exclusive.** A mechanism answers either an Admission question (may this content enter?) or an Enforcement question (may this act happen?), never both. Enforcement may not widen the posture it is running under and may not write project configuration; the only state it may write is a ledger row recording a human decision, which takes effect through the *next* admission. | `security_topology::phases_are_exclusive`; no `nuo-engine` write to `.nuo/` |
| `[INV-SEC-11]` | **One ledger.** There is exactly one grant store and one status derivation. No second trust or attestation status enum exists, and no consumer derives a trust state by counting ledger rows. | `security_topology::one_ledger`; `attestation`/`workspace_security` modules absent |
| `[INV-SEC-12]` | **Policy purity.** The policy crate is synchronous and links neither durable storage (`rusqlite`, `nuo-persistence`), nor an async runtime, nor OS-process mechanisms (`nuo-host`). | manifest + `fn` signature scan |
| `[INV-SEC-13]` | **A denial names itself.** Every `Deny` carries a typed reason with phase, subject, and remedy; there is no untyped refusal string in the security path. | type system + `denial_reasons_are_total` |
| `[INV-SEC-14]` | **One path authority.** Exactly one function turns a model- or project-supplied path into a resolved path. Its lexical pass, canonical pass, and admitted-root set are not re-implemented anywhere. | call-site census |
| `[INV-SEC-15]` | **Sanitization has one definition and a closed set of sinks.** Tool output is sanitized by one function at both sinks through which it leaves the process: the `ToolOutput` value (which covers the transcript row *and* the spool file) and the live stream. A third call site is a design change, not a new sink. | call-site census of exactly two + e2e |
| `[INV-SEC-16]` | **Monotonic narrowing.** `child.posture ⊆ parent.posture` for every spawn; narrowing is a total function and is asserted on the resulting values, not on the intent. | property test over generated postures |
| `[INV-SEC-17]` | **Every domain has a producer.** Every `AssetDomain` variant has a declared inventory and at least one non-test producer; a variant with no producer is deleted. | ADR-0232 applied by scan |
| `[INV-SEC-18]` | **Every project surface is declared.** A project-authored path that the shipped build reads is inside a declared `AssetDomain` inventory, and every project-authored path the build does *not* read is a recorded exclusion. No doc comment may name a project-surface reader the build does not have. | inventory scan vs. reader census, in both directions |
| `[INV-SEC-19]` | **Posture is derived, not copied.** An admitted posture carries an epoch; a consumer that holds a stale epoch must re-derive before acting. | epoch monotonicity test |
| `[INV-SEC-20]` | **One egress policy.** Untrusted destination validation is one function; every outbound door (web tool, MCP transport, remote skills, background process) calls it, and every inter-agent envelope that crosses a process boundary passes signature enforcement. | call-site census + `[INV-ACP-02]` restored |
| `[INV-SEC-21]` | **No read performs a migration.** A read path never writes, deletes, or rewrites state. | `read_paths_are_pure` (fs sandbox in test) |
| `[INV-SEC-22]` | **Kinds have producers.** A grant kind, status variant, or verdict arm with no producer in the shipped build is deleted (D8, D9). | producer census |
| `[INV-SEC-23]` | **The security vocabulary has one import path.** No crate re-exports another crate's security types under a second module path. | `no_cross_crate_reexport` extended to `nuo-host` |
| `[INV-SEC-24]` | **Policy is not implemented at the enforcement site.** A consumer may call the policy crate; it may not re-derive a policy answer inline. | `architecture_convergence` extension |
| `[INV-SEC-25]` | **A denial is never askable.** The evaluation order puts denial rules above grant matching and above asking, so no interactive answer, no `unattended` posture, and no policy arm can override a hard refusal. | order property test (§5.5) |
| `[INV-SEC-26]` | **Approval cannot widen under an unreachable human.** `Ask` under `HumanPosture::Autonomous` is `Deny`; `unattended` converts `Ask` to `Allow` only for reversible subjects and never converts a `Deny`. | exhaustively enumerated unit test (§13.1) |
| `[INV-SEC-27]` | **A session grant does not outlive its incarnation, and a scope carries both answers.** A `GrantScope::Session` row is unreadable from any incarnation but the one that wrote it; a scope's grants and its refusals share one lifetime. | two-direction `GrantLedger` incarnation test (§5.7.5) |
| `[INV-SEC-28]` | **A declaration is not a decision.** A tool declares its hazard and its accesses; it never decides whether it is subject to policy. The policy layer derives that from the posture, so a tool cannot opt itself out of the chain. | no `Tool::…` method returns a `Verdict`/`bool` about whether policy applies (D21) |
| `[INV-SEC-29]` | **A declaration is enforced or deleted.** A declared capability whose enforcement is a defaulted `false`, whose claimed test does not exist, or whose only reader is its own constructor is a defect. Every `Tool` capability either gates a decision in the policy crate or is removed. | `declarations_are_enforced` (D25, D26, D29) |
| `[INV-SEC-30]` | **No wire field without a reader.** A security field on a protocol type is read by a non-test consumer, or it is deleted. | consumer census per field (D29) |
| `[INV-SEC-31]` | **A grant write is atomic.** Recording a decision is one transaction; no read-modify-write of the ledger exists, and no comment claims a lock that is not there. | the ledger port takes one command, not a state value (D28) |
| `[INV-SEC-32]` | **A count is a claim.** Every security rule whose satisfaction is a number is recorded in the committed census (`security-census.txt`) with both the current count and the count the rule requires; the gate fails when either moves. A rule with no row is not enforced. | `governance::architecture_firewall::test_inv_security_topology_census` |
| `[INV-SEC-33]` | **Unconfined is not unchecked.** Turning confinement off widens the *set* of admitted roots; it never skips the canonical (symlink) pass. `!is_confined()` may gate containment, never canonicalization. | census row `unconfined bypasses that skip the canonical containment pass` |
| `[INV-SEC-34]` | **No claim without a test.** A comment that asserts an architecture test exists must name a test the census knows about. The census is the executable list of those tests, so an unbacked claim is a measurable defect, not a documentation nit. | census row `doc claims asserting an architecture test that does not exist` |
| `[INV-SEC-35]` | **Superseded guards are retired, not stacked.** A guard that a newer authority replaces (the four `resolve_path`/`confined`/`candidate` helpers) is deleted in the change that lands the replacement; a tree holding both is not "defence in depth", it is four chances to disagree. | census row `superseded path guards` |

---

## 5. The Model

### 5.1 Two phases

```text
                    ┌──────────────────────────────────────────┐
   project content  │  ADMISSION                               │
   arrives on disk  │  "may this enter the session?"           │
        │           │                                          │
        ▼           │  inventory → digest → ledger → status    │
   ┌─────────┐      │            → Verdict                     │
   │ watcher │─────▶│                                          │
   └─────────┘      └───────────────────┬──────────────────────┘
                                        │ admitted posture
                                        │ (capabilities + roots
                                        │  + denials + epoch)
                                        ▼
                    ┌──────────────────────────────────────────┐
   model proposes   │  ENFORCEMENT                             │
   an act           │  "may this act happen now?"              │
        │           │                                          │
        ▼           │  subject → posture → Verdict             │
   ┌─────────┐      │            │                             │
   │ dispatch│─────▶│            ├─ Allow  → mechanism         │
   └─────────┘      │            ├─ Ask    → human → grant     │
                    │            └─ Deny   → observation       │
                    └──────────────────────────────────────────┘
```

The arrow between the boxes is the *only* arrow. Admission produces a posture;
enforcement consumes it. Enforcement may **not** produce a posture and may not
write project configuration — that is `[INV-SEC-10]`, and it is the rule D6
violates.

A human decision is produced in one place and consumed downhill:

```text
  Ask ──▶ park ──▶ human ──▶ Decision
                              ├─ Invocation  → capability for this call, not recorded
                              ├─ Session     → ledger row, GrantScope::Session
                              ├─ Durable     → ledger row, GrantScope::Workspace | User
                              └─ Refusal     → ledger row, status Refused
```

Every arm writes a **ledger row** — the record of a human decision — and never a
posture and never a `.toml` file. Recording is not widening: a grant only
changes behaviour when the posture is re-derived, and re-derivation is
admission's job. So a decision is followed by one re-admission (the same call
`reload_trusted_assets` makes today, `handlers_slash/security_ops.rs:20`), and
the new posture reaches every consumer at once, with a new epoch
(`[INV-SEC-19]`).

This is how D6's two bugs both become unrepresentable:

- the engine can no longer *persist a root* — it can only ask for a durable
  grant, and the durable grant is a ledger row whose subject is
  `Asset(AdditionalRoots)`;
- the engine can no longer *widen the live boundary behind the trust surface's
  back* — because it cannot mutate the posture at all, and the ledger row it
  creates is immediately visible to the re-admission that follows, which is what
  paints the surface.

### 5.2 `Subject` — the one authority vocabulary

```rust
/// What a grant or a decision is about. Closed: a new kind of authority is a
/// deliberate compile error at every `match`, never a stringly-typed variant.
#[non_exhaustive]
pub enum Subject {
    /// A project-supplied asset class, admitted by content fingerprint.
    Asset(AssetDomain),
    /// A filesystem location, admitted by lexical + canonical containment.
    Path(PathScope),
    /// A shell command line, admitted by parsed segment.
    Command(CommandScope),
    /// An outbound destination, admitted by resolved address.
    Egress(EgressScope),
    /// An inbound/outbound inter-agent hand-off, admitted by signature
    /// enforcement at the process boundary (§8.4, D30).
    Peer(PeerClass),
    /// The right to spawn a child with a given capability ceiling.
    Child(CapabilityCeiling),
    /// Writing durable local state.
    State(StateScope),
}

/// Which side of a process boundary an inter-agent envelope crosses.
pub enum PeerClass {
    /// Same `Fabric`, same process. `[INV-ACP-02]` names the process boundary,
    /// not the agent boundary, so a local hand-off is legitimately exempt —
    /// and the exemption is a posture value rather than an oversight.
    Local,
    /// Another process or a remote gateway. Signature enforcement is required
    /// regardless of the `collaboration` feature flag.
    Remote,
}

/// Where the grant lives.
pub enum GrantScope {
    /// This call only. Never recorded.
    Invocation,
    /// This session only. Recorded with the session id; dies with the session.
    Session,
    /// This workspace, across sessions.
    Workspace(WorkspaceId),
    /// This user, everywhere.
    User,
}

/// How the grant is matched.
pub enum Fingerprint {
    /// Content digest (assets).
    Digest(ContentDigest),
    /// Exact value (a path, a URL, a command line).
    Exact(String),
    /// Declared prefix on a word boundary (`cargo test *`).
    Prefix(String),
    /// Everything of this subject kind.
    Any,
}
```

`Subject` replaces `ScopeTarget`, `PermissionScopeKey`, `AssetLocator`,
`TrustDomain`'s dual use as both a domain and a command argument, and the six
ad-hoc scope strings scattered through the server. `ScopeTarget` survives only
as the *derivation* input a tool declares to describe its own call
(`crates/nuo-tool/src/scope.rs:38`) — it is a tool contract, not an authority
vocabulary, and §6.4 records that distinction.

`Fingerprint` is why one ledger serves both phases. For an asset, the
fingerprint is the content digest, so a `git pull` invalidates the grant
automatically — the property the current project plane already has and the
asset plane approximates with a lease. For a path or a command, the fingerprint
is the literal or a validated prefix, so a `cargo test *` grant matches exactly
what the shell parser says it matches
([ADR-0212](../adr/0212-shell-aware-command-permissions-and-role-scoped-sqlite-store.md)).

### 5.3 `AssetDomain` — the admission vocabulary

```rust
#[non_exhaustive]
pub enum AssetDomain {
    /// `AGENTS.md`, `.cursorrules`, `.windsurfrules`.
    RuleFiles,
    /// `.nuo/instructions/**`.
    Instructions,
    /// `.nuo/skills/**`, `skills/**`.
    Skills,
    /// `.nuo/hooks/**` and `[[hooks]]` in `.nuo/config.toml`.
    Hooks,
    /// `[mcp.*]` in `.nuo/config.toml` and `.nuo/mcp.json`.
    McpServers,
    /// `[workspace].additional_roots`.
    AdditionalRoots,
    /// `.nuo/themes/**`, `themes/**`. The one surface that is read with no
    /// gate today.
    Themes,
    /// User-level executables (`~/.config/nuo` MCP and global hooks).
    UserExecutables,
}
```

Seven project domains plus the user plane. `Commands` and `Roles` are **not**
variants: neither has a reader in this build (D10), and a variant whose
inventory no loader fills is the "closed classifier with a member that has no
producer" defect
([ADR-0232](../adr/0232-a-classifier-is-only-closed-if-its-members-have-producers.md))
moved from an enum into an admission table. Two consequences follow, and both
are the point:

- `Commands` and `Roles` appear in `EXCLUDED_SOURCES` with a reason (§7.2), so
  `[INV-SEC-18]` can prove they were decided rather than forgotten;
- when a loader lands, the variant, its source table entry, and the review row
  land in the same change — which is the only change that can justify them.

Each variant declares its inventory as data, not as a `match` arm:

```rust
pub struct AssetSource {
    pub domain: AssetDomain,
    /// Paths relative to a root. A directory is walked.
    pub paths: &'static [&'static str],
    /// Table projections of shared config files, so editing one table does
    /// not invalidate another domain's grant.
    pub projections: &'static [Projection],
    /// Whether this content is executable or prompt-injecting. Drives the
    /// review surface's severity, not its decision.
    pub hazard: AssetHazard,
}

pub const ASSET_SOURCES: &[AssetSource] = &[ /* one entry per domain */ ];

/// Project paths that are deliberately *not* admitted, each with the reason
/// and (where applicable) the change that would end the exclusion.
pub const EXCLUDED_SOURCES: &[ExcludedSource] = &[
    /* session state, `.nuo/virtual`, `.nuo/commands` (no loader yet),
       `.nuo/roles.toml` (ADR-0254), `.nuo/agents` (no reader) */
];
```

This is the fix for D10 and D17: `domain_paths()` and its five-arm `match`
disappear, the two overlapping constant lists become one entry, `Themes` gains
a declared inventory, and `[INV-SEC-18]` becomes checkable in **both**
directions — the governance test walks `ASSET_SOURCES`, unions the paths, and
compares against a census of project paths the shipped build reads, *and* it
checks that no doc comment names a project-surface reader the census does not
contain.

The asset half of the posture is a **map**, not six fields (D18):

```rust
pub struct Posture {
    /// Monotone in admitted content. A consumer holding an older epoch knows it
    /// is stale without a lock dance (`[INV-SEC-19]`).
    pub epoch: Epoch,
    pub workspace: Option<WorkspaceId>,
    /// One entry per `AssetDomain`; the review surface projects the six
    /// `WorkspaceTrustState` values it paints from these (`§7.3`).
    pub assets: BTreeMap<AssetDomain, WorkspaceTrustState>,
    /// Primary + additional roots, canonicalized, in admission order.
    pub roots: Vec<ResolvedRoot>,
    /// Which `Subject` kinds this posture admits at all (§5.2).
    pub capabilities: CapabilitySet,
    /// Hard exclusions, from config and from built-in policy (`§8.2`).
    pub denials: Vec<DenialRule>,
    pub confinement: Confinement,
    pub unattended: bool,
    pub human: HumanPosture,
    /// The widest `GrantScope` a decision may produce (`narrow` takes the min).
    pub max_scope: GrantScope,
    /// `~` expansion source. Declared, never read from the process environment
    /// at decision time, so a test can drive it (`§8.1` step 1).
    pub home: PathBuf,
    /// Temp + global-skills roots. A declared default a stricter posture narrows.
    pub implicit_roots: Vec<ResolvedRoot>,
    /// Live credential values the sanitizer redacts (`§8.5`). Held by the
    /// posture so `sanitize` takes no ambient parameter.
    pub secrets: Arc<[SecretString]>,
}
```

`Posture` is the whole answer to "what may this agent do right now" (D19), and it
is a value: it is cloned into a child (`narrow`, §5.6), sent on the wire (the DTO
carries every field but `secrets`, which is `#[serde(skip)]` and re-derived at
the receiving end from the credential store), and replaced wholesale on a watcher
event. There is no field of it that a consumer mutates.

### 5.4 `Verdict` — the one decision type

```rust
pub enum Verdict {
    /// The act is within the admitted posture. Carries the matched grant (or
    /// `None` for an unmet-any-criterion default) so the caller can audit it.
    Allow { grant: Option<GrantId> },
    /// Not within the posture, but a human may widen it. Carries everything
    /// the prompt needs, so the caller does not re-derive the question.
    Ask(AuthorityRequest),
    /// Outside the posture and not askable: a hard denial rule, a
    /// non-negotiable invariant, or an unreachable human under a posture that
    /// forbids parking.
    Deny(Denial),
}

pub enum Denial {
    /// An explicit rule excludes this subject. `rule` names which one, so a
    /// consumer can show "denied by `[permissions].deny`" rather than "denied".
    Rule { rule: DenialRuleId, remedy: Remedy },
    /// No grant, and the phase forbids asking — no human is reachable, or the
    /// posture forbids parking.
    Unreachable { phase: Phase, reason: UnreachableReason },
    /// A row exists but no longer describes the content, or its lease lapsed.
    Stale { grant: GrantId, because: StaleReason, remedy: Remedy },
    /// The act is refused by an invariant, not by policy: a bulk action under a
    /// ceiling that permits only per-call authority, a child asking for a
    /// workspace-scoped grant, a subject this phase cannot produce at all.
    /// `impossible` is a closed enum so the renderer never has to format prose.
    Impossible { impossible: ImpossibleReason },
}
```

Every existing decision type becomes a projection:

| Today | Becomes |
| :--- | :--- |
| `PolicyDecision::Pass` | continue the fold |
| `PolicyDecision::Approve` | `Verdict::Allow` |
| `PolicyDecision::Deny { output }` | `Verdict::Deny(Denial::Rule { .. })` |
| `PolicyDecision::MissingAuthority { .. }` | `Verdict::Ask(..)` |
| `BashVerdict::Allow` | `Verdict::Allow` |
| `BashVerdict::Confirm { .. }` | `Verdict::Ask(one_off)` |
| `BashVerdict::Deny { outcome }` | `Verdict::Deny(Denial::Rule { .. })` |
| `WorkspaceTrustState::Trusted` | `Verdict::Allow` (asset already admitted) |
| `WorkspaceTrustState::Quarantined/Changed/Expired` | `Verdict::Ask(..)` |
| `TrustDecision::{Grant, Deny}` | the human's answer to an `Ask` |

`WorkspaceTrustState` stays, because it is the *presentation* projection the
review surface paints and [ADR-0221](../adr/0221-the-trust-gate-is-composed-from-columns-and-bands.md)
freezes. It gains one definition of its derivation and loses its role as a
second state machine.

### 5.5 Evaluation order

One order, stated once, used by both phases:

```text
1. Denial rules        explicit exclusions; a Deny here is final, never askable
2. Structural limits   phase invariants (e.g. no network in a read-only hook)
3. Grant match         scan grants most-specific-first:
                         Invocation > Session > Workspace > User
                       within a scope: Exact > Prefix > Any
4. Ask policy          Ask only if a human is reachable and the posture allows
5. Default             no rule, no grant, no ask  ⇒  Deny(Unreachable)
```

Two properties fall out and both are testable:

- **A denial is never askable** (`[INV-SEC-25]`). The existing rule at
  `crates/nuo-security/src/permission_policy.rs:337` ("a `[permissions].deny`
  rule is a hard denial; it cannot be overridden by an interactive approval")
  becomes a property of the evaluation order rather than a comment inside one
  arm — which is the difference between a rule that holds because it is stated
  once and a rule that holds because every future arm remembers it.
- **`unattended` cannot widen anything** (`[INV-SEC-26]`). It only converts
  `Ask` into `Allow` for *reversible* subjects; `Ask` under `Autonomous`
  converts to `Deny`. This is today's behaviour
  (`permission_policy.rs:37-41`, and `execution.rs:956`) restated as one rule
  instead of two comments in two crates.

### 5.6 `Posture` and narrowing

`Posture` is the struct of §5.3. Narrowing is a total function over it:

```rust
impl Posture {
    /// Total. The child's authority is a subset of `self`'s, always — for every
    /// field, by construction rather than by review.
    pub fn narrow(&self, ceiling: &CapabilityCeiling) -> Posture {
        Posture {
            epoch: self.epoch.successor(),
            workspace: self.workspace.clone(),
            assets: self.assets.clone(),                    // inherited: admission is per workspace
            roots: self.roots.clone(),                       // inherited: a child may not widen
            denials: self.denials.clone(),                   // inherited: a child cannot un-deny
            unattended: self.unattended && ceiling.unattended,
            capabilities: self.capabilities.meet(&ceiling.subjects),
            max_scope: self.max_scope.min(ceiling.max_scope),
            confinement: self.confinement.narrow(ceiling.confinement), // Confined is absorbing
            human: self.human.narrow(ceiling.human),         // a ceiling may only remove a human
        }
    }

    /// Whether `other` grants nothing this posture does not grant. Each clause
    /// is one field, so a new field is a compile error here, not a silent gap.
    pub fn admits_at_least(&self, other: &Posture) -> bool {
        other.capabilities.is_subset_of(&self.capabilities)
            && other.max_scope <= self.max_scope
            && other.confinement.is_at_least_as_confined_as(&self.confinement)
            && other.denials.iter().all(|d| self.denials.contains(d))
            && other.roots.iter().all(|r| self.roots.contains(r))
            && (!other.unattended || self.unattended)
            && other.human.is_subset_of(&self.human)
    }
}
```

Four fields are inherited unchanged and five are narrowed, and the split is the
design:

| Field | Rule | Why |
| :--- | :--- | :--- |
| `workspace`, `assets`, `roots`, `denials` | inherited | facts about the workspace and prior human refusals; a child cannot reinterpret either |
| `capabilities`, `max_scope`, `confinement`, `unattended`, `human` | narrowed | authority; a child may only lose it |

`unattended` is narrowed because "auto-approve" is authority, not posture
metadata: a child of a copied parent must not become unattended on its own. The
three narrowing operations are a set meet, an integer `min`, and two absorbing
booleans — all total, no lattice required — which is why `admits_at_least` can
be a conjunction instead of a proof, and why a new field added to `Posture`
without a clause here fails to compile the exhaustive destructuring in `narrow`.

`admits_at_least` is the assertion the child-spawn path runs in debug and in
tests, and the property test in §13 generates postures to prove it for
`narrow`. This is D19's and D15's fix: the subagent gets `parent.posture.narrow(profile)`
**by value**, not a handle to the parent's mutex, so a later parent demotion
cannot leave the child lying. The child's epoch is the parent's epoch
plus one, and a stale epoch is a test failure.

### 5.7 Grant lifetime — what `Session` means, stated once

D22 exists because `GrantScope::Session` has no definition, only a container.
This section is that definition, and it is the answer to §15.1's first
resolved question.

#### 5.7.1 A session is a thread incarnation, not a conversation and not a process

```rust
pub struct SessionId {
    /// The durable thread this incarnation is running.
    pub thread: ThreadId,
    /// The incarnation. A fresh process attach and a resume both start one.
    pub incarnation: u64,
}
```

`SessionId` is **not** `ThreadId`. A thread is the durable conversation
([ADR-0173](../adr/0173-thread-is-the-durable-ssot-branch-is-a-cursor.md)); a
session is one running attachment to it. `ThreadSession::resume` /
`ThreadSession::open` (`crates/nuo-persistence/src/thread/store.rs:527`, `:543`)
reload the same `ThreadData::id`, so a resumed thread keeps its identity. Two
properties follow, and they are the whole of §5.7:

- `Session` grants are keyed on `(thread, incarnation)`, so they are **not**
  inherited across a resume;
- nothing else is keyed on the incarnation, so a resume is otherwise
  indistinguishable from the session it resumes.

**`incarnation` does not exist yet, and neither of the two things that sound
like it is it.** The tree already has two unrelated fields called *generation*,
and an implementor who reaches for either will produce a session grant that
never expires:

| Existing field | What it actually is | Why it is not `Incarnation` |
| :--- | :--- | :--- |
| `ThreadData::generation` (`crates/nuo-persistence/src/thread/mod.rs:176`, a `String` uuid minted at `:375`) | the identity of the **transcript lineage** — incremental saves are refused when it changes, which is how a rebuild or branch switch escalates to a full rewrite (`:174`, `:512`) | it changes when the *transcript* is replaced, not when a session starts; a resume keeps it, so keying on it would inherit exactly the grants §5.7.2 refuses, and a compaction would silently revoke unrelated ones |
| `Wire::Subscribed::generation` (`crates/nuo-protocol/src/lib.rs:637`) and the shell's `ThreadKey::generation` (`crates/nuo/src/shell/app/workspaces.rs:24`) | a **per-connection** monotone counter, starting at 1 (`transport/serve/connection.rs:877`) and incremented on an idempotent re-subscribe (`:1227`) | it is client-visible ordering, not identity; it resets per connection and is not durable, so two attach points to the same thread both start at 1 and neither number means "a new session began" |

`Incarnation` is therefore new state on the thread row, and Phase 0 decides its
allocation before Phase 2 writes the migration (§15.2 item 6). Naming the two
impostors here is not pedantry: the field name `generation` already means two
different things in this tree, and a third meaning added silently is how D17
(`PROJECT_RULE_FILES` vs `PROJECT_INSTRUCTION_PATHS`) happened.

#### 5.7.2 Why not inherit

The temptation is that a resumed thread *is* the same conversation, so the same
authority seems reasonable. It is the wrong trade, for three reasons in
descending order of weight:

1. **The wall-clock gap is unbounded and the content is not.** A session grant
   is issued against a posture that was admitted in the past. The resume may
   happen an hour later, a month later, or on a different machine from a copied
   `nuo.db`. Between the two sits a `git pull`, a `cargo update`, a colleague's
   force-push, and whatever else landed in a working tree nobody re-read.
   Inheritance means the first act after `--resume` can execute under authority
   granted for different bytes — which is exactly what `Changed` exists to
   prevent for *assets* (§7.3), applied to *paths and commands*.
2. **A refusal would be misread as consent.** The safe-looking refinement is to
   inherit only `Granted` rows and not `Refused` ones. That inverts the
   asymmetry the whole ledger is built on: a refusal is the one answer that must
   never be re-asked until the bytes move
   ([ADR-0127](../adr/0127-workspace-trust-review-obligation-request-lifecycle-and-consistent-refusal.md)
   §5, `[INV-TRUST-04]`), and dropping a refusal on resume makes "restart until
   the agent gets the answer it wants" a working strategy.
3. **The cost of the alternative is one prompt.** Not inheriting means at most
   one `Ask` per subject after a resume, and only for subjects the user had
   granted for that incarnation. Inheritance saves that prompt in exchange for
   authority that outlives every fact it was granted against. That is not a
   trade; it is a downgrade with a convenience attached.

There is also a mechanical argument that settles it: `Session` grants must be
*recorded* (§5.1's decision arms), so the ledger needs a `SessionId`. Once the
key exists, "the same thread id with a new incarnation" is a row that no query
in the system would ever find unless a reader deliberately chose to ignore the
incarnation — so inheritance would have to be an actively written rule, not a
default. Do not write it.

#### 5.7.3 What resume *does* carry

Inheritance is refused for `Session`. Everything else about a resume is
unchanged, and the distinction from §5.7.2 is the point:

| Kind | Survives resume? | Why |
| :--- | :--- | :--- |
| `GrantScope::Invocation` | no | never recorded; it is a capability for one call |
| `GrantScope::Session` | **no** | §5.7.2 |
| `GrantScope::Workspace(id)` | yes | keyed on the workspace root, re-admitted from content each time |
| `GrantScope::User` | yes | keyed on the user, unaffected by which thread is running |
| `Confinement` | yes, as configuration | `ThreadInitOptions::confined` is a per-thread option; the posture re-derives it |
| `ArchivedRoots` grants | yes | `Subject::Asset(AdditionalRoots)` is workspace-scoped by construction |
| Refusals (`Status::Refused`) | yes, for their scope | a workspace-scoped refusal is durable; a session-scoped refusal dies with its incarnation like any other session row |

The last row is why a refusal is never "inherited but not granted": both live
in the same row keyed by the same scope, so a rule that carries one scope
carries both or neither. That symmetry is `[INV-SEC-27]`.

#### 5.7.4 The sub-modes that `/trust` and the CLI already imply

The CLI offers three answers for cross-workspace access
(`crates/nuo/src/shell/headless.rs:483`): `[s]ession`, `[a]lways save to .nuo`,
`[e]xact save`. Those map to grant scopes as follows, and the mapping replaces
the two separate mechanisms the engine uses today
(`admit_additional_workspace_root` for one, `add_project_additional_root` +
`trust_domain` for the other):

| Answer | `GrantScope` | `Fingerprint` | Recorded |
| :--- | :--- | :--- | :--- |
| `s` (this incarnation) | `Session` | `Exact(path)` | ledger, dies on resume |
| `a` (this workspace) | `Workspace(root)` | `Prefix(dir)` | ledger, re-admitted from config |
| `e` (this exact path) | `Workspace(root)` | `Exact(path)` | ledger, re-admitted from config |

`Durable` never writes `.nuo/config.toml` (D6). What "always save to .nuo"
*meant* was "make this decision durable for this workspace", and a workspace-
scoped ledger row says exactly that without giving a tool-call handler write
access to a config file. The `[workspace].additional_roots` table remains a
hand-editable declaration that admission reads — the two coexist, and admission
is the only thing that reads either.

#### 5.7.5 The invariant

`[INV-SEC-27]` — **A session grant does not outlive its incarnation, and a
scope carries both answers.** A `GrantScope::Session` row is unreadable from any
incarnation but the one that wrote it; a scope's grants and its refusals share
one lifetime, so no rule can carry one without the other.

The mechanism is a test, not a comment: a `GrantLedger` fixture writes a
session grant, opens a second incarnation of the same thread, and asserts the
`status` is `Absent`; then writes a session *refusal*, opens a third, and
asserts the same. Both directions are asserted because the failure mode this
prevents — silently reviving a refusal, or silently reviving a grant — is a
property of the pair, not of either arm.

---

## 6. Crate Topology

### 6.1 Ownership

| Owner | Owns | Must not |
| :--- | :--- | :--- |
| `nuo-protocol` | The **wire** vocabulary: `Posture` DTO (minus `secrets`), `WorkspaceTrustState` + its total projections, `TrustDomain` (as the command-layer name list), `TrustDecision`, `AuthorityRequest`, security events | Any derivation, any I/O, any state machine |
| **`nuo-security`** (new; absorbs and renames `nuo-security`) | The **policy**: `Subject`, `Grant`, `Fingerprint`, `Verdict`, `Denial`, `Posture`, `narrow`, the asset inventory, the digest computation, path authority, command authority, egress authority, flow rules, delegation rules, the `GrantLedger` port | Any durable storage, any async runtime, any process spawn, any UI |
| `nuo-persistence` | `GrantLedger` over `nuo.db`; schema and migrations | Any policy decision, any inventory knowledge, any digest computation |
| `nuo-host` | Mechanisms: sandbox, process supervision, private-file modes, fs watcher | Any security vocabulary of its own; no re-export of `nuo-protocol::security` (D14) |
| `nuo-engine` | **Enforcement points**: the pre-dispatch gate, the post-result sanitizer, the `Ask` orchestration (park, fire hooks, record) | Any admission, any project-config write, any inline re-derivation |
| `nuo-server` | Composition: build the posture, own the watcher, serve `/trust`, reload consumers | Any policy answer of its own |
| `nuo-view` | Presentation of an already-decided posture | Any derivation beyond a total projection |

### 6.2 Module tree

```text
crates/nuo-security/src/
├── lib.rs                     # the frame: two phases, one algebra
├── verdict.rs                 # Verdict, Denial, Remedy, Phase, ImpossibleReason
├── subject.rs                 # Subject, GrantScope, Fingerprint, WorkspaceId
├── grant.rs                   # Grant, GrantId, Status (4 values), Lease, SessionId
├── ledger.rs                  # GrantLedger port: record / revoke / status only
├── posture.rs                 # Posture, CapabilitySet, narrow, admits_at_least
├── admission/                 # synchronous, the only I/O in the crate
│   ├── mod.rs                 # admit(root, ledger) -> Posture
│   ├── inventory.rs           # ASSET_SOURCES + EXCLUDED_SOURCES + the walk
│   ├── digest.rs              # digest construction + config projections
│   └── project.rs             # ledger rows -> WorkspaceTrustState (total)
└── enforcement/               # pure: (posture, subject) -> Verdict
    ├── mod.rs                 # evaluate + the evaluation order (§5.5)
    ├── path.rs                # PathAuthority: the one path implementation
    ├── command.rs             # shell tokenization + command policy
    ├── egress.rs              # destination validation (moved from nuo-tool-web)
    ├── flow.rs                # sanitize::text / sanitize::output
    └── delegation.rs          # CapabilityCeiling, Posture::narrow callers
```

`admission/{inventory,digest}.rs` are the only modules that touch the
filesystem, and they are synchronous. `enforcement/*` is pure: a `Posture` and a
`Subject` in, a `Verdict` out. `flow.rs` is the one module that is a pure
function over *content* rather than a decision over authority, and it lives here
because a second regex table somewhere else is the failure mode it exists to
prevent. That split is the whole point — it is why `[INV-SEC-12]` is worth a
manifest test.

`admission/inventory.rs` and `admission/digest.rs` are the only modules that
touch the filesystem, and they are synchronous. `enforcement/*` is pure: a
`Posture` and a `Subject` in, a `Verdict` out. That split is the whole point —
it is why `[INV-SEC-12]` is worth a manifest test.

### 6.3 Dependency rules

```text
nuo-protocol ─┬─▶ nuo-security ─┬─▶ nuo-engine ─▶ nuo-server
nuo-tool ─────┘                 │
                                └─▶ (implemented by) nuo-persistence
nuo-host ─────────────────────────▶ (mechanisms only, no policy import)
```

- `nuo-security` depends on `nuo-protocol`, `nuo-tool` (for `Tool`,
  `RiskProfile`, `ToolOutput`), `serde`, `serde_json`, `sha2`, `regex`,
  `thiserror`, `tracing`. Nothing else. Not `tokio`, not `rusqlite`, not
  `nuo-host`, not `nuo-persistence`.
- `nuo-persistence` implements `nuo_security::ledger::GrantLedger`. This is the
  only direction that works: the port is declared where the policy is, and
  implemented where the storage is — the pattern `PermissionBackend`
  (`crates/nuo-engine/src/runtime/permission_backend.rs:15`) already proves out
  for permission rules.
- `nuo-tool-web` keeps the *HTTP client* and loses the *policy*. It calls
  `nuo_security::enforcement::egress`.

### 6.4 Retirement map

Nothing is moved "for tidiness". Each row is a defect from §1.2.

| Retired | Destination | Defect |
| :--- | :--- | :--- |
| `nuo-security` (crate name) | renamed to `nuo-security`; the identity is retired, not shadowed ([ADR-0269](../adr/0269-workspace-crate-identity-nuo-prefix-for-every-library-crate.md)) | D13 |
| `nuo-security::guard`, `trajectory_guard` | `nuo-engine::cognition::loopguard` (they detect repetition; they have no adversary) | D13 |
| `nuo-security::interaction` | `nuo-security::posture` (the posture *is* the interaction policy) | D19 |
| `PermissionChain` as `async` + `PermissionContext` async trait | `enforcement::evaluate`, synchronous; `Ask` handled by the caller | §3.6, D12 |
| `BashVerdict` | `Verdict` | D12 |
| `AssetAttestationLedger`, `asset_attestation.rs` | deleted; rows become `Subject::Asset` + `Fingerprint::Digest` in the one ledger | D1 |
| `WorkspaceSecurityStore` policy half | `nuo-security::admission` | D2 |
| `WorkspaceSecurityStore` storage half | `nuo-persistence::grant_ledger` | D2 |
| `AttestationStatus` | deleted; `Status` + `WorkspaceTrustState` projection | D1, D18 |
| `WorkspaceSecuritySnapshot` (six fields) | `Posture` (map) on the wire; its `assets` map projected to the six review-surface rows | D18 |
| `TrustDomain::ALL` as `[Self; 6]` | `ASSET_SOURCES` (one table) | D18, D17 |
| `PROJECT_RULE_FILES` **or** `PROJECT_INSTRUCTION_PATHS` | one: `AssetSource { domain: RuleFiles, paths: PROJECT_RULE_FILES }`, and the instructions dir is its own domain | D17 |
| `admit_model_path`, `resolve_cross_workspace_candidate`, `PROJECT_ROOT_MARKERS` | `enforcement::path` (resolution) + `enforcement::path::candidate` (suggestion only) | D4, D6 |
| `WorkspaceFsProvider::confined` | `enforcement::path`; the provider takes an already-resolved path | D4 |
| `WorkspaceJailMiddleware` | deleted | D4 |
| `ExecutionEnvironment::resolve_path` | deleted; `resolve` moves to `PathAuthority` | D4 |
| `SystemToolContext::resolve_path` | deleted; fs tools receive resolved paths | D4 |
| `ToolMiddleware` trait + `SecretScrubMiddleware` + `WorkspaceJailMiddleware` | `enforcement::flow::sanitize`, called at the two sinks in §8.5 | D5, D23 |
| `HazardLevel::requires_permission` and the early return in `Tool::permission_submission` | the policy layer decides; the tool keeps `hazard_level()` as a declaration only | D21 |
| `RiskProfile::from(HazardLevel)` (the lossy inverse) | deleted; one direction only, asserted by `hazard_has_one_direction` | D24 |
| `HazardLevel::ProcessLifecycle` (no producer) | deleted unless a tool starts producing it | D24 |
| `Tool::scopes()` + `ToolScope` + their re-export | deleted (14 default impls, 18 constructions, 0 call sites); §8.6 | D25 |
| `Tool::path_bound()`'s `false` default | inverted: a declared write access gates the path even when `path_bound` is not declared; §8.6 | D26 |
| `ProcessKillSpec` | deleted (no consumer outside tests; one fabricated construction); §8.6 | D29 |
| `nuo-host`'s `pub use nuo_protocol::security` | deleted; consumers import `nuo_protocol` directly | D14 |
| `HazardTier` | deleted (zero consumers); `HazardLevel` remains the tool contract, `CapabilityCeiling` is the authority | D7 |
| `AttestationStatus::SessionEphemeral` | replaced by `GrantScope::Session`, which now has a real producer | D8 |
| `WorkspaceSecurityStore::load_from`'s `.json` shim and `read_state`'s import | deleted | D16 |

---

## 7. Admission Design

### 7.1 The flow

```rust
/// Derive the admitted posture for a workspace. The only entry point.
///
/// Synchronous by contract: callers run it inside `spawn_blocking` when they
/// are on an async executor. `[INV-SEC-12]`
pub fn admit(root: Option<&Path>, ledger: &dyn GrantLedger, now_s: u64) -> Posture {
    let Some(root) = root else {
        // A workspace-free role (`ops`, `philosophist`) has no project plane.
        // Its user plane is still admitted. This is the one place the
        // "no workspace" case is decided.
        return Posture::user_only(ledger, now_s);
    };
    let mut assets = BTreeMap::new();
    for source in ASSET_SOURCES {
        // Hashing is the expensive half and happens exactly once per
        // (domain, content); `status` is a single SELECT (§9.2).
        let digest = digest::of(root, source);
        let key = GrantKey::workspace(root, Subject::Asset(source.domain), digest.fingerprint());
        let status = ledger.status(&key, now_s).unwrap_or(Status::Absent);
        assets.insert(source.domain, project::trust_state(status, digest.present()));
    }
    Posture {
        epoch: Epoch::of(root, &assets),     // derived, monotone in content
        workspace: Some(WorkspaceId::of(root)),
        assets,
        roots: roots::resolve(root, &assets),        // §7.2's AdditionalRoots row
        capabilities: CapabilitySet::workspace_default(),
        denials: denials::from_config(root),
        confinement: Confinement::from_config(root),
        unattended: false,                            // the session sets this, not admission
        human: HumanPosture::Interactive,             // ceiling narrows it (§8.7)
        max_scope: GrantScope::Workspace(root_id),
    }
}
```

Three things this buys:

- **One decision.** The `Status → WorkspaceTrustState` projection is a total
  function of the status, whether content is present, and whether the
  fingerprint matches, so the six presentation states keep exactly one
  definition and the review surface is unchanged.
- **One cost.** The digest is computed once per admission, and an admission
  happens when the posture is (re)built — at bootstrap, on a watcher event, and
  after a grant. D3's per-hook re-hash disappears because hooks read the
  posture, not the store.
- **One epoch.** `Posture::epoch` advances on every rebuild; a
  consumer holding an older epoch knows it is stale without a lock dance.

### 7.2 Which project surfaces are admitted

D10's table becomes a decision, and the decision is recorded as data:

| Surface | Decision | Reason |
| :--- | :--- | :--- |
| `AGENTS.md`, `.cursorrules`, `.windsurfrules` | `RuleFiles` domain | Prompt injection via clone ([ADR-0141](../adr/0141-agents-md-is-user-owned-workspace-input-not-repository-documentation.md)) |
| `.nuo/instructions/**` | `Instructions` domain | Same channel, scoped ([ADR-0164](../adr/0164-instructions-are-one-pipeline-over-system-and-project-sources.md)) |
| `.nuo/skills/**`, `skills/**` | `Skills` domain | Prompt injection plus a shadowing priority attack on user skills |
| `.nuo/hooks/**`, `[[hooks]]` | `Hooks` domain | Arbitrary process execution at lifecycle points |
| `[mcp.*]`, `.nuo/mcp.json` | `McpServers` domain | Arbitrary process execution plus egress |
| `[workspace].additional_roots` | `AdditionalRoots` domain | Widens the filesystem boundary |
| `.nuo/themes/**`, `themes/**` | **new `Themes` domain** | Parsed project input rendered inside the terminal (`shell/config.rs:53`). Low hazard, but it is the one surface **currently loaded with no gate at all**, and it is the only real omission in D10. |
| `.nuo/session.json`, `.nuo/sessions/` | **excluded**, with a recorded reason | Product-written session state, not project-authored content; admitting it would let a repository rewind its own thread |
| `.nuo/virtual/**` | **excluded** | Virtual-path namespace, resolved by its own resolver ([ADR-0257](../adr/0257-read-boundary-hardening-virtual-path-confinement-and-modular-dispatch.md)) |
| `.nuo/commands/**` | **excluded in this RFC**, with a recorded reason and a follow-up | No loader exists (D10), so there is nothing to gate. Adding a `Commands` domain now would create a review row for content the build cannot read — the "documented capability with no producer" failure D10 is about, in a new place. The domain and its loader land together, in the change that gives the capability a producer; the recorded exclusion is what makes that deferral explicit and lets `[INV-SEC-18]` pass honestly. The five doc comments that promise the loader are corrected in Phase 0. |
| `.nuo/roles.toml` | **excluded**, with a recorded reason | [ADR-0254](../adr/0254-orthogonal-thread-role-and-workspace-primitives.md) deleted workspace-local role loading. `host.rs:13`'s "and workspace overrides" is stale prose, corrected in Phase 0. If workspace roles ever return, they return as a domain in that ADR's successor, not ahead of it. |
| `.nuo/agents/` | **excluded**, with a recorded reason | Scaffolded by `/init` (`project.rs:182`) and read by nothing. Either a loader or the scaffold goes; this RFC names the site, it does not choose. |

Two rules make this table enforceable rather than aspirational:

1. **An exclusion needs a reason and a mechanism.** "Nothing reads it" and
   "ADR-0254 deleted it" are reasons; "we didn't get to it" is not, which is why
   the `Commands` row names *both* the deferral and the change that ends it.
2. **No row may describe a capability the build does not have.** A doc comment
   promising `.nuo/commands` loading is checked by `[INV-SEC-18]` exactly like a
   missing gate is: the scan compares the declared surface table against the
   readers it finds, and a claim with no reader fails the gate.

The exclusion rows are part of `EXCLUDED_SOURCES` (§5.3), so `[INV-SEC-18]`'s
scan has something to compare against and a new project path cannot be added
without a decision.

### 7.3 Lease, refusal, and the six presentation states

One `Status`:

```rust
pub enum Status {
    /// No row. The content may or may not be present; nothing was decided.
    Absent,
    /// A grant whose fingerprint matches the current content, unexpired.
    Granted,
    /// A recorded human refusal whose fingerprint matches the current content.
    Refused,
    /// A row exists but no longer describes the content, or its lease lapsed.
    Stale { because: StaleReason },
}
```

`StaleReason::ContentChanged` and `StaleReason::LeaseLapsed` are what
distinguish `Changed` from `Expired` on the review surface. The projection:

| `Status` | current content present? | fingerprint match? | `WorkspaceTrustState` |
| :--- | :--- | :--- | :--- |
| `Absent` | no | — | `Absent` |
| `Absent` | yes | — | `Quarantined` |
| `Granted` | yes | yes | `Trusted` |
| `Refused` | yes | yes | `Denied` |
| `Stale{ContentChanged}` | yes | no | `Changed` |
| `Stale{LeaseLapsed}` | yes | yes | `Expired` |

Four status values, six presentation states, one total function, and
`needs_review` (`crates/nuo-protocol/src/security.rs:62`) keeps its existing
definition and its existing exhaustive test. The 30-day lease survives as
`Grant::lease`; it is no longer a second expiry model competing with
`expires_at_s`.

### 7.4 The review surface is not touched

[ADR-0270](../adr/0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md)
made the review a thread body with two mandatory verbs and ~19 invariants. None
of them are about where the snapshot comes from. The shell keeps
`TrustReviewState` (`crates/nuo/src/shell/trust_review.rs`), the view keeps
`domain_rows` / `needs_review` (`crates/nuo-view/src/trust_gate.rs:181`, `:201`),
and the wire keeps `TrustDecision`. What changes is only:

- the snapshot's asset half becomes a map, so `domain_rows` iterates rather
  than matching six fields;
- `TrustDomain` gains `Themes`, and its `label()`
  (`crates/nuo-protocol/src/security.rs:131`) gains the one label. `Mcp`,
  `Skills`, `Hooks`, `Instructions`, `ExWorkspace`, `UserAssets` keep their
  existing names, order, and spelling, so no existing row moves;
- `domains_needing_review` (`:231`) iterates the map in `ASSET_SOURCES`
  order, so the row order stays stable and the existing snapshot tests keep
  their expectations.

One new row can appear (`.nuo/themes`), and only in a workspace that has theme
files. That is the entire visible footprint on the surface, and §13 asserts the
row order so ADR-0221's pixel invariants keep meaning what they meant.

### 7.5 Re-admission

The watcher already exists (`crates/nuo-server/src/composition/bootstrap.rs:1317-1492`).
It gains one job: on a change under any admitted path, recompute the affected
domain's digest, compare against the posture's recorded digest, and *if it
differs*, rebuild the posture (new epoch) and publish it. Enforcement reads the
posture; therefore a demotion takes effect on the next act without any component
polling the ledger.

The subtle case, which today is handled by luck: a change *during* a long tool
call. The posture a call was admitted under is the posture that call keeps —
bounded, honest, and stated — and the *next* call sees the new epoch. That is
`[INV-SEC-19]`, and it is why the epoch is on the posture rather than a counter
in the store.

---

## 8. Enforcement Design

### 8.1 Path authority — the one implementation

```rust
pub struct PathAuthority<'a> {
    roots: &'a [ResolvedRoot],   // primary + additional, all canonicalized
    confinement: Confinement,    // Confined | Unconfined(session reason)
    resolver: &'a dyn PathResolver, // canonicalize + symlink_metadata, injectable
}

pub enum PathVerdict {
    Admitted { resolved: PathBuf, root: ResolvedRootId },
    Escalatable { candidate: ExternalCandidate },  // cross-workspace
    Denied(Denial),
}

impl PathAuthority<'_> {
    /// The only function in the workspace that composes a model-supplied string
    /// into a filesystem path. `[INV-SEC-14]`
    pub fn resolve(&self, raw: &str) -> PathVerdict {
        let expanded = expand_tilde(raw, self.home);                 // 1
        let target = if expanded.is_absolute() {
            expanded
        } else {
            self.primary.join(expanded)                              // 3
        };
        let normalized = lexical_normalize(&target);                 // 2

        // 4: an unconfined session asked for this explicitly, and the posture
        // records that it did. There is no per-call unconfined bypass.
        if self.confinement == Confinement::Unconfined {
            return PathVerdict::Admitted { resolved: normalized, root: RootId::Unconfined };
        }
        // 5: lexical first, so a path that does not exist yet (a write) is
        // decided without touching the filesystem.
        let Some(root) = self.lexically_admitted(&normalized) else {
            return match self.candidate(&normalized) {
                Some(candidate) => PathVerdict::Escalatable { candidate },
                None => PathVerdict::Denied(Denial::Impossible {
                    impossible: ImpossibleReason::NoExternalCandidate,
                }),
            };
        };
        // 6: the canonical pass closes the symlink escape a lexical check cannot
        // see. A dangling link is denied rather than rebuilt lexically.
        match self.resolver.canonical_ancestor(&normalized) {
            Ok(canonical) if self.canonically_admitted(&canonical) => {
                PathVerdict::Admitted { resolved: canonical, root }    // 7
            }
            Ok(_) => PathVerdict::Denied(Denial::Rule {
                rule: DenialRuleId::SymlinkEscape,
                remedy: Remedy::UseAdmittedRoot,
            }),
            // Cannot verify ⇒ cannot admit. The current `resolve_path` would
            // have returned the path here (D4).
            Err(_) => PathVerdict::Denied(Denial::Impossible {
                impossible: ImpossibleReason::EscapeUnverifiable,
            }),
        }
    }
}
```

The algorithm, stated once:

```text
1. expand `~`                       (declared, not ambient: home comes from the posture)
2. lexical normalize `.`/`..`       (refuse to resolve above the root of the spelling)
3. absolute?  no  → join primary root
4. Unconfined?      → Admitted (session explicitly asked; recorded in the posture)
5. lexical containment against the admitted root set and the declared
   implicit roots (temp, global skills)          → miss ⇒ Escalatable
6. canonicalize the longest existing prefix; re-test containment
   against canonical roots                       → miss ⇒ Denied(escape-via-symlink)
7. return the *resolved* path, never the spelling
```

Every step is a decision recorded in the posture, not a hard-coded constant:

- step 1's home is `Posture::home`, so a test can drive it without mutating the
  process environment;
- step 5's implicit roots are `Posture::implicit_roots`, so "temp is always
  admitted" becomes a *declared default* that a stricter posture can narrow;
- step 6 is the pass that `resolve_path` and `WorkspaceJailMiddleware` are
  missing (D4), and it is not optional because there is no second
  implementation to fall back to;
- step 7 is why `WorkspaceFsProvider::confined`'s "operate on the checked path,
  not the original spelling" comment (`local.rs:301-303`) survives as the
  algorithm's own contract rather than as one provider's private discipline.

`PathResolver` exists so the authority is unit-testable without a filesystem,
and so a future `Docker` or `E2B` environment can supply its own canonicalizer.
The local implementation is three calls; the in-memory one is a `HashMap`.

**The call site.** `Agent::dispatch_preflight` calls `PathAuthority::resolve`
once per path-bearing call, before the permission chain, and attaches the
result to the call. Tools receive a resolved path in `ToolContext`; a tool that
calls `std::fs` on a model-supplied string is a defect the governance test
catches by censusing `std::fs` in the tool crates.

**Cross-workspace escalation** is one function that returns a *candidate*, not
a decision to widen:

```rust
pub fn candidate(&self, resolved_outside: &Path) -> Option<ExternalCandidate>;
```

The engine's new job is: `candidate → AuthorityRequest → park → reply → ledger`.
It never writes `.nuo/config.toml`, and it never mutates the live root set
(D6). A `Durable` reply writes `Subject::Asset(AdditionalRoots)` — that is, it
makes the *next admission* see a new root, which the existing
`AdditionalRoots` trust domain already governs.

### 8.2 Command authority

`command_parse` and `bash_policy` move into `nuo-security` essentially intact —
[ADR-0212](../adr/0212-shell-aware-command-permissions-and-role-scoped-sqlite-store.md)'s
work here is correct and hard-won (quote-aware segmenting, redirection and
substitution never matching a prefix rule, hazard-free simple segments on a word
boundary). Two changes:

1. **Return a `Verdict`, not a `BashVerdict`.** `Confirm` becomes
   `Ask { one_off: true }`, which is exactly what it means.
2. **The built-in deny set becomes posture data.** A compiled-in rule that no
   posture can see is a rule the review surface cannot show; `DenialRule` rows
   with `origin: Builtin` fix that without changing behaviour, because step 1
   of §5.5 still runs first.

### 8.3 Egress authority

`ssrf.rs` moves from `nuo-tool-web` to `nuo-security::enforcement::egress`
verbatim — the FakeIP carve-out, the `inet_aton` coverage, and the
resolve-then-validate-at-dial-shape all survive. What changes is the set of
doors that must call it ([ADR-0271](../adr/0271-web-vendors-are-modules-behind-capability-declared-readiness.md)'s
"behind capability-declared readiness" is the same discipline):

| Door | Today | After |
| :--- | :--- | :--- |
| `read_url`, `search_web` | guarded | guarded |
| MCP HTTP transport (`runtime/mcp/client.rs:586`) | **unguarded** | guarded |
| Remote skill fetch (`cognition/skills/remote.rs`) | unguarded | guarded |
| Inter-agent envelope to another process (`routing/router.rs:137`) | **unguarded** (D30, §8.4) | guarded by signature enforcement |
| Background job / hook process | `NetworkAccess::Disabled` in the sandbox | unchanged (the sandbox is the mechanism, the policy says `Deny`) |
| Provider transport | intentionally unguarded | unchanged, and *stated*: provider endpoints come from user-authored config, are attested at the user plane, and are not model-supplied |

The last row matters: today "provider URLs are not SSRF-checked" is an
implicit consequence of where the code lives. It becomes a documented posture
entry with a reason, which is the difference between a decision and a default
(§3.2).

### 8.4 Inter-agent authority — the boundary that has an implementation and no caller

D30 is the cleanest example in the tree of a policy gap that looks like a wiring
gap. `AgentEnvelope::enforce` (`crates/nuo-acp/src/signature.rs:210`) is
already the right shape: one function, one policy value
(`SignatureEnforcement`), one typed rejection (`AdmissionRejection`), and a doc
comment that names it the single source of truth. Nothing needs redesigning.
Two things need doing:

| Site | Today | After |
| :--- | :--- | :--- |
| `AgentRouter::route` (`crates/nuo-acp/src/routing/router.rs:137`) — the one place an envelope crosses to another agent or leaves for a remote gateway | `RoutingPolicy` only | `Posture` supplies the `SignatureEnforcement` for the *destination class* (local member vs remote gateway) and `route` calls `envelope.enforce(...)` before delivering |
| Local intra-agent calls (same `Fabric`, in-process) | unguarded | **explicitly `Permissive`**, and the reason is stated: a process boundary is the boundary `[INV-ACP-02]` names; an in-process hand-off is not one |
| `HmacSigner` / `EnvelopeSigner` construction | tests only | the composition root builds one per `Fabric`, keyed from the same credential store `Posture::secrets` reads; the key never round-trips through a tool |

The classification is `Subject::Egress`'s sibling —
`Subject::Peer { class: PeerClass }` with `PeerClass::Local | Remote` — so the
decision is a posture entry rather than a flag on the router. That keeps the
count of "things that decide" at one, and it makes the `collaboration` feature's
two `#[cfg]` blocks (`runtime/registry/resolution.rs:486`, `:502`) a
*capability* switch (does the shipped build link the lane at all) rather than a
*security* switch (does the lane get verified when it is linked). Those are
different questions, and today one feature flag answers both by answering
neither.

A note on why this is in a security RFC rather than in an ACP one: the envelope
code is correct and finished, so the only decision left is *who owns the
authority answer*. Leaving it in `nuo-acp` would give the protocol crate a
posture dependency it must not have
([ADR-0002](../adr/0002-canonical-agent-coordination-protocol-acp.md)
`[INV-ACP-03]`: no dependency on the runtime), so the answer is
`nuo-security` holding `Subject::Peer`, and `nuo-acp` keeping the mechanism.

### 8.5 Flow — sanitization at every sink, from one definition

`SecretScrubMiddleware` becomes `enforcement::flow::sanitize`, a pure function
over the same regex set plus the live-credential list, and the dead
`ToolMiddleware` trait is deleted.

There is **one definition and two call sites**, and the count is two because
D23's table measured the sinks rather than guessing:

| Sink | Sanitized at | Why there |
| :--- | :--- | :--- |
| Transcript row **and** spool file | once, on the `ToolOutput` value, at `Agent::record_tool_result` entry (`cognition/agent/rounds/tools.rs:261`) | every downstream formatter reads that value: `format_tool_result_message` (`:562`) renders the row and calls `spool_and_fold_generic_output` (`:504`, itself calling `write_spool_file`) or `write_spool_file` directly (`:578`). Scrubbing the value covers all three; scrubbing after formatting would need a second call site that would drift |
| Streamed chunks | the `ToolStreamSink` adapter's `emit` (`cognition/agent/execution.rs:205`) | the tool emits these while it runs; no result exists yet, so no `ToolOutput` can be scrubbed |

The count is **two, not three and not one**, and both wrong numbers are
instructive:

- "one" (the shape Revision 1 of this RFC asserted) covers the transcript and
  the spool but leaves the stream — the sink a user is watching — leaking;
- "three" would put a second call inside `write_spool_file`, which receives
  already-sanitized bytes from the same value and would either double-scrub
  (`[REDACTED_OPENAI_KEY]` inside a pattern match) or, worse, be the only site
  that ran when the first was refactored away.

`sanitize` is therefore two functions in one module:
`pub fn text(&str) -> Cow<'_, str>` and
`pub fn output(&ToolOutput) -> Cow<'_, ToolOutput>` (returning the input
borrowed when nothing matched, so the hot path allocates nothing). The stream
path calls `text` per chunk; `record_tool_result` calls `output` once.

A secret that straddles a chunk boundary is the one piece of non-obvious state
the design needs: the sink carries a bounded tail (the longest literal in the
rule set) between chunks, emits only the prefix it can prove is not the start of
a match, and flushes the retained tail on the call's terminal event. That state
lives in the adapter, not in `sanitize`, so `sanitize` stays a pure function of
its input — which is what makes it testable without a call, a runtime, or a
sink.

`[INV-SEC-15]` is a census of exactly two `sanitize::` call sites plus one
definition: a third call in `nuo-engine` fails the gate, a second regex table
anywhere in the workspace fails it, and `write_spool_file` failing to receive its
bytes from the same scrubbed value fails it.

The rule set itself gains two entries the current code lacks:

- the pattern list covers vendor token shapes but not the secrets this product
  actually holds. `Posture::secrets` supplies the live values, and the
  sanitizer redacts any literal match before it can reach the transcript, the
  spool, or the wire. A tool that `cat`s the user's own `auth.toml` currently
  publishes the bearer token to the model, and that is the concrete failure this
  closes;
- `crates/nuo-tool/src/residency.rs:76` already enumerates credential paths
  (`.netrc`, `id_rsa`, `.ssh/`, `.aws/`, …) for a *different* purpose (content
  capture into the undo journal). The sanitizer reuses that classification as a
  second trigger: a result whose declared `Subject::Path` is
  credential-classified is withheld from the transcript entirely, not merely
  pattern-scrubbed, because a credential file's content has no shape a regex set
  can be complete against. The two purposes stay distinct — one decides what may
  be *stored*, the other what may be *seen* — but they read one list.

### 8.6 What happens to the tool contract's dormant declarations

`[INV-SEC-29]` and `[INV-SEC-30]` are not a licence to delete things that look
unused. Each of D25, D26, and D29 gets a per-field decision, and the decision is
in this RFC rather than deferred to whoever implements it:

| Declaration | Decision | Reasoning |
| :--- | :--- | :--- |
| `Tool::scopes()` + `ToolScope` (D25) | **delete** | Zero readers and zero `match` sites. The stage gate it names does not exist and is not in this RFC's scope, so the declaration is a promise nobody can keep. Deleting it removes 14 default impls, 18 constructions, and one doc claim that the toolset is stage-gated. If stage gating ever lands, it lands with a reader in the same change (§7.2's `Commands` rule, applied to a trait method) |
| `Tool::path_bound()` (D26) | **keep, and invert the default** | It gates a real decision (`execution.rs:1206`), so it is a declaration worth having. But it must default to *the conservative answer*, not `false`: the engine gate becomes `if self.is_confined() && (tool.path_bound() || tool.accesses(...).declares_write())`, so a tool that declares a write is gated whether or not it declared `path_bound`; and `declarations_are_enforced` asserts the set of `path_bound() == false` tools is exactly the set whose `accesses()` never names a path. That is the test the doc comment already claims exists |
| `PermissionRequest::hazard` (D29) | **render it** | The overlay already builds a header and a scope band from the sibling fields (`overlays/permission.rs:763` reads `elevation`, `:814` reads `suggested_scope`), so one more line puts `hazard.label()` where the type promised it. Deleting it would remove a genuine classification the user benefits from, to save nothing |
| `ProcessKillSpec` (D29) | **delete** | Consumed by nothing outside tests, and its one production construction is fabricated (`process_group_killable: true` for a command that may not be group-killable, `pkill_target` derived from the first word). Interrupt and cancel already work through `ToolContext`'s cancellation token, which is the live mechanism; a second descriptor that no code can act on is a hazard of its own kind — a reader believes a hung hook can be reaped and the answer is "no" |
| `ToolScope`'s re-export in `nuo-tool` | **follows `scopes()`** | One owner, one name ([ADR-0180](../adr/0180-single-ownership-of-shared-vocabulary.md)); the re-export dies with its only consumer |
| `HazardLevel::ProcessLifecycle`, `hazard_level()` as an overridable method (D24) | **keep `HazardLevel`, remove the lossy inverse** | `HazardLevel` is a real projection with a real prompt consumer once D29 renders it. `RiskProfile::from(HazardLevel)` has zero call sites and cannot round-trip, so it is deleted; `hazard_level()` loses its default and every tool that cares declares it, which makes "this tool's hazard differs from its risk" expressible *and* reviewable |

Two of these deletions remove a public trait method, which is a breaking change
to `nuo-tool`. That is correct and is the reason the RFC exists: `scopes()` has
had zero readers for as long as it has existed, so nothing downstream can be
depending on it, and a compatibility shim for a method whose implementation count
is 14 and whose call-site count is 0 is the `ToolMiddleware` mistake (D5) waiting
to happen again.

### 8.7 Delegation

```rust
pub struct CapabilityCeiling {
    /// Which `Subject` kinds, with which scopes. Meet-ed against the parent's.
    pub subjects: SubjectCeiling,
    /// A child never receives `Workspace` or `User` durably; `min` with parent.
    pub max_scope: GrantScope,
    /// Children default to `Autonomous`: a child that cannot park on a human
    /// fails closed instead of waiting forever on one that is not there.
    pub human: HumanPosture,
    /// `Confined` is absorbing: `Unconfined` in a ceiling cannot widen a
    /// confined parent.
    pub confinement: Confinement,
    /// A ceiling may *remove* auto-approve, never add it.
    pub unattended: bool,
}
```

`ExecutionPolicy` survives as the *topology* carrier (depth, budget, lifecycle),
and `ToolPolicy` survives as the subagent's *tool-set* filter — both are
correct and neither is an authority model. The authority is the `Posture`, and
`derive_child` (`crates/nuo-protocol/src/execution_policy.rs:113`) gains a
`Posture::narrow` call that is checked, not assumed.

`[INV-SEC-16]`'s property test generates a parent posture and a ceiling, narrows,
and asserts `parent.admits_at_least(&child)` — over every `Subject` variant,
every `GrantScope`, and both confinement values. That is the property D19 says
nobody can currently state.

---

## 9. Wire, Storage, and Versioning

### 9.1 Wire

`PROTOCOL_VERSION` (`crates/nuo-protocol/src/lib.rs:384`) goes to **38**:

- `WorkspaceSecuritySnapshot` becomes `Posture` with a
  `BTreeMap<AssetDomain, WorkspaceTrustState>` for the asset half and an
  `epoch: u64`;
- `HarnessSnapshot` carries the new shape;
- `AuthorityRequest` replaces `PermissionRequest`'s security-relevant fields
  with a `Subject` (the UI's `preview`, `label`, and `description` stay: they
  are presentation and [ADR-0125](../adr/0125-workspace-effect-journal-reversibility-as-a-declared-property.md)
  §9 keeps them);
- `RoundEvent::ConfinementChanged` becomes `PostureChanged { epoch }` and the
  client re-projects rather than applying a delta. One event, one meaning: "your
  posture value is stale, here is the new one".

Per the repository's own rule (`lib.rs:346`: "the floor moves with the
ceiling"), this is a hard break with no compatibility lane.

### 9.2 Storage

One table, one door:

```sql
CREATE TABLE security_grants (
    scope_kind     TEXT NOT NULL,   -- 'session' | 'workspace' | 'user'
    thread_id      TEXT NOT NULL,   -- thread id    (session scope only, else '')
    incarnation    INTEGER NOT NULL,-- attach epoch (session scope only, else 0)
    scope_id       TEXT NOT NULL,   -- workspace digest | '' (user)
    subject_kind   TEXT NOT NULL,   -- 'asset' | 'path' | 'command' | 'egress' | 'peer' | 'child' | 'state'
    subject_id     TEXT NOT NULL,   -- asset domain | path | command line | host | peer class | child id
    fingerprint    TEXT NOT NULL,   -- digest | exact | prefix | '*'
    status         TEXT NOT NULL,   -- 'granted' | 'refused'
    granted_at_s   INTEGER NOT NULL,
    expires_at_s   INTEGER NOT NULL DEFAULT 0,  -- 0 = no lease
    origin         TEXT NOT NULL,   -- 'human' | 'builtin' | 'policy'
    PRIMARY KEY (scope_kind, thread_id, incarnation, scope_id,
                 subject_kind, subject_id, fingerprint)
);
```

`thread_id` and `incarnation` are separate columns rather than one opaque
`SessionId` string so that `[INV-SEC-27]`'s two assertions are both expressible
as SQL, and so a session row is not findable by a query that forgot the
incarnation. Two consequences are deliberate:

- a `Session` row is unreachable from a second incarnation (§5.7.5), by
  construction of the primary key rather than by a filter someone must remember
  to write;
- a `Session` row is **also unreachable across threads**, which is what makes
  `PermissionStore`'s current "one in-memory set per bound store" (`permission_store.rs:61`)
  safe to keep as the cache: the cache and the ledger agree on the key, so a
  cache miss cannot widen anything.

The rows themselves are deleted when their incarnation ends, by the same
lifecycle hook that closes the thread's journal — not by a TTL, because a TTL
would make a session grant's lifetime depend on a clock rather than on the thing
§5.7 defines.

**Every write is one statement, and the port has no way to express a
read-modify-write** (`[INV-SEC-31]`, D28). The `GrantLedger` port is the
mechanism, not a promise:

```rust
pub trait GrantLedger {
    /// One decision, one statement (`INSERT ... ON CONFLICT DO UPDATE`).
    fn record(&self, row: GrantRow) -> Result<(), LedgerError>;
    /// Revoke a subject's rows, one statement.
    fn revoke(&self, key: GrantKey) -> Result<u32, LedgerError>;
    /// Read. Never mutates. `[INV-SEC-21]`
    fn status(&self, key: &GrantKey, now_s: u64) -> Result<Status, LedgerError>;
}
```

There is deliberately **no** `save(&State)` and no `load_for_update()`, because
those two names are the shape of the bug: a caller that can hold a whole state
value across a mutation can lose a concurrent write, and the current store does
exactly that in three methods (`read_state_for_update()` at
`workspace_security.rs:206`, `:240`, `:256`) with
no lock to serialize them (`[INV-SEC-31]`). Removing the ability to express it is
stronger than adding a lock, and the resulting SQL is one `UPSERT` per decision —
fewer statements than the read-modify-write it replaces.

- A **migration** creates it. A **second migration** drops
  `state:workspace_security` and every `attestation:loc:*` key from the existing
  KV plane, and a **third** drops any session-scoped rows from
  `permission_rules` if such a shape ever existed (it does not today; the
  migration is a no-op guard, present so that the invariant has one place to
  live rather than relying on the absence of a column). No data is translated
  (§11).
- `PermissionBackend`'s rule table (`db/permissions`) is *not* merged into this
  one in this RFC. It is a genuinely different object — a role-scoped
  allow/revoke pair over `(tool, scope)` that is consulted by the command
  policy, not by admission — and merging two storage models for the sake of one
  table is how ADR-0212 happened. It gains, however, a `Subject` derivation so
  that both surfaces speak §5.2, and its `PermissionScopeKey` gains the same
  `(thread_id, incarnation)` pair so that a session grant in either store has
  one lifetime definition.

### 9.3 No read writes

`[INV-SEC-21]`: the ledger's `status` path is a `SELECT`. The `.json` shim
(D16) and the in-read import are deleted with no replacement, because the new
table has no legacy shape to import from. A test opens a ledger in a
read-only directory and asserts `status` succeeds and no file's mtime moves.

---

## 10. Security, Reliability, and Failure Modes

### 10.1 Threat model (unchanged in scope, tightened in coverage)

| Adversary | Vector | Today | After |
| :--- | :--- | :--- | :--- |
| **Cloned repository** | `AGENTS.md`, instructions, skills, hooks, MCP, `additional_roots`, themes | six admitted, themes **ungated**; two more surfaces documented but unread (D10) | every surface the build reads is a declared domain; every surface it does not read is a recorded exclusion |
| **Malicious content change after trust** | `git pull` inside a trusted tree | digest mismatch ⇒ `Changed`; hooks and skills re-check, themes do not | one ledger; every consumer reads one epoch, so no consumer can act on a stale posture |
| **The model itself** | path escape, command injection, SSRF, secret exfiltration | path escape closed at one gate with three other implementations drifting; command parse is solid; SSRF one door of four; **secret scrub never runs** | one path authority; command parse unchanged; egress on every door; sanitization at the single choke point |
| **A compromised project hook** | read/modify host, egress | Bubblewrap, read-only, no network — correct | unchanged; the *policy* now also says `Deny(Network)` explicitly so the sandbox is not the only answer |
| **A confused-deputy subagent** | exceed parent authority | snapshot inherited by reference; narrowing assumed | `Posture::narrow` total, `admits_at_least` asserted, epoch checked |
| **An impostor agent or a tampered envelope** | impersonate a peer, replay a message, cross a process boundary unsigned | `enforce` is complete and called only by tests (D30); `[INV-ACP-02]` is violated in the shipped build | `Subject::Peer` + signature enforcement at `AgentRouter::route` (§8.4); `[INV-SEC-20]` covers the boundary |

### 10.2 Fail-closed matrix

| Failure | Behaviour | Why |
| :--- | :--- | :--- |
| Ledger unavailable / corrupt | every domain `Quarantined`, every subject `Deny(Unreachable)` | today's behaviour at `workspace_security.rs:134` ("failing closed"), generalized to one place |
| Digest unreadable (permission error, EIO) | that domain `Changed` if a row existed, else `Quarantined` | today's behaviour at `:146-160`; the `Changed`-vs-`Quarantined` distinction is why the user sees "re-review" rather than "trust again" |
| Symlinked asset file | domain `Changed` with `Denial::Rule{symlink}`; the file is never read | today's behaviour at `:411-416` and `:494-499`, now one rule instead of two copies |
| Canonicalization of a path fails | `Denied(EscapeUnverifiable)` | the current `resolve_path` would have admitted it (D4) |
| Human unreachable, `Ask` raised | `Deny(Unreachable{HumanAbsent})`, metrics note | `permission_policy.rs:37-41`, `execution.rs:956` |
| Watcher misses a change | next admission (session attach, `/trust`, reload) recomputes | admission is not dependent on the watcher being perfect |
| Posture epoch stale at act time | the act proceeds under its admitted epoch; the next act re-derives | §7.5; documented, not accidental |
| Sandbox unavailable for a project hook | hook does not run (`HookOutcome::Pass` + warning) | today's behaviour at `nuo-server/src/runtime/hooks.rs:98-101` |

### 10.3 What this RFC deliberately does not fix

- **A model that repeats a denied call.** Bounded by the loop guard and the turn
  budget ([ADR-0197](../adr/0197-permission-denial-is-an-observation.md) §3).
- **A user who grants `bash *`.** `[INV-SEC-10..24]` cannot save a user from an
  authority they deliberately handed over; the dangerous-command confirm
  (`Ask{one_off}`) still fires, and that is the whole mitigation.
- **Prompt injection after admission.** Admission decides *whose text enters*;
  it cannot decide what the text means.
  [ADR-0225](../adr/0225-a-block-carries-a-boundary-not-a-render-mode.md) and
  `[INV-CTXSRC-04]` own that, and this RFC does not move the boundary.

---

## 11. Migration and Compatibility

### 11.1 The clean break

There is no migration of the two legacy stores. On first run after this lands:

- `state:workspace_security` and every `attestation:loc:*` key are dropped by
  migration;
- the next session sees every present asset domain as `Quarantined` and every
  user-level executable as `Quarantined`;
- the review surface mounts once, the user ticks what they want, and the ledger
  is repopulated.

This is the honest cost of D1 and D2. Translating would require mapping two
different key spaces and two different expiry models into one, and getting it
wrong is a *widened* grant — the single failure this subsystem exists to
prevent. A one-time review is recoverable; a silently-broadened durable grant
is not. `[INV-SEC-11]`'s whole point is that there is nowhere for a translated
row to hide.

### 11.2 What users notice

| Change | Notice |
| :--- | :--- |
| One re-trust of present project assets | Once, at first launch |
| `/trust` grammar unchanged (`mcp`, `skills`, `hooks`, `instructions`, `ex-workspace`, `user-assets`) | — |
| One new domain in `/trust` and the review gate: `themes` | Only in a workspace that has theme files |
| `.nuo/hooks`, `.nuo/skills`, `.nuo/mcp.json`, `.nuo/config.toml` keep their existing names | — |
| `/confinement off` unchanged | — |
| Cross-workspace `[a]lways` now writes a ledger row instead of editing `.nuo/config.toml` | `additional_roots` remains hand-editable, and the next admission reads it; the *auto-edit* is gone |
| Session-scoped cross-workspace grants are now visible to the trust surface | New, and the point of D8 |

### 11.3 Crate-level break

`nuo-security` is renamed. Every `nuo_security::` path in the workspace
changes; the compiler finds all of them, which is the argument for a rename over
a facade. The retired name joins `UNPREFIXED_CRATE_DIRS`-adjacent retirement in
`tests/integration/governance/architecture_convergence.rs:606` and the
`UI_FORBIDDEN` list at `crates/nuo-test-support/src/dev/firewall.rs:62`.

---

## 11.5 What Has Landed

Revision 1 of this RFC was a proposal with nothing built. Revision 2 records what
exists, so a reader can tell the frame from the work.

### Landed: the census, and the first defect it found (Phase 0 + part of Phase 3)

`crates/nuo-test-support/src/dev/security_topology.rs` computes fifteen counts
from the tree, `security-census.txt` is the committed record, and
`governance::architecture_firewall::test_inv_security_topology_census` fails when
they disagree in either direction. An inner-loop copy
(`dev::security_topology::tests::the_committed_census_matches_the_tree`) runs from
`nuo-test-support` alone, because the integration tier cannot compile while
`nuo-server` is mid-edit.

Three rows are **at target** (a move is a regression), twelve are **debt** (a
move is recorded, and the target names the phase that reaches it). The census
found three defects this document did not have before it was written —
`[INV-SEC-33]`, `[INV-SEC-34]`, `[INV-SEC-35]` — and one of them
(`[INV-SEC-33]`: `--unconfined` skips the canonical symlink pass) is a live
security bug rather than a bookkeeping gap.

The frame's first two decisions are ratified in
[ADR-0274](../adr/0274-security-is-two-phases-and-one-census.md); the rest of
§5's model stays a proposal until its phase lands.

### Landed: one path authority (`[INV-SEC-14]`, `[INV-SEC-33]`, `[INV-SEC-35]`)

§8.1 is now real, ahead of the rest of Phase 3, because the census found a live
bug in the code it describes.

`nuo_protocol::execution::resolve_contained` is the one function that admits a
caller-supplied string into a filesystem path. It takes an `AdmittedRoots` value
and an `unconfined` flag, runs the lexical pass, then the canonical pass, and
returns a typed `PathEscape` (`OutsideRoots` / `SymlinkEscape` /
`EscapeUnverifiable`).

The three guards that re-implemented it now delegate, and the fourth copy is
deleted:

| Site | Before | After |
| :--- | :--- | :--- |
| `ExecutionEnvironment::resolve_path` | lexical pass, **no** canonical pass, returned the *unnormalized* spelling | delegates; returns the checked spelling |
| `WorkspaceFsProvider::confined` | canonical pass, **no** lexical pass | delegates |
| `Agent::admit_model_path` | both passes, written differently again | delegates; error is `PathEscape`, not a `String` |
| `nuo-engine`'s private `resolve_existing_ancestor` | a fourth copy of the ancestor walk | deleted |

Two behaviour changes fall out, and both are pinned by tests in
`nuo-protocol/src/execution.rs`:

- **`--unconfined` widens the admitted root set; it does not skip
  canonicalization** (`[INV-SEC-33]`). It used to return before the canonical
  pass, so turning confinement off also disabled the symlink check. The test
  `unconfined_widens_roots_but_still_resolves_symlinks` failed against the old
  code by name.
- **The returned path is the checked path.** `resolve_path` tested containment on
  the normalized form and returned the caller's spelling — a check-then-use
  mismatch, and the reason `project/../optics/Cargo.toml` came back untested.

The census moved four rows: `[INV-SEC-33]`, `[INV-SEC-34]`, and `[INV-SEC-35]`
graduated from debt to at-target, and `[INV-SEC-14]` gained a second enforced row
counting the delegating consumers.

### Landed: one table, one statement (`[INV-SEC-31]`)

The trust ledger's grant path was a lost-update read-modify-write: no lock in the
file, three methods each doing `read → mutate a BTreeMap → write the whole map`,
and a doc comment claiming a "state lock" that did not exist. It is now
`workspace_trust_grants` (migration 10), one row per `(workspace, domain)`, and
the store's mutation surface is **two single-statement verbs** — `upsert_grant`
and `delete_workspace`. There is no `save(state)` and no `load_for_update`, so the
shape that loses an update cannot be expressed ([INV-SEC-31]).

Four things changed with it:

- **One projection.** `trust_state` is now a total function of the stored row and
  the content on disk, and it is the only definition of the `Absent /
  Quarantined / Trusted / Denied / Changed / Expired` mapping. `[INV-SEC-11]`'s
  debt drops from two status enums to one (`AttestationStatus` remains, and is
  Phase 2's second half).
- **A refusal has no lease.** A granted row carries the 30-day deadline; a denied
  row carries `0`, because a refusal stands until the content moves. That is
  §7.3's table expressed in the schema rather than in a comment.
- **The legacy map is dropped, not translated** (migration 11). Translating would
  have to reconcile two key spaces and two expiry models, and a mistranslation is
  a *widened* grant. Every present domain comes up `Quarantined` once
  (§11.1).
- **A read no longer writes.** The `.json` rewrite and the in-read legacy import
  are gone; `snapshot` is a `SELECT` plus one digest per domain, and the
  `load_from` name no longer silently renames a `.json` path to `.db`
  ([INV-SEC-21]).

### Landed: one trust vocabulary, and the user plane joins the same table (`[INV-SEC-11]`)

Phase 2's second half. `AttestationStatus`, `AssetLocator`, and
`AssetAttestationLedger` are deleted; the user plane now uses
`workspace_trust_grants` with `workspace_key = 'user'`, so a user-level MCP
server's decision compares a fingerprint against the same `digest` column a
project asset uses.

What this closed, in D1's terms:

- **One status vocabulary.** `WorkspaceTrustState` is the only trust state enum.
  `AttestationStatus` had six variants to `WorkspaceTrustState`'s six with a
  different membership (`SessionEphemeral` on one side, `Absent` on the other),
  and `SessionEphemeral` was written by nothing.
- **One expiry model.** `ATTESTATION_LEASE_TTL_SECS` and the trust store's own
  30-day arithmetic were two constants for one policy; there is now one
  (`GRANT_LEASE_TTL_SECS`), and a refusal carries `0` on both planes.
- **No derived-by-counting state.** `compute_user_assets_trust` walked the MCP
  config, asked the second ledger per server, and folded four `usize` counters
  into a `WorkspaceTrustState`. A count cannot distinguish "one asset changed"
  from "one quarantined and another changed". `aggregate_user_assets` reads the
  decisions and applies one escalation order.
- **One projection.** `project_user_asset` and `trust_state` are the same
  function over the same columns, so a changed command line and a changed file
  produce `Changed` through one code path.
- **The user plane is asked only where the sandbox is not.** A sandboxed MCP
  server is bounded by its workspace root's trust; asking the user about the
  executable as well would be two answers for one boundary.

`AssetLocator`'s eleven variants collapse to `UserAsset { axis, name }` because
the axis is data, and `AssetSpec` survives untouched — it is the *content*
identity, which is exactly what a digest column should hold. Migration 12 deletes
the old `attestation:loc:*` keys rather than translating them: those fingerprints
were computed over a different serialization, so a translation is a re-derivation,
and a mistranslated fingerprint is a widened grant (§11.1).

### Landed: the policy chain is synchronous, and the sanitizer has callers (`[INV-SEC-12]`, `[INV-SEC-15]`)

Two invariants, one change, because they were the same defect seen from two
sides.

**`[INV-SEC-12]` — deciding is not I/O.** `PermissionPolicy::evaluate`,
`PermissionChain::evaluate`, and every one of the five gates are now plain
`fn`s. The two gates that needed I/O receive their results through
`PolicyContext` instead of performing it:

| Gate | Before | After |
| :--- | :--- | :--- |
| `HookPolicy` | `ctx.ctx.check_pre_tool_use(..).await` — spawned hook processes mid-decision | reads `PolicyContext::pre_tool_use`, resolved by the caller before the chain |
| `BrokerPolicy` | `tokio::time::timeout(PREVIEW_TIMEOUT, tool.preview(..)).await` | reads `PolicyContext::preview`, computed and bounded by the caller |

The async work moved to `Agent::resolve_policy_facts`, which is where the
runtime already is. The consequence is not stylistic: the chain can no longer be
suspended between the denial check and the grant check, so "a `[permissions].deny`
rule is a hard denial" stops depending on nothing having mutated the store in
between. `nuo-security` also lost its `async-trait` dependency and its `time`
feature, so `[INV-SEC-12]` is now a manifest fact rather than a review convention.

**`[INV-SEC-15]` — the sanitizer got its callers.** `ToolMiddleware` is deleted
along with `WorkspaceJailMiddleware` and `SecretScrubMiddleware`. The redaction
policy moved to `nuo_security::flow` — synchronous, pure, in the policy crate —
and is called at exactly the two sinks §8.5 named:

| Sink | Call site |
| :--- | :--- |
| transcript row **and** spool file | `Agent::record_tool_result` entry, on the `ToolOutput` value both are rendered from |
| streamed chunk | the `ToolStreamSink` adapter's `emit`, via one `redact_stream_chunk` shared by stdout and stderr |

The sweep is an exhaustive `match` with **no wildcard arm**, so a new
`ToolOutput` variant cannot ship unscrubbed — the old implementation ended in
`_ => {}`, which is the same declared-but-not-wired shape one level down
(`[INV-SEC-30]`).

`WorkspaceJailMiddleware` was not moved because it was not needed: it re-checked
a path the engine already admits at `admit_model_path` and the fs provider
re-checks at `confined`. Deleting it removed the third copy of a rule that
`[INV-SEC-14]` reduced to one.

### Landed: the tool contract stops expressing authority (`[INV-SEC-24]`, `[INV-SEC-28]`, `[INV-SEC-29]`, `[INV-SEC-30]`)

Four defects, one trait. All four were the same mistake: a `Tool` answering a
question that belongs to the policy layer.

**`[INV-SEC-28]` — `path_bound` was an opt-in safety property.** It defaulted to
`false` and each fs tool opted in. A new tool that declared `accesses()` and
forgot the flag got **no path gate at all**, and the doc comment claimed an
architecture test that did not exist (`[INV-SEC-34]`). It is now derived —
`!self.accesses(..).0.is_empty()` — and the engine gate is a union: a tool is
path-bound if it declares any file access *or* overrides the method. Forgetting
now leaves the gate on. The five fs overrides are deleted.

**`[INV-SEC-24]` — a tool could exempt itself from the chain.**
`Tool::permission_submission` opened with
`if !self.hazard_level().requires_permission() { return None; }`, and
`BrokerPolicy`'s fast path keyed off `submission.is_none()`. So a tool declaring
itself `Safe` decided it was not subject to policy. The method now always
returns a submission; `BrokerPolicy` decides, via `declared_safe`, whether the
call needs authority. `HazardLevel::requires_permission` is deleted.

**`[INV-SEC-29]` — `ProcessKillSpec` described a mechanism that does not exist.**
Four fields for reaping a child (`process_group_killable`, `pkill_target`, …),
consumed by nothing; the one production construction fabricated them from the
command's first word. Cancellation goes through `ToolContext`'s cancellation
token, which is the live mechanism. Deleted with `HazardTier` (zero consumers).

**`[INV-SEC-30]` — `PermissionRequest::hazard` was produced and never read.**
Every prompt carried the tool's declared hazard and the overlay ignored it, so a
prompt for `read` and a prompt for `execute_command` looked identical. The
overlay now renders `hazard.label()` in the header, colour-graded by severity.

Plus `RiskProfile::from(HazardLevel)` — the lossy inverse with zero call sites —
is deleted (D24), so hazard mapping is one direction with one definition.

### Landed: the inter-agent boundary, and no handler writes configuration (`[INV-SEC-19]`, `[INV-SEC-10]`)

The last two rows. Both were "the mechanism exists, nothing calls it".

**`[INV-SEC-19]` — a crossing envelope is admitted before it leaves.**
`AgentRouter::route` now has exactly two exits that reach a sender: a local
mailbox delivery, and `cross()`. Only the second leaves the process, and only the
second applies a policy.

`add_remote_gateway` takes a **required** `BoundaryEnforcement`, with two named
constructors so the two answers cannot be confused with a bare boolean:

| Value | Meaning |
| :--- | :--- |
| `BoundaryEnforcement::crossing(verifier, signer)` | signs what this side sends, then verifies it against `Strict` with a 5-minute skew bound, before handing it to the transport |
| `BoundaryEnforcement::in_process()` | same `Fabric`, same process — `[INV-ACP-02]` names the *process* boundary, so an in-process hand-off is legitimately exempt |

Verifying what this side is *about to* send looks redundant and is not: it turns
"this side has a signer but the far side's key is unknown" into a named error
here, instead of a silent drop on the peer. A refusal is
`ProtocolError::AdmissionRejected`, and nothing reaches the sender.

**`[INV-SEC-10]` — enforcement does not author project configuration.**
`Agent::persist_cross_workspace_root` called
`Config::add_project_additional_root`, which rewrote
`<workspace>/.nuo/config.toml` from inside a tool-call handler and then attested
`TrustDomain::ExWorkspace` over the content it had just mutated. All three
consequences are the phase inversion §5.1 forbids:

- a handler decided that a file in the repository should change, and which line;
- the digest it recorded described its own edit;
- the write was not atomic with the attestation, so an interrupted approval left
  a persisted root no trust state vouched for.

The grant is now what the user answered: this session's admitted set, plus a
durable trust decision for the `Always` variants. `Config::add_project_additional_root`
is deleted; the *reader* stays, because a user-authored `additional_roots` entry
is still how a width that outlives the session is expressed — written by the
user, in the config plane.

### State of the census

**22 enforced rows, zero debt.** Every claim in §1.2 that a mechanical scan can
check is now either satisfied or deleted. The remaining unmechanized items are
the ones §12's later phases own (one ledger merge, the `nuo-security` rename).

### Not yet landed

`Verdict` landed as the chain's return type — `Allow` / `Ask { request, rule }` /
`Deny { output, kind }` — and `PolicyDecision` is gone: "no opinion" is now
`Option::None` rather than a fourth verdict. `Subject`, `Posture`, and the wire
change are still §5's proposal. That is the largest piece of the frame still on
paper, and it is deliberately not half-built: a closed enum whose variants have
no producer is the defect this RFC's gates exist to catch.

Phase 3's admission inventory landed: `AssetDomain`, `ASSET_SOURCES`,
`EXCLUDED_SOURCES`, `Projection`, `domain_paths()`, and `config_projection_key()`
live in `nuo-protocol`, and the digest reads them instead of keeping its own
constants and `match`. `TrustDomain` still enumerates six domain names rather
than being derived from the table — §5.2's last step, and part of the `Subject`
work.

Section 13 is ten-sixteenths mechanical: the implemented checks live in
`crates/nuo-test-support/src/dev/security_gates.rs`, and each partial gate names
the clause it does *not* cover in `Gate::limits`, printed with any failure. The
six that need a parser are listed by name and reason in `UNDECIDED_GATES`.

The census is at zero debt because every mechanically checkable claim in §1.2 is
satisfied or deleted. It is *not* a claim that the architecture is finished: a
census counts lies, not missing structure.

**Convergence.** The remaining speculative roadmap (`Subject`/`Posture` wire
unification, SQLite `Incarnation`, and parser-based §13 gates) was retired by
[ADR-0276](../adr/0276-security-model-convergence-occam-and-kiss.md). Read
[Security Reference](../reference/security.md) for the converged current state.

---

## 12. Work Plan

Six phases. Each ends with the tree building, the full suite green, and its
deletions actually deleted — a phase that lands a new abstraction without
removing its predecessor is not done.

### Phase 0 — The frame, and the gates that make it stick

1. This RFC; the ratifying ADR stub with §4's wording.
2. `tests/integration/governance/security_topology.rs` with every check in §13
   that can be written against the *target* shape. They fail; they are supposed
   to.
3. `docs/reference/security.md` and `docs/explanation/security-model.md`
   describing §5 in reference prose.
4. **Correct the false docs** from D10, because a red gate that is
   contradicted by a doc comment is a gate the next reader will delete:
   the `.nuo/commands` "markdown-template path" claims in
   `crates/nuo-server/src/handlers/slash_handler.rs:13`, `:20`, `:86`,
   `crates/nuo-server/src/runtime/thread_driver/driver/mod.rs:78`,
   `crates/nuo-server/src/product/project.rs:27`, and
   `crates/nuo-server/src/composition/bootstrap.rs:835`; and
   `crates/nuo-engine/src/runtime/host.rs:13`, `:17`'s "workspace overrides",
   which [ADR-0254](../adr/0254-orthogonal-thread-role-and-workspace-primitives.md)
   deleted. Each becomes either an accurate statement or an
   `EXCLUDED_SOURCES` row. Decide `.nuo/agents`: scaffold it or delete it
   (`crates/nuo-server/src/product/project.rs:182`).
5. **Decide the `Incarnation` allocation** (§15.2 item 6) before Phase 2 writes
   the `security_grants` migration, because the primary key depends on it. A
   migration that ships without the incarnation column cannot satisfy
   `[INV-SEC-27]` without a second migration, and a second migration on a table
   whose rows are security grants is exactly the change nobody wants to review
   twice.

*No production behaviour changes. The phase's deliverable is a red gate plus a
tree that no longer lies about itself.*

### Phase 1 — `nuo-security` exists, and the old name is gone

1. Rename the policy crate to `nuo-security` and split its modules into the two
   phases: `enforcement/` for the gates, root for the authority seam.
2. Land `verdict.rs`, `subject.rs`, `grant.rs`, `ledger.rs`, `posture.rs`.
3. `PermissionChain` becomes synchronous; `Ask` leaves for the caller;
   `PermissionContext` loses its async trait.
4. `nuo-engine`'s `Ask` orchestration lands: park, hooks, reply, ledger.
5. Delete: `ToolMiddleware`, `SecretScrubMiddleware`, `WorkspaceJailMiddleware`,
   `BashVerdict`, `PolicyDecision`.

*Exit:* the enforcement path compiles against `Verdict`; the governance file's
`[INV-SEC-12]` and `[INV-SEC-13]` checks pass.

### Phase 2 — One ledger

1. `security_grants` migration (with `thread_id` + `incarnation`); the two
   drop-migrations; `GrantLedger` impl in `nuo-persistence` as three
   single-statement methods (`record`, `revoke`, `status` — §9.2, D28). The
   session-scope key is `(thread_id, incarnation)` from the first version of the
   table — a later column addition would be a migration on live security rows.
2. `admission/{inventory,digest,project}.rs`: the `ASSET_SOURCES` table, the
   `EXCLUDED_SOURCES` table, the walk, the digest, the four-to-six projection.
3. Delete `asset_attestation.rs`, the policy half of `workspace_security.rs`,
   `AttestationStatus`, `PROJECT_INSTRUCTION_PATHS` (folded into
   `ASSET_SOURCES`), `SecurityOps::compute_user_assets_trust`.
4. `Posture` on the wire; `PROTOCOL_VERSION` 38; every construction site
   and test updated.
5. `TrustDomain` gains `Themes`; the review surface iterates. `Commands` and
   `Roles` land as `EXCLUDED_SOURCES` rows, not as variants (§5.3).

*Exit:* `[INV-SEC-11]`, `[INV-SEC-17]`, `[INV-SEC-18]`, `[INV-SEC-21]`,
`[INV-SEC-22]`, `[INV-SEC-27]`, `[INV-SEC-31]` pass; the five trust-gate suites
are green with the same row order.

### Phase 3 — One path authority

1. `enforcement/path.rs` with its injected `PathResolver`.
2. `Agent::dispatch_preflight` is the single call site; resolved paths ride
   `ToolContext`.
3. Delete `admit_model_path`, `resolve_cross_workspace_candidate`,
   `WorkspaceFsProvider::confined`, `ExecutionEnvironment::resolve_path`,
   `SystemToolContext::resolve_path`, `PROJECT_ROOT_MARKERS`.
4. `persist_cross_workspace_root` is deleted; the durable path is now
   `Ask → ledger(AdditionalRoots)`, and the three `/trust`-style answers map
   through §5.7.4's table.
5. `nuo-tool-fs` takes resolved paths and stops calling `std::fs` on
   model-supplied strings.
6. `Tool::permission_submission`'s early return and
   `HazardLevel::requires_permission` are deleted; the chain decides (D21);
   `RiskProfile::from(HazardLevel)` and `HazardLevel::ProcessLifecycle` are
   deleted (D24).
7. §8.6's decisions land: `Tool::scopes()`/`ToolScope` and
   `ProcessKillSpec` deleted, `path_bound()`'s default inverted,
   `PermissionRequest::hazard` rendered. `declarations_are_enforced`,
   `no_wire_field_without_reader`, and `hazard_has_one_direction` go green.

*Exit:* `[INV-SEC-10]`, `[INV-SEC-14]`, `[INV-SEC-28]`, `[INV-SEC-29]`,
`[INV-SEC-30]` pass; the cross-workspace integration tests
(`tests/integration/engine/it/`) are green through the new flow.

### Phase 4 — Egress, flow, and the peer boundary

1. Move `ssrf.rs` to `enforcement/egress.rs`; `nuo-tool-web` calls it.
2. MCP HTTP transport and remote skill fetch call it.
3. `Subject::Peer` + `PeerClass`; `AgentRouter::route` calls
   `AgentEnvelope::enforce` for `PeerClass::Remote`, and the composition root
   builds the `HmacSigner` from the credential store (D30, §8.4). The
   `collaboration` feature stops being a security switch.
4. `enforcement/flow.rs`; `sanitize::output` called once at
   `record_tool_result` entry (covering the transcript row and the spool), and
   `sanitize::text` called in the `ToolStreamSink` adapter's `emit` with its
   bounded tail — with live-credential redaction from `Posture::secrets` and
   credential-path withholding from `nuo_tool::residency`.
5. Provider endpoints recorded as an explicit `Deny`-by-design entry with a
   reason.

*Exit:* `[INV-SEC-15]`, `[INV-SEC-20]` pass; the E2E suite asserts a
`sk-`-shaped string written by a tool appears at none of the three observation
points in §13.4 (transcript row, stream frame, spool bytes).

### Phase 5 — Delegation and the epoch

1. `Posture::narrow`, `admits_at_least`, `CapabilityCeiling`.
2. Subagent receives a posture by value; `parent_workspace_security`'s
   `Mutex<Option<Arc<Mutex<..>>>>` is deleted.
3. `PostureChanged { epoch }` on the wire; the shell re-projects.
4. `HazardTier` deleted; `HazardLevel` documented as the tool contract.

*Exit:* `[INV-SEC-16]`, `[INV-SEC-19]` pass; the property test runs in CI.
`SessionId` reaches the `Ask` orchestration here, which is why Phase 2 could
already write its row key.

### Phase 6 — Documentation and retirement sweep

1. `docs/dev/subsystems.md` §2.3 rewritten for `nuo-security`.
2. ADR-0188 superseded (`[INV-GUARD-01]` → `[INV-SEC-12]`);
   ADR-0196 amended (its §1 is now `PathAuthority`, not an engine gate).
3. `nuo_host::security` re-export deleted; every citation updated.
4. Retirement entries added to `docs/adr` scans and `firewall.rs`.

---

## 13. Test Plan

### 13.1 Unit — pure, no runtime

`nuo-security` is synchronous and I/O-injectable, so its whole surface is
tested with literals:

- `Verdict` evaluation order: denial beats grant; structural beats grant;
  `Invocation > Session > Workspace > User`; `Exact > Prefix > Any`.
- `Ask` under `HumanPosture::Autonomous` is `Deny(Unreachable)`, and under
  `Interactive` is `Ask` — exhaustively over every `Subject` variant.
- `unattended` converts `Ask` to `Allow` for reversible subjects and never
  converts a `Deny`.
- `Status → WorkspaceTrustState` is total over 4 statuses × 2 content presence ×
  2 fingerprint match, with the table in §7.3 as the expectation.
- `PathAuthority::resolve` against a fake `PathResolver`: `..` above root, `~`,
  absolute outside, symlink escape, dangling symlink, nonexistent write target,
  temp root, skills root, unconfined session, and the canonical-return-not-
  spelling property.
- `narrow`: `admits_at_least` over generated postures (§13.3).
- `sanitize`: every vendor pattern, plus a live credential from
  `Posture::secrets`, plus a `ToolOutput` variant sweep so a new variant cannot
  be added unscrubbed (`ToolOutput`'s `_ => {}` arm at
  `middleware/scrub.rs:100` is exactly the hole this closes).

### 13.2 Governance — the red gate from Phase 0

`tests/integration/governance/security_topology.rs`:

| Check | Asserts |
| :--- | :--- |
| `phases_are_exclusive` | no file under `crates/nuo-engine/src` writes a `.nuo/` path or calls a config-persisting function |
| `one_ledger` | `asset_attestation.rs` and the policy half of `workspace_security.rs` do not exist; exactly one `enum …Status` whose variants include `Trusted`; no consumer derives a state by counting |
| `policy_is_pure` | `crates/nuo-security/Cargo.toml` deps ⊆ the allow-list; no `async fn` in the crate's `src` outside `#[cfg(test)]` |
| `one_path_authority` | `canonicalize` appears in exactly one non-test file outside `nuo-host`; no `fn admit_` outside `nuo-security` |
| `sanitizer_sinks_are_exactly_two` | `sanitize::` appears exactly twice in `nuo-engine` and nowhere else, at the two sites named in §8.5; `write_spool_file` has exactly two callers — `spool_and_fold_generic_output` (`cognition/agent/rounds/tools.rs:505`) and `format_tool_result_message` (`:578`) — and the former is only reached from the latter (`:606`, `:618`), so both write bytes derived from the one scrubbed value; `Message::tool_result` is constructed in one function |
| `one_egress` | the egress validator is called from exactly the doors listed in §8.3, and every envelope crossing a process boundary is checked by `AgentEnvelope::enforce` (D30, §8.4) |
| `domains_have_producers` | every `AssetDomain` and `Status` variant has a non-test producer; every `Verdict` arm is constructed |
| `exclusions_are_recorded` | every project path the shipped build reads is in `ASSET_SOURCES`, every project path it does not read is in `EXCLUDED_SOURCES` with a reason, and no doc comment names a reader the census cannot find (D10) |
| `no_second_import_path` | `nuo-host` has no `pub use nuo_protocol::security` and no `pub use` of another crate's security types |
| `read_paths_are_pure` | a ledger opened inside a `0o500` directory answers `status` and changes no mtime |
| `tools_declare_but_do_not_decide` | no `Tool` method returns a decision about whether policy applies (D21); `requires_permission` has zero subscribers |
| `hazard_has_one_direction` | `RiskProfile::from(HazardLevel)` does not exist (D24); `HazardLevel::ProcessLifecycle` has a non-test producer or does not exist |
| `declarations_are_enforced` | the set of tools whose `path_bound()` is `false` is exactly the set whose `accesses()` never names a path (D26); every `Tool` trait method has at least one non-test caller, or is absent (D25) |
| `no_wire_field_without_reader` | every security field on a `nuo-protocol`/`nuo-tool` request type is read by a non-test consumer outside the crate that constructs it (D29) |
| `grant_write_is_one_command` | the ledger port exposes no `save(state)`-shaped method; a grep for a `read_state_for_update`-shaped pair finds none (D28) |
| `session_scope_carries_incarnation` | every `session` row's key carries `(thread_id, incarnation)`; a `GrantLedger` fixture proves a second incarnation cannot read the first's row (§5.7.5) |

Every check asserts a **minimum observation count** (the pattern the suite
already uses: "a scan that sees nothing certifies nothing",
`architecture_convergence.rs:670`), so a rename cannot silently disable one —
and every *exact* count is exact in both directions, so neither a deletion nor an
addition passes silently.

### 13.3 Property and model tests

- `narrow` monotonicity: for random `(posture, ceiling)`,
  `posture.admits_at_least(&posture.narrow(&ceiling))`.
- Lattice laws for `CapabilitySet` intersection: commutative, associative,
  idempotent, and `⊤`/`⊥` behaving.
- Model-based: a state machine over `{Admit, Grant, Refuse, ChangeContent,
  Lapse, Revoke, Spawn, Act}` with the invariants "a refusal is never overridden
  by an `Ask`" and "an act never changes the ledger".
- Digest stability: a file's digest is independent of `umask`, of an editor's
  atomic rename, and of traversal order (§the properties
  `compute_files_digest` already normalizes at `workspace_security.rs:417-427`,
  pinned as properties rather than as one example).

### 13.4 Integration and E2E

- A cloned-repository fixture with a hostile value in **each** of the seven
  project domains plus the user plane loads nothing until granted, and loads
  each one on grant.
- A `git pull` that edits a trusted skill demotes exactly that domain, and the
  next tool call re-derives.
- A tool writes `sk-proj-…` to stdout, and the assertion is made at **three**
  observation points, because two call sites cover three sinks (§8.5): the
  transcript row, the `RoundEvent::ToolStream` frame the client received, and
  the bytes of the spool file on disk. A one-place assertion would have passed
  against today's tree while the stream leaked; dropping the spool assertion
  would let the value-vs-formatting split regress silently.
- A subagent asks for a path its parent cannot reach: `Deny`, with the parent's
  denial as the reason.
- An MCP server declared in `.nuo/mcp.json` with `url: http://169.254.169.254/`
  is refused at the egress layer once trusted.
- `--no-confinement` still admits `/etc/hosts` and still records that it did.
- `--resume` after a session grant: the first matching call raises `Ask` again
  rather than proceeding, and the issued prompt offers `[s]ession` without any
  indication that a prior session grant exists (§5.7.2). The mirror assertion —
  a workspace-scoped grant under the same flow does **not** re-prompt — runs in
  the same test, because a rule that only asserts the deny direction cannot tell
  a correct implementation from one that re-prompts everything.

### 13.5 What is *not* tested by unit tests

Cross-cutting behaviour that only the shipped binary exhibits: the wire
round-trip for `PostureChanged`, the review gate's pixel invariants after the
map change, and the server's re-admission on a watcher event. These live in
`tests/e2e/` and the existing `snapshot_tests/trust_review.rs`, unchanged in
kind.

---

## 14. Alternatives Rejected

### A — Keep `nuo-security` and add `nuo-security` beside it
Rejected. It reproduces D13's disease as an architecture: two crates whose
boundary is "tool permission" versus "asset permission", which is not a
distinction either phase makes. Every consumer would import both.

### B — Put the policy in `nuo-protocol`
Rejected. `nuo-protocol` is the wire crate; it is depended on by every crate in
the graph including `nuo-view` and the provider leaves. Policy there would make
the SSRF guard and the ledger port part of the wire contract, and a protocol
bump would be required to change a regex.

### C — Keep policy in `nuo-persistence` and add a facade
Rejected, and this is the current state (D2). Storage would still decide; the
facade would only rename the decision. It also inverts
[ADR-0188](../adr/0188-guardrails-depend-on-contracts-not-persistence.md) for
every future consumer.

### D — Keep `ToolMiddleware` and actually wire it
Rejected. A trait with two implementors and zero call sites is a compatibility
facade ([`[INV-VOCAB-03]`](../adr/0180-single-ownership-of-shared-vocabulary.md)).
Wiring it would mean a middleware list, an ordering contract, and a place for a
future implementor to run after the sanitizer — three new invariants to buy the
same two behaviours that two named functions give with none.

### E — Keep two ledgers, unify only the status enum
Rejected. The status enum is the *cheap* half. The expensive half is that two
key spaces and two expiry models must be reconciled on every read, which is
what `compute_user_assets_trust` does by counting. Unifying the vocabulary and
leaving the storage would preserve D1's real cost and hide it better.

### F — Make `Verdict` carry a rendered `ToolOutput`
Rejected. That couples the policy crate to the tool contract's presentation
(`ToolOutput` is what the *model* reads), which is how the current
`PolicyDecision::Deny { output }` ended up formatting user-facing English inside
a policy module. `Denial` carries a typed reason and a remedy; the caller
renders.

### G — Migrate the legacy grants rather than re-trusting
Rejected for the reason in §11.1: a mistranslated row is a silent widening.

### H — Keep `WorkspaceSecuritySnapshot` and add fields
Rejected. D18 is the reason the domain list froze; adding a seventh field makes
the eighth harder, and every new domain pays a wire bump plus ~25 literal edits.
The map is the fix, and it is only a wire break once.

### I — Introduce Landlock / seccomp now
Deferred, not rejected (§2 N5). It is a `nuo-host` mechanism inside an existing
`Deny` decision; it does not change this RFC's frame, and bundling a kernel-
surface change into a policy reorganization would make both unreviewable.

### J — Keep `Tool::permission_submission` as the chain's entry predicate
Rejected. The tool would keep deciding whether policy applies (D21), so a tool
added tomorrow opts itself into the chain or out of it by writing a `match`. The
declaration (`hazard_level`, `accesses`, `scope_target`) stays on the tool; the
*decision* moves to `enforcement::evaluate`, which reads the posture and cannot
be influenced by the subject of the decision. `[INV-SEC-28]`.

### K — Inherit a resumed session's `Session` grants
Rejected in §5.7.2, and the rejection is worth restating as an alternative
because it is the one a reviewer is most likely to prefer. It trades one prompt
for authority that outlives every fact it was granted against, and the
"inherit grants but not refusals" refinement is strictly worse: it makes resume
a way to launder a refusal, which is the exact loop
[ADR-0127](../adr/0127-workspace-trust-review-obligation-request-lifecycle-and-consistent-refusal.md)
§5 exists to close.

### L — Sanitize only the terminal result and accept the stream and spool gaps
Rejected by measurement, not by principle. D23 counts three sinks and two call
sites; a design that nominates one covers the two nobody worried about and
leaves the stream, which is the one a user watches. The corrected count is not
"more call sites is better" — it is *two* sites, because the transcript and the
spool share one value. A number that was measured is the only kind that can be
asserted.

---

## 15. Questions and Definition of Done

### 15.1 Resolved questions

These were open in Revision 1 and are now decided in the body. They stay here
because the *reasoning* is the record; the normative text is §5.7 and §7.2.

1. **Should a resumed session inherit its session-scoped grants? — No.**
   Resolved in §5.7. `Session` is a thread *incarnation* (`SessionId { thread,
   incarnation }`), not a conversation and not a process. The deciding argument
   is not convenience but the same content-binding principle that makes
   `Changed` exist for assets: the grant was issued against a posture admitted
   before an unbounded wall-clock gap, during which the working tree may have
   moved. Inheriting would let the first act after `--resume` execute under
   authority granted for different bytes. Inheriting *only grants* and not
   *refusals* is worse, because it makes resume a way to launder a refusal.
   Cost of the decision: at most one `Ask` per previously granted subject, and
   only for that incarnation.
2. **`Themes` as a domain, or an exclusion? — A domain.** §7.2. It is the one
   project surface the build reads with no gate at all, and "which project input
   is trusted" should have one answer shape. The reviewer may still reverse it
   by moving the row to `EXCLUDED_SOURCES` with the reason "rendering only, no
   code execution, no prompt injection"; `[INV-SEC-18]` passes either way, which
   is the point of recording exclusions at all.

### 15.2 Open questions

1. **`AdditionalRoots` after a durable cross-workspace grant.** The new flow
   writes a ledger row rather than editing `.nuo/config.toml`. Should the
   ledger row *also* be materialized into config so a teammate cloning the repo
   gets the same roots? *Proposed:* no — a root admission is a property of one
   user's machine. `[workspace].additional_roots` stays hand-authored, and §5.7.4
   states the mapping so no worker has to re-derive it.
3. **`.nuo/agents/`.** `/init` scaffolds it and nothing reads it. Delete the
   scaffold, or keep it as a documented placeholder for a future agent-definition
   file? *Proposed:* whichever the product wants, decided in Phase 0 — but not
   left as a directory a user creates files in and the build ignores.
4. **`.nuo/commands` when the loader lands.** §7.2 records the exclusion and
   names the change that ends it. The reviewer should confirm the domain and the
   loader land together, rather than the domain landing alone and becoming a
   review row for content nothing can execute.
5. **Whether the ledger should expose a `list()` for a `/security` inspector.**
   `[ADR-0217](../adr/0217-context-projection-is-inspectable-and-prefix-drift-is-reported.md)`
   made the context plan inspectable and it paid for itself. The equivalent here
   would be a `/security` view of every grant, its scope, its fingerprint, and
   its epoch. *Proposed:* in scope for a follow-up, not for this RFC — the
   ledger is the artifact, and inspecting it is a separate surface.
6. **`Incarnation` allocation.** §5.7.2 needs a monotone per-thread counter. It
   can be derived (a durable counter on the thread row) or observed (a UUID per
   attach, compared for equality only). *Proposed:* a durable `u64` on the
   thread, because `[INV-SEC-27]`'s SQL needs an equality key rather than a
   total order, and a durable counter makes a ledger row's unreachability
   provable without comparing timestamps.

### 15.3 Definition of Done

The change is "industrial-grade" when, and only when, all of the following hold:

1. `docs/reference/security.md` describes the two phases, the `Verdict`
   algebra, the evaluation order, the domain table (with exclusions), and every
   `[INV-SEC-1x]` with its owning test — and every row of that table resolves.
2. `crates/nuo-security` exists with the §6.2 tree, is synchronous, and its
   manifest passes `[INV-SEC-12]`.
3. The `nuo-security` name appears in `docs/` only with a history marker,
   and appears nowhere in `crates/`.
4. Exactly one ledger table exists, exactly one path authority exists, the
   sanitizer has exactly the two sinks named in §8.5, and exactly one egress
   validator exists — each proven by a governance check with an exact count
   rather than "at least one".
5. The trust review surface's behaviour is unchanged: the five existing
   trust-gate suites (`nuo/src/shell/tests/trust_review.rs`,
   `shell/trust_review/tests.rs`, `shell/snapshot_tests/trust_review.rs`,
   `nuo-view/src/trust_gate/tests.rs`, and the pixel assertions) pass without a
   behavioural edit, and their row order is additionally asserted.
6. `cargo nextest run --profile unit --profile integration --profile e2e` is
   green, `cargo doc` is green, and `clippy` is green with the workspace's
   `deny` set.
7. ADR-0188 is superseded and ADR-0196 is amended; §4's tags are defined exactly
   once, in the ratifying ADR.
8. A user upgrading from `0.0.106` gets exactly one re-trust of their present
   project assets, sees one new `themes` row only if their workspace has theme
   files, and loses no non-security behaviour.
9. No doc comment names a project-surface reader the build does not have: the
   five `.nuo/commands` claims, `host.rs`'s "workspace overrides", and the
   `.nuo/agents` scaffold are each either implemented or recorded as an
   exclusion (D10, Phase 0 item 4).
10. `[INV-SEC-27]` is proven in both directions: a session grant and a session
    refusal are each unreadable from a second incarnation, and a workspace grant
    under the same flow is still readable (§13.4). A resume that silently
    re-prompts everything would fail the second half.
11. Every declared security capability is enforced or gone (§8.6):
    `Tool::scopes()`/`ToolScope`, `ProcessKillSpec`, `RiskProfile::from(HazardLevel)`,
    and `HazardLevel::ProcessLifecycle` are deleted; `path_bound()`'s default is
    inverted so a declared write gates the path; `PermissionRequest::hazard` is
    rendered or deleted. `declarations_are_enforced`,
    `no_wire_field_without_reader`, and `hazard_has_one_direction` pass.
12. `[INV-SEC-31]` holds structurally: the `GrantLedger` port has no
    state-shaped write, so a lost update is unrepresentable rather than merely
    unlikely, and no doc comment claims a lock that is not there.
