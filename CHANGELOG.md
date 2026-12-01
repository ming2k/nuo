# Changelog

All notable changes to this project are documented in this file.

The format loosely follows [Keep a Changelog](https://keepachangelog.com/), and
the project adheres to the federated SemVer model described in
[ADR-0004](docs/adr/0004-federated-cluster-semver-and-release-topology.md).

## [0.0.110] - 2026-12-01

### Changed

- **Scoped surface layers, unified modal barrier, reconciled leases, and
  zero-borrow inputs ([ADR-0294](docs/adr/0294-scoped-surface-layers-unified-modal-barrier-and-zero-borrow-inputs.md)).**
  Replaces the flat `overlay_stack` + `parked` map + `SurfaceLifecycle` queue
  with three structurally ordered layers (`scene_overlays < thread_overlays <
  app_overlays`), enforces four-way modal consistency (`[INV-MODAL-01]`) on
  keyboard routing as well as pointer/dim/focus, reconciles queue outbox holds
  and thread dialog refreshes declaratively from live layer visibility
  (`[INV-SURFACE-14]`), gives `InputInjection` and `HistorySearch` dedicated
  buffers that never borrow `ComposerState::input` (`[INV-INPUT-01]`), and
  passes authoritative modal viewport rects top-down (`[INV-SURFACE-16]`).
- **Build-mode-independent dev sandbox, state-directory residency, and
  first-class observability ([ADR-0295](docs/adr/0295-build-mode-independent-dev-sandbox-state-residency-and-observability.md)).**
  Unifies dev sandbox detection in unconditional first-line `nuo::dev_env::init()`
  (`cargo run`, `target/` builds including `--release`, debug builds, or
  `NUO_DEV=1`, with `NUO_NO_DEV` opt-out and `NUO_HOME` precedence), relocates
  dev sandboxes out of `target/nuo-dev` into the platform state directory
  (`<state>/nuo-dev/<checkout>-<sha256_8>`) so they survive `cargo clean` and
  isolate linked worktrees, retires runtime `cargo build` fallback, and surfaces
  a warning-toned `DEV` TabBar badge plus `Sandbox:` in `nuo status --diagnostic`.
- **Declarative provider retry profiles and per-error-kind budgeting.**
  Adds `RetryProfile` (`Standard`, `Conservative`, `Relay`) on provider specs
  and channels plus `QuotaExhausted` / non-retryable classification so
  anti-abuse-sensitive consumer OAuth channels cap `429 RateLimited` retries
  with a higher backoff floor while relay gateways handle upstream 5xx
  failovers cleanly.
- **netune `v0.1.3` → `v0.1.4`.** The Go HTTP/2 regular-header profile becomes
  provenance-exact: only the names the transport stamped keep Go's tail order
  (`content-length`, `accept-encoding`, `user-agent`), an application-set
  `user-agent`/`accept-encoding` stays an ordinary map entry, and the map order
  is Go's rotation of the insertion order rather than a Fisher-Yates shuffle.
  A differential oracle against a real Go runtime pins the wire, and the
  connection half (SETTINGS order, the 1 GiB `WINDOW_UPDATE`) matches it. The
  upgrade is additive for Nuo — `open_request` keeps its signature and the new
  explicit form is `open_request_stamped` — and it is the Antigravity stream
  profile, the one caller that pairs `h2` with `go-nethttp`, that this makes
  exact. `Cargo.lock` moves all eight `netune-*` packages to the same tag.
- **Help is two surfaces, one reference ([ADR-0293](docs/adr/0293-help-is-a-contextual-card-and-a-peer-reference-tab.md)).**
  `F1` remains the contextual, state-gated card; its `→` opens the sovereign
  `Help` reference tab, a singleton peer of Settings/Dashboard with a total,
  filterable catalog of every declared chord, scene/dialog verb, precondition
  reason, and slash spelling. The reference is keyboard-selectable
  (`↑↓`/Page/Home/End), `Enter` expands the selected row's detail, `/` filters,
  and `Tab` cycles facets. The in-modal `Now`/`All` toggle, `HelpSetAll`, and
  `ContentModalSpec::HELP_ALL` are retired.
- **One declared chord, one name per surface, one slash catalog
  ([ADR-0291](docs/adr/0291-retire-the-shadow-key-table-and-declare-every-executable-chord-once.md),
  [ADR-0292](docs/adr/0292-one-name-per-surface-and-one-slash-catalog.md)).**
  The hard-bound shadow key table is deleted; `Alt-1..9`, `Alt-[`, and `Alt-]`
  are declared bindings, and a remap now retires the old chord. `Alt-t` is
  `New Thread` (the tab is only its container), destination labels project from
  their own surface, and slash spellings live in one provenance-carrying
  catalog. Dead composer spellings (`/send`, `/steer`, and the retired
  registry-only aliases) are no longer advertised; `/focus`, `/history`,
  `/queue`, `/queue block`, `/queue clear`, `/permissions clear`, and `/redraw`
  are real client routes. Ignored or retired `[keybindings]` entries
  (`new_tab`, a single-chord `switch_tab`, an invalid chord) now raise a
  startup notice instead of only a log line.
- **The Antigravity identity stamp is re-extracted from the shipped `agy`
  1.5.20 bundle (2026-12-01, static bundle extraction; no live MITM capture of
  this lineage).** `ANTIGRAVITY_VERSION` / `ANTIGRAVITY_BUILD_NUMBER` move to
  `1.5.20` / `1031873201` (google3 build id `file:/google_src/files/1031873201`;
  binary 281,662,176 bytes), and the shared `ANTIGRAVITY_USER_AGENT` becomes
  `antigravity/cli/1.5.20 (aidev_client; os_type=linux; arch=amd64;
  cl=1031873201; auth_method=consumer)` — single source of truth in
  `nuo-protocol`, mirrored by the provider spec, the freeze test, and
  `docs/reference/openapi/antigravity.yml`. Static disassembly of 1.5.20's
  `codeassistclient.userAgent` (pclntab-located) confirms the UA assembly is
  shape-identical to 1.5.12, and that the new optional detail tokens
  (`purpose=`, `proxy_client=`, `host_path=`, `datacollection_opt_in=false`)
  and the `hub` three-segment variant are never set on the default consumer
  path — the emulated header is unchanged. OAuth client pairs, secrets,
  scopes, endpoints, and the `/v1internal:*` verb table are byte-identical in
  1.5.20. The 2026-11-19 1.5.12 live capture remains the authoritative
  transport observation.

## [0.0.109] - 2026-11-30

### Added

- **A cold start restores the desk it left: an entry-scoped `Bench` of open
  thread tabs ([ADR-0282](docs/adr/0282-entry-scoped-bench-continuity-and-resume-by-default.md),
  `[INV-CONT-01]`–`[INV-CONT-07]`).** Bare `nuo` no longer drops the user onto a
  blank thread after a terminal close, SSH drop, crash, or upgrade. The launch
  context decides *which* desk (`EntryKey`: `remote:` by endpoint, `role:` for
  the workspace-free presets, `project:` by normalized project root) and the
  persisted `Bench` (`$XDG_STATE_HOME/nuo/benches/<entry>.json`, four fields)
  decides *what* to re-mount. Nomenclature is strict: `Workspace` stays the
  server's permission boundary and is never a viewport bucket. A second window
  in the same project opens clean instead of cloning the primary's tabs (an
  OS-reclaimed advisory lease, `[INV-CONT-04]`), the focused tab subscribes first
  and the rest hydrate lazily, and a restored tab the server reports gone is
  retired from the bench. `--new` / `-n` opens a blank thread explicitly.
  Restoration is **read-only attach**: a server that survived keeps running its
  round, and a server that restarted leaves the existing `RetryPoint` and draft
  for an explicit `/retry`.
- **`nuo update`: a self-updating client in three decoupled phases
  ([ADR-0284](docs/adr/0284-self-updating-client-three-phase-upgrade-and-package-manager-boundary.md),
  `[INV-UPD-01]`–`[INV-UPD-07]`).** `nuo update` / `--check` / `nuo update
  <version>` stage a release asset over `netune` (no `curl`, no shell), verify
  its SHA-256 against a release manifest (fail-closed, no unsigned path), swap it
  atomically beside the target, and only then consider activation. A busy server
  is never interrupted: activation happens only for a provably idle local
  server, otherwise the new image takes effect on `/restart` or the next launch.
  A copy owned by Homebrew, Cargo, Nix, WinGet/Scoop, an OS package manager, or
  a `target/` dev build is refused with that manager's own command instead of
  being overwritten. One advisory lock serializes concurrent updaters, and a
  24-hour, opt-outable, off-the-critical-path release check can only *mention*
  that a release exists.
- **`/restart` and `/update` in the TUI, and a one-shot `Handoff` ticket
  ([ADR-0283](docs/adr/0283-protocol-compatibility-window-soft-image-drift-and-in-place-handoff-restart.md),
  `[INV-HANDOFF-01]`–`[INV-HANDOFF-06]`).** `/restart` flushes the desk and
  drafts, restores the terminal, then replaces the process image in place on
  Unix (`exec` — same PID, same tty, same tmux pane) with a private ticket that
  restores *this* window exactly and replays only its launch-context flags.
  Activation is always user-triggered; the client never silently restarts while
  the user is typing or reviewing a permission prompt.

- **A gated, deterministic scene gallery covering every reachable surface
  ([ADR-0285](docs/adr/0285-gated-deterministic-scene-gallery-and-coverage-ledger.md),
  `[INV-TUI-PREVIEW-03]`, `[INV-TUI-PREVIEW-04]`).** The production-path gallery
  grows from 8 to 26 scenes across six domains — the transcript (running, focus &
  browse, and the trust-review body), diff, dashboard, all five settings
  categories, the overlay family (permission sheet, question modal, stdin
  injection, `ask_user`, thread picker, follow-up queue, context plan, Tools, MCP,
  Skills, Permissions, port share, armed/copy toasts) and both telemetry surfaces
  (Thread Stats, Session Trace). The catalog is now a `SceneDef` registry whose
  module is compiled by both the Cargo example and the new
  `tests/integration/presentation` gate, so the interactive workbench and the
  snapshot baseline cannot drift; rendering is deterministic (`FIXED_ELAPSED`
  round start, fixed spinner phase, a `TZ=UTC` nextest setup script), and the
  asserted artifact pairs the text grid with a style fingerprint and a
  background map so a palette regression is a reviewable diff. A coverage-ledger
  test fails when a production `pub fn draw_*` entry point is neither galleried
  nor named in `NOT_GALLERIED` with a reason, and fails again when that list
  goes stale.

### Changed

- **A dialog blocks only what it is about, and lives as long as its subject
  ([ADR-0288](docs/adr/0288-a-surface-blocks-only-what-it-is-about.md),
  `[INV-SURFACE-11]`, `[INV-SURFACE-12]`).** Dialogs are scoped by subject:
  *app* dialogs (palette, threads picker, models, connections, usage, quotas,
  help, notices, provider sheets) block and dim the whole frame and stay open
  across tab switches; *thread* dialogs (tools, MCP, skills, permissions, thread
  stats, session trace, context plan, queue, session tree) block and dim only
  their tab's body, so the tab strip stays live and at full contrast above them.
  Leaving a tab now parks its thread dialogs exactly as they were and brings
  them back when you return — each tab can have its own dialog open — while the
  queue editor releases its outbox pause while hidden and re-takes it on return,
  and a restored dialog re-fetches its data for its own thread. Thread dialogs
  are no longer offered over a Dashboard or Settings tab, and every modal panel
  lays out beneath the tab strip, so no panel can cover it on a short terminal.
- **Same-protocol image drift is a soft signal, not a refusal
  ([ADR-0283](docs/adr/0283-protocol-compatibility-window-soft-image-drift-and-in-place-handoff-restart.md)).**
  `versions_compatible -> bool` is replaced by a three-valued
  `ServerCompatibility` (`Current` / `SoftDrift { RebuiltImage | VersionSkew }` /
  `ProtocolIncompatible`). A server that speaks this client's wire protocol is
  connectable even when its executable is one build older, so installing a
  release no longer refuses every new terminal opened while another one has a
  round in flight. Idle-gated server replacement now covers version skew as well
  as a local rebuild, and only a genuine protocol break is fatal. The retired
  `local_pair_compatible` helper and the `is_dev_drift` predicate are deleted
  rather than kept as compatibility shims.
- **The security topology census is re-blessed after the `[INV-SEC-28]` gate
  reached parity in `early_tool_eligible`.** The census row for the
  `declares_path ||` union moves 1 → 2: the speculative-start pre-check now
  applies the same union as `execute_tool`, which is precisely the "one rule,
  not an opt-in" shape the invariant states. `security-census.txt` is the diff a
  reviewer should read here.

### Removed

- **`/trust` and `/untrust`, and with them the last exception to the composer's
  scope ladder ([ADR-0290](docs/adr/0290-project-trust-is-a-thread-scoped-manager-not-a-setting.md),
  `[INV-TRUST-23]`).** ADR-0289 emptied the project rung but kept these two
  because the capability had no other surface; this closes that gap first and
  then deletes the spellings:
  - **Workspace Trust** is a session-scoped dialog (palette → Workspace Trust,
    no chord), rendering the domain roster from the snapshot the client already
    holds — no query on open. `g` grants the selected domain for its current
    content, `d` refuses it, `r` revokes every grant. The *review* scene keeps
    its own, different contract: it is an interrupt, it settles its whole
    candidate set, and it cannot be dismissed.
  - Two typed requests replace the command grammar:
    `AgentRequest::SetWorkspaceTrust { domain, decision }` (exactly one domain,
    nothing else) and `AgentRequest::RevokeWorkspaceTrust`. `TrustWorkspace`
    keeps its review meaning — granting from a manager must **not** refuse a
    pending domain the operator never opened, so the difference is a named
    `TrustMode` parameter on the server rather than an inference from the
    payload. `PROTOCOL_VERSION` 40.
  - One reload path for grant, refuse and revoke (`reload_after_trust`):
    snapshot, agent posture, config merge, additional roots, project
    rules/instructions, hooks, harness state, async MCP/skills. This replaced
    the driver's inline tail *and* the slash handler's `reload_trusted_assets`,
    which is why ~300 lines of `/trust` grammar could go without losing a step:
    `TrustRoute`, `trust_route`, `parse_trust_domain` and the command handlers
    are deleted with the built-ins.
- **`/context` was a key that did nothing, and a gate now says so.** Its
  `OpenContextPlan` arm lived in the telemetry handler while `classify_action`
  routed it to the navigation family, so the documented reading opened no
  panel. Found by `every_surface_opening_action_opens_its_surface`, a new table
  gate that drives every surface-opening action through the real dispatch —
  after the same wrong-family bug bit `OpenThreadById` and twice more in this
  work, all with every neighbouring unit test passing.

- **The composer now serves the thread's scope ladder, not the client's chrome
  ([ADR-0287](docs/adr/0287-the-composer-serves-the-threads-scope-ladder.md),
  `[INV-CMD-14]` revised).** ADR-0286 asked "is the current thread the subject?",
  which condemned `/new` and `/exit`; it left nine spellings that address
  something *above* the thread — and three of them were redirects. The composer
  now reaches exactly three rungs: the thread (`/compact`, `/context`, `/stats`,
  `/trace`, `/diff`, `/undo`, `/export`, `/search`, `/retry`, `/fork`, `/tree`,
  `/models`, `/language`, `/threads`), its session (`/tools`, `/permissions`,
  `/auto-approve`, `/confinement`, `/jobs`), and its project (`/skills`, `/mcp`,
  `/trust`, `/untrust`, `/init`). Nine spellings left, each naming the gesture
  that replaced it:
  - `/dashboard` → `Alt-0`; `/settings`, `/config` → `Alt-,`; `/close` → `Alt-w`
    (tab kinds and the viewport, not the thread).
  - `/notices`, `/logs` → `Alt-o`; `/help` → `F1`/`Alt-h` (the client's own log
    and keymap).
  - `/port`, `/ports`, `/share` → the palette. This also makes ADR-0045
    `[INV-CMD-02]` true for the first time: host networking had been a slash
    command the whole time.
  - `/usage` → the palette (the thread's own accounting is `/stats`); `/quota`,
    `/quotas` → the palette; `/connections` → the palette or `a` in the model
    picker (credentials are host-wide; `/models` stays because the model pin is
    per thread, ADR-0277).
  - Four of those were `record_surface_only` **redirects** in the dispatcher —
    `/usage` answered "open the terminal app and run `/usage` there". They are
    deleted from `define_builtin_commands!` too, so a non-TUI client is no longer
    told to try elsewhere by a command that does nothing.
  - Presentation follows: five `CommandSpec::slash` hints, the model picker's
    "Add a connection via /connections" empty state, and the two "No provider
    configured" messages (now client-neutral) stopped advertising the spellings.
- **Thread lifecycle left the composer's slash vocabulary
  ([ADR-0286](docs/adr/0286-a-composer-spelling-names-an-operation-on-the-current-thread.md),
  `[INV-CMD-14]`).** A `/`-name now has to name an operation whose *subject* is
  the current thread, so three spelling *families* are gone and one chord is new:
  - `/new` and `/thread` — creating a thread has no subject (it mints one).
    `Alt-t` (or the palette) was always the real trigger; the spelling carried an
    opening prompt only the TUI could implement, and its empty-thread path was a
    *third* mechanism (`session.reset()` in place) that the server cannot express
    as the composition's declared steps. `thread.start_fresh` is now performed by
    one path: `Subscribe(New)` plus a client-side recycle of the empty thread.
  - `/exit` — its payload was `AgentResponse::Exit`, an instruction to the front
    end, while the manifest declared it as `thread.end`. `Ctrl-c` quits;
    `Ctrl-Shift-p` → Kill Thread ends the thread. The `thread.end_foreground`
    composition and `BuiltinCmd::Exit` are deleted, and the stale claim in
    `AgentRequest::EndThread`'s doc (that `/exit` sends it) is corrected.
  - `/resume`, `/session`, `/sessions` — aliases of `/threads` whose *set* was
    split across layers: `/sessions` was answered locally, `/resume` and
    `/session` went over the wire, and `/session` also carried a second grammar
    (`open|resume|list|new|fork|status`) implemented by a translation table.
    `/threads` is the one spelling, its `<id>` argument now actually travels
    (id or unambiguous prefix, shared with the picker's Enter), and the picker
    gained the chord it never had (`Alt-s`).
  - Refusal is a first-class outcome, not an unknown command: nothing is
    dispatched, the whole draft is handed back (`[INV-CMD-12]`), and the notice
    names the gesture that replaced the spelling. `UnknownCommand` and
    `ClientNotice::RetiredSlash` are distinct because "we removed this" and "you
    mistyped this" are different sentences.
  - `/clear` and `/reset` were already retired as commands, but their steering
    lived in the trigger-word suggestion table, which can only target a command —
    so it pointed at `/new`. They moved to the refusal table, which can name a
    gesture.
- **`InputAction::Quit` and the arm that handled it.** With `/exit` gone the
  variant had no producer left (a quit key resolves to `InputAction::CtrlC`),
  and ADR-0179 `[INV-PROV-07]` does not keep a variant nothing produces.
- **Eleven phantom palette hints and the fourth copy of the vocabulary they
  formed.** `keymap::CommandSpec::slash` advertised `/kill`, `/send`, `/steer`,
  `/history`, `/focus`, `/interrupt`, `/queue`, `/queue block`, `/queue clear`,
  `/redraw` and the retired `/session`; none is a command. The field is
  presentation, which is why nothing failed when it lied — a gate now checks
  every hint against the client routes and the dispatcher's vocabulary.
- **`crates/nuo-server/src/handlers/handlers_slash/session_route.rs`** (the
  legacy `/session` grammar), `commands::exit`, `commands::new_session`,
  `start_fresh_session`, and `handle_send_slash`'s two client-side lifecycle
  special cases: all unreachable once the spellings went, so all deleted.

### Fixed

- **An agent's request belongs to the thread that raised it
  ([ADR-0288](docs/adr/0288-a-surface-blocks-only-what-it-is-about.md),
  `[INV-ASK-01]`).** A background thread's permission prompt, question or stdin
  request no longer takes over the composer of the tab you are reading; it waits
  in its own tab, which shows `Attention`. Rejecting a permission now settles
  only that thread's batch — it used to reject every thread's pending tool calls
  and answered the rejected request twice. A half-answered question keeps its
  picks when you switch away and back.
- **Text typed into a stdin prompt is never saved as the thread's draft
  (`[INV-ASK-02]`).** While the input-injection sheet borrowed the composer, the
  one-second draft autosave persisted the typed stdin — a `sudo` or SSH password
  included — to the draft ledger on disk.
- **ADR-0259 said "6 canonical scenes" where its own decision section and the
  example listed 8.** Corrected, and the ADR now points at ADR-0285 for the
  current catalog.

## [0.0.108] - 2026-11-30

### Added

- **A local `netune` checkout is co-developed in a linked `dev` worktree, never
  in the canonical lock ([ADR-0281](docs/adr/0281-local-sibling-repositories-are-co-developed-in-a-linked-worktree.md),
  `[INV-WS-02]`).** The override ships as a committed template
  (`.cargo/local-siblings.toml`) that a `git worktree`-based `dev` checkout copies
  to the git-ignored `.cargo/config.toml`; `.githooks/pre-commit` refuses a
  locally patched `Cargo.lock` and a release-shaped version bump while a
  `[patch]` table is active, and `[INV-WS-01]` now names that one legitimate
  local mode instead of failing the integration tier inside it. `[INV-WS-02]`
  keeps the template's patch table equal to `[workspace.dependencies]`'s
  Git-sourced entries, so a dev build cannot mix a local `netune` with a tagged
  `netune-http2`. Operating procedure:
  [docs/dev/netune-local-development.md](docs/dev/netune-local-development.md).

### Changed

- **netune v0.1.3 alignment: a peer HTTP/2 stream reset is a retryable failure,
  not a terminal protocol error.** `netune` and `netune-trace` move from `v0.1.2`
  to `v0.1.3` (the pin and its commentary in `[workspace.dependencies]`), so
  `RST_STREAM` after a head arrives as `NetError::StreamReset { stream_id, code,
  before_head }` — class `reset`, `NET-E-HTTP2-STREAM-RESET`, retryable except
  `HTTP_1_1_REQUIRED` — instead of terminal `NetError::Protocol`, and it is never
  replayed by the transport. Nuo needed no call-site change: attempt
  classification reads `NetError::is_retryable()` and the diagnostic code rather
  than matching the enum, so a mid-generation reset now reaches the provider
  retry path that already handles a transient stream failure. A `PROTOCOL_ERROR`
  reset also drains that `H2ClientSession` — in-flight siblings complete and the
  next attempt dials fresh — so one poisoned connection no longer reselects
  itself from the pool. HTTP/2 diagnostics now agree with the error they return
  (GOAWAY and `REFUSED_STREAM` refusals record `NET-E-HTTP2-REFUSED` as
  retryable, only locally detected codec violations stay
  `NET-E-HTTP2-PROTOCOL`/terminal), and HTTP/2 and HTTP/3 heads drop the
  connection-specific fields (`connection` and everything it nominates,
  `keep-alive`, `proxy-connection`, `transfer-encoding`, `upgrade`, `te` other
  than `trailers`) that a peer was entitled to reset; non-UTF-8 header values are
  carried lossily instead of as an empty string. Verified against the tag:
  `cargo check --workspace --all-targets`, the `nuo-provider`, `nuo-tool-web`,
  `nuo-provider-catalog`, and `nuo-engine` unit tiers (689 tests), and the
  governance invariants `[INV-WS-01]` / `[INV-WS-02]`.

- **Concurrent children are admission-controlled; a declared limit now has an
  enforcer ([ADR-0280](docs/adr/0280-concurrent-children-are-admission-controlled.md)).**
  - **`ExecutionPolicy::max_children_budget` → `max_concurrent_children`.** The
    field declared `16` (root) / `32` (developer) since it was introduced and was
    read by **nothing** — no counter, no comparison, no refusal. A tree-wide search
    found it only in its definition, its three constructors, and a `> 0` predicate.
    The old doc said "concurrently **or in total**", which specifies neither limit;
    the rename states the unit the enforcer actually implements.
  - **The subagent tool now holds a `tokio::sync::Semaphore`** sized from the
    policy at `bind_execution_policy` (the single place the policy enters the
    tool), so the number declared and the number enforced cannot drift. A dispatch
    acquires a permit before building a child and releases it on settle.
  - **Contention waits, it does not fail.** A model that fans out eight
    `spawn_agent` calls in one batch has no in-turn way to act on a "too many
    children" error; a permit queue simply runs them `n` at a time and returns
    every result. Acquire is cancellation-safe (an interrupted turn drops the
    pending future).
  - **Admission is an RAII guard**, not a paired release call: normal completion,
    an error arm, a cancelled child, and a dropped future all release exactly
    once. A `background: true` dispatch moves its permit **into the detached
    task**, so background work cannot escape the bound.
  - **`spawn_agent` still declares `ToolAccesses::none()`** and that stays
    correct: independent research children genuinely do not conflict, and the
    batch scheduler arbitrates *file* access, not policy limits. The scheduler was
    structurally incapable of bounding fan-out; the tool that owns the resource
    now does.
  - Proven by `concurrent_subagents_never_exceed_the_admission_budget`: four
    dispatches under a budget of two peak at two and all four complete. Removing
    the gate makes the same test observe **four**, which is the unbounded fan-out
    this closes.

- **Reasoning depth defaults are a framework rule, not a per-model literal
  ([ADR-0279](docs/adr/0279-reasoning-depth-default-is-a-framework-rule-not-a-baseline-literal.md)).**
  - **`Model::default_effort` is deleted.** A compiled capability record declares
    *what a model can do* — it now carries the accepted effort **ladder** and no
    opinion about depth. 158 hand-written `default_effort` literals across 20
    baseline tables (111 `High`, 24 `Medium`, 19 `Low`, with no rule behind the
    split) are removed.
  - **Depth preference has exactly three sources, in order**: the user's stored
    choice, a trusted **live catalog** declaration
    (`DiscoveredModel::default_effort`, persisted via
    `FittedModelInfo::default_effort` and exposed as the separate
    `model::resolve_default_effort` lookup), then
    `Effort::DEFAULT_WHEN_UNSPECIFIED` (`Medium`).
  - **Two clamps, opposite directions.** `Effort::clamp_to` (**down**) remains the
    user-choice clamp — a request never sends more than it asked for.
    `Effort::clamp_up_to` (**up**) is new and resolves *defaults*: a default may
    over-deliver depth and may never under-deliver it. `channel_default` now uses
    the upward clamp, so a gapped ladder (`LOW_HIGH_MAX`, no `medium`) resolves
    the midpoint to `high` instead of silently degrading to `low`.
  - **Fixed: DeepSeek Flash ran two rungs shallower than its own vendor
    contract.** The baseline asserted `default_effort: Low` (with a test
    demanding it "must default to Low rather than Medium"), contradicting
    `docs/reference/openapi/deepseek.yml` (`default_effort: high`). A shallower
    plan decomposes a task into more probe steps, and a stateless surface replays
    the whole conversation per step, so the "cost optimisation" inverted itself:
    more rounds, more tokens, worse answers. The same fix applies to the four
    CommandCode DeepSeek lanes and one CodeBuddy-CN model.
  - **The catalog parser now reads both advertised shapes** — Moonshot's
    `think_efforts.default_effort` and OpenRouter's `reasoning.default_effort` —
    so a provider's stated default is honored instead of dropped.

### Fixed

- **A confined read outside the workspace could hold a round open forever, with
  the activity bar frozen on `● exploring`.** `EarlyTools` starts a read-only
  call while the provider stream is still open, and it deliberately drops its
  event channel — safe only while nothing it starts can need a human. But the
  confined cross-workspace gate (`check_or_prompt_model_path_boundary`) parks on
  the operator, and it is reached from *inside* that call: `Read`, `FindFiles`
  and `SearchText` all leave `scope_target` at its `Unspecified` default, so
  `early_tool_eligible` admitted a call whose target lies outside every admitted
  root. The `PermissionRequest` went to the dropped receiver, the tool parked on
  a decision nobody was shown, and `EarlyTools::finish` awaited it without any
  bound — the round only ended when the user interrupted. Three layers close it,
  each of which is also the right shape on its own:
  - **Eligibility excludes exactly the calls that gate would park.** One new
    helper (`unadmitted_path_argument`) is the single statement of "which call
    parks a human"; the boundary gate and eligibility both read it, so the
    speculative path can never start what the visible path would have to ask
    about. Such a call dispatches normally, where the prompt is shown.
  - **`EarlyTools::finish` is bounded and cancellation-aware**
    (`EARLY_TOOL_DRAIN_GRACE`). The recovered map is an optimisation — a call
    with no entry is re-executed on the visible path, and only side-effect-free
    tools are ever eligible — so abandoning a call that has not settled costs a
    repeated read, never a lost effect.
  - **A park is now owned by its waiter.** `HumanRequestBroker::park` returns a
    `ParkedHuman` guard, not a bare oneshot: awaiting it is unchanged, but
    dropping it *unsettled* withdraws the request (counted as `cancelled`, never
    as a human reply). Being bounded only helped if abandoning was also clean —
    a dropped future cannot run cleanup, so every drop path (an interrupted
    dispatch, this abandoned speculative call, a panicking task) used to leave a
    request parked whose receiver was gone: `/metrics` showed debt nobody could
    settle, and a late reply "settled" a request no one was waiting on.
- **The eligibility decision is not repeated per argument delta.** `maybe_start`
  runs once per tool-call stream fragment, and deciding eligibility resolves the
  target on the filesystem; a call that can never start (a refused path) would
  have re-walked the filesystem on every fragment of its own argument stream.
  Refusals are now memoized per call id — they are final within an attempt,
  because nothing they read (tool surface, checkpoint/guard masks) changes
  mid-stream. This is the reviewer's own fix, not a drive-by: adding the
  confinement check introduced the walk.
- Proven by three tests that each fail on their own revert:
  `a_confined_read_outside_the_workspace_prompts_instead_of_hanging_the_round`
  (prompt reaches the real channel once, grant runs the tool, round completes),
  `a_speculative_read_that_never_settles_does_not_hold_the_round` (a read that
  hangs forever is abandoned after the grace and re-executed, history keeps its
  result), and `an_abandoned_dispatch_withdraws_its_parked_permission` (an
  abandoned waiter leaves `parked_count() == 0` and a late reply cannot settle
  it), plus the broker's own
  `dropping_an_unsettled_park_withdraws_the_request` /
  `dropping_a_settled_park_changes_nothing` pair for the ownership rule.

- **A closed tool schema rejected a good call by rewriting its arguments
  first.** Two defects in argument preparation, both of which destroyed the
  information the model needed to correct itself:
  - `additionalProperties: false` no longer prunes unknown keys. Pruning dropped
    a misspelled optional flag silently and erased the wrong name (`new_str`
    instead of `new_string`) from both the validation error and the `Received:`
    echo, so a call ran without the argument the model believed it had passed.
    Unknown keys are left intact and rejected with an actionable error, and the
    message names up to `MAX_ALLOWED_HINTS` accepted properties.
  - A `null` survives preparation whenever the schema admits it — a `type` array
    containing `"null"`, `const: null`, an `enum` with a null variant, an
    `anyOf`/`oneOf` branch, or a referenced definition reached through `$ref`
    (`allows_null` now resolves references and is depth-bounded). Only an
    optional property whose schema cannot accept `null` is dropped as an omitted
    argument; a *required* nullable field no longer loses its value. A wrong
    required-field name reports both the received key and the expected one, and
    a single string in the echo is truncated to `MAX_ECHO_STRING_BYTES` so a
    long `old_string` cannot crowd the later keys (the misspelled parameter
    that matters) out of `Received:`.

- **`COMMON_LADDER` / `COMMON` were two byte-identical "single sources of truth"
  ([ADR-0279](docs/adr/0279-reasoning-depth-default-is-a-framework-rule-not-a-baseline-literal.md)).**
  `nuo_protocol::effort::COMMON_LADDER` and
  `nuo_provider::effort_ladders::COMMON` both declared `low`/`medium`/`high` and
  both claimed to be *the* generic fallback. A duplicate constant is not a style
  problem: the day one gained a rung and the other did not, two providers would
  answer "what does an unknown model accept?" differently with no compiler
  complaint — and a *default* clamped onto the two readings would differ too.
  - **The provider copy is deleted.** The generic subset lives with the vocabulary
    that defines its rungs; `effort_ladders` now holds only *concrete family*
    ladders, which is what its own module doc already said it was for. The nine
    specs that used `effort_ladders::COMMON` (Grok, MiniMax, Qwen on the
    OpenCode-Go relay; MiniMax on CodeBuddy-CN) import
    `nuo_protocol::COMMON_LADDER` directly.
  - **`common_ladder_is_the_single_conservative_subset` pins the content as
    properties**, not just as a literal: the neutral default must be representable
    on it, and the unverified deep tiers (`xhigh`/`max`) must stay absent.

- **`context_gate`'s module doc claimed the projection gate was never installed.**
  It is installed on both paths (`agent_setup::install_projection_gate`, and
  `bootstrap.rs` for every spawned child), so the paragraph now records the
  history as history and names the two call sites a reader should verify.

## [0.0.107] - 2026-11-29

### Added

- **Security topology census: a policy that is declared but not wired is now a
  counted defect ([ADR-0274](docs/adr/0274-security-is-two-phases-and-one-census.md),
  [RFC-0007](docs/rfc/0007-admission-and-enforcement-one-security-model.md)
  `[INV-SEC-32]`).**
  The failure mode this closes is not a missing feature: `SecretScrubMiddleware`
  implements redaction and is called by nothing, `AgentEnvelope::enforce`
  documents itself as the single source of zero-trust admission and is called
  only by tests, and `Tool::path_bound`'s doc comment claimed an architecture
  test that did not exist. All three are present, idiomatic, and green — a diff
  cannot show them, so a count must.
  - **One committed census, drifted in neither direction.**
    `crates/nuo-test-support/src/dev/security_topology.rs` derives fifteen counts
    from the tree; `security-census.txt` records them; the gate fails when
    current and committed disagree, in *either* direction, row by row. A fix
    cannot land silently and a regression cannot either — the number's movement
    is a reviewable diff. An inner-loop copy runs from `nuo-test-support` alone
    so the gate works while `nuo-server` is mid-edit.
  - **A row is enforced or it is debt.** An `at_target` row pins a number that is
    already correct; a `debt` row records outstanding work and carries the count
    the rule requires, so the distance to done is always on the page. A debt row
    that reaches its target must graduate, which the gate enforces by refusing an
    incoherent row.
  - **Writing the census found three defects the RFC's own review missed**
    (`[INV-SEC-33..35]`), including one live security bug: an `--unconfined`
    session short-circuited *before* the canonical pass, so turning confinement
    off also disabled the symlink check.

### Changed

- **The policy crate is `nuo-security`, split into the two phases it actually
  has ([RFC-0007](docs/rfc/0007-admission-and-enforcement-one-security-model.md),
  [ADR-0274](docs/adr/0274-security-is-two-phases-and-one-census.md)).**
  `nuo-guardrails` is renamed and re-rooted. The old name described a grab bag;
  the crate has exactly two jobs and now says so.
  - **`admission/`** — may this content enter? A `GrantLedger` **port** with
    three single-statement verbs (`record`, `revoke`, `status`) and no way to
    express a read-modify-write; the SQL lives in `nuo-persistence` and the
    adapter at the composition seam, so the policy crate still links no storage
    (`[INV-GUARD-01]`).
  - **`enforcement/`** — may this act happen? The eight gates (`bash`, `command`,
    `flow`, `guard`, `interaction`, `scoped_tools`, `shell`, `trajectory`) moved
    under one module whose doc states what each decides.
  - **The authority seam stays at the root**: `permission_store` and
    `permission_policy`, because "who is asked" and "what decides" are different
    questions and flattening them is how the two trust stores happened.
  - **Every reference follows**: 33 files by rename, 6 by module path. The two
    historical ADRs that record the *old* name are deliberately left untouched —
    rewriting history to hide a rename is the one thing an ADR set must not do.

- **The inter-agent boundary admits what crosses it, and no handler rewrites
  project configuration ([ADR-0274](docs/adr/0274-security-is-two-phases-and-one-census.md)
  `[INV-SEC-19]`, `[INV-SEC-10]`, `[INV-ACP-02]`).**
  The last two census rows, both of the same shape: a complete mechanism with no
  production caller.
  - **`AgentRouter::route` now applies a boundary policy.** `AgentEnvelope::enforce`
    documented itself as "the single source of truth for the zero-trust admission
    decision" and was called only by tests, so the shipped build accepted unsigned
    inter-agent envelopes at exactly the boundary ADR-0002 says must reject them.
    `add_remote_gateway` takes a **required** `BoundaryEnforcement`:
    `crossing(verifier, signer)` signs what this side sends and verifies it under
    `Strict` with a 5-minute skew bound; `in_process()` is the named exemption for
    a same-process hand-off. A refusal is `ProtocolError::AdmissionRejected` and
    nothing reaches the transport.
  - **`Agent::persist_cross_workspace_root` no longer calls
    `Config::add_project_additional_root`.** A tool-call handler was rewriting
    `<workspace>/.nuo/config.toml` and then attesting `ExWorkspace` over the
    content it had just mutated — a handler authoring project configuration, the
    phase inversion RFC-0007 §5.1 forbids, with a non-atomic write and an
    attestation that described its own edit. The grant is now the session's
    admitted set plus a durable trust decision; the config writer is deleted and
    the reader stays, because a durable width is authored by the user.
  - **The security topology census is at 22 enforced rows and zero debt.**

- **The tool contract stops expressing authority ([ADR-0274](docs/adr/0274-security-is-two-phases-and-one-census.md)
  `[INV-SEC-24]`, `[INV-SEC-28]`, `[INV-SEC-29]`, `[INV-SEC-30]`).**
  Four declarations on `Tool` each answered a question that belongs to the policy
  layer. All four were present, idiomatic, and green.
  - **`path_bound()` is derived, not opted into.** It defaulted to `false`, so a
    tool that declared `accesses()` and forgot the flag had **no path gate at
    all** — while its doc comment claimed an architecture test that did not exist.
    The default now reads the declaration the tool already had to make, and the
    engine gate unions it with any override. Forgetting leaves the gate **on**.
    Five fs-tool overrides deleted; a regression test drives a tool with no
    override through the gate and asserts the refusal.
  - **A tool can no longer exempt itself from the permission chain.**
    `permission_submission` began with `if !hazard.requires_permission() { return
    None }`, and the broker's fast path keyed off that `None` — the authority
    model deciding its own applicability. The declaration always arrives now;
    `BrokerPolicy` decides. `HazardLevel::requires_permission` deleted.
  - **`ProcessKillSpec` deleted.** Four fields describing how to reap a child,
    consumed by nothing, with one fabricated production construction.
    Cancellation goes through `ToolContext`'s cancellation token. `HazardTier`
    (zero consumers) went with it.
  - **`PermissionRequest::hazard` is rendered.** It was populated on every prompt
    and read by no surface, so a read-only prompt and an arbitrary-execution
    prompt looked identical. The overlay now shows the hazard label, graded by
    severity.
  - **`RiskProfile::from(HazardLevel)` deleted** — the lossy inverse with zero
    call sites; hazard mapping is now one direction with one definition.

- **The permission chain is synchronous, and output sanitization finally has
  call sites ([ADR-0274](docs/adr/0274-security-is-two-phases-and-one-census.md)
  `[INV-SEC-12]`, `[INV-SEC-15]`).**
  Two declared policies were not wired. `SecretScrubMiddleware` implemented
  redaction and was invoked by nothing; the policy chain was `async` all the way
  down because two gates performed I/O mid-decision.
  - **Deciding is not I/O.** `PermissionPolicy::evaluate` and
    `PermissionChain::evaluate` are plain `fn`s. The hook verdict and the tool
    preview are resolved by `Agent::resolve_policy_facts` before the chain and
    ride `PolicyContext`, so the decision can no longer be suspended between the
    denial check and the grant check — and a hard denial stops depending on
    nothing having mutated the store in between.
  - **`nuo-guardrails` lost `async-trait` and its `time` feature.** A gate that
    wants to `.await` now cannot compile there, which makes the invariant a
    manifest fact instead of a review convention.
  - **`ToolMiddleware` is deleted** with both its impls. The redaction policy
    moved to `nuo_guardrails::flow`, and it is called at exactly two sinks: once
    on the `ToolOutput` value that the transcript row and the spool file are both
    rendered from, and once per streamed chunk in the `ToolStreamSink` adapter.
  - **The sweep is exhaustive with no wildcard arm**, so a new `ToolOutput`
    variant cannot ship unscrubbed. The old `_ => {}` was the same
    declared-but-not-wired shape one level down.
  - **`WorkspaceJailMiddleware` is deleted, not moved.** It re-checked a path the
    engine already admits and the fs provider re-checks; it was the third copy of
    a rule `[INV-SEC-14]` reduced to one.

- **One trust vocabulary: the user-asset ledger joins the workspace ledger
  ([ADR-0274](docs/adr/0274-security-is-two-phases-and-one-census.md)
  `[INV-SEC-11]`).**
  Two ledgers answered one question — "has a human decided about this external
  thing?" — with two key spaces, two six-variant status enums, and two expiry
  constants. The user plane now uses `workspace_trust_grants` with
  `workspace_key = 'user'`, and a user asset's `AssetSpec` fingerprint is the same
  `digest` column a project asset's content digest fills.
  - **`AttestationStatus`, `AssetLocator`, and `AssetAttestationLedger` are
    deleted.** `WorkspaceTrustState` is the only trust-state enum;
    `GRANT_LEASE_TTL_SECS` the only lease; a refusal carries `0` on both planes.
  - **`compute_user_assets_trust` no longer counts.** It walked the MCP config,
    asked the second ledger per server, and folded four `usize` counters into a
    state — which cannot tell "one asset changed" from "one quarantined and
    another changed". `aggregate_user_assets` reads the decisions and applies one
    escalation order.
  - **One projection for both planes.** A changed command line and a changed
    `AGENTS.md` both reach `Changed` through `trust_state`.
  - **The user plane is asked only where the sandbox is not.** A sandboxed MCP
    server is bounded by its workspace root's trust; asking about the executable
    as well would be two answers for one boundary.
  - **Migration 12 deletes the old `attestation:loc:*` keys rather than
    translating them** — those fingerprints came from a different serialization,
    and a mistranslated fingerprint is a widened grant. Every user asset comes up
    quarantined once and is re-trusted through the gate the user already knows.
  - **Schema version 12.**

- **Workspace trust is one table, and a grant is one statement
  ([ADR-0274](docs/adr/0274-security-is-two-phases-and-one-census.md)
  `[INV-SEC-31]`, `[INV-SEC-11]`, `[INV-SEC-21]`).**
  The durable trust store was a serialized map under one `kv_store` key, and
  every decision read the map, mutated one entry, and rewrote the whole map —
  the lost-update anomaly ADR-0212 already fixed for permission rules one table
  over. The security store, which is the more dangerous of the two, kept it.
  - **`workspace_trust_grants`, one row per `(workspace, domain)`**, with the
    content digest the decision was made against. The mutation surface is two
    single-statement verbs (`upsert_grant`, `delete_workspace`); there is no
    `save(state)` and no `load_for_update`, so the shape that loses an update
    cannot be written. Two concurrent approvals on different domains both land.
  - **One projection instead of two state machines.** `trust_state` is a total
    function of the stored row and the bytes on disk, and it is the only
    definition of the six presentation states. A refusal carries no lease: it
    stands until the content moves. A grant carries the 30-day deadline.
  - **A read no longer writes.** `snapshot` is a `SELECT` plus one digest per
    domain; the in-read legacy JSON import and the silent `.json` → `.db`
    rewrite are gone.
  - **The old map is dropped rather than translated** (migration 11). A
    translation would have to reconcile two key spaces and two expiry models,
    and a mistranslation is a *widened* grant — the one failure this subsystem
    exists to prevent. Every present domain comes up `Quarantined` once and the
    user re-trusts.
  - **Schema version 11.** Two migrations, each checksummed and immutable.

- **A thread's project context is frozen at birth and restored on open
  ([ADR-0273](docs/adr/0273-a-thread-freezes-its-project-context-at-birth-and-restores-it-on-open.md)
  `[INV-CTXEPOCH-01..08]`).**
  `AGENTS.md`, `.nuo/instructions/**`, and the workspace topology change on disk
  without anyone deciding anything, so re-reading them on every open made one
  conversation see two different rule sets: turn 1 assembled under one `AGENTS.md`,
  turn 40 after a `git pull` under another, with nothing in the transcript to
  explain it.
  - **The frozen set is derived, not listed.** A thread's baseline captures
    exactly the inputs whose declared stability is `Workspace`
    (`[INV-CTXEPOCH-01]`), so a new workspace-derived input joins the snapshot the
    day it is declared.
  - **Assembly reads the baseline; only the drift comparison reads the disk.** One
    seam (`context_inputs_with(.., restore_workspace)`), one loader for the three
    inputs (`cognition::context::workspace`), so "what the project says" cannot
    grow a second answer (`[INV-CTXEPOCH-02]`).
  - **The baseline is session state, not a transcript fact.** It rides the journal
    as a `#[serde(default)]` field, so a pre-contract thread loads with `None` —
    and a thread that predates this contract is marked `first-recorded`, never
    credited with a birth capture it never had (`[INV-CTXEPOCH-05]`).
  - **The kernel captures; the host persists.** The `Agent` hands the record over
    and the round's turn-boundary save point stores it, so the freeze lands on the
    same durable boundary as the messages it froze the context for
    (`[INV-CTXEPOCH-04]`).
  - **A moved rules document is disclosed once per epoch**, in band: a
    `ContextBaseline` notice plus a `Context` row in `/context`. Reference data
    moving (the topology) is shown and never announced
    (`[INV-CTXEPOCH-06]`). Opening a thread is the first disclosure point, because
    a thread reopened after months may never make a request.
  - **Trust outranks the freeze** (`[INV-CTXEPOCH-07]`). The Instructions trust
    domain is read live on every request: `/untrust` or an expired attestation
    blanks the frozen band exactly as it blanks the live one — all three inputs,
    never two out of three — and a revocation is not reported as drift (a decision
    is not a file that moved).
  - **A subagent inherits the thread's epoch, and never captures one**
    (`[INV-CTXEPOCH-08]`). The baseline cell is shared by handle, so a child
    assembles the same rules as the thread it reports into and a `/context rebase`
    reaches both; its drift witness is keyed `<thread>#subagent`, because a child
    that wrote to the parent's key would make the parent's next request report a
    `Head` defect that never happened.
  - **Only a dispatch commits.** `AssemblyPurpose::{Dispatch, Observe}` splits
    "build the bytes" from "this is the prompt the thread now runs on": estimation
    (which runs on the blocking pool), `/debug preview`, and the payload-relief /
    overflow-compaction re-projections read the witness without moving it, record
    no measurement, and capture no baseline. They used to do all three.
  - **`/context rebase`** is the one act the command carries: it adopts the current
    files as the next epoch. The bare form stays a reading; the subcommand is
    declared `Mutation`.
- **Prefix drift is per thread and names what it was measured against
  ([ADR-0273](docs/adr/0273-a-thread-freezes-its-project-context-at-birth-and-restores-it-on-open.md)
  amends [ADR-0217](docs/adr/0217-context-projection-is-inspectable-and-prefix-drift-is-reported.md)
  §2).** `PrefixWitness` lived on the `Agent`, one per process, keyed by nothing:
  the first request of thread B was compared against the last request of thread A,
  and a restarted process had no witness at all, so the first request of every
  reopened thread reported `unchanged` by construction.
  - The witness is keyed by thread id, and `ContextPlan::drift_basis` states the
    comparison point (`None` / `PreviousRequest` / `ThreadBaseline { epoch }`).
  - A `Head` movement against the previous request is still a **defect**; the same
    movement against a thread baseline is an upgraded build. `is_defect_against`
    is the only predicate a reader may use, and a governance scan enforces it
    (`[INV-CTXEPOCH-03]`).
  - `PlannedBlock` and `PlannedBlockView` carry a SHA-256 `digest` of their
    rendered bytes — never the bytes — so drift can name *which* block moved after
    a restart (`[INV-CTXPLAN-06]` still holds: no prompt text is durable).
  - The persisted request projection carries `drift_basis` and `context_epoch`,
    so a forensic reader re-opening the archive knows what the movement was
    compared against without needing the process that wrote it.
- **`PROTOCOL_VERSION` 37 → 38, and the notice vocabulary enters the census.**
  `NoticeKind::ContextBaseline` is a new variant of an enum that already crosses
  the wire on `RoundEvent::Notice`; `ContextPlanView` gains `drift_basis`,
  `baseline_drift`, and `epoch` on a variant payload of `AgentResponse`. The
  larger defect the bump closes: `NoticeKind`, `NoticeSeverity`, `NoticeSource`,
  and `AgentNotice` were **outside** `wire-census.txt`, so `PayloadRelief` and
  `ImageInputWithheld` had been added across two releases without moving the
  number. They are in the census now, so the next variant cannot slip past it
  (`[INV-WIRE-10]`, ADR-0275).

- **One path authority, and `--unconfined` no longer skips it
  ([ADR-0274](docs/adr/0274-security-is-two-phases-and-one-census.md)
  `[INV-SEC-14]`, `[INV-SEC-33]`, `[INV-SEC-35]`).**
  `nuo_protocol::execution::resolve_contained` is now the only function that
  admits a caller-supplied string into a filesystem path. The three guards that
  re-implemented it are gone:
  - `ExecutionEnvironment::resolve_path` had the lexical pass and **no** canonical
    one, and returned the *unnormalized* spelling it had never checked — a
    check-then-use mismatch;
  - `WorkspaceFsProvider::confined` had the canonical pass and no lexical one;
  - `Agent::admit_model_path` had both, written differently again.

  All three now delegate, and the fourth copy (`resolve_existing_ancestor` in
  `nuo-engine`) is deleted. Two behaviour changes follow, both now pinned:
  - **`--unconfined` widens the admitted root set; it does not skip
    canonicalization.** The flag is a statement about roots, not a licence to
    stop resolving links, so a symlinked path is still resolved to its real
    target before the call uses it.
  - **The returned path is the checked path.** `resolve_path` returned the
    caller's spelling after testing containment on the normalized form; it now
    returns the normalized/canonical form it tested.
  - **A dangling symlink fails closed** instead of being rebuilt lexically
    beneath an admitted parent, and a refusal is a typed `PathEscape`
    (`OutsideRoots` / `SymlinkEscape` / `EscapeUnverifiable`) rather than one
    formatted string, so the prompt can name the remedy.

- **Web search and page reading are two vendor axes with a full backend catalog
  ([ADR-0271](docs/adr/0271-web-vendors-are-modules-behind-capability-declared-readiness.md)).**
  Search grew from seven backends to nine — added Serper (`google.serper.dev`,
  `X-API-KEY`), Brave Search (independent index, `X-Subscription-Token`), and
  DeepSeek Search (`/v1/tools/search`, preferring its model-facing `summary` over
  the display `snippet`, with `need_content: false` so a search never pays for
  every hit's page body) — and the reader axis from one to three: Jina, Firecrawl
  (`/v2/scrape`, distinguishing Firecrawl's own quota status from
  `data.metadata.statusCode`, which is the *target's* status), and DeepSeek Fetch
  (`/v1/tools/fetch`). Tavily and Bocha moved onto the same request/response
  contract, and Exa/Parallel now share the `tools/call` dialect with their
  credentials in headers rather than in the URL (a key in a query string is echoed
  by every transport error this crate formats). Availability, the settings rows,
  and the credential store all derive from one `WebProviderCapability`
  declaration, so `search_web`/`read_url` availability and the Settings → Web
  Search / Web Reader panels are generated from the same catalog instead of a
  per-vendor `match` in each tool.

- **Keyboard ownership is a property of the frame, not of the transcript band
  ([ADR-0145](docs/adr/0145-composer-and-transcript-are-peer-focus-planes.md)
  `[INV-FOCUS-04]` amended for the second time).**
  With the transcript plane owning the keyboard, the focus cue used to lift only
  `transcript_area`. Everything around it — the TabBar/SceneBar head band, the
  activity strip, the composer slot, and the model bar — stayed on the unlifted
  page, so one screen carried three page levels separated by two full-width hard
  edges with no glyph to explain either of them. The composer panel made it worse
  than a seam: `input_bg_inactive` sits only a hair above the page, so once the
  page rose and the panel did not, the inert panel nearly fused with the body
  above it — the composer stopped reading as recessed chrome and the crossing
  looked like one surface smeared into another.
  - **One page tone per frame.** `focus_plane::FramePaint::resolve` asks the base
    palette once and returns both the theme to paint with and the cue the theme
    cannot carry. `begin_stage_frame` paints the frame surface, the head band, the
    body and the footer stack through it; `StageRender::paint` hands the same
    contract to the shell's composer, model bar, find bar, completion popup,
    overlay family, provider-delete confirm and toasts, so "one frame, one page
    tone" is a property of the return value rather than a convention half a dozen
    call sites had to remember.
  - **The lift now covers every background the frame paints.** `Theme::frame_lifted`
    and its headroom classifier include `panel_bg`, both input tones, `toast_bg`,
    `which_key_bg`, `backdrop`, `input_selection_bg`, `crate_bg` and `keycap_bg`.
    Leaving the composer pair out is what compressed the panel; leaving the floats
    out would have compressed every card the frame can raise.
  - **The entry marker sits on the frame's page.** It is painted from the frame's
    theme, so it can never punch an unlifted notch into a lifted frame.
  - **Clean break, no deprecation debt.** The pane-scoped vocabulary is retired:
    `pane_focus*` / `pane_lifted*` / `has_pane_wash` / `pane_bands` become
    `focus_lift*` / `frame_lifted` / `has_focus_lift` / `lift_bands`; the free
    painters `draw_pane_focus` / `draw_entry_marker` become the methods
    `FramePaint::paint_cue` / `FramePaint::paint_entry_marker`, so neither can be
    handed a bare `&Theme` and punch an unlifted notch into a lifted frame;
    `transcript_theme` becomes `FramePaint`; the theme tokens are `focus_lift_bg` /
    `entry_marker_fg`; and the config section moves from `[components.pane]` to
    `[components.frame]` (`lift_bg` / `marker_fg`) — an old `[components.pane]`
    table is ignored rather than reinterpreted, since the tokens it names no
    longer exist.
  - **One plane source, one palette measurement.** `begin_stage_frame` reads the
    plane from the `StageProps` its caller already filled instead of taking a
    second `FocusPlane` argument that could disagree with it, and
    `FramePaint::resolve` walks the palette's headroom **once** per frame
    (`focus_lift_delta` → `frame_lifted_by`). The classification that walk uses
    returns an `Iterator` rather than a `Vec`, so the per-frame paint path no
    longer allocates the 46-entry tuple list to consume it immediately.
  - **Painted-grid gates.** `no_row_of_the_frame_is_left_on_the_unlifted_page`
    asserts the *absence* of the seam as a pixel fact on every shipped scheme,
    `the_composer_panel_keeps_its_rung_across_the_crossing` pins the relationship
    the band-scoped lift compressed, and
    `the_cue_is_resolved_from_the_base_theme_exactly_once` makes the double-lift
    trap unrepresentable rather than merely documented.
- **Workspace trust is a thread body with a mandatory two-verb decision
  ([ADR-0270](docs/adr/0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md)).**
  The gate owned the whole terminal and early-returned from the render pass, which
  stopped being true the moment the shell grew tabs: `Alt+1..9` / `Alt+w` / `Alt+,`
  are resolved *above* the gate's keyboard claim, so the keys moved the user to
  another tab while the screen stayed black on the old one, and the tab strip — the
  frame's only visible answer to "where am I?" — was painted over by the very
  surface asking for a decision.
  - **A body, not an interstitial.** `TrustReviewState` lives on
    `ThreadInstance` beside the per-thread `WorkspaceSecuritySnapshot`, and
    `draw_trust_review_body` paints it between the shared head band and an empty
    footer stack. The head band stays live; parking an undecided workspace and
    coming back is a real option, and the decision waits on the thread
    (`[INV-TRUST-17]`). No composer, hint bar, interaction sheet, or completion
    menu is mounted behind it, and the body is a pointer barrier: a click is not an
    answer.
  - **A mandatory decision, stated as a closed type.** `TrustReviewAction` has
    navigation, toggling, verb focus and one commit — no `Cancel`, no `Skip` — so
    no key *can* be routed to a dismissal; `Esc` and every unbound key are inert
    (`[INV-TRUST-18]`). That closes two shipped defects: `Esc` was labelled `skip`
    while *durably denying* every offered asset, and every unbound key (`j`, `Tab`,
    a stray letter) fell through a `_ => Cancel` arm and did the same thing
    silently.
  - **A verb over assets, not an option list.** `TrustReviewVerb`
    (`Trust selected` / `Decline all`) names the wire `TrustDecision` it commits,
    and `TrustReviewOutcome { decision, domains }` is the only shape that reaches
    the control plane. The verb band replaces the `Esc skip` footer, and the
    confirm key reads the verb it will commit. A grant with nothing ticked is not a
    decision and does not submit.
  - **No process-wide latch.** Every `HarnessSnapshot` reconciles *its own
    thread*: owes a decision → mount; owes nothing → retire; decision in flight →
    leave alone. A parked review keeps owing, a settled workspace can never leave
    one up, and an attestation failure
    (`TrustReviewAttestationError { thread_id, message }`) resumes the decision on
    the thread it belongs to. A pending review projects `Attention` in the TabBar,
    so a parked decision never paints as idle.

- **`F1` Help is a contextual card first, generated from the declarations that
  own the keys
  ([ADR-0272](docs/adr/0272-help-is-a-contextual-card-first-progressive-disclosure-two-views-and-the-middle-dot-ban.md)).**
  The Help modal no longer opens on a five-section, thirty-row manual, and it
  keeps **no second copy of the keybindings**: both views render from
  `palette::verbs::scene_verbs` and `keymap::COMMAND_REGISTRY`. A row exists only
  because a verb or a command exists, so a remap moves the painted chord, a new
  verb reaches `All` without touching the card, and a verb whose `Requires`
  predicate is unmet is dropped from `Now` by the same function the palette dims
  it with (`[INV-HELP-05]`). `→` expands to the two-column `All` reference and
  `←` returns (`[INV-HELP-06]`); `Tab` is inert inside the card because the card
  documents `Tab` as the composer's steer/follow-up verb. `DialogKind::Help` is
  now `Ephemeral` and sized by `ContentModalSpec::HELP` / `HELP_ALL`, which also
  gain the new `min_width_cols` floor. Section titles are `SceneKind::label()`,
  the subtitle is the thread's authentic title or nothing (no id tails,
  ADR-0268), key columns are measured per view, and the body has zero leading
  indent.
- **`PaletteContext` is the one frame projection for every discovery surface.**
  It also carries `has_messages`, `unread_faults`, `has_input_history`,
  `can_scene_back` / `can_scene_forward`, and `thread_label`, so the palette, the
  in-dialog key reference, and `F1` read one snapshot instead of three locally
  built ones. `Requires` gains `TranscriptEntries`, `SceneStack`, and
  `ComposerHistory` (a named conjunction, because the enum is single-valued);
  `Verb` gains a `now` flag declaring which verbs belong on the contextual card.
- **The review never paints a decision it cannot show.** A `Paragraph` in a
  too-tall rect clips from the bottom, and this card's bottom is its footer, so on
  the app's own 44x12 minimum the six-asset gate painted every row and silently
  dropped both verbs and every key: a *mandatory* decision with no visible way to
  answer it. The card now degrades in a fixed order (separators, then the context
  line, then the consequence, then the headline) and never drops the rows, the
  verbs, or the confirm key; below even that it states the geometry instead of
  painting half a question (`[INV-TRUST-20]`).
- **The footer drops its lowest-ranked key instead of advertising `F1 more`.** The
  shared keycap ladder's overflow slot promises a legend; here `F1` is the global
  Help dialog, which cannot answer, reorder, or even name this surface's keys. A
  legend nobody can open is a lie the footer told at 44 to 50 columns
  (`[INV-TRUST-21]`).
- **A colorless palette keeps every cue.** The focused verb was filled with
  `brand()`/`err()` and the cursor band rose to `selected()`; on a `Structured`
  palette all four are `Reset`, so the verbs were told apart by weight alone and the
  cursor band vanished, leaving a cursor that exists only in the state machine.
  Both degrade to reverse video, the archetype's own focus vocabulary
  (`[INV-TRUST-22]`).
- **A row never mangles its status to fit.** The two fields share one budget, so the
  **label** yields first: a status is a one-word closed-vocabulary token where a
  truncation reads as a *different* status (`new` clipped to `ne` is not an
  abbreviation), while a path abbreviates legibly and still names the asset family.
- **A decision the link cannot carry is not a decision in flight.** The send
  result was discarded, so an unreachable server left the surface in `Submitting`
  forever: the failure mode this surface exists to prevent, reached from the one
  direction the snapshot cannot correct. An undelivered decision now resumes the
  question with the reason on screen.
- **The chrome-hiding set is the scene's capability, not a literal.** `Dashboard`,
  `Settings`, `CommandLog` and `Diff` were written out at seven call sites, so a
  seventh scene could be added and still inherit a composer measured behind a body
  that never draws one. `SceneKind::is_chat_pane()` (plus `SceneKind::ALL`)
  declares it once; the review is a second reason the composer keeps no height. The
  dead `is_reading_scene`, which claimed this job and named a different, narrower
  set, is gone.

### Removed

- **`F1` Help's in-modal row-click dispatch.** `HelpActionKind`,
  `SurfacesState::pending_help_action`, `execute_help_action`, and the stale
  `Key/Click direct action` footer hint are deleted; the card is a read-only
  reference in both views (`[INV-HELP-07]`, ADR-0272 completes ADR-0151
  `[INV-PLANE-02]`).
- **The `ask_user` borrow on the trust gate.** `nuo_view::trust_gate::gate_request`,
  `answer_to_domains`, `TRUST_GATE_REQUEST_ID`, the two defensive reply-path
  interceptions, and `QuestionModel::open_closed` / `FreeText` are deleted: a closed
  binary decision was never a question, and the label→domain mapping made a painted
  string load-bearing. `QuestionModel` has one shape again — the AI-authored open
  question, which is the only thing that actually asks one.
- **`PreAttach` vocabulary.** `pre_attach.rs`, `UiKey::PreAttach`,
  `InputAction::PreAttach*`, `AppMutation::PreAttach`,
  `UiRuntime::trust_gate_dismissed`, and `NUO_FORCE_PRE_ATTACH` are gone;
  `NUO_FORCE_TRUST_REVIEW` mounts the acceptance fixture on the initial thread,
  which is where a real review lives.

## [0.0.106] - 2026-11-27

### Changed

- **Project-level landing surface (`nuo_view::landing`).**
  Replaced `nuo_view::empty_state` with the stage-level `nuo_view::landing`
  hero (`draw_project_landing`, `ProjectLandingProps`, `StageRender`,
  `LandingGuidance`), decoupled from transcript scroll/selection/focus wash,
  with live keymap-projected capability carousel hints (`CarouselKeys`),
  visibility-gated carousel redraws (`project_carousel_active`), and
  `provider_picker_synced` gating to prevent false startup setup warnings.
- **Wire frame ceiling raised to 64 MiB and lighter wire transcript projections.**
  Raised `MAX_WIRE_FRAME_SIZE` from 16 MiB to 64 MiB to align with WebSocket's
  default limit, and added `project_transcript_for_wire` to strip
  `provider_meta` and raw base64 image pixels from `ThreadSnapshot` and
  `ConversationReplaced` payloads while leaving durable storage untouched.

### Fixed

- **Persistence causal-chain continuity, blob rehydration, and stale shard detection.**
  Preserved `thread_branches.head_fact_id` on fact-free incremental delta
  writes, self-healed blanked branch heads from the newest `causal_nodes` row,
  allocated non-colliding `seq` numbers for incremental forked-branch deltas,
  updated active branch heads in `commit_turn` (with `SessionUndo` rollback),
  made `load_session_blobs` best-effort across entries, rehydrated text blobs
  during `projection::repair`, and detected stale cold-open projections via
  `msg_count` and `projection_watermark`.
- **Live post-promotion snapshots and subscription generation hygiene.**
  Latched `PendingSession::promoted` (`Weak<HostedThread>`) before caching
  `latest_snapshot` so `AttachHandle::Building` handles serve live snapshots
  and session IDs on lag re-anchor or re-subscribe instead of frozen copies,
  removed stale `last_snapshot` caches, propagated wire send errors, widened
  `events_tx` (4096) and `mux_tx` (1024), and carried active subscription
  `generation` on coalesced `PendingDelta` and `handle_end_thread` frames.
- **Degraded lifecycle visibility in fullscreen scenes and tall message layout.**
  Surfaced client/server `lifecycle_status` warnings in Tier 2 `SceneBar` across
  Settings, Dashboard, Diff, and Command Log scenes, cleared and painted the
  backdrop directly in `draw_diff_scene`, and widened `HeightCache` heights
  from `u16` to `usize` so >65,535-row messages never overflow virtual layout
  accounting.

## [0.0.105] - 2026-11-27

### Changed

- **Every library crate carries the `nuo-` prefix (ADR-0269, `[INV-NAME-01]`).**
  The 37 library packages are renamed `nuo-<role>`, and their directories move
  to `crates/nuo-<role>` with them (`engine` → `nuo-engine` at
  `crates/nuo-engine`, `tool-web` → `nuo-tool-web`, …). Code paths follow the
  Cargo-derived names (`use nuo_engine::…`). This is a clean break with no
  alias, re-export, or `package =` rename for the old names. `nuo` and
  `nuo-tests` are unchanged. Update `-p` flags (`cargo nextest run -p nuo-engine`)
  and `RUST_LOG` directives (`nuo_engine=debug`; the explicit tracing targets
  are now `nuo_inference_wire::provider` and `nuo_protocol::agent`). There is no
  behaviour or wire change: `PROTOCOL_VERSION` stays at 37, and the wire census
  is renewed only for the path-qualified `AgentResponse` / `RoundEvent`
  declarations.
- **Name-keyed governance gates match exactly and cannot pass vacuously.**
  The presentation firewall reports `R0` when a crate it governs is missing.
  The lean-CLI link gate compares `cargo tree` package names instead of
  substrings. The living-doc and rustdoc retired-name scans (ADR-0187) match
  whole tokens and retire every unprefixed `crates/<name>` path. Manifest edge
  gates parse dependency tables instead of searching manifest text. A new
  `crate naming` CI step enforces prefixed, directory-matched, unaliased crate
  identity, and checks that every `nuo_<crate>::<name>` cited in a comment
  exists in that crate.
- **Crate paths are relative.** The ~520 leading-`::` paths
  (`::tool::ToolOutput`) that worked around same-named local modules are now
  plain `nuo_tool::ToolOutput`. Only `macro_rules!` bodies and derive output
  keep the hygienic absolute form.

## [0.0.104] - 2026-11-27

### Fixed

- **Clipboard fault routing and notice bubble hygiene.**
  Routed clipboard write failures (preserving untruncated multi-line diagnostic
  detail), vision-blocked image paste rejections, and skipped non-image file
  paste warnings through typed `ClientNotice` variants (`ClipboardWriteFailed`,
  `ImagePasteRejected`, `NonImageFilesSkipped`), added `App::retain_local_ack`
  so `show_local_toast` logs acknowledgements without arming a duplicate 4 s
  notice bubble or clobbering active fault bubbles, unified ephemeral clipboard
  receipts without mutating the notice log from the notice viewer, and stopped
  `tick_toast_timers` and the animation loop from repeatedly firing toasts while
  images are staged in the composer.
- **Retryable initial subscription recovery on server initialization.**
  Cleared optimistic `subscribed_threads` alongside `initial_subscribe_in_flight`
  when an initial subscribe is refused with `ERR_SERVER_NOT_READY`, ensuring
  `reconcile_subscriptions` re-sends once the server transitions to `Ready`.
- **Subagent `SceneBar` breadcrumb spacing under narrow widths.**
  Reserved a 2-column `JOIN_ENUMERATE_COLS` gap before right-side breadcrumbs in
  `draw_scene_bar` so truncated role/context text never collides with breadcrumb
  navigation.

## [0.0.103] - 2026-11-27

### Added

- **Observable storage migration progress and honest server readiness (ADR-0266, RFC-0006; wire protocol v37).**
  Extended `ServerPhase::Initializing` with optional `StorageInitDetail`
  (`BackingUp`, `Migrating { step, total, name }`, `Verifying`) and
  `started_at_ms` emitted exclusively when pending database migrations run;
  wired `PersistenceHandle::ensure_ready()` into `initialize_storage()` so
  storage errors fail fast into `ServerPhase::Failed`; switched
  `ServerPhaseChanged` to watch-only delivery, shared one `ShutdownGate` without
  `handle_gate()`, replaced the 50 ms failure sleep with deterministic
  `ConnTable::wait_empty_or_cancel`, moved `catch_up_projections_once()` out of
  first-thread bootstrap to post-`Ready` background execution, unified client
  init waiting into a progress-aware watchdog, and made `/readyz` and
  `nuo status --diagnostic` reflect live `ServerPhase` and `PersistenceHealth`.

### Changed

- **Zen Thread SceneBar and UUID-free untitled chrome (ADR-0268).**
  Rendered staffed role tokens bare and uppercase on chromatic surfaces while
  preserving intact brackets on non-chromatic framed surfaces, kept the Tier 2
  Thread `SceneBar` title slot silent on untitled threads so all remaining slack
  flows to the workspace path, projected untitled Tier 1 tabs (and the tab
  overview / command palette) as `new thread` / `new thread N` instead of random
  UUID tails, and removed unused `thread_id` / `id_tail` chrome plumbing.
- **Wire protocol bumped to v37 (`PROTOCOL_VERSION = 37`).**
  Clients and servers must match v37 during handshake.

### Fixed

- **Causal link establishment and warm-server startup deadlock (ADR-0267).**
  Enqueued `AppMutation::LinkEstablished` ahead of connection translator spawns,
  gated `reconcile_subscriptions` on an active connected link with
  confirmation-gated `pending_initial_subscribe` tracking, and dropped the
  pre-connect placeholder outbox receiver immediately so initial subscriptions
  can never vanish into an unread channel.

## [0.0.102] - 2026-11-26

### Added

- **Versioned content shards, pure catalog plane, and owner-only storage privacy (ADR-0255, ADR-0256).**
  Split derived content projections into versioned `shards/content-XX.db` files,
  purified `nuo.db` into a catalog-only plane with genuinely nullable
  `thread_policies.workspace_root` (Migration v9), enforced `0o700`/`0o600`
  owner-only filesystem permissions on durable storage (`persistence::fs_privacy`),
  and retired the unreferenced parallel `ThreadStore` / `SqliteThreadStore` stack.
- **Server lifecycle contract and session-free handshake (ADR-0260; wire protocol v36).**
  Added typed `ServerPhase`, `ServerInitStage`, `ThreadTarget`, and lifecycle
  error codes (`ERR_SERVER_NOT_READY`, `ERR_SERVER_DRAINING`, `ERR_SERVER_FAILED`)
  with unified readiness projection across server, view, and TUI.
- **Unified two-tier header, single-row thread SceneBar, and visual discipline (ADR-0258, ADR-0259, ADR-0261).**
  Consolidated chrome, disclosure renderers, settings views, and view headers
  under `crates/view`, introduced palette-native in-flight hue/chroma envelopes,
  and added the production-path `scene_gallery` example.
- **Orthogonal `/trace` navigation and deterministic L1 Round Inspector (ADR-0263).**
  Replaced overloaded `Enter` drill-down with closed `TraceView` (`Enter` enters
  child container, `i` inspects highlighted item, `Esc` unwinds one layer),
  added multi-actor `TraceAttemptKey`, and durably persisted `RoundSummary`
  records inside atomic turn commits.
- **Durable append-only projection directives for pruning and partial media offload (ADR-0264).**
  `ThreadSession::commit_context_projection` now appends `DirectivePayload::Prune`
  deltas (`PrunedToolOutput` and lossless `PrunedMediaOutput` with
  `retained_image_indices`) so `model_window()` converges across rounds and
  restarts while keeping `full_transcript()` strictly immutable.
- **Supply-chain hardening and time-stack modernization (ADR-0265).**
  Pinned Rust `1.100.0` (`rust-toolchain.toml`), enabled `cargo deny check` in CI
  (`deny.toml`), denied `unsafe_code` workspace-wide by default, and migrated the
  entire workspace off unmaintained `chrono` (`RUSTSEC-2026-0543`) to `jiff 1.0`
  (removing datetime dependencies from `model-routing` altogether).

### Changed

- **Read boundary hardening and modular dispatch in `tool-fs` (ADR-0257).**
  Modularized `read` into dedicated text, image, document, and line-index modules
  with tightened virtual-path confinement and versioned conflict tokens.
- **Driver-owned session title orchestration (ADR-0262).**
  Moved session title generation ownership cleanly into `server::runtime::thread_driver::titler`
  and retired dead engine-side title ports.
- **Wire protocol bumped to v36 (`PROTOCOL_VERSION = 36`).**
  Clients and servers must match v36 during handshake.

### Migration Notes

- **SQLite Migration v9 (`0009_pure_catalog_and_nullable_workspace.sql`) is irreversible in place.**
  It drops retired content-plane and `SqliteThreadStore` tables (`fts_thread_facts`,
  `causal_nodes`, `thread_branches`, `thread_commands`, `thread_leases`,
  `thread_blobs`, etc.) that now project from per-session journals into
  `shards/content-XX.db`. Back up `$XDG_DATA_HOME/nuo` before upgrading if you
  anticipate rolling back to `v0.0.101`.

## [0.0.101] - 2026-11-26

### Added

- **Live TabBar activity indicators without strip reflow (`[INV-TAB-16]`).**
  Added pure per-frame tab activity projection (`TabStatus::Idle`, `Running`,
  `Attention`) in `nuo::shell::event_loop::render::projection` so active thread
  tabs show a pulsing spinner and human-gated threads show an attention glyph
  in place without changing pill geometry. Permission, question, and stdin
  prompts now emit `ChromeEdit::ActivityFolded(Phase::AwaitingUser)` so
  background tabs surface human attention immediately.
- **Honest attach/prepare lifecycle UX and draft preservation on setup failure.**
  The empty-state hero and status bar now project every server-attested
  `protocol::ThreadPhase` (`Binding`, `Loading`, `Preparing { stage }`,
  `Failed`) honestly — including while resuming a thread — and submitting a
  message while a thread is in `ThreadPhase::Failed` restores the user's draft
  and records a `SessionPrepFailed` notice rather than queuing into a dead
  inbox.
- **Single source of truth for built-in provider defaults.**
  Introduced `protocol::model_providers::BuiltinProviderDefaults` and canonical
  gateway User-Agent constants (`CODEX_USER_AGENT`, `CODEBUDDY_USER_AGENT`,
  `ZCODE_USER_AGENT`, `OPENCODE_USER_AGENT`, `ANTIGRAVITY_USER_AGENT`) shared
  by every `crates/provider-*` spec and `view::providers::PROVIDER_PRESETS`,
  mechanically enforced by
  `governance::architecture_convergence::provider_presets_match_authoritative_model_provider_specs`.
- **CI unused-dependency gate (`cargo machete`).**
  Added `cargo machete` to `.github/workflows/ci.yml` to prevent unused
  dependencies from accumulating in shipped crates.

### Changed

- **Workspace dependency consolidation and lean binary surface.**
  Consolidated `dirs` into `directories` via `host::paths::home_dir()`, pruned
  unused dependencies across workspace crates, and gated `nuo::dev` behind the
  optional `dev-tools` feature so shipped `nuo` binaries do not link `regex` or
  `walkdir`.
- **TUI render & test architecture compliance (`[INV-SIZE-01]`, `[INV-TEST-07]`).**
  Extracted pure per-frame projections into
  `crates/nuo/src/shell/event_loop/render/projection.rs`, externalized
  `render/tests.rs` and `crates/view/src/empty_state/tests.rs`, unified notice
  fault classification under `NoticeSeverity::is_fault`, and renamed shell CLI
  types to `TuiCliArgs` / `TuiMode`.
- **Documentation alignment.**
  Synced Quick Start `nuo thread open` usage across `README.md` and
  `README-zh.md`, updated `docs/dev/subsystems.md` and OpenAPI references to
  current `crates/provider-*` crate names, and extended
  `living_docs_use_current_crate_names` to scan `.yml`/`.yaml` specs.

### Removed

- **Unreferenced library surfaces (breaking for external library consumers; wire protocol remains v35).**
  Removed `protocol::MIN_PROTOCOL_VERSION` (exact `PROTOCOL_VERSION` matching
  only), privatized `protocol::version::compare_versions`, replaced wildcard
  re-exports in `protocol::lib` with explicit exports, removed `Model.protocol`
  and `FittedModel.protocol` (routing belongs solely to `ModelProviderSpec` and
  `Channel`), removed the unreferenced `inference_wire::generative::types` IR
  and `TokenClass`, removed the deprecated `persistence::instances` shim, and
  retired `server::composition::provider_baseline_fidelity_tests`.

## [0.0.100] - 2026-11-26

### Added

- **One Action Manifest: declared primitives, compositions, and checked trigger routing.**
  Introduced `protocol::action`, `server::composition::thread_actions`, and
  `nuo::shell::action_routes::ROUTES` as the single source of truth for action
  authority, class, and presentation, plus the third `CommandEffect::SessionControl`
  variant so topology transitions such as `/new` file receipts rather than
  staging residue rows. All five "create a thread" triggers (`TabBar +`,
  `Alt-t`, Palette `NewTab`, Help portal, and Composer `/new`) now funnel
  through one resident `start_fresh_thread` path, and `/new <prompt>` preserves
  its argument
  ([ADR-0252](docs/adr/0252-one-action-manifest-declared-primitives-and-compositions.md),
  `[INV-VERB-01..06]`).
- **One owner per field: `ThreadInstance` and `Viewport` (Wire Protocol v35).**
  Collapsed duplicate per-thread state bags (`ThreadWorkspace`,
  `TabContextState`, manual `park`/`install` reconciliation, and `SessionGate`)
  into a single `ThreadInstance` map keyed by `ThreadKey { id, generation }` and
  a sibling terminal-global `Viewport`, unifying foreground and background
  mutations and aligning client emptiness with durable `ThreadData::is_user_facing_empty`
  ([ADR-0253](docs/adr/0253-one-owner-per-field-thread-instance-and-viewport.md),
  `[INV-INSTANCE-01..05]`). **Breaking wire change**: `PROTOCOL_VERSION` and
  `MIN_PROTOCOL_VERSION` advance to `35`.
- **Orthogonal Thread, Role, and Workspace primitives (DB migration 0008).**
  Separated `thread_id`, stateless capability roles, and optional workspace
  attachments: deleted `ThreadScope`, `WorkspaceFilter`, `RoleWorkspace`,
  workspace-local `.nuo/roles.toml`, and `trg_thread_policy_scope_immutable`
  (dropped by `0008_orthogonal_thread_role_workspace.sql`). `/role <id>` now
  hot-swaps the active role profile in place (`/role <id> --new` starts a fresh
  thread), and `nuo thread ls / stop / rm` accept independent `--role` and
  `--workspace` filters (removing `--all-roles` and `--global`)
  ([ADR-0254](docs/adr/0254-orthogonal-thread-role-and-workspace-primitives.md),
  supersedes [ADR-0170](docs/adr/0170-role-scoped-thread-history-and-workspace-binding.md),
  `[INV-ORTHO-01..04]`).

### Changed

- **ADR registry consolidation and documentation alignment.** Audited and
  normalized ADR frontmatter and governance gates across `docs/adr/`, and
  updated user docs, CLI help strings, built-in `/role` specs, and integration /
  E2E tests to match ADR-0252/0253/0254.

## [0.0.99] - 2026-11-25

### Added

- **Multiplexed thread sessions and O(1) resident per-thread workspaces (Wire Protocol v34).**
  One client connection now hosts `N` subscribed threads (`Wire::Subscribe`,
  `Wire::Unsubscribe`, `Wire::Subscribed`, thread-addressed `Wire::Request`), and
  each open tab keeps a resident `ThreadWorkspace` in memory so tab switches are
  O(1) swaps with zero reconnect or Markdown re-layout while background threads
  continue streaming live
  ([ADR-0251](docs/adr/0251-multiplexed-thread-sessions-and-resident-per-thread-workspaces.md),
  `[INV-MUX-01..04]`). **Breaking wire change**: `PROTOCOL_VERSION` and
  `MIN_PROTOCOL_VERSION` advance to `34`.
- **Fixed-K rebuildable content shards and split storage lanes.** Derived
  thread content (`causal_nodes`, `thread_branches`, `thread_blob_refs`,
  `command_acts`, `workspace_effects`) is partitioned across `K = 16`
  rebuildable SQLite content shards (`content-XX.db`), while the single catalog
  writer executes SQL only (`PreparedSave`), backups/optimize run off the writer
  lock, and projection workers run on a bounded fair lane pool
  ([ADR-0242](docs/adr/0242-the-derived-index-is-split-into-a-catalog-plane-and-rebuildable-content-shards.md),
  [ADR-0248](docs/adr/0248-storage-work-is-split-by-what-it-needs.md),
  `[INV-STORAGE-01..06]`).
- **Workspace effects and command acts as journal frames (DB migration 0007).**
  `/undo` workspace effects and unbounded command acts are now durable journal
  frames projected append-only into `workspace_effects` and the new normalized
  `command_acts` table, retiring `thread_policies.commands_json`
  ([ADR-0249](docs/adr/0249-workspace-effects-and-command-acts-are-journal-frames-and-append-only-projections.md),
  `[INV-TRUTH-01..02]`).
- **Server-scoped drafts with deterministic catalog reconciliation.** Unsent
  drafts are partitioned per server endpoint under
  `$XDG_STATE_HOME/nuo/drafts/<server-scope>/` and reconciled against the server
  catalog via `CheckThreadsExist` / `ThreadsExistence` and live `ThreadDeleted`
  broadcasts
  ([ADR-0250](docs/adr/0250-drafts-are-server-scoped-and-reconciled-against-the-catalog.md),
  `[INV-DRAFT-06..08]`).

### Fixed

- **A resumed transcript can be scrolled back to the first turn.** Compaction
  now folds the *model window* and never the conversation
  ([ADR-0246](docs/adr/0246-compaction-folds-the-model-window-never-the-conversation.md),
  `[INV-CMP-07..11]`). `Thread::path` returns the whole branch again, and the
  horizon it used to stop at is `Thread::live_path` — the request-window walk
  used by `ThreadWindow`, the compactor's fold candidates, and nothing else. The
  visible history was never deleted, only projected away by the hydration
  snapshot's source walk, so every existing session repairs on read: no
  migration and no data recovery step.
- **The compaction checkpoint no longer invents a watermark.** The transcript
  mirror derived `CompactionMeta::folded_through_seq` by parsing a UUID fact id
  as an integer, which always produced `0`; the `compact` directive hid nothing
  and the mirror only looked right because the entries had already been
  truncated. The checkpoint now names its seam by reference
  (`first_kept_fact_id`) and each reader resolves it against the order it holds,
  so a stale coordinate cannot be stored twice (`[INV-CMP-09]`).
- **A fold is no longer a fork or GC boundary.** Fork targets and the vacuum
  roots use the conversation: a folded round stays a legal fork point and stays
  reachable until no branch reaches it at all.
- **One "message count" for every surface.** The picker row, session detail,
  hydration summary and stored `msg_count` column all count dialogue entries
  (`Transcript::message_count()`); before, three of them counted entries
  including working-state rows and compaction checkpoints (`[INV-CMP-11]`).
- **Unsent composer drafts survive every view transition and the process.** A
  draft belongs to the thread it was typed into, not to the tab that happened to
  be showing it: it is parked in a per-thread ledger under
  `$XDG_STATE_HOME/nuo/drafts/` and handed to the composer by one protocol
  (`App::hand_composer_to_current_thread`). This closes six losses at their root
  ([ADR-0247](docs/adr/0247-a-draft-belongs-to-a-thread-and-outlives-every-view-transition.md),
  `[INV-DRAFT-01..05]`): a cross-thread tab switch blanking the composer on the
  first post-attach frame; a tab replaced in place handing the arriving tab's
  `Default` context over the typed text; staged images and large pastes dropped
  by the lossy per-tab copy; a non-ASCII draft restoring its caret at a
  `chars().count()` offset; and `/new` or `/threads` recycling a thread whose only
  content was unsent text.
- **`DraftCapsule` is one value type, `view::composer_draft::ComposerDraft`.** It
  gained the composer view offset it was missing and is shared by the transient
  stash and the parked-draft ledger, so a restore lands the caret and viewport
  exactly where the user left them.
- **The input-injection sheet parks into the one stash.** Its private
  `injection_stashed_input: String` (which silently dropped pasted images) is
  deleted.
- **Ctrl+C clearing the composer deletes the parked draft** rather than leaving a
  copy that the next transition would hand straight back.

## [0.0.98] - 2026-11-23

### Fixed

- **Checkpoint restore survives the envelope migration.** A resumed
  `CompactionCheckpoint` message is classified by its provenance and read
  through `tool::envelope::parse_with_body`, so it restores as a compacted card
  instead of rendering raw `<checkpoint …>` markup. The deterministic excerpt
  excludes checkpoints by provenance, not by a text prefix (`[INV-CMDMSG-02]`,
  ADR-0232/ADR-0226).
- **One tool-result header everywhere.** Google Antigravity's degraded history
  path now renders through `tool::tool_result::render`; the provider-invented
  `[Tool result for call …]` spelling is gone and the governance scan rejects
  any future variant (`[INV-TOOLHEADER-03]`, ADR-0227).
- **Every external text door is framed.** MCP `tools/call`, `resources/list`,
  and web-search snippets are framed as untrusted data alongside web articles
  and MCP resources (`[INV-UNTRUSTED-03]`, ADR-0228).
- **A corrupt journal tail no longer poisons future appends.** Segment scan
  verifies the frame CRC and commit JSON and truncates at the first invalid
  frame; replay stops there instead of failing the session (ADR-0236 §2).
- **Deletion is serialized and reclaimable.** `mark_deleted` takes the append
  gate, fsyncs the marker, and re-running it reclaims bodies left by a crash;
  the bootstrap catch-up sweeps orphaned bodies under a `DELETED` marker
  (ADR-0241).
- **One forensics writer.** `record_request_projection` enqueues through the
  process-wide ring thread and waits for the attempt; there is no second
  direct-write path (ADR-0240).
- **`url` 2.5.9**: fixes RUSTSEC-2026-0592 (stack overflow on nested `blob:`
  URLs).

### Changed

- **Invariant registry cleanup.** Renamed colliding tags (`INV-CMDMSG-*`,
  `INV-CATALOGPIPE-*`, `INV-CATALOGSUMMARY-*`, `INV-INSTR-*`,
  `INV-THREADSSOT-*`, `INV-FOLDVIEW-*`), defined the previously phantom
  `INV-PAYLOAD-01/02`, and tightened
  `adr_invariant_tags_have_one_definition_site` to recognize heading and
  bullet leads and to count one site per ADR file.
- **ADR-0243 is disambiguated.** The catalog-summary decision is now ADR-0244;
  it amends ADR-0059 and migration 0002 rather than the migrations-baseline
  ADR-0189.
- **ADR-0236 is reconciled with ADR-0241.** Deletion semantics, the derived-row
  catch-up, and the `commit_receipts` role are stated as implemented.
- **ADR-0230 now states the adapter rule as implemented.** One adapter module
  owns both `McpTool` and `McpResourceTool`; `McpResourceTool` declares its
  access scope and every MCP text door is framed.
- **Compaction prompt scaffolds have one renderer.** `<conversation_to_compact>`,
  `<prior_summary>`, `<additional_context>`, and `<active_todo_list>` are
  produced by `tool::envelope::prompt_block`, which neutralizes terminators.
- **Removed the dead `SaveThreadAggregate` writer command.** Branch mutations
  already persist through the journal full-rewrite path and its projection.

## [0.0.97] - 2026-11-19

### Added

- **Gemini 4 Neon, Hydrogen, and Carbon model support.** Registered `gemini-4-neon`, `gemini-4-hydrogen`, and `gemini-4-carbon` across Google/Antigravity model tables, dialect tier lexicon, Google `ListModels` discovery, and Antigravity `-xhigh` effort suffix ordering (`GEMINI_LEVEL_XHIGH` ladder for Neon and Hydrogen).

### Changed

- **Spatial separation across TUI surfaces.** Replaced inline `|` pipe dividers with spatial gaps and tone separation across tool summaries, completion usage hints, composer recall/hints, toast actions, provider quota buckets, telemetry, and status lines.
- **Compact centered trust gate card.** Framed the pre-attach workspace trust gate as a compact centered card (`PANEL_MAX_WIDTH = 56`) on `theme.panel()` with inner padding and a `theme.raised()` decision band, matching `docs/reference/tui/trust-gate.md`.

## [0.0.96] - 2026-11-19

### Added

- **Declarative context engineering and prefix-drift inspection (`[INV-CTXSRC-01..07]`, `[INV-CTXPLAN-01..07]`).** Context sources now declare `Moment`, `Topic`, rank, stability, and budget ([ADR-0215](docs/adr/0215-context-sources-declare-moment-topic-rank-stability-and-budget.md)), prompt guidance branches on declared tool capability rather than hardcoded tool names ([ADR-0216](docs/adr/0216-the-prompt-branches-on-declared-tool-capability-not-tool-names.md)), and the assembled projection is inspectable with prefix-drift reporting ([ADR-0217](docs/adr/0217-context-projection-is-inspectable-and-prefix-drift-is-reported.md)).
- **`/context` is an inspector, not a wall of text.** A bare `/context` now opens `DialogKind::ContextPlan`: the request's token shape (instructions, history, tool schemas, temporary, and the residual between the per-block attribution and the measured region), every declared source in **emission order** with band headers, the selected block's exact rendered body expanded in place, every disclosed loss, and the prefix-drift verdict. The plan is queried over the wire (`AgentRequest::QueryContextPlan`), because a terminal client holds no `Agent`; the reply carries the rendered text of every active block, so "how much does this cost" and "what does it say" are one surface ([ADR-0220](docs/adr/0220-the-context-plan-is-a-wire-surface-and-its-dialog-is-a-projection-of-it.md)).
- **`overhead` names its layers.** `RequestTokenEstimate` carries `instructions_tokens` and `tool_schema_tokens` beside `history_tokens`, and `ContextTokenSnapshot` publishes both, so a nine-thousand-token tool surface no longer reads as a long prompt. `/stats` and the context inspector read the same numbers.
- **Contextual command palette (`Ctrl+P` / `Ctrl+Shift+P`).** The command palette is now a pure projection of active session context (`PaletteContext`), surfacing context-relevant actions first ([ADR-0218](docs/adr/0218-the-command-palette-is-a-pure-projection-of-context.md)).
- **The answer language is a declared session fact (`/language`, `agent.language`).** A session that started in Chinese used to drift into English: the prompt is English, every tool result and guard nudge is English, and a compaction rewrote the history into an English skeleton — while nothing ever stated which language the *answer* was in, so the only signal was a majority vote English always won. `response_language` in `agent.toml`, or `/language zh-CN`, now renders one `agent.language` block that names the language, exempts verbatim material (code, paths, command output), and declares the surrounding English **non-authoritative for language**. Undeclared renders nothing — the harness never invents a language. Subagents inherit the parent's handle ([ADR-0222](docs/adr/0222-the-answer-language-is-a-declared-session-fact.md)).
- **Bounded reachability fast-fail, selective pool flush, TCP keepalive, and owned client WebSocket liveness ([ADR-0224](docs/adr/0224-bounded-reachability-failure-keepalive-and-owned-client-websocket.md)).** Added `ProviderErrorKind::Unreachable` and `TransportError::Unreachable` backed by `netune::NetError::is_unreachable()`, capping consecutive offline attempts at `UNREACHABLE_MAX_ATTEMPTS = 3` in both principal rounds and subagent loops; configured 30 s Unix TCP keepalive across provider, `tool-web`, and MCP HTTP transports; flushed shared connection pools before retry backoff on connection-level faults (`Transport | Unreachable | Timeout`); migrated all `crates/nuo` client WebSocket links (`attach`, `remote`, `control`, `monitor`) from `tokio-tungstenite` onto `netune::WsSession` with 20 s Ping / 10 s Pong liveness; separated local vs remote TUI relink backoff (`10` vs `20` attempts) with `Esc`/`Ctrl+C` cancellation and live status feedback; and bounded `tool-web` header+body deadlines by `WebConfig::timeout_secs` with a single retry on transient transport or HTTP `502/503/504` failures.

### Changed

- **Migrated terminal substrate from `nuotc` / `crossterm` to `graticule` (`graticule-canvas` + `graticule-tty`) with all-motion hover ([ADR-0223](docs/adr/0223-graticule-substrate-vt-input-parser-and-all-motion-hover.md)).** Pure presentation crates (`ui-primitives`, `view`) depend strictly on `graticule-canvas`; `nuo` uses `graticule`'s single-reader `InputReader` and timeout-aware `VtParser` (20 ms `ESC` disambiguation, eliminating SGR split leaks and ghost `Esc` events without `SgrLeakGuard`), enabling `MouseMode::AllMotion` (`?1003h` + `?1006h`) with hover coalescing and redraw short-circuiting.
- **The Antigravity channel mirrors the decrypted `agy` 1.5.12 wire (`netune v0.1.2`).** Captured end-to-end through a transparent MITM relay (CONNECT proxy + locally trusted CA + live upstream forwarding), the shipped `1.5.12` / `1024904911` bundle's real business flow overturns the 1.5.9-era transport model: **every** Cloud Code lane — unary `/v1internal:*` calls and the model-streaming `v1internal:streamGenerateContent?alt=sse` (chunked upload) — is HTTP/1.1 (`http/1.1`-only ALPN) with the branded UA `antigravity/cli/1.5.12 (aidev_client; os_type=linux; arch=amd64; cl=1024904911; auth_method=consumer)`; `Go-http-client/2.0` now describes only the h2 telemetry lane (`play.googleapis.com /log`, the auto-updater), so the stream-lane UA override is removed and a relay-configured custom UA stays on every lane. `antigravity_tls_profile(is_stream)` resolves both lanes to `antigravity-cli-unary`, and the transport pairs that profile with netune's new `antigravity-cli` HTTP/1.1 wire profile (Go's `Host, User-Agent, Content-Length, sorted caller headers, Accept-Encoding` order, Title-Case, port-free `Host`) — netune gained that profile, the Go transport's `accept-encoding: gzip` offer (`ClientConfig::accept_encoding_gzip`, enabled on the Antigravity HTTP/1.1 pool with transparent decode), default-port stripping for `Host`/`:authority`, and the capture-arbitrated `signature_algorithms_cert` SHA-1 tail (`rsa_pkcs1_sha1`, `ecdsa_sha1`) in the Go `boringcrypto` ClientHello. The inference envelope now stamps `requestId` (`agent/{uuid}/{epoch-ms}/{uuid}/{counter}`) and `requestType: "agent"` on main agent turns — the 1.5.9-era claim that those fields were title/checkpoint-only no longer holds. The nuo-emitted ClientHello and decrypted head were byte-diffed against the capture: identical modulo per-connection randomness. `docs/reference/openapi/antigravity.yml` gains the decrypted-capture revision (transport correction, `requestId`/`requestType` facts, new unary verbs `listExperiments`/`fetchAdminControls`/`fetchUserInfo`/`recordTrajectoryAnalytics`, h2 telemetry framing re-verification, residual-divergence rewrite: the rustls-era divergences are gone with the owned engine).
- **The TabBar no longer carries a standing `F1 help` keycap.** The client row's right edge keeps only the conditional `[!N]` fault badge, returning 13 columns (keycap + legend gap) to the tab rail at every width. Help discovery moves to the empty-state carousel, which now rotates a `See every shortcut with F1 or Alt-h` page; `F1`, `Alt-h`, and `/help` are unchanged ([ADR-0219](docs/adr/0219-tabbar-carries-no-standing-keycap-and-help-discovery-moves-to-the-empty-state.md)).
- **The workspace trust gate is rebuilt as columns and bands.** Each offered asset is a row with its status right-aligned in its own tone (`changed` / `new` / `expired`) instead of `Project instructions  |  [Changed]`; sections are separated by one blank row and a raised band rather than a rule; the prompt is one line per reason class instead of four sentences; the workspace path appears only when a user-global asset makes the boundary the question; and the footer advertises `↑↓` / `Space` only when there is more than one row. Answers now map through the offered set, so a label naming an unoffered asset grants nothing ([ADR-0221](docs/adr/0221-the-trust-gate-is-composed-from-columns-and-bands.md)).
- **A closed question no longer carries a free-text row.** `QuestionModel::open_closed` is the shape for a decision over a known set (the trust gate); `QuestionModel::open` keeps the synthetic "Other" row for AI-authored `ask_user`. Suppressing it only at paint time left the highlight able to land on an unpainted row, where `Enter` submitted an invisible decision.
- **`/context --json` is now the complete machine form.** It serializes the same `ContextPlanView` the inspector renders — bodies included — instead of a body-less record projection. Two JSON shapes for one plan was the divergence hazard the whole inspection lineage exists to remove, and the body-less form answered strictly fewer questions ([ADR-0220](docs/adr/0220-the-context-plan-is-a-wire-surface-and-its-dialog-is-a-projection-of-it.md) §5).
- **Wire protocol 32.** `AgentRequest::QueryContextPlan` / `AgentResponse::ContextPlan` are new variants, `RequestTokenEstimate` and `ContextTokenSnapshot` gain fields, and `Resume::Tool` carries an owned name. A v31 peer cannot decode the variants and would read the unnamed layers as absent, so the floor moves with the ceiling; the census is renewed.

### Removed

- **The separate rendered-prefix snapshot.** `default_prefix_json` now carries every block's body, so the second golden pinned the same bytes twice. The invariant it existed for survives as an assertion: the bodies joined in emission order must equal `render_blocks(plan.fixed)`, byte for byte.
- **The session's second compaction pipeline.** `persistence::thread` still carried a complete, reachable-looking summarizer (`run_compaction`, `summarize_with_provider`, `serialize_for_summary`, `build_excerpt_summary`, `compact_messages`, `CompactionSelection`, `select_compaction*`, `SUMMARY_TEMPLATE`, …) with **no production caller** — the live path is `CausalCompactor` → `split_compaction::compact_facts`. Its "respond in the same language" prompt was also why the missing language requirement looked handled. Deleted outright, along with its duplicated `ContextProjectionResult` (the session now re-exports `protocol::ContextProjectionResult`).

## [0.0.95] - 2026-11-18

### Fixed

- **Large-window models no longer compact at ~10% of their window.** A hidden default `max_input_tokens = 128000` capped every model, so a 1M-token model compacted at ~109k tokens while the status bar showed ~11% used. Context thresholds now derive only from the active model's declared window (1M → compaction near 850k) ([ADR-0214](docs/adr/0214-context-thresholds-follow-the-model-window-and-are-not-user-configuration.md)).

### Removed

- The user-facing `agent.toml [context]` policy (watermarks, `max_input_tokens`, enable flags, protect budgets, schema version), `ContextPolicy`/`WatermarkPolicy`, and the unused offline `migration_policy` converter. Existing `[context]` sections and legacy `compaction*` keys are ignored with a warning and dropped on the next config save.

## [0.0.94] - 2026-11-18

### Added

- **Shell-aware command permissions over role-scoped SQLite rules.** `execute_command` inputs are tokenized with quote-aware shell parsing: chains and pipelines (`&&`, `||`, `;`, `|`, newlines) are evaluated segment by segment, redirections/substitutions/subshells/execution-hijacking env overrides never match prefix rules, and a trailing-`*` rule (`cargo test *`) matches only hazard-free simple segments on a word boundary. Interactive approvals now distinguish `Always` (persists the suggested prefix, e.g. `cargo test *`) from `AlwaysExact` (persists the literal command) ([ADR-0212](docs/adr/0212-shell-aware-command-permissions-and-role-scoped-sqlite-store.md)).
- **Role- and workspace-scoped permission persistence in `nuo.db`.** A `STRICT` `permission_rules` table (migration v3) replaces the per-project `permissions.json` file. Rules are keyed by `(role_id, scope_kind, workspace_key)`, workspace-free roles (`ops`, `philosophist`) can now persist `Always`, global rules are inherited by workspace scopes, and `last_used_ms` is updated through a debounced fire-and-forget writer command.
- **Zero-prompt safe read-only inspection.** `execute_command` auto-admits provably read-only workspace commands (`ls`, `cat`, `rg`, `git status/diff/log/show`, `cargo metadata/tree`, version queries, …) after every hard-deny gate, with shell variables (`$VAR`, `${VAR}`, `%VAR%`), Windows drive/UNC paths, and mutation flags (`date -s`, `hostname <name>`) rejected.
- **One discovery tool.** `find_files` now owns shallow directory listing (`max_depth=1`), tree previews (`max_depth=2`), recursive globs, exclusions, entry-kind and sort filters, and ignore visibility over one ignore-aware walker ([ADR-0213](docs/adr/0213-read-is-file-only-and-find-files-owns-directory-discovery.md)).
- **PDF page ranges.** `read.pages` accepts `N`, `N-M`, `N-`, and `-M`; out-of-range starts are typed failures and truncated results report the next unread page.
- **Provider-owned custom catalog discovery.** Codex/ChatGPT Plan, Copilot, DeepSeek, Qoder, and Antigravity catalogs are implemented in their provider crates behind an opaque `RemoteCatalogSource::Custom(id)`; `provider-catalog` is vendor-neutral and depends on no provider crate. The CodeBuddy auth/CN/INTL crates are merged into `provider-codebuddy`.

### Changed

- **`/auto-approve` is the canonical posture command** (`/unattended`, `/auto`, `/delegate`, `/autopilot`, `/yolo` remain aliases; `--auto-approve` is canonical with `--unattended` still accepted). Auto-approve bypasses interactive confirmations in-flight without persisting allow rules, while `[permissions].deny`, hook, disabled, and bash hard-deny decisions remain enforced.
- **`read` is file-only.** A directory path returns a typed error that directs the model to `find_files(max_depth=1)`; `read` arguments now mean lines (and PDF pages) only. `ToolOutput::Listing` carries `truncated`/`hint` instead of directory paging coordinates ([ADR-0213](docs/adr/0213-read-is-file-only-and-find-files-owns-directory-discovery.md)).
- **Persistence throughput and write granularity.** Read-only connections are pooled with their prepared-statement caches, the writer/readers use a larger page cache and `mmap`, WAL uses SQLite's recommended `synchronous=NORMAL`, and session commits distinguish `MetadataOnly`, `Delta`, and `FullRewrite` so metadata updates never rewrite transcript lineage.
- **Protocol 31.** `PermissionDecision::AlwaysExact` and `PermissionRequest.suggested_scope` extend the permission negotiation; custom catalog sources serialize as `None` on the wire so the protocol remains vendor-neutral. The floor moves with the ceiling.

### Removed

- `permissions.json` and its persistence plumbing (`ProjectPaths`, `NoProjectStorage`, `Agent::set_project_root`); legacy files are not auto-imported ([ADR-0212](docs/adr/0212-shell-aware-command-permissions-and-role-scoped-sqlite-store.md)).
- The `read` directory-listing branch and `ToolOutput::Listing`'s `offset`/`next` paging coordinates.
- The split `provider-codebuddy-auth` / `provider-codebuddy-cn` / `provider-codebuddy-intl` crates.

## [0.0.93] - 2026-11-17

### Added

- **Deferred tool discovery (`tool_search`) and `ToolExposure`.** Tools now declare `Direct`, `Deferred`, or `Hidden` exposure ([ADR-0208](docs/adr/0208-tool-contract-validation-snapshots-and-deferred-discovery.md)). MCP tools default to deferred (opt-out via `defer_tools = false`) and are activated per-session via `tool_search` using BM25F field-weighted ranking without disturbing the stable direct prefix.
- **Typed structured/media tool outputs and compiled schema validation.** Added `ToolOutput::Structured` and `ToolOutput::Media`, compiled JSON Schema input/output validation and unambiguous argument coercion (`jsonschema 0.61`) at the dispatch boundary, and immutable per-request `ToolSnapshot` catalogs.
- **MCP progress, cancellation, and resource parity.** Stdio and Streamable-HTTP MCP requests run concurrently without holding the transport lock across awaits, propagate `notifications/cancelled` and `notifications/progress`, re-initialize on HTTP `404` session expiry, route `tools/list_changed` / `resources/list_changed` / `prompts/list_changed`, and expose `resources/list` and `resources/read` ([ADR-0210](docs/adr/0210-mcp-cancellation-and-progress.md)).
- **Declarative `[permissions].deny` enforcement (`DenyPolicy`).** Config-level deny rules now hard-refuse matching tool scopes ahead of interactive confirmation prompts.

### Changed

- **Single `Tool::execute` contract and bounded previews/errors.** Replaced `parameters()` with `parameters_schema()`, made `Tool::preview` async with bounded windowed diffs (8 MiB input cap, 5 s wait), and capped tool error payloads at 8 KiB with full spooling.
- **Off-thread bounded `read` pagination.** Moved `read` filesystem probing and line scanning onto `spawn_blocking` with cancellation checks, a 64 MiB scan budget, and sparse 1 MiB checkpoint resumption ([ADR-0209](docs/adr/0209-read-pages-run-off-thread.md)).
- **UTF-8 safe truncation** in persistence thread observation previews and `/jobs` output summaries.

### Removed

- Removed legacy `Tool::call` / `call_structured` / `call_structured_with_events` entry points and dead `CommandTool`, `DynamicTool`, `McpTool`, `ToolRegistry`, and `ApprovalHandler` surfaces ([ADR-0208](docs/adr/0208-tool-contract-validation-snapshots-and-deferred-discovery.md)).

## [0.0.92] - 2026-11-17

### Changed

- **netune v0.1.1 GA alignment.** `netune` and `netune-trace` move from `v0.0.32` to `v0.1.1`. The transport now builds production clients through `Client::builder()` so the rustls ALPN offer follows `enable_http2` (a directly constructed `TlsRouterConnector::new` offers HTTP/1.1 only), replaces `ClientConfig` struct literals with `with_*` builders now that the type is `#[non_exhaustive]`, and drops the `Client<C>` connector type parameter because netune erased it. The shared clients keep Nuo's total-budget policy with `request_timeout(None)`: non-streaming model calls pass their own 300 s deadline, while a streaming turn deliberately has no overall deadline. Because netune's 30 s default response-head bound would otherwise cut off a non-streaming answer before its 300 s budget, the shared clients align that bound with the same 300 s and leave the 60 s body-idle bound as the streaming liveness check. netune v0.1.1 declares `rust-version = 1.95`, so the workspace MSRV moves from 1.89 to 1.95.
- **Trace schema v3 keeps Nuo's endpoint metadata outside the transport envelope.** netune 0.1's `RequestTrace` no longer carries `attempt`/`endpoint`; `AttemptTrace` now pairs the transport envelope with Nuo's `EndpointRef` (`provider`, `model`, `authority`) at the attempt sink, joined by the same `trace.meta.id`. Failed and timed-out attempts rebuild the envelope with `RequestTrace::new` instead of a struct literal.
- **Body failures are `AttemptError`s.** netune 0.1 returns the terminal snapshot with a body failure, so `NetTransport` publishes that exact evidence instead of rebuilding it; a caller-side body deadline still yields its own terminal diagnostic and trace. Unknown future `DiagnosticPhase` and `RetryVerdict` variants are mapped fail-closed.

## [0.0.91] - 2026-11-16

### Changed

- Updated `netune` and `netune-trace` dependencies to `v0.0.32` (`netune-tls` driver slice panic fix, TLS 1.2/1.3 hardening, typed connect/resolve errors).
- Consolidated effort/protocol capability configuration, provider request handling, tool-fs/tool pipeline surfaces, and notice/diff overlay tests.

## [0.0.89] - 2026-11-15

### Changed

- **netune v0.0.29 alignment.** Migrated `TlsConnector` callers to `TlsRouterConnector`, split `antigravity-cli` into `antigravity-cli-unary` (`http/1.1` only, routed through a dedicated `enable_http2: false` shared client) and `antigravity-cli-stream` (`h2, http/1.1` paired with `go-nethttp`), and updated `Cargo.lock` to netune `v0.0.29`.
- **Workspace crate layout & protocol v30.** Finalized the crate directory/package rename across the workspace, bumped `PROTOCOL_VERSION` / `MIN_PROTOCOL_VERSION` to `30` with a renewed wire census, and brought ADR-0193–0207, rustdoc links, and formatting into compliance with all CI gates.

## [0.0.88] - 2026-11-15

### Changed

- **The durable schema is a single immutable baseline plus numbered migrations.** The 38-step replay chain, its `if migration.version == N` dispatch ladder, conditional interim repairs, and the `thread_revisions`/`asset_attestations` scaffolding are deleted. A fresh database applies `migrations/0001_baseline.sql` once; later changes are new numbered artifacts. This is a clean break: databases written by the retired chain have no `schema_migrations` ledger and are refused with a path-bearing error instead of being migrated ([ADR-0189](docs/adr/0189-immutable-baseline-plus-numbered-migrations.md)).
- **Migration v2 removes derived thread columns.** `threads.msg_count` and `threads.last_user_prompt` duplicated the fact log and could disagree with it. The list projection now derives both from `causal_nodes`, and the role lookup is case-insensitive (`Role` serializes capitalized). This is the first real upgrade through the new runner and exercises its backup path.
- **Pending migrations snapshot the database first.** An existing database is copied with `VACUUM INTO` to `<db>.pre-v<N>.<timestamp>.bak` before any pending migration; a failed snapshot refuses the upgrade ([ADR-0191](docs/adr/0191-persistence-failure-is-fail-fast-without-a-database-cli.md)).
- **`role_memory.db` is versioned too.** The runner is schema-agnostic; role memory has its own baseline, catalog, ledger, checksum, backup, and structural verification instead of `CREATE TABLE IF NOT EXISTS` on every open ([ADR-0192](docs/adr/0192-every-durable-sqlite-file-has-a-versioned-schema.md)).
- **The schema is verified structurally on every open.** The live `sqlite_master` (tables, indexes, views, triggers, constraints) is compared byte-for-byte with an in-memory build of the compiled catalog; a missing, extra, or edited object refuses the open and names the object and database path. The baseline uses `STRICT` tables, `json_valid` checks on JSON columns, explicit foreign-key cascades, and `thread_id` for fact/projection scope ([ADR-0190](docs/adr/0190-schema-integrity-is-verified-structurally-at-open.md)).
- **`read` extracts text-layer PDFs instead of rejecting them.** PDF detection stays a content check (`%PDF-` in the first KiB, never the extension), and extraction runs behind an injected host `DocumentExtractor`: 64 MiB source, 1,000 pages, 4 MiB text, and a 30-second wall clock. The result is the existing line-numbered `Code` shape with `[page N]` provenance; encrypted, malformed, and scanned PDFs remain typed failures with no OCR fallback. The filesystem tool crate links no PDF parser ([ADR-0193](docs/adr/0193-pdf-reads-are-bounded-text-extraction-through-a-host-document-seam.md)).
- **No `nuo db` administration surface.** There is no `db status/check/repair/backup/migrate` command. Persistence failures are fail-fast, path-bearing errors handled through the existing session-preparation path; recovery is a file-level backup or moving the database aside ([ADR-0191](docs/adr/0191-persistence-failure-is-fail-fast-without-a-database-cli.md)).

### Removed

- The `v01_v15`, `v16_v25`, `v26_v30`, and `v31_v35` migration modules, the version-dispatch ladder, the interim-v5 repair, the `sessions` schema guard, the migration catalog fingerprint, and the legacy usage-ledger importer.

### Security

- **Dependency advisories cleared for the production cut.** `rusqlite` moves from 0.31 to 0.41, bundling SQLite 3.54.1 and closing RUSTSEC-2026-0459; `rsa` moves from 0.9 to 0.10, closing the Marvin timing advisory (RUSTSEC-2023-0071), and the Qoder PKCS#1 v1.5 padding now comes from the OS CSPRNG instead of the non-cryptographic `fastrand` state. `rustls` moves to 0.23.46, `rustls-webpki` to 0.103.17, `tokio` to 1.54.1, and `webpki-root-certs` to 1.0.12. The declared MSRV is now 1.89: `rusqlite` 0.41 requires it, and the workspace already used let-chains (1.88).
- **`rustix` moves to 1.1.6.** Closes RUSTSEC-2026-0486 (unsound zero-length xattr buffer) on the terminal/clipboard path.
- **PDF parsing adds one unmaintained-dependency warning.** `pdf-extract` pulls `ttf-parser`, which RustSec marks unmaintained (RUSTSEC-2026-0192, no fixed upgrade). It is not a known vulnerability, and the parser stack is confined to `nuo-host` ([ADR-0193](docs/adr/0193-pdf-reads-are-bounded-text-extraction-through-a-host-document-seam.md)).
- **The repository carries its MIT license text.** `LICENSE.md` is added at the root; every `Cargo.toml` already declared `license = "MIT"`.

## [0.0.87] - 2026-11-14

### Changed

- **Thread is the durable SSOT; SessionIR is deleted.** Thread commands cross one receipted store door (command receipts, fencing leases, and blob liveness), branches are cursors over an append-only fact log, and the transcript is a projection. The session-IR compiler, context-lifecycle checkpoints, and the old durability record/sink path are gone, request assembly uses the request-plan region/block containers, and `PROTOCOL_VERSION` moves to 29 with no compatibility lane ([ADR-0172](docs/adr/0172-request-plan-containers-are-regions-and-blocks-are-boundaries.md), [ADR-0173](docs/adr/0173-thread-is-the-durable-ssot-branch-is-a-cursor.md), [ADR-0174](docs/adr/0174-thread-command-receipts-fencing-leases-and-blob-liveness-share-one-durable-door.md), [ADR-0175](docs/adr/0175-session-ir-is-deleted-and-the-transcript-is-a-projection.md)).
- **The test pyramid is explicit and nextest-only.** A publish-free root `nuo-tests` host owns the single integration and E2E entries, large inline test modules moved to sibling `tests.rs` files, shared sandbox/mock-provider/CLI helpers live in `nuo-test-support`, and CI runs unit, integration, E2E, and architecture gates as separate nextest profiles ([ADR-0178](docs/adr/0178-layered-test-architecture-and-hermetic-e2e-boundary.md)).
- **One `read` capability replaces `read_text` + `read_image`.** The model-facing surface is now `read` (`path`, `offset`, `limit`). It dispatches internally by filesystem kind and magic bytes: text pages are capped at 2,000 lines / 50 KiB / 2,000 chars per line, directories list one level with deterministic pagination, PNG/JPEG/GIF/WebP return typed `ToolOutput::Image` payloads, and NUL-bearing, invalid-UTF-8, and PDF files are reported instead of decoded. The ghost `read_image` capability is gone; `find_files` and `search_text` remain separate query tools ([ADR-0176](docs/adr/0176-read-is-one-capability-with-bounded-content-dispatch.md)).
- **`edit_text` retries with a unique line-window normalization.** Exact matching stays first; when it misses, CRLF/trailing-whitespace/typographic differences are folded at whole-line granularity, never by rewriting unmatched bytes and never by ignoring leading indentation. `replace_all` is explicit, normalized matches are disclosed in the patch warnings, and preview/execution still share one pure matcher ([ADR-0177](docs/adr/0177-edit-matching-is-exact-first-with-a-unique-line-window-normalization.md)).
- **Workspace topology is cached by root-manifest mtime.** The system-prompt section no longer re-reads every explicitly listed member manifest on every model request; one `stat` invalidates the cache.

### Fixed

- **Ghost built-ins and duplicate registrations are gone.** `use_skill`/`list_skills` are no longer `BuiltinTool` variants — they were implemented but never installed in any toolset, so the enum advertised capabilities the runtime could not produce. Their structs remain programmatic utilities (`/skills` uses `ListSkillsTool` directly), not model-facing tools. The persistence `recall_memory` implementation and the direct `code_query` insertion were removed in favor of the self-registered port/factory paths, so each capability has exactly one producer. `search_text` now emits structured `ToolOutput::Matches` instead of a formatted string, making the variant live ([ADR-0179](docs/adr/0179-one-capability-one-producer-and-no-ghost-builtins.md)).
- **Background sub-agent rejection no longer points at nonexistent `execute_command` modes.** The message now says only that the child runs inside the calling turn.

## [0.0.86] - 2026-11-13

### Fixed

- **Deleting a thread no longer fights its append-only workspace journal.** `workspace_effects.thread_id` declared `ON DELETE CASCADE` while the journal's no-delete trigger correctly refuses every row delete (`[INV-EFFECT-01]`), so any thread that had journaled a file mutation could never be removed — `nuo thread rm` reported `workspace journal rows are append-only` per thread. Migration 33 rebuilds the table without the foreign key: the observation and its thread id survive as evidence, while the completed, un-reversed pre-image bytes are expired on thread deletion so the CAS collector can reclaim them. A direct `DELETE FROM workspace_effects` is still refused.
- **`saving request` no longer pays for the whole FTS index.** Migration 28 dropped four FTS trigger names but the thread-canonical rebuild had re-created the membership pair as `trg_entries_membership_*`, so every commit still indexed FTS inline and a full transcript rewrite ran `DELETE FROM fts_entries WHERE session_id = ?` against an `UNINDEXED` column — a full scan of ~400 k rows / ~1 GB of FTS state. On the live database that scan took 8–9 s on a new session's first save, which is exactly the `● saving request` stall. Migration 31 drops every transcript trigger that writes the derived FTS table, and the derived reset/delete paths now enumerate the session's membership rowids (`[INV-DERIVED-06]`) while they still exist. A measured 570-message full rewrite drops from 8.4 s to 0.2 s; a new session's first save from ~150 ms to ~30 ms. Schema v31 ([ADR-0158](docs/adr/0158-derived-indexes-are-built-off-the-commit-path-from-durable-cursors.md)).
- **Binary-drift detection survives the Layer-0 split.** `nuo-protocol` had reimplemented the ADR-0021 image digest as a hash of only the first 8 KiB, while the server publishes the canonical length-plus-sampled-windows digest from `nuo-host`. The two values could never match, so a server running the very same installed binary was refused as a stale rebuild and `nuo` could not open. The client now computes the image verdict with `nuo-host`'s canonical digest and passes it into the protocol layer, which stays free of filesystem I/O. Mismatch and detach guidance now names the real CLI verb: `nuo server stop` / `nuo server start`.

### Changed

- **Role workspace policy is explicit and thread scope is write-once.** `RoleWorkspace::None` becomes `Unbound` (serde still writes/accepts the historical `"none"`, and accepts `"unbound"`), and `CustomRole::workspace` is a plain policy with `inherit` as the serde default instead of `Option<RoleWorkspace>` — the old encoding had two `None`s with opposite meanings. Built-in roles now expose `workspace_policy()` and `requires_workspace()` is derived from it, so the manifest and resolver cannot drift. A thread's role and resolved workspace are immutable for its lifetime: `/role` resumes or starts a thread owned by the target role instead of rebinding the current transcript, and schema v32's `trg_thread_policy_scope_immutable` enforces the rule for every writer. `Fixed` workspace paths must be absolute ([ADR-0170](docs/adr/0170-role-scoped-thread-history-and-workspace-binding.md)).
- **Thread bulk scopes are role-first.** `nuo thread ls/stop/rm` now take `--workspace <path>` as a second stage that requires an explicit `--role` (the default role is not enough) to select another binding for an `inherit` role (refused for workspace-free roles, confirmed for fixed ones) and `--global` for the explicit every-role × every-binding admin scope; `--all-workspaces` is retired in favour of `--global`. `--all-roles` remains the every-role-in-one-workspace expansion, and `--all` remains "all threads in the resolved scope". This removes the ambiguity where adding `--all-roles` silently changed the workspace dimension too ([ADR-0171](docs/adr/0171-thread-removal-is-durable-and-server-owned.md)).

## [0.0.85] - 2026-11-12

### Changed

- **Dependency and build-profile hygiene.** Inline `http`, `regex`, and `hex` requirements now resolve through `[workspace.dependencies]`, and unused direct and dev dependencies (`pulldown-cmark`, `glob`, `inventory`, `url`, `bytes`, `toml`, `mockito`, plus unused `tokio`/`tempfile` edges) are removed. Catalog discovery tests take `test-path-override` through the `nuo-persistence` façade instead of depending on `nuo-host` directly. Capability features now match call sites: `arboard` drops `image-data`, and `image` decodes only JPEG/PNG. External dependencies build at `opt-level = 1` in dev/test, while release artifacts use thin LTO, one codegen unit, and stripped symbols. `nuo-guardrails` scopes its panicking-clippy allowance to test builds.

## [0.0.84] - 2026-11-12

### Added

- **OpenDesign Cloud API provider.** The new `opendesign` channel (`providers/nuo-provider-opendesign`) targets the account-scoped gateway at `https://amr-link.open-design.ai/v1` over OpenAI Chat Completions with an `sk-amr-…` API key. It seeds the Go/Design Plan rows (DeepSeek V4.1 Flash and Eco, V4 Flash/Pro, Claude Haiku 5.5, GPT-6 Luna, GLM-5.3 Flash/FlashX, Kimi K2.7 Code, MiMo V2.6, MiniMax M3.1 Flash, Hunyuan H4 Preview), declares the probed effort ladders for gateway-specific rows while reusing the shared model baselines for ids other providers already own, and keeps the live `/v1/models` catalog authoritative for membership. The connection preset is offered in `/connections` and the OpenAI-compatible catalog parser now reads the gateway's nested `metadata.context_limit` / `output_budget` / `architecture.input_modalities` fields.

### Changed

- **netune v0.0.28: consumer seams without a wire change.** The dependency moves from v0.0.27 to v0.0.28, which exposes the exact negotiated ALPN name beside the trace enum, resolves and confines a QUIC authority inside the connector's attempt, and adds a head-only HTTP/1.1 writer for caller-owned header sets. Nuo's egress is netune's shared HTTP/1.1 + HTTP/2 request path, so the release changes no request bytes here: the QUIC and head-only seams have no call site in this workspace, and raw ALPN stays a connector-level seam rather than entering `TransportTimings` ahead of a consumer. The v0.0.27 diagnostic evidence contract (`AttemptError`, `TraceSnapshot`, stable codes) and the 10 s handshake bound are unchanged.
- **`nuo-protocol` is Layer 0 again.** The crate no longer depends on `nuo-provider`, `nuo-host`, `nuo-mcp`, `dirs`, netune, arboard, or notify. Provider-neutral contracts moved down into it: secrets and endpoint identity, effort/reasoning/tuning, instructions, prompt cache, pricing, model/effort/provider catalogs, conversation revisions and continuation state, wire surfaces/dialects, provider/auth/error vocabulary, and the `Provider` execution trait. `nuo-host` and `nuo-provider` now depend downward on `nuo-protocol` and re-export the moved paths for source compatibility. `TransportDiagnostic` crosses into the protocol as pure data, so `ProviderError` remains usable by persistence and UI without linking the network stack. The dependency invariant is pinned by `crates/nuo-protocol/tests/layering.rs`.
- **Protocol 27 (ADR-0171).** `ControlReply` carries an optional JSON `payload` for data-bearing control verbs (`ListThreads`, `StopThreads`, `PurgeThreads`, usage/endpoint reports). The wire census is renewed with the bump.

## [0.0.83] - 2026-11-12

### Changed

- **netune v0.0.27: failure evidence crosses the transport boundary.** Nuo now consumes netune 0.0.26's diagnostic spine instead of reducing every attempt failure to a message. `TransportError` carries a bounded `TransportDiagnostic` — the stable `DiagnosticCode`, phase, retry verdict, bounded message, real trace id, and drop counts — and `ProviderError` preserves it across the harness, rendering the code beside the message. `send_traced` failures and body-stream failures publish their `TraceSnapshot` to the attempt sink before returning, so a failed attempt is observable through the same channel as a successful one; a caller-side deadline records `NET-E-TIMEOUT` with the last observed phase rather than discarding the collector. The hand-built placeholder `TraceId::new("transport")` is gone: schema-v2 envelopes come from the collector's `TraceMeta`. Control-plane, MCP, web, and remote-skill call sites append the code and trace id when they flatten an attempt error to a string ([ADR-0169](docs/adr/0169-netune-failure-evidence-crosses-the-transport-boundary.md)).

## [0.0.82] - 2026-11-10

### Changed

- **netune v0.0.25 bounds every outbound establishment phase nuo reaches.** The dependency moves from v0.0.9 to v0.0.25, so all provider, control-plane, web, MCP, and remote-skill egress inherits one 10 s handshake budget across TLS, the HTTP/2 preface + SETTINGS exchange, proxy tunnels, WebSocket upgrades and SOCKS5 UDP associate. Expiry is a retryable `connect` failure naming the phase, so a peer that accepts TCP and stalls is no longer reported by a streaming watchdog as a generation failure; the HTTP/2 response header-block limit (raw block and decoded list) and target-authority validation before a request line or `Host` header are inherited too. `https://` proxy URLs are refused by the substrate rather than silently downgraded to plaintext; nuo does not configure a proxy, so this is a closed escape hatch rather than a behaviour change.
- **Tiered observation replaces the shared recorder.** The transport no longer holds an `Arc<Mutex<Recorder>>` or manufactures `RequestTrace` envelopes. Provider attempts own a `TraceCollector` and delegate byte observation to netune's `Observation::Traced` tap, because `dns_us`/`tcp_us`/`tls_us` and stream readiness are derived from the same protocol timeline; control-plane calls keep a small collector only to name the phase a timeout interrupted. Calls that never consume a trace (MCP, remote skills, web fetch) inherit netune's `Observation::Counters` default, so they read no clock and allocate no ring; the shared client states that policy explicitly. The whole-attempt sink now receives the response body's own envelope, so a trace carries the negotiated `ConnectionIdentity`, the schema version, and the fidelity its tap actually produced (L1 for HTTP/1.1, L0 for HTTP/2) instead of a hard-coded `l1`. Pool assertions use the typed `PoolKey`.
- **The wire census records shape, not only member names.** `wire-census.txt` now stores a SHA-256 digest of each wire type's normalized declaration in addition to its member list, including the nested `RoundScope` and `TurnContext` declarations, so a field/type/serde-attribute change cannot hide behind an unchanged outer type name. The ignored `bless_wire_census` test remains the only writer ([ADR-0136](docs/adr/0136-wire-drift-is-a-frame-not-a-disconnect.md) 2026-11-10 amendment).

### Fixed

- **Turn-scoped events carry their own context, so re-attachment cannot lose the sweep.** `AgentResponse::Round` now carries `RoundScope::Turn { context, event }`; `RoundEvent::TurnStarted` and `StreamDiscard` are unit markers and the context names the attempt, its 0-indexed turn, and the turn's single send time. The shell deletes `positions_by_session` and `turn_sent_at_by_session`; a mid-stream attach no longer depends on having observed `TurnStarted`, and a retried attempt always sweeps the failed attempt's trailing provisional rows — text, reasoning, and still-`Ingesting` tool steps — before committed dialogue. This is a clean wire break: `PROTOCOL_VERSION`/`MIN_PROTOCOL_VERSION` move to 26, with no compatibility lane ([ADR-0168](docs/adr/0168-turn-scoped-events-carry-their-own-context.md), [ADR-0167](docs/adr/0167-a-discarded-attempt-carries-its-own-position.md)).

## [0.0.81] - 2026-11-08

### Fixed

- **A tool call has one identity, so a retry or a reconnect can no longer leave a wall of `receiving input` rows.** The pipeline previously modelled one call under three identities — the provider id, a dispatch-time `call_{uuid}`, and a process-local `announcement: u64` — and the frontend inferred the pre-dispatch state from an *empty call id*. The announce → collapse → result handshake was then a chain of lookups with different tie-breaks (`rfind` for a pending announcement, forward-scan for a result), so a duplicate announcement inserted a second row that never terminalized, and a retraction that was lost with a dropped link could not be recovered by the reconnect. `ToolCall.id` is now the single identity: the harness mints it at the first named fragment (or adopts the provider's), and every later event — progress, dispatch, stream, preview, result, retraction — carries it. The transcript reducer is idempotent and monotone in that id (`ToolStepUpsert` replaces `ToolStart`/`ToolAnnounce`/`ToolCallCollapse`), retraction removes only a still-`Ingesting` row, and a round boundary with the harness idle sweeps every provisional row — no translator-local state, so it survives a relink. Every abort path retracts, including the loop hard stop. This is a clean wire break: `PROTOCOL_VERSION`/`MIN_PROTOCOL_VERSION` move to 24 and `ToolAnnouncementsRetracted { announcements }` becomes `ToolCallsRetracted { ids }` ([ADR-0166](docs/adr/0166-a-tool-call-has-one-identity-and-the-tool-step-reducer-is-idempotent.md)).

## [0.0.80] - 2026-11-08

### Added

- **Instructions come from three sources through one pipeline.** System sections, cross-project `[[instructions.user]]` entries in `agent.toml`, and trusted project files under `.nuo/instructions/**` share one registry, one selector matcher, one ordering rule, and one protocol projection. `[model_guidance]`, its resolver, and `RouteSettings::model_guidance` are removed; existing tuning moves to the user source. The model-request module is renamed `instruction.rs` with no aliases ([ADR-0164](docs/adr/0164-instructions-are-one-pipeline-over-system-and-project-sources.md), [ADR-0165](docs/adr/0165-user-instructions-absorb-model-guidance-as-the-user-source.md)).
- **`nuo thread rm --all [--force]` purges every live thread.** The CLI reads the snapshot it already exposes and issues one existing `KillThread` per id over the trusted control channel, so purge adds no wire instruction, no new persistence path, and no bypass of the single-writer invariant ([ADR-0161](docs/adr/0161-thread-purge-is-a-client-side-orchestration-over-the-existing-kill-contract.md)).

### Fixed

- **A stream restart no longer replays a visible attempt.** Attempts are classified by whether they emitted visible output (an assistant text delta, a reasoning delta, or a tool-call announcement). Silent retries spend `[resilience] retry_max_attempts` (default 30); restarts after visible output spend `[resilience] stream_restart_max_attempts` (default 3, `0` ends the round), and the failed visible attempt is discarded rather than replayed over its own partial transcript ([ADR-0162](docs/adr/0162-stream-restarts-are-a-separate-budget-and-visible-attempts-are-discarded.md)).
- **Tool-call argument streams are loop-guarded.** `StreamLoopChannel::ToolCall` and a bounded `tool_input` tail feed the same `StreamLoopDetector` and Stream Sentinel as prose, so a degenerating argument stream is caught without capping legitimate multi-file batches; batch size stays the model's decision and the unused `nuo_tool::ToolPolicy` is deleted ([ADR-0163](docs/adr/0163-tool-call-argument-streams-are-loop-guarded-and-batch-size-is-the-models-decision.md)).

## [0.0.79] - 2026-11-08

### Fixed

- **A cyclic causal graph could consume all available memory and kill the server.** A whole-transcript mirror repair advanced `causal_seq` by one drain batch instead of to the rebuilt end, so the next batch re-mirrored rows that already existed; the mirror's upsert then rewrote their `parent_id` to the newest node, pointing the chain's head into its own tail. `linear_path` followed the cycle without a visited set — the live server reached 22.9 GB RSS and was OOM-killed mid-turn, which is what made `saving request` sit and the client die. Lineage is now write-once (a conflict fills only a `NULL` parent), a rebuild moves the cursor to the rebuilt end, and every walk terminates on a revisit ([ADR-0159](docs/adr/0159-causal-lineage-is-write-once-and-derived-views-repair-on-read.md)).
- **Corrupted derived graphs repair themselves.** A flush probes for a lineage edge that is not append-ordered (a forward/equal parent, an orphan parent, or a self-edge) and for lost coverage (the graph's newest seq is behind the transcript's last mirrorable entry), then rebuilds from the durable transcript even when the cursors claim full coverage. A bounded online scrub (32 sessions every 5 s while the writer is idle, resumable cursor in `derived_meta`) runs the same routine, so the 34 damaged sessions and any future damage heal without a startup scan or a one-off migration. A rebuild also clears the dangling `threads.active_leaf` instead of resolving an empty active branch.
- **Derived-index batches are one transaction.** Graph rows, cursor, FTS rows, and the pending row describe a single position; committing them statement-by-statement paid an fsync per row on a `synchronous=FULL` connection (a 926-node rebuild was ~900 commits) and could leave the cursor disagreeing with the rows after a crash. A guard rolls the transaction back if the work unwinds.
- **Compaction is now one durable transcript fact.** A typed `EntryPayload::Compaction` carries the horizon structure (first kept node, split parent, folded boundary, files), and the causal `Compaction` node is derived from it by the normal drain. `commit_compaction` writes the checkpoint entry and the `Compact` directive in one transaction and writes no graph row; the previous two-write commit (and its crash window) is gone. A checkpoint is reconstructed from the transcript after any derived-state loss ([ADR-0160](docs/adr/0160-compaction-is-a-transcript-fact-and-the-causal-node-is-a-derive.md)).
- **Compaction honors its horizon.** The IR compactor walked `linear_path`, which ignores `state.compaction_horizon`; because the kept tail's head keeps its parent pointing into the folded chain, every later fold re-read and re-summarized the archived prefix. It now walks `resolve_active_branch`, carries the previous summary and file manifest forward from the horizon, and a target that fits the active path produces no second fold.
- **A fold now has a post-condition.** The tail is bounded by the gate minus the request overhead and the summary budget, the summary is clamped to 2 000–24 000 tokens after either summarizer, and `find_cut_point_nodes` keeps *at most* the tail budget instead of at least the target. A fold that cannot reach the gate reports `CompactionInsufficient` (warning + `AgentNotice`) instead of silently re-triggering on the next send.
- **Schema v29.** Adds `derived_meta` (scrub cursor) and clears `threads.active_leaf` for main-line (`trunk`) sessions; the version gate refuses older binaries. No transcript facts are rewritten and the live database has zero checkpoint entries to convert.

## [0.0.78] - 2026-11-07

### Fixed

- **Turn persistence is O(delta) by contract, not by inference.** `commit_turn` deep-compared the caller's whole window against the durable projection on every commit to decide append-vs-rebuild. The caller now declares `CommitBasis::{Appended, Reprojected}` (`Reprojected` is set only when a context projection rewrote committed messages) and the store verifies an append claim with a single tail comparison. The causal mirror's cross-save linkage is now proved: a coverage probe detects an empty/truncated/rewound graph and rebuilds it from the durable transcript inside the same transaction, instead of linking a tail onto nothing. The blob ledger reuses the hashes the row write already computed instead of decoding every image twice, and a failed publish no longer records a reference ([ADR-0155](docs/adr/0155-turn-persistence-is-o-delta-and-storage-maintenance-never-blocks-the-writer.md)).
- **Storage maintenance can no longer stall the writer.** WAL checkpointing moved to a dedicated `nuo-storage-maintenance` thread with its own connection (100 ms busy timeout), PASSIVE-only with an exponential retry ladder, `TRUNCATE` solely after a full backfill with no registered readers, and a 512 MB hard-cap error signal. SQLite's automatic checkpoint is disabled so a commit never walks a pinned wal-index. The previous policy ran `wal_checkpoint(TRUNCATE)` on the writer thread every 5 s with a 5 s busy timeout; one untracked read snapshot made it park the writer for the full timeout, and session saves took 20–55 s while the WAL grew to 862 MB.
- **Storage phases are labeled as storage.** `starting request`, `saving request` and `preparing context` now fold to distinct `Phase` variants, so a slow write is visible as a slow write instead of masquerading as context assembly.
- **Request projections use the token-weights cache.** `project_historical_tool_outputs` and the mid-turn projection gate no longer re-tokenize every historical tool body on each of the three or four request builds per round.
- **Derived indexes moved off the commit path.** The FTS triggers are dropped and the causal mirror no longer runs inside a save. A commit writes the transcript and one `derived_pending` row; `derived_cursors` drive a bounded, resumable drain on the writer while it is idle. Readers flush first — the Session IR for its own session, transcript search for the whole queue — so read-your-writes is explicit. Session deletion and transcript replacement purge both views, and an IR fold advances the causal cursor instead of letting the drain relink folded facts. A physical hot/cold database split was rejected: it cannot be committed atomically across two stores, while the outbox model removes the derived work from the command path inside one crash-consistent transaction ([ADR-0158](docs/adr/0158-derived-indexes-are-built-off-the-commit-path-from-durable-cursors.md)). Schema v28.

### Changed

- **Provider calls borrow the assembled request.** `Provider::{chat, stream_chat, stream_chat_events}` take `&ModelRequest`; the per-attempt `TransportTelemetry` is an explicit streaming argument instead of a field on the request. The dispatch path no longer deep-copies the conversation per attempt, and the Anthropic/OpenAI builders serialize from the borrowed window (copying only the messages a wire cleanup actually changes). Wire output is unchanged; the Google builder's internal owned reconciliation is the remaining borrow candidate ([ADR-0157](docs/adr/0157-provider-calls-borrow-the-assembled-request.md)).
- **Wire protocol 23.** Envelope payloads are nested (`{"type":"Response","response":{…}}`) instead of `#[serde(flatten)]`-merged, frames are serialized directly into the framed buffer behind their reserved length prefix, and consecutive streamed deltas of one channel are coalesced for 8 ms before framing. This is a hard break with no compatibility lane: `MIN_PROTOCOL_VERSION` moves with `PROTOCOL_VERSION` ([ADR-0156](docs/adr/0156-nested-wire-envelopes-in-place-frame-encoding-and-coalesced-stream-deltas.md)).

## [0.0.77] - 2026-11-07

### Fixed

- **Apple and Windows builds.** `nuo-host` now casts `TIOCSCTTY` to `c_ulong` (it is `u32` on Apple targets), and `nuo-tool` imports `Path` for its `#[cfg(windows)]` PowerShell probe. Both arms had never been compiled before the release job first ran on `v0.0.76`; a macOS/Windows `cargo check --workspace --all-targets` matrix now gates them on `main`.
- **Tag releases create their GitHub Release before uploading.** `upload-rust-binary-action` only uploads to an existing release, so the release job now runs `create-gh-release-action` first, cutting the release body from this changelog.

## [0.0.76] - 2026-11-07

### Changed

- **netune v0.0.7**: HTTP/3 traces on one client are derived per exchange instead of attributing every request to the first. The per-request TLS/HTTP2 identity path used by the Antigravity channel is unchanged.

### Fixed

- **Tag releases produce binaries again.** `on.push` listed only `branches`, so the `release` job's `refs/tags/v*` condition could never match and no past tag built a binary. `tags: ["v*"]` is now in the trigger, and the job declares `contents: write` so asset upload does not depend on a read-only repository default.

## [0.0.75] - 2026-11-07

### Added

- **Antigravity channel adopts the `agy` 1.5.3 wire identity**:
  - **Version and user agent**: `ANTIGRAVITY_VERSION` / `ANTIGRAVITY_BUILD_NUMBER` move to the shipped `1.5.3` / `1016078699` capture (`antigravity/cli/1.5.3`), and `docs/reference/openapi/antigravity.yml` is refreshed from the same capture.
  - **Per-request wire identity**: every Antigravity surface — generation, interactions, OAuth, and quota — now sends `tls_profile("antigravity-cli")`. `RequestBuilder`/`RequestParts` carry the profile through the transport, and the shared client negotiates HTTP/2 and routes the profile through netune's `TlsRouterConnector`.
  - **netune v0.0.6**: the `antigravity-cli` profile pairs Go's `crypto/tls` ClientHello (`h2,http/1.1`, no GREASE, Go cipher and group order) with Go's `net/http` HTTP/2 framing (Go `SETTINGS` order, 1 GiB connection window, `:authority`-first pseudo-headers). A Go hello over Chrome framing would have been a more distinctive hybrid than either real stack.
- **Announcement identity and retraction (ADR-0026 amendment)**: the harness mints a process-unique announcement id at `ToolCallStarted` and carries it through `ToolInputProgress` and the discharging `ToolCall`; every abandoned attempt emits `RoundEvent::ToolAnnouncementsRetracted`; the frontend removes exactly those provisional rows and never renders them as cancellations. Protocol 21 → 22, with the wire census re-blessed. New invariants `[INV-ANN-01..05]` (opaque identity, retraction not cancellation, dispatch survives retraction, scoped retraction, every abort path retracts).

### Changed

- **Turn latency: effective input ceiling, tool-output retention, and image normalization (ADR-0153)**:
  - **Effective input ceiling**: `ContextPolicy` gains `max_input_tokens` (default 128k); every watermark now derives from `min(declared_window, max_input_tokens)`. A 1M-token route compacts at ~109k instead of ~850k, so long ReAct rounds no longer run every turn at a quarter-million-token prompt.
  - **Request-projected tool-output retention**: historical tool results are banded from the tail (verbatim / frozen head / cleared placeholder) on full-replay deliveries. Both lossy bands preserve the `Spool File` / `Artifact Path` / `Virtual Path` re-fetch pointer. `RemoteStored` continuations are exempt so their `previous_response_id` cursor stays valid.
  - **Ingest image normalization**: clipboard, pasted-file, tool-produced, and rehydrated-artifact images are downscaled to a 1568 px long edge and a 4 MiB encoded budget, with JPEG fallback for oversized lossless payloads.
  - **One-pass request revisions**: semantic head, envelope fingerprint, and cacheable-prefix fingerprint are derived in a single traversal; `cache_plan()` reuses the prefix identity. Request projection also stops copying nested subagent transcripts.
  - **Clean break**: removed the never-wired `Message::cache_frozen` flag and `Freeze` projection directive; `freeze_tool_output` is now a live, idempotent request-projection primitive.

### Fixed

- **Command Code Goat: a healthy windowed plan no longer disables every model.** Exhaustion now keys on the control plane's per-window `exceeded` verdict (with a 99.9% used floor for a server that answers at capacity without flipping it), not the plan-level `windowLimits.limited`, which is `true` for every windowed plan. `resetAt` is passed through as the epoch-millisecond tick it is; scaling it as seconds pinned the reset roughly 56 000 years into the future, so an expired limit never re-enabled its models.
- **Wire census re-bless restored.** `cargo test -p nuo --test architecture_firewall -- --ignored bless_wire_census` regenerates `crates/nuo/src/dev/wire-census.txt`; the canned header no longer points at the retired `nuo dev census` command.

### Removed

- **Unwired Spatiotemporal Aspect Engine and dead cognitive tasks (ADR-0154)**: Deleted the `cognition::aspects` module (`AspectEngine`, `AspectPhase`, `AspectVerdict`, `AspectHook`), the per-round `PreFlight` model call (its verdict was only logged), the empty round-EOL hook, and the caller-less `EnvironmentSensorTask`. Removed the corresponding protocol types (`ExecutionTier`, `PreFlightRouteInput/Output`, `PreFlightRouterTask`, `EnvironmentSensorInput`, `EnvironmentReminderOutput`, `EnvironmentSensorTask`) and `HarnessTaskPipeline::{route_pre_flight, sense_environment}`. This removes up to 1 s of dead latency before every user round.

## [0.0.74] - 2026-11-07

### Added

- **Universal Text Overflow, One-Pass Column Budgets & Focus Reveal (ADR-0152)**:
  - **Semantic text overflow (`nuo-ui-primitives::components::overflow`)**: Unified string fitting (`fit()`, `fit_with()`, `fit_line()`) respecting semantic strategies (`End`, `Middle`, `Start`, `Window`). Preserves distinguishing suffixes on versioned wire IDs and hashes (`claude-3-7…-20250219`), keeps path tails, and rebases fuzzy search highlight spans.
  - **One-pass column budget solver (`nuo-ui-primitives::components::columns`)**: Eliminates bidirectional column pushing and multi-percentage collisions. Solves column widths through priority degradation, honest dropping of optional fields at narrow terminal widths, and demand-bounded slack restoration.
  - **In-place focused row reveal**: Overflowing cells on the focused table row slide declaratively via a ping-pong marquee window tied to the event loop's 100 ms animation cadence.
  - **Declarative storybook coverage**: Added `ModelRowCard` story family (`Comfortable`, `Contended`, `Narrow`, `Reveal`), advancing the canonical storybook catalog to 50 stories across 12 domains.
  - **Text overflow and column budget governance firewall (`[INV-TEXT-OVERFLOW-01]`, `[INV-ROW-GRID-01]`)**: Mechanical gate preventing ad-hoc ellipsis construction and unbudgeted percentage arithmetic in presentation modules.

### Fixed

- **Rustdoc intra-doc link integrity**: Fixed broken and private intra-doc links across 8 core packages (`nuo-ui-primitives`, `nuo-host`, `nuo-harness`, `nuo-tool`, `nuo-view`, `nuo-persistence`, `nuo-protocol`, `nuo-server`), restoring clean `cargo doc --workspace --no-deps` execution under strict workspace lints.
- **Developer documentation link references**: Renamed manual testing guide to `docs/dev/build-and-run.md` and repaired internal cross-references.

## [0.0.73] - 2026-11-06

### Added

- **Notice Center Dialog Storybook Component**:
  - Pure declarative `NoticeDialogCard` component with 5 canonical stories (`Empty`, `MultiSeverity`, `Detail`, `Overflow`, `Extreme`) for sovereign visual inspection of `DialogKind::Notices` (ADR-0134, ADR-0146).
  - Generalized `content_modal_area_in` primitive to center modal frames within arbitrary sub-rectangles.

### Changed

- **TabBar Edge Margins & Seamless Alternating Tab Strip**:
  - **1-column end margins (`TABBAR_H_INSET = 1`)**: While `tabbar_bg` continues to bleed edge-to-edge across the full terminal row, interactive content (tab rail and right-pinned status cluster) is now inset by 1 column on both ends, providing visual breathing room and eliminating collision against terminal window borders.
  - **Seamless tabs without dead gaps**: Removed 1-column separator blanks between tabs. Adjacent tabs now butt seamlessly against each other, recovering horizontal space for tab titles and delaying overflow paging in compact terminal geometries.
  - **Alternating background distinction**: Unselected tabs alternate between `theme.panel()` and `theme.body()` to guarantee crisp, instant visual boundaries between adjacent inactive tabs, while the selected tab commands `theme.selected_bg`.

## [0.0.72] - 2026-11-05

### Added

- **Command Error Routing, Recoverable Draft Restoration & Notice Toast (ADR-0149)**:
  - Transcript admission purity: unknown slash commands and command execution faults no longer produce permanent error rows in the dialogue transcript (L0).
  - Recoverable draft restoration: mistyped or rejected commands are restored into the composer prompt draft rather than lost.
  - Toast routing: errors route to the transient top-right notice toast (L4) and persistent notices log (L2).
  - Eliminates synthetic command row deposit and cancellation artifacts when opening modal dialogs via slash commands.
- **Command Log Residency: Flush Body, Fold Block & Full Log as Scene (ADR-0150)**:
  - Command log promoted to a dedicated L0 scene (`CommandLog`), retiring the L3 command output modal dialog overlay.
  - Eliminates left-border rail contraband (`│`) that corrupted terminal selection and copy-pasting (`Shift`-drag), replacing it with clean flush bodies.
  - Fold compaction block with honest omission counts, failure signatures, and truthful clipboard receipts.
- **Command Domain Orthogonality & Sovereign Tab Navigation (ADR-0151)**:
  - Sovereign tab navigation chords across views without modal conflicts.
  - Purifies the F1 Help modal into a read-only reference dialog by retiring in-modal single-key accelerator direct dispatch (`[INV-HELP-02]`).

### Changed

- **Governance consolidation**:
  - Inlined architecture firewall, source residency, wire census, and color purity guards directly into `nuo::dev` and workspace integration tests, retiring the standalone `nuo-governance` crate.

## [0.0.71] - 2026-11-04

### Fixed

- **Google / Antigravity: thought signatures are replayed only where they are valid** —
  a refused turn no longer surfaces as a bare `400 Corrupted thought signature.`
  - **Root cause.** The provider conflated the three places Google mints a
    `thoughtSignature`, and replayed all of them as if they were interchangeable.
    A token validates against the exact bytes of the part that minted it, on the
    backend that minted it, so each conflation produced a terminal 400:
    1. a signature on a `thought: true` reasoning part was recorded as a *text*
       signature and stamped onto the answer, a part that never carried it;
    2. a signature on one delta of a multi-delta streamed answer was stamped onto
       the *merged* answer text, whose bytes the token never signed;
    3. a token minted by a different wire identity (a model/provider switch, a
       resumed session, a relay vs. first-party route) was replayed verbatim.
  - **Signature sites are now distinct.** `gemini_text_thought_signature` is kept
    only when the merged answer is byte-identical to the one signed part;
    otherwise the token survives as the new `gemini_terminal_thought_signature`
    — the documented signature for a turn's `functionCall` group — which is the
    only other valid home. Reasoning-part signatures are never recorded.
  - **A terminal frame does not disqualify a text signature.** This surface sends
    the zero-length terminal signature frame on essentially every answer, so
    gating the text signature on its absence denied it every time and demoted a
    valid token to turn level. The two sign different things and are kept
    separately. A zero-length visible text part also no longer counts as a text
    part when deciding byte-identity, since it contributes no bytes.
  - **Replay is gated on the full minting identity.** Responses stamp
    `gemini_thought_signature_origin` with the **ingress authority and** the wire
    model that minted them, and the request builder replays a token only on an
    exact match. The model id alone was insufficient: the same id is served by
    Google AI Studio, by Cloud Code's `v1internal`, and by any relay configured
    through `with_base_url`, and replaying across those is the cross-backend case
    `Corrupted thought signature` describes. A foreign or unstamped token is
    dropped (the upstream explicitly accepts an omitted signature and falls back
    to quality degradation, never a refusal) rather than forwarded on faith.
  - **One token, one site.** A text signature is no longer cloned onto the turn's
    calls, and a text-part signature additionally requires the sanitized bytes to
    equal the original (`sanitize_assistant_content` rewrites assistant text).
  - **Streamed signature resolution is deferred to the terminal frame**, because
    replayability is a whole-stream question: per-payload resolution cannot tell
    a one-delta answer from the first delta of a forty-delta answer.
  - **The shared `Message` accessors no longer conflate the sites.**
    `Message::gemini_thought_signature` used to answer for *any* call key from
    the answer-text token, and `has_gemini_thought_signature_for` reported a call
    signed on the strength of it — the same conflation, one layer down. The
    text/turn sites are now reachable only through
    `gemini_turn_thought_signature` and `gemini_thought_signature_origin`.
  - **Refusals are attributable.** `RequestShape` now reports
    `replayedThoughtSignatures` / bypass-sentinel counts (`=none` when absent, so
    the reader is never left guessing whether the field was omitted), and the
    diagnostic guidance names a replayed `thoughtSignature` as the first suspect
    — the class that no field-level message could previously suggest. A
    `Corrupted`/`Invalid thought signature` refusal is explicitly locked as
    *not* a refused thinking surface, so it keeps failing loudly instead of
    latching the channel into permanent chain-withholding.
  - Documented the measured replay contract (rejected vs. accepted shapes, and
    the newest-`functionCall`-group presence rule) in
    `docs/reference/openapi/antigravity.yml`.

### Removed

- **Provider-specific accessors deleted from the provider-agnostic `Message` type.**
  `Message::gemini_thought_signature`, `gemini_turn_thought_signature`,
  `gemini_thought_signature_origin`, `has_gemini_thought_signature_for` and
  `has_gemini_thought_signatures` are gone — no clean break, no deprecation shim.
  They had **zero callers repo-wide**, they hard-coded a provider's private key
  vocabulary inside `nuo-tool` (which cannot even see the provider's key
  constants), and the first of them still conflated a text-part token with a
  per-call token: the exact defect this release fixes, preserved one layer down
  where the fix would not reach it. `provider_meta` is again what its own doc
  always claimed — a vendor blob whose contract is owned entirely by the provider
  that writes it. `nuo-tool` now contains no provider-specific knowledge — a
  `grep -i 'gemini|anthropic|openai|claude'` over the crate returns only the
  OpenAI-family envelope method its callers require and one test fixture.
- **Two dead OpenAI-envelope builders deleted from `ToolRegistry`.** `model_specs`
  and `model_specs_scoped` had zero callers repo-wide, and they re-encoded an
  OpenAI function envelope inside a protocol-neutral crate — the same envelope was
  spelled three times in this crate. Now there is exactly one definition
  (`registry::function_envelope`), which `Tool::to_openai_function` delegates to,
  and its wire shape is pinned as a **literal** in a test. Comparing the helper
  against itself would happily agree with a wrong shape; pinning the bytes is what
  a provider consuming it actually depends on.
- **Rot guard on the removed coupling.** The `provider_meta` doc on
  `TranscriptEntry` (nuo-protocol) now states that adding such an accessor is what
  turns the opaque field back into an invisible cross-layer wire contract, and the
  protocol-crate fixture that asserted a provider's key name now uses an
  explicitly provider-agnostic placeholder (the spec requires agent-neutral
  content, and no test there needed the coupling).

### Changed

- **`BodyInput::signature_origin` is required, not `Option`.** An optional
  identity reads as "none available" and silently disables replay protection for
  any caller that omits it — an invisible failure (tokens dropped, tool quality
  quietly degraded) that would spread to every future call site. A route with no
  identity must now say so explicitly. The *recorded* origin stays optional by
  necessity: a turn persisted before stamps existed still has none, and unproven
  is treated as foreign.
- **Provider response parsing narrowed to `pub(crate)`.** `usage`, `message`,
  `stream_text`, `stream_events`, `stream_payload`, `stream_payload_value`,
  `StreamPayload`, `TextSignatureSites` and `ResolvedSignatureSites` were `pub`
  but are implementation details of this provider; only `RequestShape`,
  `clarify_error_with_shape` and the signature key constants are real API.
  Unused cross-crate surface is where rot accumulates unnoticed.
- **`Endpoint::ingress_host` promoted to `pub`** so the signature-origin identity
  can name the backend that minted a token.

### Added

- **Ownership lock for tool-history reconciliation.** `reconcile_tool_history`
  re-prunes pairing on every request while the protocol compiler already lowers
  the history for this wire (`lower_messages_for_google`), so two authorities
  touched one invariant. Rather than delete the provider's safety net, its
  relationship is now asserted: it must be **idempotent over already-lowered
  history**, driven through the real public compile path (not a test-only shim,
  which would become a third authority). A future divergence fails a test instead
  of shipping a silent reshuffle.
- **The duplicated assistant-text scrub is documented as subordinate.** The
  provider's `sanitize_assistant_content` cannot call the authoritative
  `nuo_harness::dispatch::strip_fallback_invocation_markup` (the dependency runs
  harness → provider, never the reverse), so the duplication is deliberate and
  must stay *narrower than* the authority. Divergence is made safe rather than
  hoped-away: a text-part signature is replayed only when the sanitized bytes
  equal the original, so drift costs a signature, never a corrupted one on the
  wire.

### Changed

- **The `Tool` delegation guard moved to the edge it actually guards.** The
  assertion for a tool that overrides neither `execute` nor `call` sat in the
  *default* `call`, so it also fired on every legitimate `call`-only tool that
  reached the string entry point through the `execute` default — it broke an MCP
  bridge test outright. The cycle is now detected where it closes: on the
  `execute` default re-entered by the `call` default, via a flag the `call`
  default sets on the context it builds. Four tests pin the shapes that must keep
  working (`call`-only and `execute`-only tools through every entry point, and
  `Null` arguments arriving at a legacy tool as `""` rather than `"null"`) plus
  the one that must not (neither overridden, which names the tool instead of
  recursing until the stack dies).

## [0.0.70] - 2026-11-03

### Added

- **Live Storybook Engine, Sub-Second Hot Loop & Catalog Expansion (ADR-0146)**:
  - Interactive workbench run loop with non-blocking event polling, continuous timer ticks, and fluid in-flight animation rendering (`Workbench::run_loop`).
  - Cross-process developer state persistence (`WorkbenchState`) preserving story index, viewport boundary, and theme across recompilation restarts.
  - Broadened component catalog covering `EmptyHeroCard`, `ModalCard`, `PaletteCard`, `ReasoningCard`, `ToastCard`, `TurnBandCard`, and `WhichKeyCard`.
- **Semantic Color Governance Firewall & First-Class Palette Specimen Topology (ADR-0147)**:
  - Mechanical color purity firewall (`nuo-governance::color_purity`) rejecting non-semantic color literals (`Color::Rgb`, `Color::Indexed`, raw names) across component renderers.
  - Centralized governance configuration in `docs/governance.toml`.
  - First-class palette specimen model (`Theme::palette_specimen()`) powering visual swatch inspections and live syntax diff previewing in the Appearance settings panel.
- **Canonical Extreme Fixtures & Zero-Dependency Watch Supervisor (ADR-0148)**:
  - In-tree `nuo dev watch` supervisor providing continuous hot rebuilds without requiring external tools like `cargo-watch`.
  - Canonical fixtures reproducing thousand-line folded compiler streams and multi-phase deep cognitive reasoning traces.
- **Dedicated Governance Crate (`crates/nuo-governance`)**:
  - Relocated architecture firewalls, ADR lineage validation, documentation link checks, source residency guards, and protocol wire census into a dedicated Layer 1 crate.

### Changed

- **Transcript entry focus marker is a crisp, quiet vertical accent bar (`▎`), not a background block.**
  - **Minimalism & Zen geometry**: Replaced the obscure, outline-less single-cell background block marker
    with a sharp vertical accent bar (`▎`, `PANE_MARKER_GLYPH`), falling back to `|` on ASCII glyph sets.
    This eliminates cognitive ambiguity and visual smudge in low-contrast terminals while avoiding the
    imperative kinetic clutter and punctuation soup of directional arrows.
  - **Sage tone for Zen**: The `zen` default theme styles the marker with its signature sage tone
    (`RGB(142, 161, 145)`), balancing instant at-a-glance locatability with calm reading immersion.
  - **Clean break**: Renamed theme field and config token `pane_marker_bg` / `marker_bg` to `pane_marker_fg` /
    `marker_fg` across `Theme` and `PaneThemeConfig` without backward-compatibility debt.

## [0.0.69] - 2026-11-03

### Changed

- **Transcript focus is a surface, not two stripes — and liveness no longer wears structure's
  color (ADR-0145 `[INV-FOCUS-04]` amended, ADR-0110 `[INV-TUI-RUNNING-01]` amended).**
  - **Focus cue geometry.** The transcript's half of the `Shift-Tab` crossing used to be a tinted
    rail down both gutter columns plus a full-width band behind the highlighted entry's header. The
    rail put the cue at the pane's two extreme edges and nowhere in the middle — everywhere the user
    is actually reading — so the plane announced itself in the margins only. The band was worse: a
    header row's foreground is the disclosure × lifecycle composition, so a background *under* it
    had to invert the running accent and the collapsed muted rung the renderers had resolved on
    purpose, and it needed a contrast re-seat (`band_text`) just to stay legible against itself.
  - **Now**: entering the pane lifts the **whole transcript surface** by one quiet step, and
    highlighting an entry adds **one marker cell** in that row's reserved gutter. The marker is a
    neutral luminance rung, never a hue, so it can read as neither a selection nor a lifecycle state
    — and because the row itself is never repainted, a focused summary keeps exactly the tone it
    resolved for the page. Both cues stay zero-layout: no row added, no column moved, no reflow on
    crossing. `EntryChrome` is gone (it existed to carry the band and its contrast re-seat); the
    marker is painted once from the layout map's sentinel row, so all five entry kinds answer
    identically.
  - **The wash is a theme fact, not a restyle pass.** `draw_transcript` renders the stream with
    `Theme::pane_lifted()` while the transcript owns the keyboard, so every renderer paints the
    lifted pane through the struct it already reads. The per-cell restyle shipped first and measured
    **5.8 ms per frame on a 400x120 pane — thirteen times the cost of painting the whole frame** —
    for a focus indicator. The lift is **additive and background-only**: every background shifts by
    the page's own delta, no foreground moves, so every separation in the document survives. (The
    first cut repainted only the cells already on the page tone, which leaves a code band at its
    absolute tone while the page rises to meet it: on the default scheme it lost more than half its
    elevation and the document flattened.) `pane_lifted_theme_matches_a_cell_wise_restyle` pins that
    equivalence; `focus_plane::cost::*` pins the shape of the fix.
  - **Whether a palette can carry a wash is measured, not declared.** `has_pane_wash()` derives from
    `pane_focus_delta()`, which requires an RGB page *and* channel headroom above every band the
    transcript builds; the declared tone is scaled back to the largest step the palette can absorb.
    So neither a careless `components.pane.wash_bg` override nor a hand-authored palette near a
    channel limit can clamp a band and flatten the document — it degrades to a smaller wash, or to
    the gutter fallback (`pane_focus_edge_style()`) when there is no honest step at all. A
    `Chromatic` theme on a near-white page now gets the correct answer instead of a washed-out one.
  - **The lift and the headroom measurement cannot drift.** `pane_lifted()` names every
    field (no `..*self`, so a new field is `error[E0063]`), and
    `pane_lifted_lifts_exactly_the_classified_backgrounds` asserts — *derived from* the
    classifier rather than a hand-picked list — that the lifted set equals the
    classed-as-background set in both directions. The original defect survived precisely
    because that test enumerated nine fields by hand and had no way to notice a tenth.
    A related trap is now pinned too: the plane question must be asked of the **base**
    theme, because on a lifted theme `app_bg` already *is* the wash, so the derivation
    reports no headroom and the gutter fallback would paint over an already-lifted page.
  - **Both invariants are now compiler-enforced.** `Theme` is `Copy` (every field is a
    `Copy` scalar), so the render-time lift is a value move and *stays* one — a future
    heap-owned field breaks the derive on the day it would introduce the cost. And the
    headroom measurement walks an exhaustive destructure of every `Theme` field with
    `deny(unused_variables)` inside the classifier, so adding a background without deciding
    whether the pane lift carries it is `error[E0027]` / `error: unused variable`, not a
    silently clamped band. The painted-grid suite now runs on **every shipped scheme**, not
    just `zen`, because each palette derives its own wash magnitude.
  - The pair lost its asymmetric names too: `entry_focus_fg` (a *foreground* field painted as a
    background cell) is now `pane_marker_bg`, and the accessors are `pane_focus()` /
    `pane_marker_style()`. Both are declarable per theme under `components.pane`.
  - **Run-state hue.** `theme.info()` was the running tone, but it is also the **structural** hue —
    `› turn N` headers, user-round headers, links, the info severity band — so a running tool step
    and the turn header directly above it were literally the same color, and "this row is working"
    became indistinguishable from "this is where the turn starts". Running states (tool steps,
    subagent peeks, `ActionStatus::Running`, declarative tool cards) now read `theme.running()`: the
    same cool family pushed to full saturation, so liveness is the one vivid thing on the page while
    structure stays muted. `theme.warning` is no longer offered as a running tone either — it is an
    *outcome* slot, and a warning-colored running row pre-announces a failure that has not happened.
    Two liveness surfaces that had been missed now follow the same rule: the activity strip's
    breathing dot (the product's *single* liveness anchor, which was breathing on the identity hue
    `brand()`) and the dashboard's running-thread badge.
  - **Two follow-on corrections**, both found by auditing the first cut rather than by a failing
    test:
    - *The lift is additive.* The first implementation repainted only the cells still on the page
      tone. That preserves every band's absolute colour — which is why its unit test passed — while
      the page rose to meet them, so a code band went from 10.6 luminance units above the page to
      4.6 and the document flattened into one slab. Now every background in the pane is shifted by
      the page's own delta, which preserves the relative ladder exactly. The tests assert the
      *step*, not the absolute tone, because asserting the absolute tone is what let this through.
    - *Focus and hover are independent.* `Interaction` resolved focus over hover into one variant, so
      hovering the row the keyboard already owned produced no cue at all. Clicking a summary focuses
      it and leaves the pointer on it, so the ordinary way of reaching a row made it go visually
      dead. `FocusedHovered` keeps both answers representable; `is_focused()` and `is_hovered()`
      answer their own question each.
  - Checks: `pane_focus` is bounded on both sides in every scheme (visible floor, ceiling well under
    the selection tone, and body text still legible on it); the marker is provably neutral and never
    `selected`; the in-flight hue is distance-checked against `info`, `brand`, `ok`, `warn`, `err`,
    and `muted` per scheme; and the painted-grid suite asserts the pane — not its edges — changes,
    the marker lands in the gutter, and `marking_an_entry_does_not_recolour_its_summary`.

## [0.0.68] - 2026-11-02

### Fixed

- **The transcript ⇄ composer crossing is now visible on both sides (ADR-0145 `[INV-FOCUS-04]`).**
  - The composer answered "who owns the keyboard?" in the **background** channel — a lit
    `input_surface()` panel against a recessed `input_surface_inactive()` one — but the transcript
    answered the same question with a foreground tint on one summary line, and only while that line
    was *collapsed*. On an expanded step the cue was suppressed entirely, and on a collapsed one it
    had to fight the disclosure and lifecycle hues for the same few characters. `Shift-Tab` therefore
    had exactly one visible half: the composer dimmed and nothing lit up.
  - The transcript now speaks in the same channel at the same weight, in every sub-state. Entering at
    *browse* — which is where plain `Shift-Tab` lands — paints a **focus rail**: the pane's gutter
    columns in `Theme::entry_focus_bg`, framing the viewport without touching a single content
    column. Highlighting an entry *adds* a full-width band behind its header row, painted on
    **expanded** entries too, because keyboard ownership is not a disclosure fact.
  - Both cues cost zero layout: the rail lives in the `TRANSCRIPT_H_INSET` gutters nothing else
    paints, and the band reuses the header's existing full-width padding. Crossing never reflows the
    pane. The band is deliberately **not** `selected_bg` — "the keyboard is on this row" must never
    read as "this text is selected" — and it re-seats the summary tone through `Theme::band_text` so
    a focused row cannot lose contrast at the moment it is looked at. On a `Structured` profile
    (VT100 / monochrome) the band degrades to DEC reverse video, the archetype's own vocabulary.
  - `Interaction::Focused` no longer resolves to the hover hue: hover and focus answer different
    questions ("would a click land here?" vs "does the keyboard own this?") and now use different
    channels, so a focused row never competes with its own pointer cue. `nuo_view::focus_plane` owns
    the pane rail; `EntryChrome` bundles the band and the contrast re-seat so a renderer cannot paint
    one without the other. `draw_transcript` also forces `focused_entry` to `None` on the composer
    plane, so "an entry is lit while the composer is live" is now unwritable at the paint boundary as
    well as unrepresentable in `Focus`.

### Changed

- **The TabBar now runs flush to both terminal edges.**
  - The top tier was drawing the same two-column frame gutter as the transcript, the footer, and the
    two head tiers below it. On the shell's topmost row that gutter is not breathing room — it is a
    hole in the border: the band's `tabbar_bg` fill stopped two columns short on each side and the
    tab rail appeared to float inward from a frame it was supposed to *be*. Row 1 is the only tier
    that now bleeds, and it is the tier where bleeding is the point.
  - Tiers 2 and 3 keep `TRANSCRIPT_H_INSET`; the new `TABBAR_H_INSET` (0) is read by `draw_tab_bar`
    alone, so "the top row is flush" is a token the renderer consumes rather than a hard-coded zero
    that the next refactor can re-gutter. Both branches of the tier — the tab rail and the `nuo`
    brand fallback — use it, so the row cannot bleed with tabs open and re-inset when the last tab
    closes.
  - Legibility moved *inside* the row instead of being carried by the frame. Tab labels were already
    projected as `" {label} "`, so the first tab still opens with one column of rail padding and
    neighbours stay a column apart; the brand fallback is the one place where a flush edge would put
    a glyph on column 0, and that is the intent — it is the shell's mark, not a list item.
  - The right side needed a real rule once the fill reached the last column: the tab rail's width
    budget now reserves `BAR_LEGEND_GAP_MIN` before the right-pinned status cluster, so a truncated
    rail's `▾`/`…` can never butt against the `F1 help` keycap at narrow widths (that constant was
    minted for the queue bar's legend and had been carrying an `#[allow(dead_code)]` ever since).
  - Covered by `row1_bleeds_to_both_terminal_edges` (rail starts at column 0, `F1 help` ends on the
    last column, painted row measures exactly the terminal width, at 44/80/120 columns and in both
    branches), plus `row1_tab_labels_keep_internal_padding_at_the_edges` and
    `row1_status_cluster_keeps_the_legend_gap_when_tabs_overflow`.

- **Shift chords are spelled as words: `⇧Tab` reads `Shift-Tab` (ADR-0054 §Amendment, ADR-0145
  §Amendment).**
  - The key vocabulary gave exactly one modifier a symbol while `Ctrl` and `Alt` were words, so the
    same modifier had two names three columns apart: a footer said `Shift-y` beside a keycap reading
    `⇧Tab`. `⇧` is also Apple's *menu* symbol rather than a legend a PC keyboard prints, and it
    renders as `□` when the terminal font lacks `U+21E7` — a lost word, not a lost decoration. It is
    East-Asian *Ambiguous* besides, so it measured one column under `unicode-width` and two under a
    CJK-locale terminal, shifting the tail of every row it appeared in.
  - `Shift-Tab` / `Shift-Enter` / `Shift-Del` are ASCII and match how the vocabulary already spelled
    the letter chords (`Shift-y`, `Ctrl-Shift-c`). `nuo_ui_primitives::keyvocab` is the single
    origin: `Key::BACKTAB.display()`, the command registry's `Switch Focus` hint, the permission
    sheet's `back`, the history row's `Shift-Del`, and the composer's `Shift-Tab composer` row all
    read it, and a new test fails if a modifier token regains a glyph. Direction arrows (`↑↓`,
    `←→`, `↑`, `↓`) are unchanged: they *are* the key rather than a modifier around one, and a word
    would spend columns on every navigation hint.
  - Only the spelling moved. `Key::BACKTAB` is still the chord, `[INV-FOCUS-01]`'s single symmetric
    crossing is untouched, and no user types a different key.
  - The composer's hint row is where it surfaced as a real defect: `Shift-Tab` is a column wider
    than `⇧Tab`, and the round-start row (`Tab follow-up mode   Shift-Tab transcript` plus
    `Enter send steer`) overran the 60-column panel while the density band still called itself
    `Full`. The band is computed from width alone, so the row silently collapsed straight to
    `F1 more` and stopped naming the crossing on the row that teaches it. `ActionDensity::ladder`
    now steps `Full → Compact` before the Floor-1 collapse, because compact still names the
    crossing and the submit verb while `F1 more` names neither.

## [0.0.67] - 2026-11-01

### Fixed

- **The queue projection and the driver's queue were two different truths (ADR-0144).**
  - `D` (delete) and `Enter` (recall-to-composer) in the queue modal mutated only the local
    `pending_dispatch`. The message stayed in the driver's `FollowUpQueue`, so it shipped at the next
    round boundary — the "deleted" prompt still ran while the user was editing it in the composer —
    and the next `QueueUpdated` snapshot put the row straight back. Both now send `QueueRemove`, the
    idempotent verb that already existed with zero call sites; `/queue clear` sends `QueueClear`
    instead of clearing every session's local rows.
  - `QueueUpdated` was a full replace that preserved `Dispatching` rows only. `Waiting` is the
    driver's projection, but `Dispatching` (an in-flight `FollowUp` ack) and `Steering` (a busy-Enter
    steer held in the running round, which the server's queue never sees) exist only client-side — and
    the driver emits a snapshot after *every* queue change, including the `QueuePaused(true)` echo of
    merely opening the modal. So every pending steer was deleted a frame after it was staged, and since
    the row *is* the payload, the later `SteerUnavailable` had nothing to restore: the prompt vanished
    with no transcript row, no draft, and no receipt. The merge is now a total `match` on
    `QueuedDispatchState` (`[INV-OUTBOX-01]`).
  - `App::take_steer_row` replaces the inline row lookups, so a steer's text **and attachments** come
    back to the composer, and the take is state-scoped so a `Waiting` follow-up can never be consumed
    by a steer-ending path. If a steer ends with no row, the client now records
    `ClientNotice::SteerContentLost` rather than dropping the message silently (`[INV-OUTBOX-02]`).
  - Opening the modal sent `QueuePaused(true)`; closing it cleared only the local latch, leaving the
    driver paused forever while the chrome said otherwise. Both exit hooks (dialog close *and* session
    switch) and the `/queue block` command — previously a local-only illusion that toasted "Queue
    paused" while the driver kept shipping — now send the verb. On the server, `queue_paused` also
    **wakes the ship loop on resume**: shipping is driven by round-boundary wakes, so clearing the flag
    alone left a queue whose round already ended parked with no event left to start it
    (`[INV-OUTBOX-04]`).
  - Recall now removes the item *before* its synthetic close releases the pause, so the driver cannot
    ship the row being recalled in that window. `J`/`K` no longer send `QueueReorder` for a `Steering`
    row (steers have no queue position), which had been moving the local list while the server no-oped.
  - Dead local-drain machinery is deleted rather than documented, following ADR-0137 §6:
    `App::begin_next_round_dispatch` and `App::requeue_dispatch` had zero production callers and
    described a client-side drain that the driver took over. `QueueBarProps::paused` / `::blocked` went
    with them — computed every frame, read by nobody.
  - Closing the panel resumed **unconditionally**, so `Ctrl+P` followed by a close silently undid the
    user's pause — the inverse of the previous defect and the same kind of lie. `queue_exit_session`
    now carries a `QueuePauseOrigin`, and the exit hook releases only a pause it set itself.
  - `SteerCancelFailed` cleared the deletion intent while the steer was still staged, making "the
    cancel lost" indistinguishable from "no cancel was requested": a later `SteerCancelled` for that id
    restored text the user had deliberately deleted. The flag now lives exactly as long as its item.
  - `QueueUpdated` is an event, so a client attaching (or re-attaching) to an already-live session
    rendered an empty queue while the driver held items — "nothing pending", then surprise prompts.
    `AgentRequest::QueueSnapshot` is the read twin, sent on the same `Ready` transition that flushes
    pre-`Ready` input. Protocol 20 → 21.
  - `/queue clear` emptied the list without cancelling a live steer, which is not in the driver's
    follow-up queue at all: the steer then landed *after* the user cleared the queue.
  - The ship pass ran **inside the wake branch**, so it depended on receiving a hint. `Notify` stores
    one permit and a boundary watcher drops its send when the channel is full, so a lost hint parked
    the queue forever — and the only symptom was a message that never ran. It is now evaluated once per
    driver iteration from checkable state (`[INV-OUTBOX-07]`); the wake arm keeps only its real duty
    (parking the queue after an interrupted round).
  - `SteerMissed` cleared the deletion intent and then restored unconditionally, so every deletion of a
    missed steer undid itself. `SteerCancelFailed` also cleared the intent while the row was still
    staged, and announced the race even when the user's own gesture had already consumed the item — one
    outcome, two receipts.
  - `DraftAdoption::OnlyIfIdle` made "the composer is busy" silently equivalent to "discard the
    restore", so an asynchronous steer restore or a queue recall dropped the user's text while the
    caller believed it had been restored. Replaced by `StashCurrent`, which adopts the new text and
    captures the in-progress draft into the capsule, so ↓ brings it back: neither side loses.
    `RecallQueued` (a one-variant enum wrapping the obvious return value) went with it.
  - The queue projection defaulted a missing `sent_at_ms` to `0`, and `sent_time_label(0)` is the Unix
    epoch in local time (`08:00` in UTC+8) — so a row whose peer reported no stamp displayed a
    fabricated wall-clock. The stamp is now optional end to end and an unknown time renders nothing
    (`[INV-OUTBOX-08]`).

- **`Select.protocol` is required, and the product-version admission lane is deleted (ADR-0144
  `[INV-OUTBOX-08]`).**
  - A handshake with no protocol number used to be admitted or refused by *exact product-version
    equality* — a second admission rule, for peers that predate the field and no longer exist. The
    field is now `u32` (not `Option<u32>`), so such a frame fails to decode and is answered with the
    `protocol_mismatch` taxonomy like any other unmodellable first frame. `version_mismatch_error` and
    its test are deleted; the protocol window is the sole gate, and the product version survives only
    to make a refusal name both builds.

- **The mid-turn projection gate exists, and a fold no longer refuses its own window.**
  - `project_context_if_needed` asks a `ContextProjectionGate` to relieve pressure between
    ReAct turns. Nothing ever installed one: `bootstrap.rs` carried the comment "install a
    gate that …" with no code under it, so the hot path took its
    `let Some(gate) = gate else { return }` early return on every turn. Long single rounds
    had no relief valve at all. `PruningProjectionGate` now does, in the only order that is
    safe mid-round: prune stale tool bodies in place (keeps every message and every
    `tool_call_id`), then fold by `TargetTokens` only if pruning left pressure above the
    prune watermark — so a prune that already relieved the session never pays for a
    summarization call. It returns `None` unless the window actually changed, so a healthy
    session is not forced into a pointless request re-assembly.
  - Its settings arrive through a closure resolved per projection rather than a captured
    value: the thresholds are model-relative, and a captured value froze the gate on the
    startup model's window, firing relief at the wrong pressure after any `/model` switch —
    worse than not firing, because it spends a summarization call to reach the wrong target.
  - The gate lives in `orchestration`, not `cognition`. It reaches
    `compact_round_history_with_mode`, and `[INV-HARNESS-04]` forbids `cognition` from
    depending on the layers that wrap it; `tests/layering.rs` caught the first placement.
  - `commit_context_projection` promised in its own doc comment to "fall back to a full
    transcript rebuild when [the projection] is not" expressible as append-only directives,
    then returned `Err` instead. Any window holding messages the session had not committed
    hit it, and a mid-turn projection cannot treat that as recoverable: the turn is already
    in flight against the projected window, so refusing leaves the durable transcript
    disagreeing with what the model was told. It now rebuilds.
  - Not a remaining gap, contrary to an earlier note here: a subagent's transcript never
    lives in two places on disk. `TranscriptEntry::from_message` documents that inline
    `children` are **not** carried — "under this model a subagent run is a session of its
    own reached through `payload.subagent`" — and `to_message` returns `children: None`. The
    embedded `children` therefore exists only in the live `Message` (which is what
    `admit_subagent_children` reads to *first* create the child row, and what the summary
    and export paths read while the child is in memory). The durable representation was
    always the pointer plus the session row; the missing piece was that the row could only
    be created *after* the run, which is what the work above fixes.

  - **Subagents are now real sessions with their own relief valve.** A subagent runs one
    round to completion through `resume_streaming_with_events` and never passes through
    `execute_round`, so neither the pre-round prune nor the pre-round compaction could reach
    it; it also held no `SessionStore`, so the mid-turn gate had nothing to project against.
    It was the one execution shape with no context relief at all, and its transcript only
    became durable *after* the round, when `admit_subagent_children` rebuilt the child from
    the parent message's embedded `children`.
    - `SessionStore::for_subagent` is the missing constructor: a child session on the same
      database and blob store, with `parent_thread_id` and `fork_kind = 'subagent'` recorded
      at creation so the lineage is a fact from the first turn. It returns the parent id it
      resolved, because `threads.parent_thread_id` references a row — a parent that has not
      committed yet cannot be referenced, and that must be visible at the call site rather
      than discovered as a foreign-key failure.
    - The dispatch layer opens that session, seeds it with the task message exactly as the
      live window builds it, and installs a per-turn persist so a crash keeps the work.
    - Relief itself is injected, not constructed there: `bind_session` takes a
      `SubagentRelief` factory and the composition root supplies the gate. The concrete gate
      lives in `orchestration`, which wraps `cognition`, and `[INV-HARNESS-04]` forbids the
      dependency — `tests/layering.rs` rejected the first, direct placement. The dispatch
      layer decides *that* a child needs relief; the root decides what it is made of.
    - `Agent::has_context_projection_gate` / `::context_prune_threshold_tokens` exist so the
      wiring can be asserted: a gate that was never installed fails silently, because
      `project_context_if_needed` reads a missing gate as "nothing to do".

- **Sessions created before the fact mirror existed now get their facts backfilled (migration 27).**
  - The graph repair below only fills `causal_nodes` on a session's *next* commit. A session
    already at the context ceiling cannot reach a next commit — precisely the session that
    needs compaction — so migration 27 backfills from `entry_memberships`, which already
    holds every entry's identity, order and sequence. `INSERT OR IGNORE` on the composite
    primary key makes it idempotent: a complete database passes through untouched, a
    partially-mirrored one completes.
  - It is a Rust step rather than inline `sql` because inline SQL in a batch is applied
    *before* the batch's Rust hooks, so a backfill there would run against the
    pre-migration-26 schema and find no `workspace_effects` table.
  - Payloads are written in the exact serde shape `NodePayload` and `Role` require —
    `{"type":"message","message":{…}}` with capitalized roles. A plausible-looking shape is
    not merely unreadable: one bad payload fails the entire hydrate, which is the failure
    this migration exists to end. The test asserts a real `load_session_ir` round-trip
    rather than a row count.
  - Parent edges are deliberately left `NULL`. The true causal parent of an entry is the
    previous entry *within one lineage*, and a database holding forked branches cannot
    answer that without risking a cross-lineage edge — a wrong edge is worse than none,
    because `linear_path` follows it. The live mirror repairs the chain on the session's
    next commit (`ON CONFLICT DO UPDATE` writes `parent_id`: a fact's payload is immutable,
    its lineage was simply never recorded), and `newest_leaf` / `read_horizon` order by
    `seq` meanwhile so the graph is usable rather than silently empty. The test asserts this
    limitation instead of papering over it.
  - `MIGRATION_CATALOG_FINGERPRINT` moves with the new entry, as the catalog-immutability
    lock requires; migrations 1–26 remain byte-identical to their shipped form.

- **Context compaction works again, and a fold now says how much it actually saved.**
  - Automatic compaction had been a silent no-op. `compact_round_history` reads the
    canonical `SessionIR`, but nothing on the live turn path ever wrote `causal_nodes`:
    `commit_turn` and `replace_messages` persisted `entries` / `entry_memberships`
    only. `session_ir()` therefore hydrated an empty graph, and
    `CausalCompactor::compact_session_ir` took its `active_leaf.is_none()` early return
    on every call. No error, no notice, an unchanged window — the session simply grew
    until the provider rejected it. `save_session_inner` now mirrors the transcript's
    dialogue into the fact substrate inside the same transaction, idempotently (an
    entry's id *is* its node id), with a segment's first node linked to the newest
    existing fact so the graph stays one walkable lineage rather than one orphan chain
    per commit. A full rewrite replaces the facts instead of colliding with them: a
    rebuilt transcript restarts its sequence at zero.
  - The overflow backstop was dead for the same reason — `compact_round_history(..).is_some()`
    was always false — so a request that hit the context limit failed outright instead of
    compacting and retrying.
  - The IR's policy columns (`thread_policies.{rules,capabilities,guardrails,budget}_json`)
    held the schema's `{}` placeholder because no live path populated them.
    `load_session_ir` decoded the policy *before* the nodes, so a single missing
    `unattended` key failed the whole hydrate and discarded the session's entire causal
    graph. Both ends are fixed: `save_session_inner` derives a complete object per group
    from the thread row it writes in the same statement, and the loader decodes each
    column independently and falls back to documented defaults. Configuration must not
    be able to make a session's facts unloadable.
  - `resolve_active_branch` ignored `state.compaction_horizon` (`linear_path` hardcodes
    `None`), so even a successful fold handed back the full pre-compaction transcript —
    which is why the compression card could report `4 archived` and reclaim nothing. It
    now honours the horizon, matching `compiler.rs`'s Pass 1, so both projections agree
    by construction. `checkpoint.window_tokens_before` also reports the window it was
    given rather than the folded prefix, the only number that answers "did this shrink
    my context?".
  - A fold never survived a reload: `load_session_ir` hardcoded
    `compaction_horizon: None`. The horizon is read back from the graph's own
    `compaction` node, so it survives every path that persists facts. `save_session_delta`
    also advances `threads.active_leaf` onto the checkpoint when a fold creates one,
    since the checkpoint hangs off the folded head (a sibling of the preserved tail) and
    would otherwise be a dangling node no projection could reach.
  - Compaction no longer discards the prompt being admitted. The live round's history is
    `model_window()` **plus** the new user message, while the IR holds only committed
    turns; assigning the IR's view back wholesale dropped the prompt and made the model
    answer the previous turn's question. The caller's uncommitted tail is preserved.
  - The automatic path now cuts by `TargetTokens` instead of `PreserveTailRounds`.
    A fixed round count preserves the last N rounds verbatim regardless of size, so on a
    session whose recent rounds exceed the target the "compaction" returned a *larger*
    window than it was called to relieve. `TargetTokens` bounds the tail by the budget —
    the role `CompactionCutMode`'s own documentation reserves for the automatic backstop,
    with `/compact` keeping the round-shaped variant.
  - `nuo-server`'s `compact_round_history` — the copy `/compact` actually calls — was a
    verbatim duplicate of the harness implementation, so any fix landed in one place
    would have left the user-facing command broken. It is now a delegation.
  - The seam these defects shared had no test: every layer was individually correct while
    the feature was dead. `nuo-harness/tests/it/compaction.rs` drives the real store
    through `commit_turn` and asserts observable outcomes — compaction engages, the
    admitted prompt survives (including under a target far below the window), the
    checkpoint reaches the window and shrinks it, and the fold survives a reopen.

### Changed

- **The composer and the transcript are peer focus planes, and one `⇧Tab` crosses between them
  (ADR-0145).** The remove direction used to be `Esc`, which gave that chord five jobs on one
  keystroke — dismiss a completion, clear the transcript focus, interrupt the running round,
  dismiss an overlay, step back inside the scene — with the first match consuming the key. Pressing
  `Esc` to stop a runaway tool call could instead relocate the keyboard to the composer with the
  round still running, and `session.clear_focus` was advertised in Help and the config schema while
  being unassignable (`from_config` refuses `Esc`).
  - `App::focused_target` and `App::transcript_focused` are replaced by one
    `App::focus: Focus` (`crate::shell::focus`) over `FocusPlane::{Composer, Transcript}` with the
    transcript sub-state (`Browse` / `Entry(target)`) carried inside it. Both fields are private and
    `Focus::entry()` is the only entry accessor, so "an entry is highlighted while the composer is
    live" is no longer representable (`[INV-FOCUS-03]`). The 56 hand-maintained write sites collapse
    onto `enter_composer` / `enter_transcript` / `browse` / `toggle` / `retain_entry`, including the
    eight mouse branches that each wrote the old pair by hand.
  - `⇧Tab` (`InputAction::ToggleFocusPlane`) is the sole explicit crossing and is an involution: it
    flips the plane and nothing else, and the transcript's highlighted entry is remembered across a
    crossing, so glancing at the draft and returning lands on the same step (`[INV-FOCUS-01]`). It
    is a dedicated CSI sequence — no POSIX line-discipline key, no emulator-reserved sequence, no
    macOS Option composition, no Kitty-protocol dependency — and it pairs with `Tab`, which acts
    *inside* the composer plane. It is deliberately not remappable, like the `Esc`/Back grammar.
  - `Esc` never crosses planes. `SurfaceVerb::ClearFocusedTarget` and its `session.clear_focus`
    config key are deleted outright; `resolve_esc` now only dismisses a completion or interrupts, and
    `CommandId::CancelOrBack`'s focus-clearing branch is gone with it.
  - The two implicit exits remain, because in each the crossing is what the gesture already means: a
    click into the input box, and `Ctrl+N`/`↓` past the last entry with nothing left to scroll.
    `Focus::retain_entry` degrades a stranded highlight to browse focus **without** moving the plane.
  - The composer hint row now advertises `⇧Tab transcript` on every composer-plane row, and the entry
    rows say `⇧Tab composer` instead of `Esc back`; the Help dialog documents `Switch focus` and the
    entry walk. Two documentation promises that the code contradicted are corrected rather than
    restated: a printable key on the transcript plane is inert and is never absorbed into an
    unfocused draft (`[INV-FOCUS-02]`), and the entry walk's canonical chords are named as
    `Ctrl+P`/`Ctrl+N` in the five places that had drifted to `Alt+↑`/`Alt+↓`.

### Added

- **The activity strip states the queue's paused condition (ADR-0144).**
  - A session can hold `N queued` while the driver ships nothing, and the strip could not say why: the
    count and preview read identically whether the queue was waiting its turn or parked. It now appends
    a `paused` clause, budgeted ahead of the preview so the reason survives width pressure, with no new
    row (`[INV-FOOTER-02]`). The item *list* stays in the queue modal — `[INV-OUTBOX-05]` restates the
    split: a status belongs on `L1` chrome, addressable cursor-bearing content belongs in an `L3` dialog.

- **Invariant-tag uniqueness is now a build gate, not a convention (ADR-0143).**
  - An `[INV-*]` tag is a citation target, so two definitions of one tag leave every later
    reference ambiguous while still resolving. Nothing in the build noticed: completing the codec
    aperture minted `[INV-WIRE-01]` (already ADR-0005's zero-I/O rule) and `[INV-LANE-01]`
    (already ADR-0014's lane exclusivity) into a live ADR, and a hand audit was the only thing
    that caught them.
  - `nuo::dev::invariant_tags` + `cargo test -p nuo --test doc_governance` → `test_invariant_tags`
    now fail on any tag defined twice across `docs/`, reporting every site with its title and its
    rule statement so the two rules are distinguishable from the failure output alone.
  - A definition is the ADR template's shape — `- **[INV-XXXX-01] Title**: rule` — and nothing
    else. Citations in prose, bold leads, tables, and `.rs` comments are ignored, so the gate stays
    signal instead of flagging the dozens of legitimate references each tag accumulates. Only
    `docs/` is scanned: authority is an ADR, and a code comment may cite a tag but not mint one.
  - Five unit tests pin it in both directions (single passes, duplicate fails, citations ignored,
    cross-file sites attributed, `.rs` cannot mint), and the check was mutation-tested against the
    live tree before landing.

### Fixed

- **`[INV-LIFECYCLE-03]` named two unrelated rules for months.** ADR-0034 defines it as *Unified
  Takeover Escalation* (all process replacement funneled through `takeover_pid`); ADR-0045 defined
  it as *Intent-Driven Server Handoff* (an explicit `--port` detaches the server from the TUI).
  The ADR index row and the ADR-0045 CHANGELOG entry both cited `[INV-LIFECYCLE-03]` without
  saying which rule they meant, so the citation was unresolvable. ADR-0045's rule is now
  `[INV-LIFECYCLE-08]`, with its index row and CHANGELOG entry updated; ADR-0034 keeps the tag it
  defined first.

### Removed

- **The unwired wire-codec lane is deleted, not documented (ADR-0143).**
  - Auditing ADR-0084's claim that `nuo-inference-wire` had been shrunk to "pure wire codecs"
    found the opposite: a full codec suite was still there and **no shipped binary called any of
    it**. Measured references from every other crate's `src`: `Endpoint`, `ProviderVendor`,
    `WireClient`, `WireRequest`, `WireResponse`, `WireChunk`, `StaticApiKey`,
    `DynamicCredentials`, `CredentialsProvider`, `WireError`, the whole `discriminative` lane,
    all five per-vendor `build_request` implementations and their dispatcher, and
    `generative/stream.rs` — **zero each**.
  - Deleted outright, no shims: `discriminative/`, `credentials.rs`, `endpoint.rs`,
    `error.rs` (`WireError` had zero constructors and zero consumers, so the two parsers
    that named a `Result` were made total and the caller's impossible `map_err` chain went
    with it), the four remaining vendor codecs, `protocol/mod.rs`'s dispatcher, `stream.rs`,
    `google_interactions::build_request`, and the two test files plus `fixtures/corpus/` that
    covered them. 5,146 → 1,676 lines (−67%).
  - `WireClient` is **not** in that list: ADR-0088 deleted it a year earlier when it converged
    every provider onto `nuo-egress`. Attribution matters here — claiming it would have been a
    claim about someone else's work, and this changelog had it wrong in its first draft.
  - Kept, each with a named live consumer: `WireProtocol` (every spec and route),
    `find_balanced_object` (harness router + two stream parsers), `loop_detector` (harness
    governance), `token_classification` (pricing), and
    `protocol::google_interactions::{parse_response, parse_chunk}`
    (`nuo-provider-google-antigravity`).
  - `http`, `async-trait`, and `thiserror` dropped. The crate can no longer perform I/O or host
    a transport, so `[INV-AP-01]` is now a manifest fact rather than a paragraph.
  - `crates/nuo-inference-wire/README.md` was left describing the deleted lane for a while
    during this work — dual-lane architecture, discriminative protocols, "Wire Codec",
    "SSE Stream Demuxer" — the exact failure mode this ADR set out to fix, in the same
    directory as the code it described. It now names the live surface and its consumers.
  - The dead layer is why the documentation rotted: the `openai_responses` codec advertised
    `previous_response_id` continuation in its module doc while its `WireRequest` had no field for
    it, and nothing noticed because nothing called it. `[INV-AP-03]` now forbids re-growing an
    unwired second implementation.

### Changed

- **Two ADRs recorded unexecuted work as verified; both are corrected (ADR-0143).**
  - ADR-0084's S2 "verification record" described `crates/nuo-decision` as "established" with a
    green gate. No such crate exists and none was ever created; ADR-0086 had amended S2 away. The
    record is retracted in place. Its S3 claim that the crate held "zero backward-compat
    forwarding shells" is marked partially retracted — the credential/endpoint layer and the
    unwired codec dispatcher survived, and `async-trait` remained a dependency of a crate the
    record calls dependency-pruned.
  - ADR-0086 recorded the discriminative lane as having **"Zero Production Consumers"**, then
    *relocated* it rather than removing it, and declared a dual-lane invariant over it. One year
    later it still had none, and the "shared transport substrate" the invariant named had none
    either. §1 and the dual-lane rule are superseded in part; its §3 (retire `nuo-decision`,
    decouple `nuo-protocol`) and §4 (no `Decision*` hedging aliases) remain live doctrine. Its
    crate-tree diagram listed ten files that never existed and is annotated as a plan.
  - Two of ADR-0086's own invariant tags collided with unrelated rules already in force
    (`[INV-WIRE-01]` belongs to ADR-0005/0006's zero-I/O rule, `[INV-WIRE-02]` to ADR-0006's
    contract-layer rule). They are re-tagged `[INV-AP-04]`/`[INV-AP-05]` so a citation resolves
    to one meaning.
  - `docs/dev/subsystems.md` and `[INV-MOD-01]` no longer claim a dependency pruning that had not
    happened.
  - ADR-0088 (which owns this crate's zero-I/O pruning, and had already removed `WireClient`) is
    amended explicitly rather than bypassed: this decision extends its pruning from transport to
    codecs and overturns its §2 rejected alternative ("discarding canonical wire IR destroys
    `SseDecoder` and breaks loop detection") by showing each clause of that premise was already
    false — the SSE decoder providers use lives in `nuo-provider`, loop detection survives, and
    `ContentBlock` was kept.
- **The OpenCode Go channel rides its portable Responses surface, as a declared dialect (ADR-0142).**
  - The vendor's Console documents that every Go text model works through every API because it
    *translates*; probing `POST https://opencode.ai/zen/go/v1/responses` with a subscription key
    confirmed 23 of the 28 catalog ids answer `200` there, tool calls included. The `opencode-go`
    spec therefore defaults to `WireProtocol::OpenAiResponses`, and every OpenAI-family baseline row
    moves with it. Anthropic- (Claude, MiniMax, Qwen) and Google-routed (Gemini) rows keep their
    dedicated `/messages` and `/v1beta` routes through `protocol_roots`.
  - A translating gateway is not any vendor's native shape, so it gets its own dialect:
    `ProviderDialect::Portable` → `OpenAiResponsesDialect::Portable`. It answers `false` to
    `nested_tool_definitions` (the gateway validates the flattened OpenAI tool object and rejects
    DeepSeek's nested `function` form with `400 … requires a native Responses target`) and to
    `supports_store` (`store` and `previous_response_id` both answer `400`; the vendor calls the mode
    "portable" because the full conversation must ride along every turn).
  - The sharp edge this closes: the upstreams behind that single URL enforce **opposite** reasoning
    replay rules — one rejects an item without a `summary` array, another rejects a turn whose raw
    chain was dropped. A `dual_form_reasoning_replay()` predicate makes those routes emit
    `summary[].summary_text` and `content[].reasoning_text` together, which is the only shape every
    upstream accepts. Pruned older turns keep an empty `summary` array and omit `content` entirely,
    because an empty `reasoning_text` is itself rejected. Items are emitted only where the wire
    demands one or a chain actually exists, so plain prose turns stay unchanged [INV-PROV-RESPONSES-REPLAY-01, INV-PROV-RESPONSES-REPLAY-02].
  - Statefulness is **per model behind that one URL**, which is why the surface declares
    `Stateless` rather than either extremity. The converted rows (`deepseek-v4.1-flash`, every
    GLM/Kimi/MiMo/Hy/LongCat/Step/Qwen and MiniMax row) hard-reject `store: true` and
    `previous_response_id`. The native rows (`grok-4.7`, `gpt-6-luna`, `gpt-5.6-luna`) genuinely
    store and complete a delta-only tool round. Because the model is selected at runtime from a
    relay-controlled catalog, the only contract that holds for all of them is the intersection:
    no `store`, full context every turn.
  - `deepseek-v4-pro` is the trap that keeps this honest: it accepts `store: true`, answers with an
    id, and still remembers nothing. "`store` returned 200" is not storage — the ADR-0114 rule,
    now demonstrated per model. The `commandcode-goat` relay is `Stateless` for a third reason: it
    accepts `store: true` then rejects every continuation with
    `InvalidParameter.PreviousResponseNotFound`.
  - Wire reference: [`docs/reference/openapi/opencode-go-responses.yml`](docs/reference/openapi/opencode-go-responses.yml),
    each fact marked `probe` (sent and read) or `docs` (vendor-stated).
- **Agent guidance is user-owned workspace input, not repository documentation (ADR-0141).**
  - `AGENTS.md` is the file the harness loads as untrusted project input behind the workspace
    trust gate (`PROJECT_RULE_FILES`, `/trust instructions`), so repository documentation no longer
    treats it as a normative source. `nuo::dev::doc_links` now drops user-owned surfaces from the
    governed documentation set entirely (they are never link-, anchor- or absolute-locator-checked),
    and fails the build when governed documentation cites one as authority.
  - The five sites that bound it are re-pointed at the standards suite that already owns each rule:
    ADR-0067 §2 no longer prescribes the file's structure, and the "mechanisms over exhortations"
    drivers in ADR-0094/0105/0106 and ADR-0126 cite
    [`docs/dev/standards/invariants.md`](docs/dev/standards/invariants.md) §1 instead. A section
    citation is now mechanically rejected in the code-styled form `AGENTS.md §3` that had rotted.
  - Retire the two dangling tags `[INV-AGENT-01]` and `[INV-AGENT-02]`: their definitions were
    deleted with ADR-0067 while 30 citations (22 documents) survived, so the tags resolved nowhere.
    The rules they stood for are enforced by [`adr.md`](docs/dev/standards/adr.md) §2–§4, which is
    what the surviving prose now cites. `[INV-AGENT-05..07]` are untouched — they are defined in
    ADR-0009/0010.
  - Fix the truncated `[INV-LOCK-01]` reference in ADR-0090's lease diagram
    (the ratified tag is `[INV-PERSIST-LOCK-01]`), and correct the `ask_user` storybook prompt that
    claimed edits to the file had to comply with ADR-0011.

## [0.0.66] - 2026-11-01

### Added & Changed

- **Command effect classes: a reading is not an act, so only state mutations are recorded (ADR-0140).**
  - Every built-in slash command now declares a `CommandEffect` — `Mutation` (an act: durable state
    changed, remembered at its timestamp seam in the thread) or `Reading` (a report of the world at the
    moment it was asked: answered in full, never recorded). The declaration lives in the one vocabulary
    table that already generates completion, `/help`, the catalog and dispatch, as `effect: { bare, verb }`
    plus a per-verb effect, and omission is a compile error.
  - `verb_effect` is a separate, mandatory field because the fallback is the handler's `_` arm, not its bare
    arm: `/jobs` lists with no argument *and* with an unrecognised one, while `/role` lists bare and
    switches identity on any argument (user role ids are dynamic, so no verb table can enumerate them).
  - The recorder collapsed into one funnel — **emit always, persist iff durable** — so a handler can no
    longer decide whether it is remembered. Three conditions: an act happened in this process, the command
    is an act, and the reply is not a rejection. `record_ack` gained `resp_tx`: it used to persist silently,
    which made `/stats`, `/trace`, `/usage` and `/quotas` invisible to every non-TUI client.
  - A dispatch completeness net brackets every mutation arm by a ledger mark, so an act that runs always
    leaves at least an invocation-only row.
  - The client files a reading's reply as a typed `ClientNotice::CommandReceipt` in the retained notice log
    instead of a thread row, and stages no optimistic row for it. Because the catalog arrives asynchronously
    (and `CommandCatalog::default()` is empty, which predicts an act), a `Reading` reply also **withdraws** any
    row staged on that stale prediction — otherwise the row was later marked `Cancelled` and stayed in the
    thread as a ghost claiming a command never answered. Surface-owned commands
    (`/models`, `/connections`, `/tools`, `/mcp`) now answer with guidance instead of being silent, and
    record nothing — this process never touched that state.
  - Wire: `CommandSpec.effect`/`.verb_effect`, `CommandSubcommandSpec.effect`, `RoundEvent::CommandResult.effect`;
    `PROTOCOL_VERSION` and `MIN_PROTOCOL_VERSION` 19 → 20, census re-blessed.
  - Bound invariants `[INV-CMD-05..08]`.
- **The pre-split command ledger is retired, not filtered (ADR-0140, schema v17).**
  - Rows written before the boundary mixed acts with readings and the class was never recorded, so no
    load-time filter can separate them. `CURRENT_SCHEMA_VERSION` 16 → 17 and the ledger is cleared on load,
    the ADR-0059 clean-break precedent: a thread's acts are reconstructible from its own state, a stale
    measurement is useful to nobody.

- **Notice catalog: one typed registry for every client disclosure (ADR-0138).**
  - The notice funnel now accepts only a typed `RenderedNotice`, whose only constructors are the closed `ClientNotice`/`ClientTopic` catalog and the closed wire projection. The free-form `record_notice(severity, topic, text, at_ms)` / `record_notice_with_detail` entry points are removed, so a producer can no longer invent a topic outside the vocabulary or fake a timestamp.
  - Every structural client disclosure (link loss, link-send failure, session-prep failure, queued-while-preparing, tab retirement, clipboard faults, provider-retry receipts, OAuth steps, catalog-sync warnings, link-open failures) is now a catalog variant with fixed severity, topic, and wording; local topics join the closed wire vocabulary, so the client's own rows no longer fall back to the generic `notification` topic.
  - Timestamps are stamped once by the funnel from the single client clock; the historical `at_ms: 0` call sites are gone. `AppMutation::NoticeDisclosure` carries the typed payload, and `startup_notices` carries catalog kinds. Binding invariant `[INV-NOTICE-08]`.

- **Severity-band notice cards: color-only severity, triangle eradicated (ADR-0139).**
  - Notice severity is now conveyed by color alone. A theme-derived `SeverityBand` (background wash + tone foreground from the palette's own severity accents) paints the notice-center topic pill, and a tone-colored left rail replaces the transcript head's lead glyph. The `[ERROR]`/`[WARN]`/`[OK]`/`[INFO]` text badges and the `▲`/`ℹ`/`✗`/`✓` header glyphs are deleted from the cards.
  - Monochrome/VT100, where every accent collapses to the terminal default and color carries nothing, falls back to an explicit textual severity marker (`topic error` / `topic warn`) — the exact profile the deleted glyph used to serve, so the removal is not a color-blind regression.
  - The raw `▲` literal — which had no `GlyphSet`/ASCII fallback and rendered `?` on VT100 — is eradicated, including from the transient toast (now `!`). Binding invariant `[INV-NOTICE-09]`.

- **Steering admission provenance: nothing enters the thread until the harness admits it (ADR-0137).**
  - Busy-Enter steering no longer appends an optimistic `DeliveryStatus::Queued` message at the transcript
    tail. It is staged **out-of-thread** in the session's existing outbox (`QueuedDispatchState::Steering`),
    and is materialized only by `RoundEvent::SteerAdmitted` via `TranscriptEdit::InsertAdmittedSeam`, which
    *appends* at the seam the harness persisted. Appending is load-bearing: `App::messages` holds the whole
    thread, so head insertion would put a round-N steer above round 1 of any conversation with history.
  - Pending steers are disclosed by the surfaces that already exist — the single-row `ActivityStrip` and the
    `Ctrl+Q` queue modal — so no new footer row is added (`[INV-FOOTER-02]`). The queue dialog now projects
    through `App::outbox_projection`, so the rows listed and the rows `D`/`Enter` address are the same set by
    construction, and a steer row is tagged as such.
  - An admitted in-round interjection renders as a **one-body-row** `› steer` block: no header row, no
    header/body gap, no top/bottom transition rows. `default_group_end` accordingly lost its steer-absorption
    branch — a steer can no longer fall between two halves of one turn, and the absorption existed to paper
    over exactly the optimistic staging this change removes.
  - Dead lifecycle state deleted rather than documented around: `DeliveryStatus::HeldNextRound`,
    `TranscriptEdit::HoldInserted`, and the `user_surface_queued` path had no producer on any production
    path. `CancelSteer` is now wired client-side, restoring pending-steer recall without a new verb.
  - Bound invariants `[INV-STEER-01..04]`.

- **Dedicated command-output pager, replacing inline transcript explosions.**
  - A focused tool step opens a full-terminal `DialogKind::CommandOutput` pager (`o`/`v`): line-numbered
    output, continuous `j`/`k`, `PgUp`/`PgDn`, `Home`/`End`, `g`/`G` navigation, `y`/`c` to copy the whole
    log, and `q`/`Esc` to return to the exact prior transcript position.
  - The pager reuses the shared `ContentModalSpec::TOOLS` frame, scrollbar, and footer primitives rather
    than carrying its own chrome.

- **Workspace-free sessions get a baseline tool surface.**
  - The native capability suite (fs/exec/ast) was previously admitted only when a session was bound to a
    project workspace, so a workspace-free session (e.g. `ops`) had no filesystem or exec tools at all. The
    suite now anchors to the session's workspace root when bound, and to the current working directory
    otherwise, with scope admission left to each role's declarative tool policy.
  - Switching to a role now applies that role's `default_confined()` posture and emits
    `RoundEvent::ConfinementChanged`, instead of inheriting whatever posture the tab was in.
  - The `ops` role gains the `debug` subagent profile.

- **Runtime diagnostics journal.** `nuo-host` gains a bounded (`1 MB`, `~500` retained entries)
  JSON-lines journal under the host log directory that records lifecycle, takeover, and transport-disconnect
  events across processes without contending on the database. Server start/exit are recorded.

- **Manual testing guide rewritten to match the unified binary.** `docs/dev/manual-testing.md` collapses a
  651-line runbook into a direct build-and-run guide (TUI, headless one-shot, server lifecycle, sandbox
  isolation), and `docs/dev/testing.md` drops the retired `nuo-tui` crate from its examples.

### Removed

- **`list_dir` is gone from the tool surface.** It had already been pruned from every role's capability set
  (ADR-0064) but remained implemented in `nuo-tool-fs` and `BuiltinTool`; the tool, its `EntryClass`
  `[DIR]`/`[EXEC]`/`[LINK]`/`[FILE]` tag machinery, its `ls`-parity table renderer, and its snapshot are
  deleted. Exploration is pattern globbing (`find_files`) and content search (`search_text`), which answer
  the same question without a stepwise browsing loop.

- **Dead SQLite command path.** `PersistenceHandle::record_command`,
  `PersistenceCommand::RecordCommand`, and `db::usage_projection::record_command` had zero callers, and the
  row they wrote violated the `commands` table's own `REFERENCES sessions(id)` constraint (`session_id = ""`
  with `foreign_keys = ON`) — the write could never have succeeded. The session file is the ledger;
  `[INV-PROV-07]`.

### Fixed

- **`hypervisor` reported the command-ledger length as `turn_count`.** It was never a turn counter, and
  narrowing the ledger to acts (ADR-0140) made it silently under-report; the session's own `round_counter` is
  the authoritative answer, reported as `round_count`.
- **Two stale artefacts from the ADR-0137 steering change**, found while landing ADR-0140: a dead debug
  `eprintln!` pair in `nuo-view/src/message_body.rs` (one of which referenced a variable out of scope, so
  the crate did not build), a `NoticeSeverity::Warn`/`Cell::bg` pair in the notice tests, and tests still
  constructing `DeliveryStatus::Queued` (deleted with the outbox move). The obsolete
  `admitted_steer_inserts_at_document_head` test asserted head insertion — the exact behaviour ADR-0137
  names as the original bug, superseded by `InsertAdmittedSeam` and covered by
  `shell/tests/steering_admission.rs` — and is removed.

## [0.0.65] - 2026-10-31

### Fixed

- **Reasoning effort selection for CommandCode `deepseek/deepseek-v4-flash-fast`.**
  - Registered `deepseek/deepseek-v4-flash-fast` (`DeepSeek V4 Flash Fast`) into `nuo-provider-commandcode-goat` baselines and `COMMANDCODE_BUILTIN_MODELS` with the `LOW_HIGH_MAX` reasoning-effort ladder.
  - Previously, `deepseek/deepseek-v4.1-flash-fast` was seeded but its V4 sibling `deepseek/deepseek-v4-flash-fast` was missing from baseline registration, causing it to fall back to an empty effort ladder so reasoning depth could not be selected in the model editor.
  - Added rate-card aliasing in `pricing::registry` for `deepseek-v4-flash-fast` and `deepseek-v4.1-flash-fast`.
- **DeepSeek Context Hygiene, Capability Alignment, and CoT Windowing.**
  - `WorkspaceTopologyGuidance`: dynamically gates parallel tool batching instructions on `Provider::supports_parallel_tool_calls` (false on DeepSeek dialects) and `code_query` references on actual tool availability in the active role, eliminating phantom tool hallucinations and conflicting batch directives.
  - `strip_fallback_invocation_markup`: implemented range-based excision of text-fallback JSON tool calls and surrounding markdown code fences, completely preventing raw tool call JSON and command snippets from leaking into persistent assistant message content.
  - DeepSeek CoT hygiene: windowed `reasoning_content` replay on OpenAI Chat Completions and Responses protocols so only the active latest assistant turn carries full chain-of-thought, while older turns with tool calls carry empty string placeholders, eliminating context saturation and V-shaped attention collapse.
  - DeepSeek baseline model guidance: implemented ADR-0130 Step 5 default baseline guidance in `Config::resolve_model_guidance` to enforce concise technical language, prohibit conversational pseudo-tool markdown blocks, and require result synthesis over command retry loops.
  - `TrajectoryGuard`: rephrased repeat tool block directives to instruct models to synthesize existing observations rather than encouraging speculative command variations.

## [0.0.64] - 2026-10-31

### Changed

- **Collapse Command Execution Output by Default.**
  - Tool step disclosure for `execute_command` now defaults to collapsed so voluminous shell output does not crowd out transcript context.
  - Failures, denials, and non-zero exit codes continue to auto-expand via the step lifecycle rules.
  - Configurable via Settings → Components or `[tui.default_expanded] execute_command = true`.

## [0.0.63] - 2026-10-31

### Added

- **Wire Drift Governance and Canonical Surface Census (ADR-0136).**
  - Protocol drift surfaces as an explicit typed frame (`Wire::Error(WireError::ProtocolDrift)`) rather than an abrupt transport disconnect.
  - Checked-in variant census (`crates/nuo/src/dev/wire-census.txt`) and `nuo dev census` tooling prevent silent wire divergence; enforced by `test_inv_wire_census_matches_protocol_version`.
  - Added link resilience tests verifying reconnects and drift detection across server-client handshakes.

### Fixed

- **Subagent Disclosure: Live Thinking and Child Steps Now Actually Expand.**
  - `TranscriptMessage::push_reasoning_delta` appended `raw` without re-parsing
    `blocks`, so an expanded *streaming* reasoning trace painted an empty shell
    until `StreamReasoningEnd` re-parsed the whole chain. The disclosure body is
    drawn from `blocks`, so this only ever showed through the subagent folding
    path (`push_subagent_event`), which is that method's only caller — the
    primary stream already appended through `push_stream`. The append now funnels
    through `push_stream`, so one streaming mechanism serves both.
  - The folding path ignored `[tui.default_expanded] thinking` entirely (the
    trace was constructed collapsed), making the setting dead for every live
    subagent trace while a resumed child honoured it.
  - Nested subagent tool steps now resolve their default disclosure from the same
    lifecycle rule as top-level steps (`nuo_view::disclosure_config::tool_step_expanded`,
    which the live applier and the restore pass also delegate to).
  - `TranscriptEdit::ReasoningFinalize` no longer hand-rolls the
    `raw`/`reparse`/`content` trio; it calls `finalize_reasoning` + `set_reasoning_duration`.

- **SceneBar Carries No Chords; Help Is the Sole Discovery Surface.**
  - Tier 2 SceneBar renders pure chevron affordances (`‹` / `›`) instead of
    `‹ Alt+[` / `Alt+] ›`. A printed chord is a hardcoded copy of a remappable
    binding, and the row's job is to say *where you can go*, not *what to press*.
  - `Key::display()` / `Key::chord()` returned `·` for `Alt+[`, `Alt+]`, `Alt+,`
    and `Alt+.` — the alt arm of the chord vocabulary only covered `a..=z`. Every
    surface asking a key what it is called got a placeholder, which is exactly
    why the SceneBar had been hardcoding the text. The vocabulary now covers the
    punctuation chords, plus `Alt+←`/`Alt+→`.
  - The Help dialog resolves every chord it prints from the live keymap
    (`GlobalOverrides` / `SurfaceOverrides`), so a user remap changes the display
    and an unbound command reads `unbound` instead of a plausible keycap. Corrected
    the mislabelled `Alt-[ / ]` row: it walks the tab's *scene history*, not tabs.
    Added a dedicated **Scene Navigation** block (history, step focus, clear focus)
    and a **Composer & System** block (send, steer/follow-up, palette).

### Changed

- **Chrome No Longer Prints Retired or Invented Chords.**
  - The activity strip advertised `C-x q` / `C-x b`, a namespace ADR-0131 retired
    outright — both keycaps named key sequences that dispatch nothing. It now
    resolves the queue chord from the live keymap (and the armed-interrupt pair
    from the resolved `CancelOrBack` binding), and renders **no** keycap when the
    command is unbound. `[INV-AFFORDANCE-02]`.
  - `ActivityStripProps` therefore carries `queue_key`, and `TranscriptProps`
    carries `interrupt_key`, both resolved by the caller.

- **The Entry-Focus Hint Names the Verb the Entry Actually Supports.**
  - `HintState::EntryFocused` gained a `subagent` discriminant, fed from the
    focused message itself (`App::focused_entry_kind`). A subagent task has no
    inline body — activation returns `EnterSubagent` — so the row now says
    `open subagent` instead of promising `Space expand` for a body the renderer
    never draws.

- **A Disclosure Policy Is Declared Only Where a Body Exists.**
  - `ToolComponent` gained `has_inline_body`. Subagent delegations declare
    `false`: `draw_subagent_inline_step` paints two fixed rows and reads no
    `expanded` flag, and activation drills into the scene rather than toggling.
  - Such components are filtered out of the Settings → Components rows
    (`disclosable_components()`), and `default_expanded()` is `false` for them
    regardless of `expanded_by_default`. The panel previously offered a
    "Subagent Delegations — expand by default" switch wired to nothing.
  - `[INV-COMPONENT-09]`-style rationale recorded as ADR-0020 §9; ADR-0020 §8 no
    longer claims subagent tasks render the disclosure marker.

- **ADR-0092 / ADR-0131 contracts updated** for the chord-free SceneBar
  (`[INV-SCENE-03]`, `[INV-INTERACT-01]`), the new `[INV-HELP-04] Sole Chord
  Discovery Surface`, and `[INV-AFFORDANCE-02] Resolved Chords Only`.

### Fixed (workspace)

- **Completed the ADR-0135 `Session` → `Thread` nomenclature migration** in
  `nuo status`, `nuo commands/thread`, the shell test fixtures, and the serve
  integration suite, and renamed the raw `EndSession` attach frame assertion to
  the shipped `EndThread`. `cargo check --workspace --all-targets` and the full
  test suite were failing to compile before this.

### Changed

- **Provider-Retry Vocabulary: the Clause Tells Time, the Record Does Not.**
  - The activity bar's setback clause is now `retry 1 in 4s` while backing off and
    `retry 1` once the retried request is in flight, replacing
    `retry 2/30 (next in 0.8s)` / `retry 2/30 (running for 1.2s)`.
  - The ordinal is the retry (one attempt past the first request), not the wire's
    `attempt`, so the first retry reads `retry 1` instead of `retry 2`.
  - The configured attempt budget left the live bar; it is stated once in the
    retained notice-log receipt (`retry 1 of 29`) and in the exhausted-round error.
  - The countdown is whole seconds rounded up (no tenths churn, never `0s`), and the
    redundant in-flight timer is gone — the status verb and the round elapsed clock
    already cover it.
  - **The countdown is the bar's alone.** The retry receipt in the notice center is
    a static card read at an arbitrary later moment, so it carries only
    time-invariant facts (`retry 1 of 29`); a countdown baked into it was not
    redundant but false, since nothing can tick a frozen card back to the truth
    (`[INV-RETRY-08]`).
  - **Both sides of the receipt's ratio are retries.** The denominator is
    `retries_capacity()` (`max_attempts - 1`), not `max_attempts`, so a round that
    may spend 29 retries reads `retry 1 of 29` and agrees with the
    "Exhausted 29 retry attempts" error for the same round (`[INV-RETRY-09]`).
  - `RetryProgress::receipt_label` and `format_retry_countdown` are the new
    vocabulary (the one-decimal `format_retry_duration` had no caller left and is
    deleted); the headless stderr record now reads its count from the same owner
    instead of re-deriving `attempt/max_attempts`.

## [0.0.62] - 2026-10-31

### Refactored

- **Decoupled Color Scheme Wire Contract and Presentation Boundary.**
  - Migrated `ColorSchemeConfig`, `ThemeFile`, and custom color scheme schemas from `nuo-host` and `nuo-protocol` to `nuo-ui-primitives`.
  - Replaced concrete UI theme types with generic `serde_json::Value` payloads in `AgentRequest::UpdateTuiColorScheme` and `AgentResponse::TuiColorSchemeUpdated`, maintaining headless server purity and eliminating presentation substrate leaks across IPC.
- **Optional System Clipboard in Headless Runtime.**
  - Gated `arboard` in `nuo-host` behind an optional `clipboard` feature flag, providing safe fallback stubs when compiling for headless or minimal server profiles.
- **Dependency Hygiene and Cargo Profile Tuning.**
  - Pruned unused crate dependencies across workspace crates, providers, and capability tools (`cargo-machete` hygiene).
  - Configured workspace dev and test build profiles with line-table debuginfo (`debug = 1`), unpacked split debuginfo (`split-debuginfo = "unpacked"`), and optimized external dependencies.
  - Added `.cargo/config.toml.example` template.
  - Consolidated standards documentation, removing obsolete workflow documents and redirecting architectural citations to `docs/dev/subsystems.md`.

## [0.0.61] - 2026-10-30

### Added

- **Two-Track Notice Architecture and Sovereign Notice Center Dialog (ADR-0134).**
  - Added sovereign `DialogKind::Notices` (`NoticesDialog`) with `DialogScope::Global`,
    presenting retained system notices in reverse-chronological card-stack layout with
    severity indicators (`ℹ`, `▲`, `✕`), topic pills, timestamps, and expandable details.
  - Added full keyboard navigation for the notice center (`j`/`k`, `Enter`/`Space`
    expansion toggle, `c` to copy focused notice or diagnostic payload, `d`/`x` to clear history,
    `Esc` to dismiss).
  - Connected the TabBar status cluster badge `[!N]` and `Alt-o` / `Ctrl-o` shortcuts
    directly to open the notice center dialog, automatically clearing unread fault badges
    while preserving history for review.

### Removed

- **Eradicated Footer Notice Dock (`[INV-NOTICE-02]`).**
  - Permanently removed `FooterRowId::NoticeDock` and associated dock sizing logic
    (`notice_dock_rows`, `notice_dock_ceiling`, `expanded_detail_rows`) from `nuo-ui-primitives`
    and `nuo-view`, guaranteeing 100% spatial immobility for the composer area.
  - Purged `RetryResolution` and `RetryResolved` event types from the protocol and
    transcript, avoiding operational retry noise pollution in the conversation document.

## [0.0.60] - 2026-10-30

### Added

- **Typed Attach Readiness (ADR-0133).**
  - Added `SessionPhase` / `PrepareStage` / `SessionPhaseUpdate` and
    `AgentResponse::SessionPhase`, so a claimed session reports
    `Binding -> Loading -> Preparing -> Ready` (or a typed `Failed`) instead of
    silently waiting for assembly.
  - Extended `SessionSnapshot` with the durable command ledger, round
    interrupts, retry resolutions, and command catalog, making it the complete
    authoritative hydration payload.

### Changed

- **The attach handshake is now bounded and network-free
  (`[INV-ATTACH-03]`, `[INV-ATTACH-04]`).**
  - `Wire::Welcome` carries only `session_id` + `SessionPhase`; protocol
    `PROTOCOL_VERSION`/`MIN_PROTOCOL_VERSION` advance to 18.
  - The server claims an identity and acknowledges before opening the session
    store, building the harness, scanning skills, running hooks, or resolving
    provider credentials. Assembly runs in a background build task with a
    request buffer and a build budget.
  - Eager OAuth refresh is removed from bootstrap and provider activation;
    credentials resolve lazily and single-flight on the first request. Remote
    skill repositories load after `Ready`; SessionStart hooks run inside a
    bounded `Preparing` phase. This fixes the reported
    `timed out waiting for handshake from server` failure when a provider's
    OAuth endpoint is unreachable.
  - The client mounts immediately on Welcome, hydrates from `SessionSnapshot`,
    gates prompt submission on `Ready`, queues pre-`Ready` input, and treats
    post-Welcome failures as retained notices. Attach/control/monitor now use
    separate liveness deadlines.
  - Registry reads no longer hold the sessions lock across SQLite overview
    reads; durable binding lookups and the bounded store open run on the
    blocking pool.

### Removed

- Removed the dead `attach_smoke` example and the duplicated transcript read in
  bootstrap.

## [0.0.59] - 2026-10-30

### Added

- **Dynamic Model Availability Rules and Live Quota Evaluation.**
  - Added `ModelAvailabilityRule` on `ProviderUsage` to allow providers to dynamically report rate limits and quotas evaluated at runtime.
  - Extended `Availability` with compact status labels (e.g. `disabled: 5h limit`, `disabled: tier`), detailed explanations, and unix epoch reset timestamps.
  - Implemented live 5h rolling quota limit tracking for Google Antigravity Claude models with automatic availability de-escalation and reset time formatting.
  - Displayed model availability status in the connection and model picker overlays, rendering status badges and reset countdowns.
- **Terminal Shortcuts and Conflicts Documentation.**
  - Documented keyboard shortcut trade-offs, escape sequences, POSIX terminal collisions, and terminal emulator configurations in `docs/explanation/terminal-shortcuts-and-conflicts.md`.

### Changed

- **Keybinding Harmonization.**
  - Bound `Alt-t` to open a new tab/session (`CommandId::NewTab`), aligned `Alt-w` for closing tabs, and verified `Alt-o` for opening notices.
  - Standardized Help Dialog bindings display, advertising canonical chords and slash commands (`/commands`, `/dashboard`, `/threads`, `/stats`, `/connections`).
  - Cleaned up section header styling in help overlays.

### Removed

- Abolished deprecated `commandcode-plan` and `opencode-plan` provider aliases and removed legacy `docs/reference/openapi/commandcode-plan.yml`.

## [0.0.58] - 2026-10-30

### Added

- **Thread Orchestration Dashboard and Decoupled Model Usage (ADR-0129).**
  - **The session dashboard is refactored into a high-visibility fleet management workstation (`[INV-DASH-01]`).** Leads with authentic semantic thread titles, live task digests, attention flags (`NeedsApproval`, `NeedsInput`, `Failed`), and real-time execution activities across a multi-column table instead of opaque directory basenames and cards.
  - **Direct, orthogonal fleet actions (`[INV-DASH-02]`).** Single-keystroke operations (`Enter`/`a` attach, `i` interrupt, `k` terminate, `s` suspend, `n` new thread, `p` prompt, `/` filter) execute immediately against the active selection.
  - **Model usage accounting is decoupled from active thread sessions (`[INV-USAGE-01]`).** Shifted from an in-thread slash command to a session-free control plane request (`ControlRequest::GetUsageStats`). Token consumption and spend analytics are queryable cold prior to thread creation via `u` / tab toggle, `C-x u`, or the command palette. Wire protocol advances to version 17.

- **Model Guidance: Dynamic Prompt Engineering and Pure Cognitive Demarcation (ADR-0130).**
  - **Abolished static `Model.model_guidance: &'static str` scaffolding.** Behavioral prompt guidance is decoupled from provider transport instances and compiled binary metadata (`[INV-GUIDE-01]`).
  - **Hierarchical resolution cascade (`[INV-GUIDE-02]`).** Model guidance resolves across user `config.toml` via `Route Override > Exact Model ID > Glob Pattern > Model Family > Baseline Default`, handling relay prefixes (e.g. OpenRouter, SiliconFlow) and local backends (Ollama) cleanly.
  - **Base tier placement and subagent inheritance (`[INV-GUIDE-03..04]`).** Injected into `InstructionTier::Base` directly following identity tone to maximize prefix cache hit ratios, and automatically inherited by delegated subagents.

- **Help Dialog Architecture, TabBar Status Cluster, and Model Bar Purification (ADR-0131).**
  - **Purified `model_bar` of diagnostic notice clutter (`[INV-AFFORDANCE-01]`).** The model bar is dedicated strictly to inference route identity and context token telemetry.
  - **Standardized TabBar status cluster.** Persistent unread fault notice indicators (`[!N]`) are relocated to the TabBar right cluster alongside the persistent `F1 help` affordance.
  - **Sovereign Help Dialog (`DialogKind::Help`, `[INV-HELP-01..03]`).** Accessible via non-printable chords `F1` and `Alt-h`, partitioned into active scene context and client functional domains with single-stroke accelerator execution. The legacy `C-x` leader chord and arming state machine are abolished.

- **Client Identity Abolition and Provider-Private Transport Encapsulation (ADR-0132).**
  - **Abolished centralized `client_identity` monolith and global `ClientPreset` enum (`[INV-PROV-ENCAP-01]`).** Platform-specific transport headers (Google Antigravity, CodeBuddy, Codex, Copilot, ZCode) are encapsulated privately within their respective provider crates.
  - **Purified connection schema (`[INV-CONN-PURITY-01]`).** `Connection` removes `client_identity` and gains `headers: BTreeMap<String, String>` for custom proxy/relay endpoints, eliminating fake IDE identity selectors from presentation.

- **OpenCode Go now reports its subscription allowance (ADR-0036).** The Go plan
  is a subscription, but it is not unmetered: it enforces request quotas across
  rolling windows (20% of the monthly allowance per 5 hours, 50% per week, 100%
  per month), and `GET /zen/go/v1/usage` is the only surface that publishes those
  counters.
  - **The capability is bound by declaration, not by string.** `opencode-go` now
    declares `QuotaPort::OpencodeGo`, so dispatch reaches the fetcher through the
    provider's own spec (`[INV-PROV-08]`) — no provider-id or base-URL substring
    matching. A stored `opencode-plan` connection canonicalises onto the same
    surface and inherits the allowance instead of silently reporting
    `Unsupported`; `opencode-zen` publishes no allowance route and stays
    unbound.
  - **The projection reports what upstream measured, and nothing more.** Each
    window becomes a periodic bucket carrying the used fraction, the RFC 3339
    reset (as both epoch and raw string), and the percent upstream stated. The
    ambient badge names the window that runs out *first* — the number that
    actually constrains the account — rather than the lowest usage figure.
  - **`status` is the exhaustion signal, not `percent`.** Upstream floors
    `percent`, so an exhausted window can legitimately read `99`; a
    `rate-limited` window is reported as fully spent whatever its floored
    percentage says.
  - **Nothing unpublished is invented.** A window absent from the response is
    omitted rather than rendered as `0% used`, and a window with no reading is
    labelled `not reported` rather than producing a fabricated `100%`. Out-of-range
    percentages are clamped, since the upstream contract is a statement about its
    own arithmetic, not about bytes relayed by a proxy.
  - **The endpoint is derived structurally from the connection's own origin**,
    which matters more than it looks: the caller passes the *default channel's*
    `base_url`, and that differs per model — `/zen/go/v1/chat/completions` for an
    OpenAI model, `inference/go/anthropic/v1/messages` for a Claude model on the
    same connection, `inference/go/google/v1beta` for a Gemini one. Anchoring on
    the origin collapses all of them onto the single allowance route, because the
    allowance is billed per account, not per protocol. No host constant can
    drift, and mirrors (`dev.opencode.ai`, a local proxy) resolve too.
  - **The projection carries only what the surfaces render.** Buckets publish the
    used fraction (bar), the reset (countdown), and the window kind (ranking and
    label); `used_amount` / `total_limit` / `unit` stay empty because no surface
    reads them and the plan meters a percentage rather than an amount.
  - **Failure modes stay distinguishable.** `401` is a rejected key, `403` is an
    `EntitlementError` (valid key, no Go subscription), and `404` is route drift
    — each worded as what it means, so an operator is never left guessing which
    of the three they are looking at. The retired pre-release proposal shape
    (`rollingUsage` / `usagePercent`) is rejected rather than aliased: a second
    contract with no producer would turn drift into a silently-empty allowance.
  - Wire reference: [`docs/reference/openapi/opencode-go.yml`](docs/reference/openapi/opencode-go.yml).

### Fixed

- **The CommandCode `deepseek/deepseek-v4.1-flash-fast` model exposed no
  reasoning-effort ("推理程度") knob.** It was present as a registered DeepSeek
  baseline (with the `LOW_HIGH_MAX` effort ladder) but was the **only**
  CommandCode DeepSeek sibling missing from `COMMANDCODE_BUILTIN_MODELS`. The
  seed list is what exposes a model's depth control in the picker offline,
  before a live catalog sync — so `flash-fast` had no effort editor until a
  sync happened to advertise it, while `v4-flash`, `v4.1-flash`, and `v4-pro`
  all did. It is now seeded alongside its siblings.

## [0.0.57] - 2026-10-29

### Fixed

- **The thread browser listed history backwards (ADR-0128).**
  - **`/threads` and `nuo thread ls` led with the oldest conversation.** Roots
    were sorted by `created_at` *ascending*, so the thread you had just started
    appeared last, below every thread you had already abandoned. Both surfaces
    now sort each sibling set newest-first (`created_at` descending, id
    ascending tiebreak), which is the order a reader actually resumes in.
  - **Stability was never the direction.** ADR-0120 §5 justified ascending order
    with an argument about rows not moving under the cursor — a property of the
    *sort key* (`created_at`, never `updated_at`), not of the comparison
    direction. The descending key keeps every stability guarantee and its test;
    `[INV-LINEAGE-03]`'s enforcement now additionally pins the direction.
  - **Lineage still outranks recency.** The direction is applied *within* each
    sibling set, so a branch created a minute ago stays under the trunk it forked
    from instead of leaping above it. The `└─` elbow now closes on the oldest
    member of a set (it is the row emitted last).
  - **The unreachable (cyclic) tail is sorted too.** Corrupt lineage used to
    print in whatever order the snapshot arrived; it now uses the same total
    order as every other row set.
  - **The dashboard dock keeps its ascending axis on purpose.** Its first field
    is the `#N` address the console consumes (`@3 retry`, and every receipt
    already in the log), so `#1` stays the oldest session; reversing the paint
    while keeping the numbers would make the address axis read backwards. Both
    directions are now stated where they are defined.
- **Workspace trust asked the wrong question at the wrong volume, and its answer
  destroyed the wrong thing (ADR-0127).**
  - **The escalation ladder was inverted.** `Changed` — *the bytes you approved
    are not the bytes on disk* — was the one posture that could **not** open the
    trust gate. It escalated to a banner instead, which in the shell routes to a
    transient toast, so every launch of a workspace whose `AGENTS.md` had moved
    since its approval showed a warning for a few seconds that could be scrolled
    past. `Quarantined` (never trusted, nothing loaded yet) got a blocking
    full-screen decision. The weakest affordance belonged to the strongest reason
    to ask.
  - **One predicate, in the domain layer.** "Needs a human decision" was computed
    three different ways: the gate accepted `Quarantined | Expired`, the banner
    fired only on `Changed`, and the grant path accepted
    `Quarantined | Changed | Expired`. The gate and banner lists were disjoint by
    construction. It is now `WorkspaceTrustState::needs_review`, read by every
    consumer, with `WorkspaceSecuritySnapshot::domains_needing_review` as the one
    enumeration. `TrustDomain::label` moved with it, so the server (which may not
    link presentation crates) and the gate name the same asset the same way.
  - **The gate says which decision it is.** A re-review and a first contact have
    identical options but are different questions: the prompt now names the
    domains that changed on disk and states that the earlier approval does not
    carry over, instead of asking a user to "authorize" what they already
    authorized.
  - **`/untrust` was never the exit the message named.** The banner said
    `or /untrust to ignore`, but `/untrust` deletes the entire trust record —
    re-arming the gate as `Quarantined` and discarding every unrelated grant
    (MCP, skills, hooks, ex-workspace). The mechanism that does mean "stop asking
    about *this* content" (`deny_domains`, which records the refused digest and
    re-arms only when the bytes change) existed but was reachable from exactly one
    call site and no command. New `/trust deny [domain]` exposes it, with the same
    domain vocabulary as a grant, and `/untrust`'s rejection now names it.
  - **Declining no longer quits.** `Esc` on the gate used to terminate the TUI,
    which was defensible while the gate could only open on a never-trusted
    workspace. Now that `Changed` gates too, that workspace is mid-session, so a
    dismissal records a content-bound refusal and yields to the chat surface with
    every affected domain still unloaded — one keystroke, nothing revoked, and
    nothing re-asked. While a decision is in flight the surface is inert
    (including for `Esc`): re-answering it would race the grant already sent.
  - **The refusal is an explicit wire intent, not an inferred one.** The decision
    travels as `TrustDecision { Grant, Deny }` alongside the domain list, because
    a bare `Vec<TrustDomain>` does not say which direction it points — and reading
    a refusal as a grant is a security inversion in the one path whose purpose is
    recording refusals. The field has no serde default (every default picks a
    direction, and the only safe direction for a malformed trust frame is to
    reject it), so `PROTOCOL_VERSION` moves to 16.
  - **The banner is now the fallback for clients that cannot answer.** It is gated
    on the declared `HumanChannelPosture` rather than on the trust state: an
    interactive client gates, an autonomous one is told. Previously every attach
    got both, and the state was standing in for a fact about the client.
- **`NoticeKind::TrustChanged` split into a condition and a failure (ADR-0127).**
  - A trust *condition* (content awaiting a decision) and a trust *application
    failure* (the decision could not be persisted) are opposite facts that the
    client must act on differently, and they shared one kind. Once the gate mounts
    on `Changed`, the shell could no longer intercept every `TrustChanged` into
    the gate's error slot — a condition is what opened the gate, so it would have
    rendered the workspace's own state as an error. `TrustFailure` is `Error`
    severity and routes to the notice log, which also gives a failed grant the
    bubble it needs to be visible instead of silent.
- **The trust gate's own surface had never been render-tested, and two defects
  had shipped (ADR-0127).**
  - **The key-hint footer was truncated, so the exit hint never appeared.** It was
    pushed as a bare `Line`, and a `Line` wider than the panel is clipped rather
    than wrapped: the rendered footer read `Enter confirm   Es`. On a screen that
    *is* the whole terminal, a clipped footer is a prompt with no stated exit.
    It now wraps and fits on one line at the narrowest usable width.
  - **The panel was 16% of the terminal, not the documented 60%.** The constant
    was `6` while its comment said "roughly 60%" and the code divided by it, so an
    80-column terminal got a 13-column panel — which forced mid-word breaks in the
    security prompt itself (`…different conten` / `t, so…`), the one sentence the
    decision depends on. Geometry now matches its stated intent, and the question
    body dropped a redundant indent that was stealing wrap width inside margins
    the panel already provides.
  - Five tests now assert the *painted* grid — exit hint present and unclipped at
    every supported width, re-review vs first-contact wording, and no mid-word
    breaks — because the gate's state object can be correct while the screen lies.
- **Two prompt-rule lists had already drifted, leaving an unattested injection
  path (ADR-0127).**
  - `load_project_rules` concatenated `AGENTS.md`, `.cursorrules`, and
    `.windsurfrules` into the system prompt, while the Instructions trust digest
    covered only `AGENTS.md`. A trusted workspace could therefore have arbitrary
    prompt text injected through the other two files — from a clone, a vendored
    tree, or a dependency fixture — with no attestation at all. For an agent
    holding tools, prompt injection is execution-by-proxy, which is the exact
    hazard the gate exists to prevent. Both sides now read
    `nuo_host::PROJECT_RULE_FILES`, so they cannot diverge again.
- **The thread browser led with the oldest thread, and one corrupt-lineage case
  led with whatever the wire sent (ADR-0128).**
  - `created_at` ascending answers "what did I start first in this repo?", which
    is not what a browser is opened for. ADR-0120's ordering *key* was right and
    its *direction* was argued from the wrong premise: it rejected "most recent
    first" because a recency key (`updated_at`) is unstable, but *creation*
    recency is written once at fork and never revised, so it is as immovable
    under a streaming token as the ascending order. Roots and each sibling set
    now sort `created_at` **descending** (id ascending tiebreak) in both the
    picker and `nuo thread ls`; the stability clause is untouched, and the sort
    stays per sibling set so a newer branch still paints beneath its trunk.
  - The rows unreachable from any root (a `parent_id` cycle) were emitted in
    **snapshot arrival order** — the one place the browser's order depended on
    how the wire happened to serialize. They are now sorted with the same
    comparator.
  - The closing `└─` elbow follows position, so it now belongs to the *oldest*
    sibling and the newer ones keep the lane open with `├─`. The renderer did not
    change; the geometry it reads describes the new order.
  - The dashboard dock's `creation_order` axis is deliberately **not** reversed:
    its rows carry the `#N` console address a user types, and renumbering `#1` to
    mean "newest" would invalidate every address already read off the dock.
- **The first frame cost up to 2 s on a terminal that does not answer, and
  liveness discovery parked a worker thread.**
  - `enter_terminal` performed the kitty keyboard-protocol handshake — `ESC[?u
    ESC[c`, then wait for primary device attributes — before the first paint. A
    terminal that never replies (many multiplexers, some CI/pty harnesses, any
    emulator without kitty support) stalled the first frame for crossterm's full
    timeout: ~2057 ms against ~53 ms on a terminal that answers. The handshake is
    now a separate `negotiate_keyboard_enhancement`, called once the UI is
    already on screen and memoised for the process, since a terminal's
    capabilities cannot change under a running one. Keys arrive in their legacy
    encoding until the push lands, which the input reader already normalises.
  - `transport::discover` and `nuo_host::ipc::probe` were synchronous, using
    `std::thread::sleep` while another client spawned and blocking `connect` to
    test liveness. Every client start and every control verb goes through them,
    so an in-runtime caller — the render loop included — stalled a Tokio worker
    for up to ~700 ms. Both are now async (`probe_async`), with every wait a
    timer and every probe a Tokio socket.

## [0.0.56] - 2026-10-29

### Added

- **`/diff` and `/undo` are real, and they refuse rather than lie (ADR-0125).**
  - **Three documented capabilities were backed by nothing.** `/diff` emitted a fixed
    acknowledgement string; `/undo` moved the session tree's active leaf and restored
    *no file content*, while reporting the turn rolled back; `Tier1Mutation`'s
    "commit journal undo" described a journal that did not exist. Documentation that
    promises a mechanism it lacks is worse than a missing feature, and
    `docs/reference/commands.md` now describes what the commands do, including the
    refusal.
  - **Reversibility is a declared, closed property.** `EffectClass`
    (`None`/`FileBytes`/`ExternalEffect`/`ProcessEffect`/`Opaque`) is orthogonal to
    `RiskProfile`: risk answers "must a human authorize this?", effect answers "can it
    be undone?". Derivation from declared `ToolAccesses` may **promote** severity but
    never launder it, so an under-declared write is corrected upward and an
    unlocatable mutation fails closed to `Opaque`.
  - **The journal is write-ahead.** Pre-images reach the CAS before the mutation runs,
    so a crash mid-write leaves changed bytes with a record instead of silently
    unrecorded. Four invariants are enforced by SQLite triggers, not convention:
    observations are write-once (`INV-EFFECT-01`), reversal is one-shot and monotonic
    (`INV-EFFECT-02`), completion is one-shot (`INV-EFFECT-03`), and an unconfirmed
    effect cannot be reversed (`INV-EFFECT-04`).
  - **Reversal is a three-way check.** `/undo` restores byte-for-byte only when the file
    still holds exactly what this thread wrote; if the user (or a later round, or a
    formatter) changed it since, the file is left alone and the refusal is reported.
    Multiple writes to one path unwind newest-first, through their own history.
  - **Shell and network effects are receipts, not forgiveness.** They are recorded and
    shown under "cannot undo" with the reason, so the surface is complete rather than
    comfortable. Making `execute_command` reversible via OS snapshots was evaluated and
    rejected: it would restore files while a published package or pushed commit stayed
    pushed — a plausible lie the user acts on.
  - **Credential files are never captured.** A `.env`, an `id_rsa`, a `.git-credentials`
    is withheld from the content store (`INV-EFFECT-07`), because that store outlives
    the session and ADR-0032 already forbids exactly this leakage for nuo's own state.
    The change is still recorded and `/undo` explains why it cannot be restored.
  - **Write tools declare their accesses again.** `write_file` and `edit_text` had
    stopped declaring any file access, so two concurrent writes to one path did not
    serialize in the scheduler and the jail middleware recovered the target by
    string-matching argument names. Both now declare `accesses` and `scope_target`
    from one mapping, while reads keep `Unspecified` so they stay auto-admitted.
- **Pure previews, at the approval gate and across the turn (ADR-0125 §9).**
  - `Tool::preview` returns the change a call *would* make without making it, computed
    by the same function the execution path uses — so an approved diff cannot differ
    from the bytes written.
  - The permission sheet shows the unified diff with `+N -M` counts in **both** states:
    a prompt whose most decision-relevant content hides behind a toggle is a prompt
    that gets approved unread. Two honest non-answers are stated explicitly — "no
    change: identical content", and "this call's effect cannot be shown in advance".
  - Previews are also emitted at preflight next to the `ToolCall` events, so a batch's
    whole footprint is visible before anything runs and a batch-level decision is
    possible at all. `ToolPreview` is classified `Ephemera` by the exhaustive `class()`
    audit: a resumed transcript must never replay a diff nothing applied.
- **Pre-image liveness and retention.** The CAS collector's live set is a union over
  the tables that can reach the bytes (`INV-EFFECT-06`) — the first cut derived it from
  `blob_refs` alone, so the first maintenance pass would have deleted every pre-image
  and broken `/undo` silently. Retention expires **bytes, not rows**
  (`INV-EFFECT-05`): the observation survives, so a change that happened never stops
  having happened.

- **Attach refusals are typed, stale tabs are retired, and session rebasing is
  identity-addressed (ADR-0123).**
  - **A tab can outlive its session; the client no longer dies for it.** The
    expected outcome — "you clicked a tab whose session is gone" — used to
    propagate a `?` from the attach handshake to `main`, so the whole client
    (including the session you were actually working in) exited. The attach loop
    now branches on the server's refusal code: `session_gone` retires the tab and
    falls back to the picker, `session_unresumable` keeps the tab (its history is
    real) and reports the fault, and only a refusal with *no* taxonomy — a
    genuine transport fault the server never authorized a recovery for — stays
    fatal `[INV-ATTACH-02]`.
  - **The taxonomy survives every hop.** `ResolveOutcome` grew a `Refused { code }`
    variant, `serve.rs` sends it through `send_error_with_code`, and the client
    carries `AttachError { code, message }`. Previously `Wire::Error { message, .. }`
    discarded the code with a `..` and the registry flattened three different
    failures into one `String`, so the decision site had nothing to branch on but
    prose `[INV-ATTACH-01]`.
  - **`ERR_SESSION_GONE` / `ERR_SESSION_UNRESUMABLE` are implemented, not just
    declared.** Both constants had documented the correct behaviour and had been
    referenced by nothing; they are now re-exported from `nuo_wire` and load-bearing.
  - **Ghost tabs are no longer manufactured.** `AppMutation::LiveSession` is now
    `{ previous_id, next_id }` and rebases *the tab that represents the session
    being left* — never "the active tab". The old positional rebase turned a
    freshly-replaced tab into a pointer at a never-persisted session that the
    idle reaper then reclaimed after five minutes, which is why the crash looked
    intermittent and time-dependent `[INV-TAB-13]`. `ConversationCleared` and
    `ConversationReplaced` both carry `previous_id` to make the address available.
  - **Liveness is attested, never inferred.** A tab is retired only on a
    server-proved `session_gone`; `MonitorEvent::SessionRemoved` is *not* an
    oracle, because suspension and idle teardown publish it while leaving the
    transcript durable `[INV-TAB-14]`.
  - **The disposal is retained.** Retirement and un-resumable disclosures ride
    `TuiLaunchConfig::startup_notices` into the next run's notice log
    (`App::record_notice`), so "why did my tab disappear?" is answerable minutes
    later instead of being a stderr line the alternate screen paints over.
  - **Protocol break, no shim**: `ConversationCleared`/`ConversationReplaced` gain
    a required `previous_id`, `PROTOCOL_VERSION` moves to 15 and
    `MIN_PROTOCOL_VERSION` moves with it. A `#[serde(default)]` fallback would have
    restored exactly the positional guess being deleted, converting a compile-time
    incompatibility into a runtime corruption that only surfaces after the reap.

- **A retained notice log, so a bubble can no longer take its message with it
  (ADR-0121).**
  - **The log is the home; the bubble is a pointer to it.** Every disclosure the
    client surfaces — a routed `AgentNotice`, a failed clipboard write, a link
    that could not be opened — is appended to the `L2` notice log
    (`SurfaceId::NOTICES`) *before* any bubble is painted, and the applier owns
    that decision in one place (`App::record_notice`). A producer can no longer
    express "bubble without record", which is what made a message that vanished
    before it was read unrecoverable `[INV-NOTICE-01]`.
  - **Retention is unconditional; interruption is not.** A fault (`Warning` /
    `Error`) raises a bubble that names the viewer in a hint row
    (`Ctrl-o · all notices`); an acknowledgement (`Info`) is retained and bubbles
    with no hint. `NoticeSeverity::is_fault` is the single predicate behind the
    shape, the duration and the hint, so the three cannot drift.
  - **The bubble's escape hatch cannot be truncated away.** The hint row is
    reserved *before* the message wraps (`message_row_budget`), so a long backend
    error yields rows to the pointer instead of clipping it `[INV-NOTICE-03]`.
  - **Dwell time is derived from reading load, inside published bounds.** A
    fault lives `clamp(6s + 400ms·words, 6s, 10s)` — above WCAG 2.2.1's 5s
    perception threshold, below Material's 10s snackbar maximum — so a one-line
    fault gets ~8s and a wrapped backend error gets the 10s ceiling. An
    acknowledgement stays at Material's 4s default, below the threshold, because
    it reports something the user just did `[INV-NOTICE-04]`.
  - **A keystroke no longer defeats the dwell.** Typing dismisses an
    acknowledgement but *not* a fault: the key that would clear it is usually the
    key that means "I am moving on", and the fault has not been read yet. A fault
    yields to `Esc` only when `Esc` has no other job (not with the viewer, an
    overlay or a sheet open), so one press never destroys both the interruption
    and the place it points at.
  - **`Ctrl-o` / `/notices` / palette / badge-click opens the dock**: a
    **footer-stack row**, not a modal and not a float. Newest at the bottom, one
    row per notice with severity glyph, `HH:MM` stamp and topic tag; `Enter`
    (or a click) expands the full wrapped message; `y` copies the whole log as one
    `[nuo diagnostic] kind=notices` block; `x` clears it. Docking is what keeps the
    conversation readable *above* it and the composer live *below* it — reading the
    fault and the turn it interrupted stays one task, and retyping or retrying is
    never blocked. Its height is **a function of the viewport only** — a quarter of
    the screen, floored at a readable minimum, capped at half so it never displaces
    the conversation — because a log-length-derived height reflowed the transcript
    on every arriving fault. The sole growth input is the selected notice's
    expanded detail, which the user asked for with `Enter`
    `[INV-NOTICE-02, INV-NOTICE-06, INV-NOTICE-07]`.
  - **The log is client-global, not a dialog.** `NoticeViewer` state lives on
    `App` and the dock is a footer row, so it survives a scene or session switch —
    `DialogKind`'s session-scoped unwinder would discard it exactly when the user
    switched tabs to go looking `[INV-NOTICE-02]`.
  - **An unread-fault badge on the model bar.** `SurfaceLog` now carries its own
    `unread` watermark (incremented on push, cleared by `mark_read`), so the
    count survives re-layouts and a viewer that was never constructed. The badge
    (`!N notices` + the chord) is a click target and counts *faults only* — a
    badge that fired for "copied to clipboard" trains the user to ignore it.
  - **Diagnostics stop degrading onto the time axis.** `layer_for` drops its
    `ambient` parameter and the thread scene declares
    `SurfaceCapabilities::SHELL { log: Some(NOTICES) }`, closing the last open
    item of ADR-0116: a client can no longer be routed into a log its
    capabilities never declared.

### Changed

- **`ReceiptLog` is retired, not deprecated.** Its eight-entry,
  severity-filtered, timestamp-less window and its two duplicate `render`
  paths are replaced by the shared `SurfaceLog` tier (`app::receipts` now holds
  the typed vocabulary, not a second store), so "where does this content live?"
  still has exactly one answer. `AppMutation::NoticeToast` and
  `AppMutation::SurfaceLog` collapse into `AppMutation::NoticeDisclosure`.
- **`Copy Recent Warnings and Errors` is now `Copy Recent Notices`** and copies
  the retained log verbatim, including `Info` disclosures the old path dropped.

- **A provider retry is chrome, not conversation (ADR-0122).**
  - **One attempt vocabulary.** The count is `attempt/max_attempts`, composed in
    exactly one function (`nuo_view::retry::RetryProgress`), and every consumer
    reads it: the bar's clause, its compact form, the receipt-log line, the
    recovered anchor and the exhausted-error phrasing. Before this, the bar
    rendered `attempt-1/max_attempts-1` and a transcript row rendered
    `attempt/max_attempts` from the *same* `RetryScheduled` event, so one
    struggling request read as `retry 5/29` on the bar beside `retry 6/30` in the
    scrollback. The constructor clamps, so `retry 0/0` is unrepresentable.
  - **No transcript row while a retry is in flight.** `MessageKind::ProviderRetry`
    is deleted. A live setback is chrome (`SessionChrome::transport_setback`,
    retired by the next phase write) plus one notice-log receipt per scheduled
    attempt carrying the route and the fault. A transcript entry that
    re-rendered every second defeated the height cache and was not a record.
  - **A transport payload no longer becomes a conversation message.** Interrupting
    a backing-off round used to rewrite the retry entry in place into a permanent
    notice whose detail was the pretty-printed HTTP envelope — the whole Google
    `503 / MODEL_CAPACITY_EXHAUSTED` body, multi-line, in the scrollback, the
    export and search. The interrupt anchor now carries the last fault as one
    line; the full payload lives in the notice log and the client log file.
  - **The hidden write is gone.** That rewrite was a second responsibility inside
    `TranscriptEdit::Interrupted` — a variant whose name promised only a stop —
    and it bypassed the `Append` admission gate because `UpsertRetry` carried no
    `EventClass`. Both are replaced by `TranscriptEdit::RetrySettled`, and the
    recovered round is admitted as a `TurnOutcome` anchor like every other
    outcome (`[INV-RETRY-03]`).
  - **Recovery is now reported.** The success side was previously retired outright
    ("transient retries that recovered are implementation details") while the
    failure side persisted a full body. A round that survived N faults now leaves
    `Recovered after N provider retries (round R)` with the fault list as its
    detail — the symmetric twin of a round interrupt.
  - **`NoticeKind::ProviderRetry` is retired, not absorbed.** The harness
    published `RetryScheduled` *and* a `Notice(ProviderRetry)` with the same facts
    in prose; the router then discarded the notice. It is deleted, and its one
    legitimate user — the "Completed tool call not repeated" receipt for a
    replayed checkpointed call — becomes `NoticeKind::CheckpointReplay`, which
    routes to the log where "why didn't that tool run?" is answerable later.
    `NoticeOrigin::Provider` collapses to `System` (both its fields were dead),
    and the diagnostic header stops emitting a live `attempt=` it can no longer
    know.
  - **Subagent setbacks get the same treatment.** `SubagentEvent::RetryScheduled`
    / `RetryResolved` replace the child's `Notice` + `Activity("waiting to retry
    (3s)")` pair, and the parent step holds one boxed `SubagentRetry` (live
    progress *and* recovered faults in one type). The peek row's rank order is
    explicit — parked human decision, then live setback, then derived activity —
    and no renderer parses a count back out of a rendered sentence.

### Fixed

- **`nuotc` 0.0.6: a full-frame restyle no longer corrupts wide-glyph rows.**
  Opening any modal recesses the live surface by restyling *every* cell of the
  frame (`recess_backdrop(Recess::Dim)`). `Paint::restyle` implemented that
  read-modify-write by handing the restyled cell to `CellGrid::set`, which exists
  to place a *glyph* and therefore repairs the wide-glyph pairs a landing could
  straddle: a style-only change to a `Continuation` blanked the head to its left,
  and a style-only change to a `Wide` head blanked its continuation. One recess
  demoted every continuation in the frame.
  - **The symptom is stranded cells, not a colour choice.** A row is walked by
    advancing each head by `CellWidth::advance`, so a head whose continuation had
    been demoted still advanced two columns while the trailing column became
    separately visitable: a 24-column row of CJK prose measured 33 columns. The
    differ then skipped the columns it believed the head already covered, the
    terminal kept showing the previous frame's pixels there, and the retained grid
    and the screen were left permanently out of step (ADR-0002 / `[INV-DIFF-01]`).
  - **Why it read as grey squares.** The demoted continuation also lost the
    surface background, leaving `Color::Reset` — which a dim cannot scale and BCE
    turns into the terminal's *own* default background. Against a dimmed `#040404`
    surface, the stranded columns therefore appeared as `#282828` blocks (the
    reporter's gruvbox background) in a one-cell-wide, multi-row checkerboard
    beside CJK text.
  - **Fix lives in the substrate, not here.** `nuotc` 0.0.6 adds the
    geometry-preserving `CellGrid::restyle_cell` (style only, never `symbol` or
    `CellWidth`) and routes `restyle` through it; `set` keeps its role as the
    glyph-placement entry point. Both layers carry a regression test that asserts
    the pairing *and* that a fully restyled row still measures exactly as wide as
    the grid — the property the differ depends on.
  - The pin moves `v0.0.5` → `v0.0.6`.

- **`thinkingLevel` was stamped in the wrong case, and a content-free Google
  `400` now explains itself.**
  - **The wire enum is closed, upper-case, and was being sent as a generic
    effort word.** `Effort::as_str()` produced `"high"`/`"medium"`, but
    `generationConfig.thinkingConfig.thinkingLevel` accepts exactly
    `LOW`/`MEDIUM`/`HIGH` (live capture,
    `docs/reference/openapi/antigravity.yml` → `ThinkingConfig`). The catalog
    also advertises a `minimal` rung the field does not accept, so that rung was
    sent verbatim as well. Both are now translated by one provider-owned mapping
    (`request::thinking_level_wire`) that clamps into the accepted enum, and the
    same function replaces the ad-hoc `to_uppercase()` in the Interactions
    builder — which had the identical `MINIMAL` bug.
  - **A `400` that names no field now carries the request that was refused.**
    Google's canonical refusal body is
    `{"error":{"code":400,"message":"Request contains an invalid argument.",
    "status":"INVALID_ARGUMENT"}}` — no field, no `fieldViolations` — so the
    notice read as one unattributable line and there was nothing to act on.
    `send_google_request` now returns the `RequestShape` it actually put on the
    wire (routed model id, stamped `thinkingConfig`, tool and content counts)
    and every refusal path folds it into the error as detail. This is *evidence*,
    not a diagnosis: the block reports what was sent and never claims to know
    which field the upstream objected to, because the upstream did not say. The
    rendering is deliberately brace-free so the client's notice normalizer
    cannot mistake the diagnostic for a JSON error body and re-parse it
    (`RequestShape::describe`, locked by
    `request_shape_reads_back_what_the_envelope_carried` and
    `a_content_free_400_gains_the_sent_request_shape`).
  - **`is_request_refusal` decides who gets the evidence.** It is the shared
    typed predicate (never prose-sniffing), so a `429`/`404` keeps its own
    guidance instead of having irrelevant request anatomy bolted onto it
    (`a_non_refusal_keeps_its_own_guidance_and_gains_no_shape`).
  - **The downgrade predicate reads the upstream text, by construction.** The
    appended guidance necessarily mentions `thinkingConfig`/`thinkingLevel`/
    `HTTP 400` — that is what makes a content-free refusal actionable — which
    means an *augmented* message matches `rejects_thinking_config` for **any**
    `400`. Deciding the elastic downgrade from it would have swallowed an
    unrelated contract violation (a bad tool schema, a refused image) and
    latched the channel into permanent chain-withholding. `rejects_thinking_config_error`
    takes the untouched `ProviderError`, so "classify before you augment" is the
    only thing a call site can express; the trap itself is asserted in
    `the_augmented_message_must_never_be_fed_to_the_downgrade_predicate` so the
    reason cannot be quietly deleted.
  - **No compatibility wrapper.** `clarify_error` (which was just
    `clarify_error_with_shape(…, None)`) is deleted rather than kept as an
    alias: a second entry point that silently drops the evidence is exactly the
    shape that lets a future call site regress. `clarify_error_with_shape` is
    the one constructor of an augmented provider error.
  - **End-to-end, not per-crate.** `a_content_free_400_reaches_the_transcript_with_its_evidence`
    drives the real provider builder, the real normalizer and the real
    `TranscriptMessage`, asserting the evidence survives into the painted block
    list — the defect spanned that boundary, so a test on either side alone
    would have passed while the user still saw one bare line.

- **A Google model's effort slider now actually changes the wire depth.**
  `EditConnectionModel` persisted the chosen rung for Anthropic and OpenAI
  routes but carried an explicit no-op arm for both Google transports, on the
  now-stale premise that "Google ignores effort and thinking" — a premise that
  predates `Transport::GoogleGenerateContent::effort`. Picking `low` on
  `gemini-3.8-flash` validated and sent the rung, the handler discarded it, the
  route kept deriving `effort: None`, and the provider fell back to
  `Effort::channel_default` (`high`); the ladder looked dead and the picker
  snapped back to the old rung. Effort is now stored on every transport, and
  only the Anthropic-specific *thinking* switch is cleared elsewhere
  [INV-ENTITY-02]. Guarded by `edit_model_persists_effort_on_google_routes`,
  which asserts both the persisted rung and the derived
  `GoogleGenerateContent { effort }` the provider factory reads.

- **Turn and round headers always carry their `HH:MM` send time.** A header is
  the only place an entry's send time reaches the reader, and most live turn
  bands had no clock at all: the `sent_at_ms` stamp was applied only to
  assistant text, so a turn whose first component was a reasoning trace
  (`› turn N  model effort`, no time) or a tool-only turn showed no `HH:MM` for
  the rest of its life. The resumed session had the mirror-image gap — the
  restore path stamped tool steps but not reasoning traces — and the harness
  persisted assistant messages with `sent_at_ms: None`, leaving resume to fall
  back to the second-truncated `timestamp`.
  - **The stamp is a property of the turn, not of whichever component arrived
    first.** The live translator mints one send time per turn at `TurnStarted`
    and every component of that turn (thinking, text, announced and dispatched
    tool steps) reads that one value, so a band can never show two different
    clocks for one turn.
  - **Admission repairs a missing stamp** instead of trusting every call site:
    `TranscriptMessage::adopt_sent_at_ms` fills an unstamped component from the
    turn that already carries a time, so a future builder that forgets cannot
    silently drop the header's clock. A component of an unstamped turn stays
    unstamped — a header must never borrow another turn's moment, and it must
    never invent one.
  - **Resume carries the same millisecond.** The harness stamps the assistant
    message's `sent_at_ms` from the attempt's recorded dispatch boundary, and the
    restore path copies it onto the reasoning trace as well as the tool steps, so
    a reloaded band shows the instant the live one did. `to_wire` still zeroes the
    field: it is storage/UI metadata, never provider conversation content.
  - Behaviour locks in `shell::render::tests::turn_headers` (the painted contract
    for round headers, thinking-first bands, tool-only bands, one-clock-per-turn,
    and the unstamped negative control) and
    `shell::tests::turn_header_time` (turn-scoped adoption through the real
    applier), plus a resume-parity case in the history-recall suite.

### Added

- **Source residency is now an enforced architectural invariant (ADR-0124).**
  Rust compiles only what a `mod` declaration reaches, so a `.rs` file nothing
  names produces no error, no warning, and no test failure — it silently stops
  existing. That had already happened twice: `crates/nuo/src/shell/snapshot_tests.rs`
  (2469 lines, 56 tests, the crate's only painted-grid regression net) lost its
  `mod` line in the `29cb306` crate relocation and sat uncompiled through three
  geometry ADRs, and `crates/nuo-protocol/src/provider_auth.rs` survived as a
  file no compiler ever saw. Nothing in the existing gate set — `cargo check`,
  `cargo test`, clippy, the presentation firewall, doc links — can observe
  reachability, which is why the loss went unnoticed until it was searched for.
  - **`nuo::dev::residency`** walks every crate under `crates/*`, `providers/*`,
    `tools/*` from the entry points Cargo really compiles (`src/lib.rs`,
    `src/main.rs`, and every auto-discovered `tests/`/`benches/`/`examples/`
    target root) and follows `mod` declarations through every layout Rust
    accepts: `name.rs`, `name/mod.rs`, the RFC 2126 sibling forest
    (`foo.rs` → `foo/bar.rs`), and explicit `#[path]` overrides. The scan is a
    comment/literal-masking lexer, not a regex, so prose and string literals
    cannot forge a declaration.
  - **Test-target asset trees are inputs, not modules.** `tests/<target>/…` is
    source only for the `tests/<target>.rs` root that declares it; otherwise it
    is data the tests read (a parser corpus, a fixture). This is what lets a
    Rust-parsing tool ship `.rs` fixtures without tripping its own gate.
  - **`[INV-ARCH-RESIDENCY-01]`** is enforced by
    `test_inv_arch_source_residency` in `crates/nuo/tests/architecture_firewall.rs`
    (so it runs in `cargo test --workspace`) and reachable as
    `nuo dev check residency` (also part of `all`). One run reports every orphan
    grouped by crate — reporting only the first would have hidden the second.
  - **`snapshot_tests.rs` is compiled again**, which immediately paid for itself:
    it surfaced a baseline predating ADR-0115's closed fold geometry, a
    notice-body wrapping bug, and the `provider_auth.rs` orphan.

### Fixed

- **A notice body no longer loses every continuation row.** `draw_notice_view`
  assembled a one-element segment list from the wrapped *slice* while passing the
  slice's logical-row-relative `start_byte` as `render_row_line`'s
  `base_offset`. Segment ranges and `base_offset` share the logical-row
  coordinate space, so on any continuation row no segment covered the slice and
  the splice correctly produced an empty line: a multi-line notice painted its
  first row and silently dropped the rest, while `content_lines` still counted
  them (so the transcript reserved height for rows that were never drawn). Fixed
  by giving the row one segment spanning the full row text — the row is
  single-styled — and locked by `notice_body_paints_every_wrapped_row`.
- **`crates/nuo-protocol/src/provider_auth.rs` is deleted.** It was a passthrough
  re-export (`pub use nuo_provider::auth::*`), which `docs/dev/standards/architecture.md`
  §2.3 prohibits outright, and it had been unreachable since `a21978b` removed its
  `pub mod` line. Dead *and* disallowed: deleting it is the only correct outcome.

## [0.0.55] - 2026-10-28

### Added

- **Thread history is a lineage graph, not a list (ADR-0120).**
  - **The fork point is a persisted fact.** `SessionStore::fork_at` records
    `fork_round`/`fork_turn` on the child in the same transaction that stamps
    `parent_id` and `fork_kind`, so the recorded address is exactly the one the
    `/fork` grammar accepts (`/fork 2` → `r2`, `/fork 2.1` → `r2.1`). It rides
    the row checksum, survives reload, and is projected to
    `SessionOverview`/`SessionDetail`/`MonitoredSession`/`SessionSummary` as one
    typed `ForkPoint`, so a turn can no longer be represented without the round
    it indexes into `[INV-LINEAGE-01]`.
  - **The picker paints the tree at any depth.** `project_session_rows` is now a
    recursive, iterative-stack forest projection producing `depth`, `is_last`,
    and a per-ancestor continuation vector, so rows paint true
    `│  ├─ `/`└─ ` lanes and every row is emitted exactly once
    `[INV-LINEAGE-02]`. Sibling order is `(created_at, id)` — a model streaming
    tokens can no longer move a row out from under the cursor
    `[INV-LINEAGE-03]`.
  - **Headless parity.** `nuo thread ls` renders the same geometry, including
    `⑂r2.1` addresses and an explicit `(from <id>)` marker for a branch whose
    origin is not in the listing.
  - **The dashboard dock states lineage in its own medium.** A card grid has no
    second axis to nest along, so a branch card carries a back-reference
    (`⇂r2.1#3` — forked at r2.1 from card #3); dock ordering and `#N`
    addressing stay on creation order so the console's addresses do not renumber.

- **Copyable diagnostics: one pipeline, one record format, one retained log.**
  - **Every copy resolves through one place.** `shell::copy::CopyRequest` is the only vocabulary —
    `Selection`, `Entry`, `Diagnostic` — and `CopyRequest::resolve` returns either a payload (text **plus**
    the receipt sentence) or a typed `CopyError`. Callers can no longer write an empty string to the
    clipboard, and the toast a user sees is derived from the decision that produced the bytes. A drag, a
    focused entry, the palette verb and the global chord all resolve identically, so two paths to the same
    bytes cannot disagree about precedence.
  - **The failure message names the remedy, not the symptom.** `nothing selected — drag over text, or
    focus an entry and press y`, `that row has no text — drag over the entry body`. Previously an
    unresolvable selection silently overwrote the clipboard with `""` while reporting "copied".
  - **`Shift-y` / `Shift-C` copy a *diagnostic record*** (`nuo-view::model::diagnostic`): a frozen
    one-line `[nuo diagnostic] kind=… severity=… topic=… provider=… model=… attempt=2/6 at=… thread=… log=…`
    header, a blank line, then the entry's verbatim body. Lowercase `y` keeps its existing "give me the
    text" meaning — the upgrade is a separate verb, never a silent payload change. Values containing
    whitespace are quoted and escaped so the header stays line-oriented and space-splittable; unknown keys
    are ignorable, so adding a field later never invalidates an older paste.
  - **A notice's body is now stored, not re-derived** (`nuo-view::model::notice_text`). `raw` and the
    per-line blocks *are* the display text, produced once at construction; the painter paints it and copy
    returns it, so "what you see" and "what you copy" are one string by construction. The retired
    paint-time parse (`parse_notice_content`) was a second projection of `raw` that could drift from the
    painted rows.
  - **Notice bodies are drag-selectable end to end.** The entry head (severity glyph, topic, timestamp, a
    live retry countdown) registers as a text-free *sentinel* region that resolves the entry for focus and
    activation; body lines register against real block indices with cumulative byte offsets. That split is
    why a retry's countdown can tick without ever reaching the clipboard. `BlockRegion::entry_sentinel`
    and `BlockRegion::is_text_region` encode the distinction once, so no consumer re-derives it.
  - **`Copy Entry as Diagnostic` / `Copy Recent Warnings and Errors` are discoverable**: both are registry
    commands with availability predicates, and the composer's hint row names the focused-entry verbs
    (`Esc back · Space expand · y copy · Shift-y diagnostic`) through the same `HintState` origin as every
    other hint, asserted resolvable by test.
  - **Transient faults outlive their toast** (`shell::app::receipts`). Warnings and errors shown as toasts —
    "Failed to open link …: permission denied", "Could not refresh models: backend disconnected", a
    clipboard write that timed out — are retained (last 8, info-level excluded) and copyable as one
    diagnostic block. A user who looks up a moment too late no longer loses the message they needed.
  - **`render_row_line` moved to the row component** (`nuo-ui-primitives::components::row`) so the
    documentary-modal body and the transcript notice body paint selection through one implementation
    instead of two copies of the same splice.

### Fixed

- **Forks of a fork were invisible, and the agent's own branches read as unrelated
  conversations.**
  - **Root cause 1: the projection stopped at depth one.** `project_session_rows`
    collected trunks and then walked a single level of children, so a
    fork-of-a-fork was sorted into `children_by_parent` and never emitted — it
    was neither a root nor a painted child. A chain `T ← F1 ← F2 ← F3` rendered
    as `T, F1`. `/fork` on a branch is supported and is the normal way to compare
    two variants of an early decision, so the feature's own output was being
    deleted by its browser.
  - **Root cause 2: the picker deleted the parent it needed.** The client filtered
    the attached session out of the overview (`retain(|s| !s.active)`) so the
    cursor would land on an alternative thread. The projection then required a
    branch's parent to be present and, when it was not, pushed the branch into
    the root list — so every branch forked out of the conversation you were
    sitting in appeared as an independent thread with no `⑂` marker. The current
    thread now stays in the snapshot, marked `[current]`, and a row whose parent
    is genuinely absent renders at the root lane with a `⑂ from <id>` marker
    instead of being reclassified.
  - **Root cause 3: the fork point was never stored.** The only trace of *where*
    a branch diverged was the title string `"{parent} (fork)"` — lossy (no
    round), non-unique (N forks of one parent share it), and user-editable. It is
    retired: `fork_at` no longer mints a title, `[INV-LINEAGE-04]` forbids
    smuggling provenance into display strings, and migration 25 strips the
    residue from branches created before this change — but only a title that is
    byte-for-byte what the retired primitive would have generated from the
    parent's current title, so a name the user actually typed survives.
  - **Root cause 4 (data loss, not rendering): a fork fell out of its own
    partition.** `save_session_delta` — the IR save that `fork_at` runs right
    after persisting the child — derived `thread_policies.workspace_root` from
    the IR's `rules_json`, where the partition binding does not live, and its
    `ON CONFLICT` arm overwrote the value the child had just been given with
    `''`. The branch was therefore absent from every query that filters by
    workspace: the picker, `--resume`, and `nuo thread ls`. The delta save now
    inherits the partition from the parent row and refuses to erase a
    non-empty binding, and `forked_branch_is_listed_in_the_same_partition_as_its_parent`
    pins it.
- **An absent title read back as an empty string.** `threads.title` is
  `TEXT NOT NULL DEFAULT ''` while every display site treats it as
  `Option<String>`, so `title.filter(|t| !t.trim().is_empty())` now runs at the
  load boundary: "this thread has no title" and "this thread has an empty title"
  are no longer the same value. This is what made a freshly forked, titleless
  branch look titled.
- **`@`-mention completion now fires mid-paragraph, not just at the start of the line.**
  - **Root cause: two index spaces met without a conversion.** The composer caret
    (`App::cursor_position`) is a **byte** offset — the editor motions, the composer
    text grid, and the `@` scanner all index by byte — while the control-plane completion
    contract (`AgentRequest::CompleteComposer`, and `replace_start`/`replace_end` on the
    reply) is a **Unicode scalar** index. The TUI sent bytes where the backend read chars,
    so for any draft whose prefix was not pure ASCII the engine could not place the caret,
    returned nothing, and the popup never opened: a mention typed after CJK prose silently
    dead-ended. `App::wire_cursor()` now performs that conversion at the single boundary
    where the two representations meet, and the request, the echoed response, and the
    cached-response comparison all go through it.
  - **The `@` scanner was never the problem** — `mention_range_at` is byte-correct by
    construction, which is why the only visible symptom was a missing popup. Both halves
    are now pinned: `mid_paragraph_mention_completes_behind_multibyte_text` (mention after
    Chinese prose), `mid_paragraph_mention_completes_on_a_later_line` (mention after prose
    on a later composer row), `mid_paragraph_mention_replaces_only_the_token` (the
    accepted edit splices the token in place and preserves the surrounding text), and
    `wire_cursor_converts_bytes_to_scalar_indices`.
  - **One completion implementation, not two.** The test-only `complete_for_frontend_test`
    fork in the TUI is deleted; unit tests now drive the server's own engine through
    `nuo_server::input_completion::complete_for_frontend_test`, so a divergence between
    what the tests exercise and what production runs can no longer hide a defect like this
    one.
- **A mistyped `/command` is now an error, never a prompt, and it gives the draft back
  (ADR-0119).**
  - **The client stopped judging command names.** The TUI compared each `/` draft against
    its local `CommandCatalog` and rewrote a miss into `SendChat`, which appended the typo
    to the transcript as a *user turn* — an instruction to the model that the user could
    not recall — while also denying any command registered by an embedding
    (`SlashCommandRegistry`) that the projected catalog had not published.
    `handlers_slash::dispatch` is now the single admission point
    (`[INV-CMD-02]`): built-in, alias, registered handler, retired-name steering, or
    `UnknownCommand`. A `/`-prefixed draft can no longer become dialogue by accident; the
    escape hatch is explicit (a leading space means prose) and the error says so.
  - **Rejection is typed and recoverable.** `CommandResult::UnknownCommand { name,
    suggestion }` replaces the prose-only error: `to_text()` owns the wording for live
    render, resume, and `/export`, while the payload lets a frontend *act*. The applier
    hands the invocation back to an empty composer (caret at end, completion dismissal
    latched), so a typo costs one `Backspace` instead of a retype; if the user has already
    started typing something else, their text wins and the rejection stays in the
    transcript.
  - **Typos name the intent.** `startup::suggest_command` resolves a rejected name by
    prefix, then by a bounded edit distance (`/modles` → `/models`,
    `/permisions` → `/permissions`), and the error reads
    `Unknown command: /modles. Did you mean /models?`. Suggestions are diagnostics only:
    never dispatched, never offered in the popup.
- **The completion vocabulary has exactly one owner — the client copy is deleted (`[INV-CMD-04]`).**
  - **What was wrong.** Removing the client's *judgement* left the client's second *copy*
    standing: a 480-line hand-written command catalog in `shell/completion.rs`, with
    `/` completion running off that copy while the server's own `complete_slash_items` was
    reachable only from tests. Two lists, no shared owner, and measured drift in both
    directions: the popup could not offer the built-in `/quotas`; it could not complete five
    aliases the dispatcher resolves (`/auto`, `/yolo`, `/session`, `/unconfine`,
    `/unconfined`); and it offered `/setup`, which the dispatcher had no arm for at all.
    No test could see this, because each list was internally consistent.
  - **What replaced it.** The TUI's `/` tier now calls
    `nuo_server::input_completion::complete_slash_items` in-process — the function is pure and
    I/O-free, so zero-latency is preserved without paying a round-trip — and keeps only
    presentation: wire offsets → byte edits, and row construction. 728 lines of duplicated
    vocabulary and matching logic are gone, along with `expand_usage_options`' second copy.
  - **The drift is now a test, not a hope.**
    `completion_catalog_matches_the_dispatchers_vocabulary` asserts agreement in both
    directions (everything advertised is admitted; every admitted command is advertised),
    `builtin_quotas_is_completable_from_the_composer` pins the concrete regression, and
    `advertised_aliases_complete_and_commit_their_canonical_target` pins that an alias
    completes under its own spelling but commits the canonical command. The test fixture is
    the server's catalog, not a test-local one.
  - **`/setup` was declared where admission happens.** It had been documented and completed
    for as long as the TUI held its own copy, but `BuiltinCmd::from_alias` never had an arm
    for it, so it completed and then dead-ended. It now resolves, and
    `documented_aliases_all_resolve` verifies every alias in the reference table dispatches.
- **The command vocabulary is named for its scope, not for a runtime layer.** "Harness
  command" described *who runs* a command and thereby invited the very boundary erosion
  `[INV-CMD-01]` forbids — once "harness" means "whatever the runtime runs", the dashboard
  and settings views look admissible. The vocabulary is now **slash command**: a `/name`
  control-plane operation scoped to the current thread. Nothing executable changed; the
  name, and the docs that carry it, now state the boundary.
- **`settle`-time draft restore is a rule, not a special case.** The command-result
  applier's restore path is the only place that writes the composer from the transcript,
  and it refuses to write into a non-empty buffer — a rejected command must never clobber
  text the user has moved on to.

## [0.0.54] - 2026-10-28

### Fixed

- **Composer caret motion is a projection onto the painted row grid (Ctrl-J empty lines are caret-reachable).**
  - **One authority for the composer's rows**: `shell::composer_grid::TextGrid` owns buffer+width → rows,
    caret byte → (row, column), (row, column) → caret byte, and the ↑/↓ motion those compose. The painter,
    the height reservation, the completion anchor, click/keyboard selection and the drag-edge autoscroll all
    read that one grid, so no two consumers can disagree about which row a byte occupies.
  - **Empty rows are caret-addressable**: a row's byte range is now closed (`start..=end`), with a soft-wrap
    seam (`end == next.start`) belonging to the continuation row. A newline's empty line has a zero-width
    range, and the old half-open `start..end` resolution could not map *any* caret byte onto it — the row was
    painted but the arrows skipped straight over it, so a line opened with `Ctrl-J` above or below the caret
    was unreachable.
  - **Layout takes no caret**: rows are a pure function of (text, width). The search for a synthetic
    "caret row" (which made the box grow/shrink with the caret and made an empty trailing line vanish the
    moment the caret left it) is gone; `calculate_composer_height` lost its `byte_cursor` argument and
    `TranscriptProps` lost the field, so layout cannot depend on caret history again.
  - **↑/↓ walk visual rows, not `\n` lines**, and keep a sticky display column (`CaretMotion`, anchored to
    the caret byte it produced so any other edit invalidates it) — a caret passing through a short or empty
    row and back out returns to its original column, and a soft-wrapped line is climbed one painted row at a
    time. Shift+↑/↓ extend the selection through the same motion.
  - **The legacy logical-line walkers are deleted** (`cursor_line_up`/`cursor_line_down`), so nothing can
    reintroduce a second, `\n`-based caret model.
- **Closed command-output fold geometry, tail-heavy window, and a derived disclosure ladder (ADR-0115).**
  - **Folding can no longer grow a step**: the fold control compared `HEAD + TAIL + 1` *lines* against a
    body that paints `HEAD + TAIL + 3` *rows* (the blank/label/blank gap), so an 8-row body "folded" into
    9 rows. `BASH_FOLD_MIN_VERBATIM_ROWS` is now derived from the geometry constants and swept by
    `bash_fold_only_applies_when_it_saves_rows` (`[INV-FOLD-02]`).
  - **The bias is enforced, not tuned**: the retained window is 2 head / 6 tail rows (25/75, mirroring
    `[INV-FOLD-01]`), with `const` assertions that `TAIL > HEAD` and `TAIL >= 2 × HEAD`, so a layout tweak
    cannot start hiding the outcome the fold exists to preserve.
  - **The folded middle is reachable**: activating an expanded command step reveals its hidden rows
    (`collapsed → expanded+folded → expanded+revealed → collapsed`), and the reveal rung exists iff the
    painted body folds — `tool_step_folded_rows`/`bash_disclosure_ladder` ask the same derivation the
    renderer paints with (`[INV-FOLD-04]`). Previously the middle was painted by nothing and selectable
    nowhere, so `N lines omitted` was a dead end.
  - **The fold label carries the diagnosis**: the omitted-row label appends the first salient failure
    signature from the hidden middle (the same scanner the model-facing fold uses), so the human and the
    model are pointed at the same line.
  - **The footer names the short copy**: the single `output truncated · partial kept` claimed a loss over
    a body nothing had cut. Coverage is now tri-partitioned (`Full` / `ModelTruncated` / `CutBeforeUi`),
    so a complete-but-folded log reads `output truncated for model context` and only a payload that
    arrived already cut claims `partial kept` (`[INV-FOLD-03]`).
  - **One derivation, three audiences**: row materialisation, carriage-return resolution, exit-status
    parsing, termination recovery, and coverage moved out of the painter into
    `nuo-view::tools::shell_output`; the renderer, the activation ladder, and the copy path now agree on
    what rows exist by construction, and the three duplicated helpers
    (`parse_unstructured_shell_content`, `command_structured_lines`, `emit_command_lines_folded`) are
    deleted.

### Changed

- **Content residency and surface layer topology (ADR-0116).**
  - **A seventh z tier for receipts**: the model is now `L0` transcript, `L1` chrome, `L2` per-surface
    receipt log, `L3` dialog, `L4` toast, `L5` banner, `L6` sheet. `L2` is the tier that did not exist —
    the correct home for diagnostics, connection/asset failures and retrieval receipts that the toast
    contract forbids and dialogue cannot host.
  - **The layer belongs to the surface, not the message**: `AgentNotice::surface`/`NoticeSurface` is
    deleted from `nuo-tool`, `nuo-protocol` and `nuo-harness`. `nuo_view::model::layer` derives the layer
    from the surface's declared capabilities by one exhaustive policy function, so a producer can no
    longer select a destination at all.
  - **The transcript is not a destination**: `ContentLayer` has no transcript variant, so the routing
    function cannot route a notice into the conversation even by omission — the prohibition is the return
    type, not a comment. This is the bug that put dialogs, configuration replies, connection failures and
    receipts into scrollback: the retired field defaulted to `Inline`.
  - **Degradation is a ladder, never a fallback to `L0`**: `log → banner → toast → absorbed`, so a client
    without a log viewer shows a toast instead of scribbling in the conversation.
- **Transcript admission purity (ADR-0117).**
  - **One writer**: `ThreadDoc::append(ThreadFact)` is the only way content enters the thread document,
    and it admits dialogue facts and turn anchors exclusively. There is no ambient `push` on the
    transcript.
  - **Exhaustive event classification**: `RoundEvent::class() -> EventClass`
    (`Dialogue`/`TurnOutcome`/`Operation`/`Telemetry`/`Ephemera`) matches every variant with no wildcard
    arm, so a new wire event fails the build until its class is chosen. The stream stays one ordered enum
    because the interleaving is what positions an operation row among dialogue.
  - **Operation rows come from the ledger**: slash-command results and configuration mutations are joined
    into the rendering by timestamp, and the live path and the resume path share that one join.
- **Dialog conversation sovereignty (ADR-0118).**
  - **Ephemeral scratch by default**: a dialog conversation carries no `SessionStore` and no `FactSink`
    and does not carry a thread's session id — the capability is absent from the type rather than
    withheld by policy. Scratch is bounded by message count, because its lifetime is the dialog's.
  - **Separate scope, or no persistence**: a dialog that needs durable recall gets its own
    `dialog:<surface-id>` membership scope over `TranscriptEntry`, never a thread's, so it can never
    appear in that thread's projection, search, export or model window.
  - **No implicit promotion**: the only path from a dialog into a conversation is a user operation
    recorded in the command ledger, appended through the thread's single writer with
    `InjectionOrigin::Dialog` provenance.

### Removed

- `NoticeSurface` and `AgentNotice::with_surface`, superseded by surface-owned layer routing (ADR-0116).
- The caret-taking composer layout contract: `calculate_composer_height` no longer takes a byte cursor and
  `TranscriptProps` no longer carries one, so layout cannot depend on caret history.
- The legacy `\n`-based caret walkers `cursor_line_up`/`cursor_line_down`, replaced by the row-grid
  `CaretMotion` so no second caret model can reappear.

## [0.0.53] - 2026-10-27

### Fixed

- **Provider-owned response statefulness (ADR-0114).**
  - **Stateless relay continuation**: `commandcode-plan` accepts `store: true` and returns a response id, but keeps no state. A tool-call turn continued with `previous_response_id` plus only its `function_call_output` therefore reached DeepSeek as a lone `tool` message and failed with `OpenAI Responses HTTP 400 Bad Request: Messages with role 'tool' must be a response to a preceding message with 'tool_calls'`.
  - **Declared surface property**: response statefulness is now `ResponsesState { Stored, Stateless }` on the provider spec (`Stateless` by default; `openai` is the only stored surface), carried by the route and intersected with the dialect's `store` support in the composition root. Anything less than both replays the full local context and never anchors a turn on a remote response id.
  - **User-declared surfaces** (BYOK) default to `Stateless`: an operator declares an endpoint, not its storage guarantees.

## [0.0.52] - 2026-10-27

### Fixed

- **Terminal substrate draw/caret sequencing and nuotc 0.0.5 integration.**
  - **Caret Diff-Draw Precedence**: Updated `nuotc` to `0.0.5`, ensuring diff cell draw commands are emitted before installing the final hardware caret coordinate, eliminating cursor dragging across terminal writes.
  - **Unified Native Byte-Offset Caret Model**: Eradicated legacy char-index conversions (`char_index_at_byte`, `normalize_cursor_char_index`) across `nuo::shell`. Cursor positions consistently operate on UTF-8 byte offsets floored to extended grapheme cluster boundaries.
  - **Multilingual & CJK Visual Caret Navigation**: Fixed multiline `cursor_line_up` and `cursor_line_down` to preserve visual display columns across lines with wide and CJK characters.
  - **Mouse Click & Selection Snapping**: Replaced legacy `chars().count()` in mouse click, drag release, and selection navigation with native grapheme boundary byte offsets.
  - **Overlay Viewports & Caret Placement**: Corrected picker search row cursor clamping and connected command palette and dashboard prompts to horizontal field viewport tracking.

## [0.0.51] - 2026-10-26

### Added

- **Unified dual-tier presentation topology, canonical presenter bridges, and elimination of the Storybook schism (ADR-0112).**
  - **Two-Tier Presentation Topology (`[INV-TUI-TIER-01]`)**: Codified the strict separation of Tier A Stateless Presenters (zero-state functional projections) from Tier B Sovereign TEA Containers (`Component` trait). Eradicated boilerplate taxes on atomic primitives.
  - **Canonical Presenter Bridges (`[INV-TUI-TIER-02]`)**: Eliminated dual-track code drift between live session transcripts and offline Storybook workbenches. Added domain extraction (`from_transcript_message`) and connected layout map rendering (`render_with_layout`) to `ToolCard` and `NoticeCard`.
  - **Dual-Mode Rendering Adaptation (`[INV-TUI-TIER-03]`)**: Guaranteed 1:1 visual parity between sub-millisecond offline Storybook snapshots and production runtime frames with spatial hit testing.
  - **Zero Backward-Compatibility Cruft**: Purged legacy string-vector action wrappers (`with_labels`) in favor of canonical `NoticeAction` and expanded `ToolPayload` to full 6-variant fidelity (`Diff`, `Command`, `Code`, `Listing`, `Matches`, `Generic`).

- **Elimination of `scripts/` directory and consolidation of workspace governance into native Rust (ADR-0111).**
  - **Complete `scripts/` Retirement**: Permanently deleted legacy Python scripts (`check_presentation_firewall.py`,
    `check_doc_links.py`, `check_adr_lineage.py`). Eradicated Python 3 dependency and polyglot build overhead from the repository.
  - **Native Rust Governance Engine (`nuo::dev`)**: Reimplemented presentation firewall (R1–R5), lean CLI link gate
    (`[INV-ARCH-CLI-LEAN-LINK]`), Markdown hyperlink integrity, and ADR lineage in `crates/nuo/src/dev/`.
  - **Audience Firewall Restored (`taxonomy.md` §2)**: The public→internal documentation firewall — public surfaces
    (`docs/{tutorials,how-to,reference,explanation}/`) must never link into `docs/dev/**` — is re-established as a
    native gate in `nuo::dev::doc_links`, closing the parity gap left when `scripts/check_doc_links.py` was retired.
  - **Integration Test Gateways**: Added `crates/nuo/tests/architecture_firewall.rs` and `crates/nuo/tests/doc_governance.rs`,
    unifying repository invariants into standard `cargo test` execution.
  - **Developer CLI Experience**: Added `nuo dev check [all|firewall|docs|adr]` for rapid local verification.

- **Running-state interaction topology, action permissibility discipline, and visual demarcation purity (ADR-0110).**
  - **Action Permissibility Tri-Partition (`[INV-TUI-RUNNING-01..02]`)**: Disentangles Mutate (guarded),
    Inspect (open), and Abort (promoted). Replaces ad-hoc boolean flags (`busy`, `disabled`, `running`)
    with domain-agnostic `ActionStatus` (`Idle`, `Running`, `Disabled`) in `nuo-ui-primitives`.
  - **Dimmed Token Ban (`[INV-TUI-RUNNING-03]`)**: Strictly prohibits applying `theme.dim()` or
    `modal_dim_factor` to in-flight or executing components, reserving dimmed palette tokens exclusively
    for dead, cancelled, or inert entities.
  - **Demarcation Purity (`[INV-TUI-RUNNING-04]`)**: Preserves orthogonal visual channels (Hue for
    lifecycle status, Luminance for disclosure weight, Tint for pointer/keyboard affordances) and
    guarantees readability floor for live stream diffs and logs.

- **Host binary relocation to `crates/nuo` and complete workspace homogenization (ADR-0109).**
  The single application host binary is relocated from the repository root `nuo/` to `crates/nuo/`:
  - **Zero Root Crates (`[INV-ARCH-TIER-01]`)**: The workspace root contains strictly the three
    plural tier containers (`crates/`, `providers/`, `tools/`). Category mismatch at root is
    eliminated.
  - **Pure Wildcard Members**: Root `Cargo.toml` declares `members = ["crates/*", "tools/*", "providers/*"]`
    and `default-members = ["crates/nuo"]`. Special-case host paths are eradicated.
  - **Firewall Gate R5**: `scripts/check_presentation_firewall.py` mechanically enforces the pure
    three-tier layout and single binary census workspace-wide.

- **Provider substrate consolidation & satellite crate retirement (ADR-0108).**
  The artificial separation of outbound transport (`nuo-egress`) and dynamic credential
  negotiation (`nuo-oauth`) is permanently resolved:
  - **`nuo-provider::transport`**: Directly builds on `netune` (owned network stack).
    Unifies singleton socket pooling (`shared_client()`), request construction,
    HTTP 2xx response validation, SSE byte-level stream reassembly, and physical
    network telemetry (`TransportTimings`, `TransportObservation`). The redundant
    dual-client bifurcation (`client::Client` vs `http::Http`) and duplicated
    URL/form encoding logic are eliminated.
  - **`nuo-provider::auth`**: Consolidates all dynamic/negotiated credential lifecycle
    mechanics (OAuth2/PKCE RFC 7636, Device Flow RFC 8628, Loopback server RFC 8252,
    token lease refresh loops, and vendor extensions) directly with `nuo-provider`'s
    `TokenSet`, `CredentialStore`, and `CredentialSource` ([INV-PROV-13]).
  - **Satellite crates retired**: `crates/nuo-egress` and `crates/nuo-oauth` are
    permanently deleted. All 16 provider crates in `providers/*` and `nuo-server`
    now depend exclusively on the single Layer 1 provider authority: `nuo-provider`.

- **Two-tier presentation purification: `nuo-ui-primitives` + `nuo-view`; `nuo-present` retired (ADR-0107).**
  The monolithic presentation substrate `crates/nuo-present` is permanently bifurcated into
  two zero-IO, strictly layered presentation libraries:
  - **`crates/nuo-ui-primitives` (Layer 3a)**: Pure, domain-agnostic UI primitives, design tokens
    (`theme`, `design`, `elevation`), driver-free key chords (`chord`, `key`, `keyvocab`),
    generic terminal components (`modal`, `dropdown`, `footer`, `keycap`, `popover`, `toast`,
    `options`, `list`, `detail`, etc.), layout helpers (`primitives`), and text wrapping (`text_layout`).
    Carries zero AI agent domain logic (`[INV-ARCH-UI-PRIMITIVES-PURITY]`).
  - **`crates/nuo-view` (Layer 3b)**: Domain presentation and AI agent interaction views
    (`model/*`, `tools/*`, `layout/*`, `message_body`, `notice`, `selectable_body`, `trust_gate`,
    `phase`, `composer_mode`, `providers`, `disclosure*`). Single-directionally consumes
    `nuo-ui-primitives` with strictly zero I/O (`[INV-ARCH-VIEW-ZERO-IO]`).
  - **`nuo-present` permanently retired**: Retired from workspace, added to firewall forbidden list.
  - **Firewall Rule R4 added**: Enforces strict purity of `nuo-ui-primitives` against domain leakage.

- **Final presentation topology: `nuo-present` + `nuo::shell`; `nuo-ui` retired (ADR-0106).**
  The ADR-0103/ADR-0105 extraction program is complete. The mutually-recursive
  presentation cluster (`model`, `text_layout`, `markdown_table`, `notice`,
  `message_body`, `tools`, `components`, `layout`, `disclosure*`) now lives wholly in
  the hard-gated zero-IO substrate `crates/nuo-present`, and the interactive runtime is
  an internal module of the host binary (`nuo::shell`, behind the default-on
  `interactive` feature). The transitional `nuo-ui` crate — a name that lied about its
  purity contract — is deleted, along with the intermediate `nuo-shell` crate. The
  firewall now enforces R3 (`[INV-ARCH-UI-ZERO-IO]`) on `nuo-present` unconditionally and
  fails if a retired presentation crate reappears.

### Changed

- **Workspace topology is now a gated invariant, not a description (ADR-0055 `[INV-TOPO-01..05]`).**
  `scripts/check_presentation_firewall.py` gained **R5**, which checks the physical layout
  itself: exactly one application crate at the root (`nuo/`) holding the workspace's only
  `[[bin]]`; every other crate in exactly one flat tier with that tier's namespace prefix
  (`crates/nuo-*`, `providers/nuo-provider-*`, `tools/nuo-tool-*`); no library crate at the
  root; no nesting past `<tier>/<crate>/`; and a literal check that the root manifest's
  `members` is the sanctioned wildcard set. Without it any crate dropped outside a tier was
  invisible to R1–R4, because those rules enumerate the workspace by glob.
  The root `nuo/` placement is therefore **kept deliberately** — it is `[INV-TOPO-01]`, the
  mechanism that makes "`nuo` is the single public binary" ([INV-CLI-01]) legible in the tree.
- **`[INV-ARCH-FLAT-01]` retired; its two stale copies deleted.** ADR-0055 superseded the
  flat-topology rule in 2026-10, but the rule survived in `docs/dev/subsystems.md` and
  `docs/dev/release-and-versioning.md` §5.2 — where it was still cited as a *rejection
  rationale* while the tree it forbade (`crates/`, `providers/`, `tools/`) was in production.
  Both copies are replaced by the ADR-0055 topology, with the retirement recorded inline. Its
  original rationale (avoiding `../../` path indirection) no longer has a failure mode: every
  inter-crate path is declared once in the root `[workspace.dependencies]`, so no member
  manifest contains a relative path at all.
- **Living docs re-aligned with the shipped presentation split (ADR-0107).**
  `docs/dev/subsystems.md` and `docs/dev/standards/architecture.md` still described the retired
  `nuo-present` as "the pure presentation substrate"; they now describe `nuo-ui-primitives`
  (domain-agnostic UI) and `nuo-view` (agent views) separately, and the Layer-3/Layer-4 diagrams
  carry real tier paths.

- **`nuotc` v0.0.4 (clean-break) adopted from its pinned GitHub tag.** The terminal canvas
  engine's compatibility surface is gone upstream (`docs/adr/0008-no-compatibility-shims`), so
  every presentation call site was re-pointed at the real paths rather than shimmed:
  - `Grid` is two types — `CellGrid` (content) and `Damage` (per-row dirty state) — so every
    render entry point constructs `Frame::new(&mut grid, &mut damage)` and reads cells through
    `get`/`get_or_empty`/`cells()` instead of the removed public `content` field.
  - `Widget` is object safe and takes `&mut self` through a clip-carrying `Paint`; every
    `render_widget` call passes `&mut`, `Clear` is a styled struct (`Clear::default()`,
    `Clear::styled`), and `StyledClear` is gone.
  - `Cell::width` is the four-state `CellWidth` enum, so wide-glyph assertions compare
    `CellWidth::Wide`/`Continuation` instead of `2`/`0`.
  - Style and symbol live only on the cell (`cell.style.fg`/`cell.style.bg`/`cell.symbol`);
    the mirrored `fg`/`bg` fields, the `Cell::symbol()`/`style()` accessors and
    `Modifier::UNDERLINED` (now `UNDERLINE`) are gone.
  - The module aliases died with the shims: `nuotc::text` → `nuotc` root re-exports
    (`grapheme_width`, `str_len`, `floor_grapheme_boundary`, `prohibited_line_*`),
    `nuotc::anchor`/`nuotc::flex` → the `nuotc` root, `nuotc::Backend::with_bce` →
    `Backend::new(..).with_bce(..)`.
  - **`ElevationArchetype` is now owned by the presentation substrate**
    (`nuo_ui_primitives::elevation`), because upstream deleted the type along with
    `SpatialCost`: the archetype is a visual-design decision, not a canvas primitive. It keeps
    `for_profile` plus the new `inner_bounds`/`is_structured`/`is_chromatic`/`is_hybrid`
    predicates, and the `Structured` border glyphs are derived from the theme's `GlyphSet`
    (`border_type_for_glyphs`) instead of a canvas-side border-type hook.
  - **`nuo::shell` paint honours the scene clip explicitly.** `nuotc::Paint` exposes cell
    writes but not the `Widget` contract, while the shell's renderers are widget-based. The
    facade therefore renders through a scratch grid the size of the frame and blits only the
    node's clip region, skipping the copy entirely when the clip covers the whole frame. The
    one read-modify-write painter (the modal backdrop recess, which dims cells already on the
    grid) paints straight into the frame by construction.

- **`nuo` gates the whole interactive stack behind `interactive`.** `nuo::shell` is
  `cfg`-gated, and `crossterm`/`nuotc`/`arboard`/`bitflags`/`similar`/`unicode-*` are
  optional dependencies pulled only by that feature, so `cargo build -p nuo
  --no-default-features` links no raw-mode driver (`[INV-ARCH-CLI-LEAN-LINK]`). The
  storybook example declares `required-features = ["interactive"]`.

### Fixed

- **Storybook snapshot legacy naming (ADR-0103).** The 29 insta snapshots kept the
  pre-rename `nuo_tui__` filename prefix after the presentation crate was renamed to
  `nuo-ui`, so insta could not match them and 28 tests failed. The snapshots are renamed
  to the `nuo_ui__` prefix; the `nuo-ui` suite is green again (1506 passed).

- **Causal session forking completeness & `'aside'` legacy purge (ADR-0058, ADR-0059).**
  - **Turn-granular forks are exact.** `/fork <round>.<turn>` previously clamped an
    out-of-range turn to the round boundary *silently*; it now fails with a precise
    error naming the round's real turn count, and intra-round slicing gained a unit
    test asserting both the slice and `[INV-FORK-04]` (parent untouched).
  - **Retired `/btw` steers into a fork instead of dead-ending (`[INV-DEPR-01]`).**
    A submitted `/btw <prompt>` (with its `/aside` / `/side` synonyms), which used to
    return `Unknown command`, is intercepted: the server forks at head and carries
    the message into the new branch through a new `AgentResponse::SessionForked.prompt`
    field, dispatched by the client once it re-attaches. Completion now steers
    `btw`/`aside`/`side` onto `/fork`.
  - **Fork mounts its tab through the checkpointing path.** The applier uses
    `App::open_tab`, so the departing parent tab's context is preserved exactly as
    every other session switch preserves it.
  - **Legacy `'aside'` residue removed.** The dead `"aside"` fork-kind match arms
    (persistence), the `TimelineKind::Aside` variant, the aside-era
    `routes_to_side` translation scaffold with its dead `ChromeEdit::TransportSetback`
    mutation, the vestigial single-variant `Buffer` enum, and the dead
    `App::view_transitioned` / `App::side_transcript_changed_pending` fields are all
    deleted, and the stale `aside`/`btw` prose across server and presentation is
    corrected (a broken rustdoc intra-doc link included).
  - **The in-place `SessionStore::fork()` is retired.** Its repoint-the-store
    behavior is precisely the "in-place timeline switch" ADR-0058 rejected; the
    sovereign `fork_at(...)` is now the sole fork primitive (ADR-0104).

- **Governance & documentation coherence (ADR-0111, ADR-0084, ADR-0108).** The
  `scripts/` → `nuo::dev` port had silently dropped the public→internal *audience
  firewall*; `nuo::dev::doc_links` now re-enforces it (public surfaces must never link
  into `docs/dev/**`), matching ADR-0111 and `taxonomy.md` §2. Dead `scripts/*.py`
  references and stale crate names were purged from living docs and comments: the
  retired `nuo-model-codec` (now `nuo-inference-wire`; its `effort`/`client_identity`/
  `model` modules live in `nuo-provider`), `nuo-oauth` (now `nuo-provider::auth`), and
  the phantom `nuo-llm-client`.

### Changed

- **Presentation purity, first module (ADR-0103 §1 / ADR-0105 M3).** `theme.rs` is now a
  pure projection: its workspace-aware IO family (`available_color_schemes_with_workspace`,
  `normalize_color_scheme_with_workspace`, `color_scheme_index_with_workspace`,
  `color_scheme_label_with_workspace`, `from_color_scheme_with_workspace`, and
  `resolve_with_profile(.., workspace, ..)`) is replaced by file-aware pure functions
  (`*_from(files: &[ThemeFile])`) over caller-supplied `nuo_wire::ThemeFile`s, and the
  filesystem loaders move to `config.rs` (`available_color_schemes`,
  `normalize_color_scheme`, `color_scheme_index`, `color_scheme_label`,
  `theme_from_color_scheme`, `resolve_theme_with_profile`). The theme module no longer
  links filesystem IO — the reference pattern the remaining presentation modules follow
  so `crates/nuo-ui` can shed its IO dependencies ([INV-ARCH-UI-ZERO-IO]).

- **Presentation purity, disclosure seam (ADR-0103 §1 / ADR-0105 M3).** A new pure
  `disclosure_config` port (`DisclosureSource` + `tool_expanded` / `reasoning_expanded`)
  replaces the `transcript.rs` / `step_interaction.rs` dependency on the shell's
  `TuiConfig`: those modules now resolve default-expand state through the port, and the
  shell implements it for `TuiConfig` (dependency inversion). No `TuiConfig` reference
  remains in their production paths.

- **Presentation purity, pure key for declarative components (ADR-0103 §1 / ADR-0105 M3).**
  The declarative component tree (`ask_user`, `notice_card`, `tool_card`, and the
  `StorybookComponent` protocol) no longer depends on the terminal driver: it consumes a
  pure `declarative::key::Key`, and the storybook runner translates
  `crossterm::event::KeyEvent` into `Key` at the boundary. The only remaining terminal
  dependency in `declarative/` is the interactive workbench runner itself.

- **Presentation purity, components off the render re-export (ADR-0103 §1 / ADR-0105 M3).**
  The `components/` modules (`detail`, `dropdown`, `meta_strip`, `popover`, `row`,
  `tooltip`) import `Theme` from the pure `crate::theme` module rather than the shell
  `crate::render` re-export, removing the last `render` coupling from the component
  library. Only `components/composer_hints.rs` (composer-panel shell chrome) still
  reaches into shell state; it is slated to move with the shell in M4.

- **Pure substrate extraction — `crates/nuo-present` (ADR-0103 §1 / ADR-0105 M3).**
  The leak-free pure modules `syntax`, `time`, `phase`, and `fuzzy` move out of the
  shell crate into a new zero-IO crate, `nuo-present`, which `nuo-ui` consumes. The
  presentation firewall hard-gates `nuo-present` under R3
  (`[INV-ARCH-UI-ZERO-IO]`): it may never declare a network, process, terminal,
  clipboard, or filesystem-layout dependency. This is the first physical step of the
  ADR-0103 split: a real pure substrate that the shell depends on, rather than a
  monolith that pretends to be pure.

- **Pure substrate extraction, tranche 2 (ADR-0103 §1 / ADR-0105 M3).** Six more
  leak-free modules move into `crates/nuo-present`: `design` (spacing/geometry tokens),
  `footer_stack`, `trust_gate`, `composer_mode`, `composer_attachments`, and `providers`
  (model-search primitives). `nuo-ui` re-exports each with unchanged visibility, so no
  consumer changed. The firewall now judges **shipped** dependencies only
  (`[dev-dependencies]` excluded — a test-time composition root is not part of the linked
  surface), which dropped `nuo-ui`'s gated debt from 7 to 6 IO deps.

- **Presentation purity, theme/elevation (ADR-0103 §1 / ADR-0105 M3).** `elevation` imports
  `Theme` from the pure `crate::theme` module rather than the shell `crate::render`
  re-export, and the external-theme test in `theme` is now hermetic: it parses a
  `ThemeFile` from TOML instead of writing and reading files through the shell's config
  loader (ADR-0073). The further extraction of `theme`/`primitives` into `nuo-present` is
  deferred: `primitives` is a re-export facade over `components` and `keymap`, and `theme`
  depends on `primitives`, so neither can move until `components` (itself blocked on
  `model`) moves first.

- **Model layer is terminal-driver-free (ADR-0103 §1 / ADR-0105 M3).** Key dispatch for
  focused transcript entries moves out of the pure model into the shell
  (`input::interactive_key::handle_focused_entry_key`); `InteractiveEntry` keeps only its
  content contract (`is_focusable`, `target_kind`, `extract_copy_text`, expansion state).
  `crates/nuo-ui/src/model/` therefore has **no `crossterm` dependency** any more — the
  last terminal-driver coupling in the model layer is gone.

- **`components/` is now a pure, driver-free component library (ADR-0072 / ADR-0103 §1).**
  The two remaining coupled files were resolved: `dropdown` consumes a pure
  `KeyStroke` (semantic key + Shift) instead of a `crossterm::KeyEvent`, and
  `composer_hints` — composer-panel chrome that reads shell state — moved out of
  `components/` to `crate::composer_hints`. The pure `Key`/`KeyStroke` types live in
  `nuo-present`, and the driver is folded into them at a single shell boundary
  (`input::keystroke`). `components/` now has **zero** `crossterm` and **zero** shell-state
  references.

- **Component keycaps take display strings, not key types (ADR-0072).** `KeyAffordance`
  and `FooterHint` no longer accept a `keymap::Key` and call `display()` internally; they
  take the already-rendered `&'static str` token, and the ~68 call sites pass
  `Key::X.display()` explicitly. `components/` therefore no longer depends on the
  crossterm-backed key type: its only remaining `keymap` reference is `which_key`'s
  `scene_namespace::SceneVerb`, which must stay coupled until `keymap::Key` is unified
  (deriving its chord display elsewhere would duplicate the advertised⇔dispatchable
  chord table).

- **The key model is unified on the pure substrate (ADR-0103 §1 / ADR-0105 M3).** The
  semantic key layer now lives in `nuo-present::chord`: pure `KeyCode`, `KeyModifiers`
  (consts, `contains`/`intersects`/`union`/`remove`/`insert`, `BitOr`/`BitOrAssign`) and
  the `Key { code, modifiers }` binding type with its 49 canonical constants, `chord()`,
  `display()` and the token tables. `keymap` re-exports it, so every `Key::CTRL_X` and
  `KeyCode::Esc` call site is unchanged, and the terminal driver survives in exactly one
  place — `keymap::key_from_event` — which folds a `crossterm` event into the pure shape.
  Tests that must drive the real event pipeline invert it through
  `input::keystroke::event_from_chord`.

- **`render`/`config` edges lifted out of the substrate cluster (ADR-0103 §1).** Two
  shell references were removed so the remaining substrate no longer reaches up:
  `tools`' disclosure tests now assert through the pure `disclosure_config` port instead
  of the shell's `TuiConfig`, and the `BlockWrapCache` transparency test moved from
  `model` to `render/tests` (where the cache lives). `model` now names no `render` path
  and `tools` names no `config` path.

- **The `theme` ⇄ `primitives` ⇄ `elevation` cycle is extracted (ADR-0103 §1 / ADR-0105 M3).**
  All three move into `crates/nuo-present`. `primitives` was a re-export facade over
  `components::{footer, inline_layout, path}`; those three re-exports now live in a thin
  shell-side `crate::primitives` shim (which also glob-re-exports the pure module), so the
  substrate no longer names `components` and every `crate::primitives::…` path still
  resolves. The `modal_footer_degrades_by_width_and_priority` test moved with its subject
  to `components/footer.rs`. `nuo-present` now owns the theme system, the geometry/modal
  primitives, and the elevation scale.

- **`empty_state` extracted (ADR-0103 §1 / ADR-0105 M3).** The empty-state carousel is
  now in `nuo-present`; its one shell reference — `keymap::Key::CTRL_R` — became the pure
  `chord::Key::CTRL_R`, since the chord model is already substrate.

- **`keyvocab` moves to the pure substrate (ADR-0103 §1 / ADR-0105 M3).** The chord glyph
  tokens (`"↑↓"`, `"Space"`, `"⇧Tab"`, …) now live in `nuo-present::keyvocab`; `keymap`
  re-exports them and `primitives` imports from the substrate directly, so `primitives` no
  longer names `keymap`.

- **Lean CLI linkage (`[INV-ARCH-CLI-LEAN-LINK]`, ADR-0105).** The interactive shell and
  pure UI substrate are now an optional, default-on `interactive` feature of the `nuo`
  binary: `Mode::Interactive` carries the raw interactive arguments (parsed at dispatch),
  and the interactive/dev entry points are `cfg`-gated. A
  `nuo --no-default-features` build links no terminal presentation stack
  (`nuotc`/`crossterm`/`nuo-ui`), verified in CI. The physical relocation of the shell
  into `nuo::shell` remains the rest of M4.

### Removed

- **Cognitive runtime consolidation — the orphaned `nuo-agent` twin is retired (ADR-0100).**
  `nuo-agent` had zero production callers: the shipped daemon runs
  `nuo-harness::Agent`, and its only inbound edge was a dead bridge
  (`agent/cognitive_bridge.rs` / `Agent::to_cognitive_agent`) whose entry point
  nothing called. Its ACP collaboration capability already lives in `nuo-acp` and
  is wired in production via `nuo/src/registry.rs::assemble_hosted` (ADR-0009 §3),
  so no capability is lost. The crate, the bridge, the now-unused
  `HarnessApprovalHandler`, and the `nuo-harness → nuo-agent` dependency edge are
  all deleted. `nuo-harness` is reaffirmed as the single cognitive runtime
  ([INV-RUNTIME-01]).

### Changed

- **Model routing aperture — `nuo-catalog` renamed to `nuo-model-routing` (ADR-0102).**
  The Layer-2 pipeline crate `nuo-catalog` is renamed to `nuo-model-routing`, cleansing the
  misleading "static dictionary" framing and eliminating namespace collision with the leaf
  ingress discovery crate `providers/nuo-provider-catalog`. The crate's role as the dynamic
  route materialization engine and the cognitive firewall protecting `nuo-harness` from
  connection and credential mechanics is explicitly codified in `[INV-ROUTING-01]` (superseding
  `[INV-CATALOG-07]`). Public interfaces are cleansed of legacy catalog naming: `build_routes()`
  supersedes `build_catalog()`, `RoutingSyncOutcome` supersedes `CatalogSyncOutcome`, and
  `sync_remote_routes` / `sync_connection_routes` supersede their catalog counterparts.
  Consumer crates import directly with zero compatibility shims.

- **`nuo-harness` internal structure reorganized into subsystem groups, with enforced inner layers (ADR-0101).**
  The crate's ~30 flat sibling modules are grouped into five navigational subsystems —
  `cognition/` (the agent's mind), `governance/` (its restraints), `orchestration/`
  (per-round policy), `dispatch/` (tool pipeline), and `runtime/` (substrate) — plus
  `tools/`. This is a pure, behavior-preserving move (`orchestration.rs` becomes
  `orchestration/mod.rs` so its path is preserved). The former `cognition ↔ orchestration`
  and `runtime ↔ cognition` cycles were broken by sinking the shared leaf helpers
  (`runtime::time`, `runtime::retry`, `runtime::message`) and moving the `pipeline`/`aspects`
  engines into `cognition`. Three boundaries are now enforced by the source-scan test
  `tests/layering.rs`: `governance` and `runtime` are strict inner layers, and `cognition`
  is wrapped by `orchestration`/`dispatch` ([INV-HARNESS-03, INV-HARNESS-04]).

- **The governance layer is now a strict inner module of `nuo-harness` (ADR-0100).**
  `ScopedToolDisable` is relocated out of the agent module into
  `nuo-harness::governance`, and retiring the bridge removed the last
  cognition→governance reference, so `governance` now depends on nothing in
  cognition. The boundary is enforced mechanically by the
  `governance_module_has_no_cognition_dependency` regression test
  ([INV-HARNESS-03]). A physical `nuo-cognition`/`nuo-governance` crate split was
  evaluated and rejected: the module graph is cyclic in both directions, so a
  crate cut would require a synthetic port layer (see ADR-0100 §Rejected
  Alternatives).

- **CodeBuddy Bifurcation into Per-Realm Channel Crates (ADR-0097 hardening).**
  The single `nuo-provider-codebuddy` crate — one crate hosting both the
  domestic and international `ModelProviderSpec`s, one shared client-identity
  constant — is split along the physical ingress boundary:
  - **`nuo-provider-codebuddy-auth`** (new): the realm-agnostic auth kernel —
    the vendor web-handoff OAuth engine (`CodeBuddyRealmSurface`, origin
    supplied by the channel), the wrapped credential envelope codecs, the CLI
    `Tencent-Cloud.coding-copilot.info` parser, and the typed
    `CodeBuddyCredentialKind` → `WirePlacement` projection. Registers no spec,
    no endpoint, no registry entry.
  - **`nuo-provider-codebuddy-cn`** (new): the domestic channel — provider id
    renamed `codebuddy` → **`codebuddy-cn`** per the CN-suffix naming rule
    (`glm-cn` precedent), origin `copilot.tencent.com`, the internal-line model
    catalog (Hunyuan 4/3, DeepSeek V4, Kimi K3.1, GLM 5.3 Flash, MiniMax M2.5),
    and its own `X-Domain: copilot.tencent.com`.
  - **`nuo-provider-codebuddy-intl`** (new): the international channel — id
    `codebuddy-intl`, origin `www.codebuddy.ai`, its own
    `X-Domain: www.codebuddy.ai`, and a disjoint model baseline.
  - **Cross-realm leaks closed** ([INV-PROV-REALM-01]): the `X-Domain` header
    left the shared `CODEBUDDY_CLIENT_HEADERS` constant (the international spec
    previously attached the *domestic* host header to every request the
    moment it shared the profile preset); each channel now composes its own.
    The BYOK credential lane enforces a per-channel realm gate: a CLI-stored
    token minted by the other account line is refused outright, keyed on the
    vendor-declared `auth.domain`.
  - **Disjoint model baselines** ([INV-PROV-CHANNEL-01]): the two specs no
    longer share a `MODELS` const; the international baseline no longer
    advertises a domestic-only `hy4-preview`.
  - **`ProviderFactory::build_credential_source` gains the connection's
    provider id**: both realms share the `CodeBuddy` dialect, so realm
    selection required the provider identity, not the dialect alone.
  - Zero backward compatibility: the legacy `codebuddy` provider id is retired
    outright (0.0.49 discipline, `zai-code` precedent) — stale
    `connections.toml` rows fail loudly rather than silently canonicalizing.

- **Documentation citations are a hard CI gate, and the drift it would have
  caught is fixed.** The workspace now denies `rustdoc::broken_intra_doc_links`,
  `rustdoc::private_intra_doc_links`, and `rustdoc::invalid_html_tags`
  (`Cargo.toml` `[workspace.lints.rustdoc]`), enforced by a new `docs` CI step
  (`cargo doc --workspace --no-deps`). Enabling the gate surfaced ~40 dangling
  citations left behind by the recent relocations (ADR-0027, ADR-0085, ADR-0102,
  ADR-0103) — links to names that had moved, been renamed, or never existed
  (`nuo_provider::auth::DeviceFlowMode`, `crate::capability::Tool`,
  `super::super::wire::codec`, `crate::RemoteCatalogCache`,
  `crate::MainAgentProfile`, `CosyIdentity`'s retired `nuo-llm-client`, …) plus
  public docs reaching into private items. Each is now either pointed at its
  current home or de-linked to a plain code span.
- **The orphaned `nuo_provider::oauth` re-export module is removed.** It was a
  legacy alias (`pub use crate::credentials::*`) with zero production
  consumers — reachable only from a test — that misrepresented OAuth as living
  in `nuo-provider`. OAuth lives solely in `nuo-oauth` (`[INV-PROV-07]` spirit:
  a contract-shaped surface with no production consumer is deleted, not kept).
- **ADR-0027's mangled `Related:` citation lists are cleaned.** Both copies
  carried a run of empty backtick citations (``, ``, ``) left by the repo-wide
  legacy-citation retirement; the surviving `ADR-0065` reference is retained.
- **The documentation-integrity gate is codified in the standards, not only in
  the config.** `docs/dev/standards/workflow.md` gains it as PR review gate 5
  and pre-release check 7 (the registry that the CI steps mirror), and
  `docs/dev/standards/adr.md` §4 stops pinning a hardcoded canonical ADR range —
  the lineage checker derives the set from `docs/adr/`, so the standard can no
  longer drift behind the registry it describes.
- **Markdown link integrity is now mechanized, not merely declared.**
  `docs/dev/standards/style.md` §1.3 has always said "dead links or broken
  anchors block publication" and `taxonomy.md` §2 has always forbidden public
  docs from reaching into `docs/dev/` — neither had a mechanism. The new
  `scripts/check_doc_links.py` (stdlib only, CI `doc links` step) checks all 798
  relative targets across `docs/**` and the root `*.md` for existence, anchor
  match, absolute/`file://` locators, and the audience firewall; fenced blocks
  and inline code are excluded so example link syntax is never mistaken for a
  citation. It found one real defect, now fixed: ADR-0014 cited
  `crates/nuo-model-codec/src/connection_auth.rs`, a path retired with the crate.

### Removed

- **The finished one-shot migration helper `scripts/retire_legacy_adr_refs.py` is
  deleted.** It existed to retire citations drawn from the pre-ingestion ADR log
  (the `0085`..`0304` range, never imported into this repository); that pass is
  complete — a dry run today reports only
  the fourteen frozen `migrations.rs` SQL comments, which are exempt by design
  and permanent. Keeping it bought nothing git history does not already record,
  and its own docstring had already gone stale (it still asserted the canonical
  series was `0001`..`0083`). `scripts/check_adr_lineage.py` remains the live
  gate, and `docs/dev/standards/adr.md` §4 no longer advertises the helper.
- The monolithic `nuo-provider-codebuddy` crate is deleted; its workspace
  entry, all imports (server registry, connection auth, TUI presets), and the
  shared `CODEBUDDY_BUILTIN_MODELS` seed list are superseded by the three-crate
  topology above.

## [0.0.50] - 2026-10-24

### Fixed

- **`connections.toml` schema round-trip.** `Connections::load` parsed a separate
  legacy struct while `save` wrote the current `Connection` shape; the two drifted
  on `entitlement` (ADR-0095), so a freshly written file failed to parse and every
  connection was silently dropped — the server then reported "No provider
  configured" despite a valid connection on disk. `load` and `save` now share one
  schema.
- **User-declared provider registry split-brain.** The server kept a second
  registry that was never seeded at boot, so after a restart `AddConnection` /
  `EditConnection` rejected providers the catalog still resolved. There is now one
  registry, replaced on each sync and seeded at boot.
- **`ProviderDialect` parsing.** `FromStr` had drifted from the serde
  representation (`codebuddy` deserialized but did not parse); it now delegates to
  serde.
- **Malformed `model_providers.toml` no longer wipes connections.** It is read
  leniently at load.

### Removed

- The unreachable `QuotaPort::SiliconFlow` path and the `nuo-provider-siliconflow`
  crate.
- The unreachable `codebuddy-intl` OAuth surface and the never-wired CodeBuddy
  origin enricher.
- Unused ADR-0095 vocabulary (`RoutingPolicy`, `SpendGuardrail`,
  `CredentialCapability`, `AuthProtocol`, `CredentialBinding`, `HeaderPlacement`,
  `AuthKind`, `AuthCapability*`) and `Config.routing`.
- The unused `QuotaTracker` trait and `ModelProviderSpec::credential_capabilities`.
- The legacy connection-decode migration layer; no backward compatibility is
  retained for pre-`0.0.49` connection files.

## [0.0.49] - 2026-10-23

### Added

- **SceneBar Breadcrumb Topology, Bidirectional Navigation, and Symmetric Keybindings (ADR-0092).**
  - Canonical Single-Guillemet Typography: Tier 2 SceneBar renders hierarchy using single guillemets (`›` / `\u{203A}`) and back cues (`‹` / `\u{2039}`), abolishing `< thread >` pseudo-tag conflation.
  - Bidirectional Navigation: Added symmetric `Alt+[` (back) and `Alt+]` (forward) navigation chords across drill-in scene depths, retiring modal-sensitive bare `[` / `]` chords and ad-hoc single-view `q` escapes.
  - Interactive Breadcrumb Hit-Testing: Added mouse click hit-testing for both the leading back affordance and individual ancestor breadcrumb segments in `ComponentTree`.
- **Tencent CodeBuddy Subscription Lane with Browser Web-Handoff OAuth (ADR-0094).**
  - First-Class Subscription Flow: Implemented browser web-handoff OAuth (`auth/state` → browser open → `auth/token` polling) with automatic token refresh (`auth/token/refresh`) for Tencent AI CodeBuddy.
  - Dual-Line Origin Pinning: Scoped credentials and endpoints cleanly across domestic (`copilot.tencent.com`) and international (`www.codebuddy.ai`) account lines.
  - Credential-Kind Header Split: Typed discrimination between Bearer subscription JWTs (`Authorization: Bearer <token>`) and BYOK keys (`X-API-Key: <token>`).
- **Canonical Dual-Lane Model Routing and Orthogonal Entitlement Governance (ADR-0095).**
  - Symmetrical Credential Lifecycle: Replaced asymmetric `Auth { ApiKey, OAuth }` with `CredentialCapability` (Static vs Negotiated).
  - Orthogonal Entitlement: Decoupled authentication protocols from commercial entitlements (`FlatRate` subscription vs `Metered` pay-per-token).
  - Priority Failover & Financial Guardrails: Added `PriorityFailover` routing policy with configurable `SpendGuardrail` (interactive confirm vs session dollar caps) to survive flat-rate rate limits seamlessly.

### Changed

- **Abolition of Pseudo-VFS and Adoption of Ephemeral Session Spool Architecture (ADR-0093).**
  - Eradicated in-band prompt-injection guidance traps (`[Guidance: ...]`) and pseudo-VFS virtual path projections.
  - Replaced with RAM-backed ephemeral session execution spools (`~/.local/state/nuo/spool/`) and salience-aware tail-heavy semantic folding with automatic error signature preservation.

## [0.0.48] - 2026-10-23

### Added

- **Tencent AI CodeBuddy Provider Channel (`nuo-provider-codebuddy`).**
  New provider channel for Tencent AI CodeBuddy (`copilot.tencent.com/v2`),
  authenticated via Bearer token or CodeBuddy CLI credentials. Supports Hunyuan 4
  Thinking (`hy4-preview`), Hunyuan 3 (`hy3`), DeepSeek V4 Flash / Pro, Kimi K3.1,
  GLM 5.3 Flash, and MiniMax M2.5 models with streaming thinking deltas
  (`reasoning_content`) and multimodal vision. Authoritative OpenAPI specification
  added to `docs/reference/openapi/` (realm-split as `codebuddy-{cn,intl,common}.yml` under ADR-0097; originally `codebuddy.yml`).

### Changed

- **The CN Plan Channel Presents Itself Under Its Official Product Name:
  `GLM Coding Plan CN`, and Legacy ZAI Artifacts Are Retired.** The `glm-cn`
  provider's label was `ZAI Code (CN)`, which was wrong in three independent ways:
  it named the Zhipu **international** brand (`Z.AI`) after an endpoint that lives on
  `open.bigmodel.cn`; it invented `Code` when the product Zhipu publishes — on
  *both* `bigmodel.cn/glm-coding` and `z.ai/subscribe` — is the **GLM Coding
  Plan**; and it spent parentheses on a region, while
  `docs/reference/tui/visual-language.md` reserves `(...)` for a measure
  qualifying a value (e.g. `4.2k (7%)`) and `ConnectionTemplate::display_title`
  states that any suffix is part of the label.
  - **Label & Description**: The label is now `GLM Coding Plan CN`: the official product name,
    with `CN` kept as a plain site-disambiguating token. The chooser description and module
    documentation reflect the domestic BigModel endpoint serving the flagship GLM-5 family.
  - **Channel Crate & Constant Purified**: Renamed `providers/nuo-provider-zai` to
    `providers/nuo-provider-glm-cn` (`nuo-provider-glm-cn`). Renamed `ZAI_CODE_MODELS` to
    `GLM_CN_MODELS` across `nuo-provider`, `nuo-tui`, and `nuo-server`.
  - **Zero Backward Compatibility / Zero Historical Baggage**: The legacy `zai-code` alias in
    `canonical_provider_id` was retired outright; unrecognized provider IDs fail loudly rather
    than silently canonicalizing. Leftover `zai-code` strings in `nuo-server` provider registry
    tests and `nuo-provider` dialects documentation were updated to `glm-cn`.
  - `PROVIDER_PRESETS` stays sorted by title, so the entry moved ahead of `GitHub Copilot`
    (byte-wise `GLM` < `GitH`); at 18 columns the title clears the narrowest chooser budget
    (53 columns at an 80-column viewport).
- **A Stale Key-Variable Claim Left the ZAI Spec.** The channel's module
  documentation asserted that the plan key resolves through a `ZHIPU_API_KEY`
  legacy name with `ZAI_API_KEY` as the preferred alias. No such built-in
  variable exists: `api_key_env` is a free-form per-connection field
  (`ConnectionSpec`), and grep finds no declared Zhipu/GLM environment name
  anywhere in the tree. The doc now says what the code does.
- **Sovereign Tab Context Isolation and TabBar Boundary Purity ([ADR-0091](docs/adr/0091-sovereign-tab-context-isolation-and-tabbar-boundary-purity.md), `[INV-TAB-11]`, `[INV-TAB-12]`).**
  - **TabBar Container Purity (`[INV-TAB-11]`)**: Tier 1 TabBar chrome (`UiKey::TabBar` and `UiKey::TabBarItem`) operates strictly as a container affordance. Background clicks and already-active tab clicks are inert, idempotent container gestures: they cancel drags and release pointer capture, but never leak cross-layer side effects (such as blurring the composer, mutating transcript focus, or clearing selection) into the active scene.
  - **Sovereign Tab Context Preservation (`[INV-TAB-12]`)**: `ClientTab` now maintains autonomous `TabContextState` tracking focus mode (`transcript_focused`), focused interactive step targets, reading scroll offset, uncommitted composer input drafts, caret positions, and input viewport scroll. Lateral workspace transitions checkpoint departing tab context and restore arriving tab context without operating habit loss.
  - Replaced legacy "click tabbar background to blur composer" defect with strict container boundary isolation. Single-click switching on inactive tabs remains instantaneous, and clicking the active tab or empty TabBar area preserves the active context.

- **The ThreadContextBar Speaks Tokens, and the Workspace Moved Right**
  ([ADR-0062](docs/adr/0062-polymorphic-scenebar-projection-sovereign-thread-context-and-consolidated-activity-strip.md)
  §2a, `[INV-HEAD-07]`). Tier 3 of the head band no longer spends 22 columns on
  the sentence-flags `UNATTENDED` / `UNCONFINED`. Posture is now a closed
  vocabulary of lowercase, unbracketed tokens — `auto` (tool calls are approved
  without asking) and `open` (file tools may leave the workspace) — joined by
  the peer-enumeration gap and drawn **only on deviation from the safe
  default**, so a normally-behaving session shows nothing but `[ROLE]` and the
  path. The workspace path moves to the row's right edge: it is the only
  element permitted to shrink, so anchoring it there keeps the governance
  cluster (`[ROLE]` + posture) at a fixed screen position — toggling
  `/unattended` now grows the cluster into the inter-cluster gap instead of
  re-truncating an unrelated element.
- **The Workspace Path Shortens From the Ancestor End, or Not at All.** It now
  goes through the shared `PathView` ladder (`Full` → `.../parent/leaf` → fish
  → basename → middle-truncate) instead of a tail truncation, so a narrow row
  keeps the leaf that names the project (`.../crates/nuo-tui`) rather than the
  ancestors the user already knows (`~/projects…`). `CONTEXT_BAR_WORKSPACE_MIN_COLS`
  is pinned to that ladder's own last stop — the bare leaf, four columns, which
  still names the project — so the path is present whenever honest information
  remains. Below it the path is dropped outright: the bar either names the
  workspace or stays silent about it, never drawing a fragment that still
  claims to be the path. (A first cut set the floor at 8, which silently
  discarded widths 4..=7 the ladder serves correctly; the constant is now
  asserted against the ladder itself rather than against a guessed number.)
- **`[INV-HEAD-07]` Ratified**: `[INV-HINT-03]` of ADR-0024 is superseded *in
  form* (its "one predictable location that never migrates with the scene"
  intent survives), and `docs/reference/tui/visual-language.md` gained the
  state-token grammar the change follows.
- **`[INV-HEAD-08]` Ratified — Posture Outranks Identity.** The posture block is
  budgeted before the role badge and is never truncated: a clipped `open`
  reading `op` would still paint in the warning tone, asserting a safety state
  the session may not hold. A long custom role therefore elides inside intact
  brackets (`[SECURITY-AU…]`) and disappears below a legible floor instead of
  degrading to `[D…]`. Truncation markers come from `theme.glyphs.ellipsis`, so
  a non-Unicode terminal gets `...` rather than `…`.
  Regression coverage: `view_header::tests::row3_*` (including
  `row3_posture_outranks_a_long_role_badge`,
  `row3_never_emits_a_truncated_posture_token`,
  `row3_workspace_floor_matches_the_ladder_capability`, and the two
  `row3_degrades_*_under_ascii_glyphs` cases, each verified to fail without
  its fix), plus five golden baselines under
  `snapshot_tests::context_bar` that lock the painted row at the widths where
  each degradation rung engages.
- **Zero Backward Compatibility / Zero Historical Baggage: Retired `ThreadHead` Outright.**
  The monolithic `ThreadHead` struct — a legacy coupling from ADR-0060 that bundled Tier 1
  client tabs (`tabs`, `active_tab`) with Tier 3 thread execution governance (`role`,
  `workspace`, `unattended`, `confined`) — has been deleted.
  - Tier 1 Client TabBar is now purely projected via `TabBarProps` (Client domain only).
  - Tier 3 ContextBar is now purely governed via `ThreadContext` (Thread domain only).
  - Purged fake `ThreadHead` constructions from `DashboardProps` and `SettingsProps`; non-thread
    scenes now cleanly take `Option<TabBarProps>` with zero thread governance leakage.
  - Purged all legacy `UNATTENDED` / `UNCONFINED` strings from ADR-0024, ADR-0050, and ADR-0060,
    aligning historical documentation directly with current invariant specifications.

## [0.0.47] - 2026-10-23

### Added

- **`nuo-client` Is Retired and Its Responsibilities Split Four Ways**
  ([ADR-0089](docs/adr/0089-nuo-client-retirement-and-four-way-responsibility-realignment.md)).
  `crates/nuo-client` is deleted outright rather than kept as a compatibility shell. Its protocol DTOs and
  discovery records move to `nuo-protocol` (`discovery`, `version`, `connection_detail`), client transport and the
  server connection lifecycle move to `nuo-tui::client`, and the interactive command catalog stays with the
  presentation crate that renders it. `nuo-server` therefore has no path to a client crate at all — the
  anti-inversion red-line is now a property of the dependency graph rather than a review convention.
- **Autonomous Persistence Resilience and Transparent Lease Handoff**
  ([ADR-0090](docs/adr/0090-autonomous-persistence-resilience-transparent-lease-handoff-and-zero-plaintext-credentials.md)).
  A `BackupManager` keeps rolling hot backups with `VACUUM INTO` (never `cp` on a live WAL database), prunes to a
  retention bound, verifies `PRAGMA quick_check` plus `user_version` before any write, and preserves the previous
  database as `<target>.pre_restore.bak` so a restore is reversible. A second process that cannot take the
  single-writer lease now degrades into IPC attach instead of failing to start.
- **Version and Protocol Negotiation Moved Into `nuo-protocol`**. `Discovery`, `ServerInfo`, the local endpoint
  defaults, and the version comparator with its stable `protocol_mismatch` / `version_mismatch` error codes are
  protocol facts, so a client can diagnose a skew without linking a transport.

### Changed

- **Routing Syntax No Longer Reaches the User as a Model Name**
  ([ADR-0081](docs/adr/0081-unidirectional-catalog-pipeline-structural-normalization-and-relay-noise-hygiene.md)
  `[INV-CATALOG-05]`). A relay id carries two separators that are not part of a name — a `vendor/` namespace and a
  `:variant` service tier — and the structural lifter tokenized on `-` alone, so `deepseek/deepseek-v4.1-flash`
  and `nex-agi/nex-n2.5-pro:free` rendered as single slash/colon-bearing tokens. The lifter now absorbs both: a
  tier is dropped when it is a member of the closed `SERVICE_TIERS` set, and a namespace is printed only when the
  tail does not already lead with a family brand from `BRAND_LEXICON` — `deepseek/deepseek-v4.1-flash` →
  `DeepSeek V4.1 Flash`, `openai/gpt-5.6-sol` → `GPT 5.6 Sol`, `meta/muse-spark-1.1` → `Meta Muse Spark 1.1`.
- **A Published Label Wins on Both Policies and Is Never Restructured.** `commandcode-plan` and `openrouter`
  declared `DisplayPolicy::Native` while publishing ids-only catalogs, which invents no label and left the raw wire
  id on every surface; both now declare `Structural`, matching what they are. A surface that *does* publish a name
  keeps it verbatim (execution-mode annotations stripped, hyphenated brands folded), because an authored label is
  prose: OpenRouter's `OpenAI: GPT-5.6 Sol` no longer collapses to `OpenAI`, and `Mixtral 8x7B / Instruct` keeps its
  separator. The closed tier set is what makes this safe — a colon that is part of a name is never eaten.
- **Colon-Spelled Promotional Tiers Are Pruned.** `is_relay_promotional_noise` read only hyphenated markers, so
  `nex-agi/nex-n2.5-pro:free` slipped past the `Curated` valve that prunes `beam-free`; the tier segment is now read
  in either spelling, because they are the same routing fact.
- **The Model Bar Draws the Route's Resolved Label.** `ModelBarProps` carries the resolved label beside the wire id,
  so the bottom chrome reads the label the catalog resolved once instead of re-deriving — or echoing — the wire id
  the picker had already relabelled.

### Fixed

- **A Pooled HTTP Connection Can No Longer Cross a Runtime Boundary.** `nuo-egress` shares one
  process-global `shared_client()`, so its keep-alive pool outlives any single caller — but a socket is a tokio
  I/O resource registered with the runtime that dialled it, and once that runtime is dropped the registration is
  dead. The pool handed the socket to the next caller anyway, whose first read failed with
  `RUNTIME_SHUTTING_DOWN_ERROR` ("A Tokio 1.x context was found, but it is being shutdown."), which reached the
  user as a provider transport failure for a request that had never been sent. `netune` v0.0.3 records the owning
  runtime per pooled connection and discards a foreign candidate, so the cost is one handshake instead of an
  unattributable error. The dependency pin moves from `v0.0.1` to `v0.0.3`; `Cargo.lock` records commit `4af9be9`.
- **The Display-Policy Declaration Is Enforced Registry-Wide.** A per-surface test cannot catch a surface that
  declared the wrong policy, because the defect is a disagreement between two declarations.
  `every_registered_surface_renders_its_seeds_without_routing_syntax`
  (`crates/nuo-server/src/provider_registry/tests.rs`) sweeps every registered spec and fails if any seed renders a
  label still carrying `/` or `:` — the check that caught the `openrouter` instance.
- **`ADR-0087` Had No Body.** The registry row and ADR-0088 both cited
  `ADR-0087` while `docs/adr/0087-*.md` did not exist, so the lineage gate would fail on the next commit. The
  decision (model-wire aperture purification, provider/connection orthogonality) is now written down as referenced.
- **The Workspace Is Green Under the Gates It Publishes.** `cargo fmt --all --check` reported 130 diffs and
  `cargo clippy --workspace --all-targets -- -D warnings` failed on 20 sites (14 `needless_borrows_for_generic_args`
  in the telemetry overlay, `unnecessary_sort_by` and `unnecessary_cast` in persistence). Both are silent again, so
  the `verify` job can gate a release tag rather than failing before it.

### Documentation

- **Crate Names in the Contributor Docs Match the Crates.** `docs/dev/subsystems.md`,
  `docs/dev/release-and-versioning.md`, and `docs/reference/state-model.md` still described `nuo-wire` and `nuox` as
  the current names; they now name `nuo-protocol` (with its `nuo-wire` package alias) and drop the retired `nuox`
  binary from the SemVer and release playbooks.
- **`nuo-harness` and `nuo-host` Keep Their READMEs.** Both were deleted wholesale to remove a stale `nuo-client`
  mention; the reference was the defect, not the document, so the READMEs are restored with the reference pointed at
  `nuo-tui::client`.
- **`ADR-0090` Records What Shipped.** Its keyring tier is not implemented: no keyring backend is linked, so Tier 2
  is marked as a target and `[INV-PERSIST-SECRET-01]` is explicitly not claimed as enforced. Backups, lease handoff,
  and ledger-governed reclamation are implemented and verified.

## [0.0.46] - 2026-10-22

### Added

- **Dual-Lane Inference Wire Topology (`generative` and `discriminative`)**
  ([ADR-0086](docs/adr/0086-dual-lane-inference-wire-topology-and-nuo-decision-retirement.md)).
  `crates/nuo-inference-wire` models both generative (chat completions,
  streaming, messages, thinking) and discriminative (probabilistic classification,
  ordinal rubric scoring) inference modalities within a single crate via
  non-intersecting module lanes (`generative` and `discriminative`). Both modalities
  share the pooled transport substrate (`WireClient`, credential sources, endpoint
  telemetry, connection caching) without crate fragmentation (`[INV-WIRE-01]`).
- **Structured Tool Argument Extraction in `nuo-tool` and `nuo-tool-derive`**.
  Extracted tool argument parsing helper (`args.rs`) and derive macros for robust,
  type-safe argument handling across tool capability crates.
- **Google Antigravity Interactions Protocol**. Added interaction channel protocol
  support in `providers/nuo-provider-google-antigravity`.

### Changed

- **Discriminative Domain Nomenclature Migration**.
  Migrated decision types to unambiguous domain nomenclature: `DiscriminativeRequest`,
  `DiscriminativeResponse`, `Question`, `Answer`, `DiscriminativeEndpoint`, and
  `DiscriminativeProtocol`, resolving nomenclature collisions with user permission
  decisions and agent cognitive loops.
- **TUI Overlays and Diagnostics Polish**. Refined modal arbitration, keymap routing,
  connection and model overlays, and multi-segment detail row components in `nuo-tui`.

### Removed

- **`crates/nuo-decision` Retired**
  ([ADR-0086](docs/adr/0086-dual-lane-inference-wire-topology-and-nuo-decision-retirement.md)).
  Excised the standalone `nuo-decision` crate, folding discriminative inference directly
  into `nuo-inference-wire`.
- **Decision IPC Passthrough in `nuo-protocol` Purged** (`[INV-WIRE-02]`).
  Removed intermediate decision re-export module and North-South HTTP client dependency
  from the East-West IPC contract (`crates/nuo-protocol`).

## [0.0.45] - 2026-10-22

### Added

- **`nuo-egress`: One Outbound Egress Substrate for the Whole Process**
  ([ADR-0085](docs/adr/0085-universal-outbound-egress-substrate-and-provider-decoupling.md)).
  The crate that carried model providers' network traffic used to know about
  prompts, images, cache routing keys and vendor error dialects — so anything
  wanting a socket had to link the AI cognitive stack. It is now a Layer-0 leaf
  holding network I/O only: pooled `Client`, the `Egress` transport seam,
  bounded control-plane `Http`/`Request`/`Reply`, byte-exact SSE reassembly, and
  domain-free `EgressError` / `EgressTelemetry`. `nuo-inference-wire::WireClient`,
  `nuo-oauth`, `nuo-server`, `nuo-provider` and every provider crate converge on
  `nuo_egress::shared_client()`, so one platform TLS configuration and one
  connection cache serve the process instead of a cache per instance — an OAuth
  refresh and an inference stream now share warm sockets.
- **`nuo-decision`: System One Decision Engine**. TypeSafe Jev questions,
  answers, calibrated probability responses, endpoints and driver clients move
  into their own crate. It shares the generative lane's transport vocabulary
  (`WireClient`, `WireError`, credential sources) and re-exports it rather than
  redefining it, so the decision face and the generative face cannot drift into
  two wire dialects.

### Changed

- **`nuo-model-codec` Is Now `nuo-inference-wire`**
  ([ADR-0084](docs/adr/0084-model-aperture-shrink-to-pure-codec-and-rename-to-nuo-inference-wire.md)).
  The name says what the crate does: encode an inference request for a vendor
  dialect and demux the answer. The coarse `protocol::{anthropic, openai,
  google}` grouping is split into explicit per-dialect modules
  (`anthropic_messages`, `openai_chat_completions`, `openai_responses`,
  `google_generate_content`, `google_interactions`), because "the OpenAI
  protocol" was never one thing and the Responses and Chat Completions
  dialects disagree on precisely the fields a shared module made easy to
  conflate.
- **Provider Cognition Returns to `nuo-provider`**. Endpoint bindings, envelope
  reshaping, prompt-cache resolution and vision projection are evicted from the
  substrate to the crate that owns provider semantics, and a new `response.rs`
  holds HTTP error classification and context-overflow recognition. Provider
  authors find `Endpoint`, `PromptCacheConfig` and `project_images_for_route`
  where the rest of the provider contract already lives.

### Removed

- **`crates/nuo-code` Retired**. Its AST query and syntax guard surfaces were a
  deterministic infrastructure engine with no consumers outside the Agent-facing
  AST tool, and they now live in `tools/nuo-tool-ast` (`src/syntax/`) — the
  crate that is already the tool projection. ADR-0013 and ADR-0055 are amended
  where they named the crate.

## [0.0.44] - 2026-10-20

### Added

- **Every Documented Gate Now Has a Runner**: `.github/workflows/ci.yml`
  executes the pre-release checklist on every push and pull request instead of
  leaving it to whoever remembered to run it locally — which is how the
  workspace reached 1,011 clippy diagnostics and 52 unformatted files. The
  `verify` job runs `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` and `python3 scripts/check_adr_lineage.py`; the
  `release` job (tags `v*` only, gated on `verify`) builds the prebuilt `nuo`
  binaries for linux-x86_64, macOS-arm64 and windows-x86_64, which Playbook 2 of
  `docs/dev/release-and-versioning.md` already promised.
  `docs/dev/standards/workflow.md` §3 now lists all six items and names the
  runner.
- **`scripts/check_adr_lineage.py`**: walks `.rs` comments and `.md` prose and
  fails on any `ADR-NNNN` citation that does not resolve inside `docs/adr/`,
  with one explicit allowlist — the SQL bodies of shipped migrations, immutable
  by construction.

### Changed

- **ADR Citations Are Resolvable or Absent**: 2,117 occurrences of 170
  pre-ingestion ADR numbers (0085..0304) that no reader could verify and no
  author could amend were retired across 341 files.
  `scripts/retire_legacy_adr_refs.py` stripped the citation token — with its
  `§` anchors, `'s` and `/` shorthand — and kept the sentence, because the
  rationale is load-bearing while the pointer was dead. Scope is comment- and
  prose-only: `.rs` string literals were never touched, since shipped migration
  SQL is pinned by `MIGRATION_CATALOG_FINGERPRINT` and prompt/assertion strings
  are behaviour. Where the citation was the grammatical subject or object, 16
  sentences were reworded by hand, and 18 doc blocks split by a removal were
  rejoined so no doc comment is left detached from its item. 22 message
  literals (log lines, the MCP truncation notice, one-door invariant messages
  and their matching `.contains(..)` assertions) were cleaned deliberately;
  migration SQL comments stay frozen, so 15 legacy numbers remain there by
  design — removing them would strand databases stamped by the old text.

### Fixed

- **Nested Changelog Bullets**: three sub-items under `[0.0.35]` and `[0.0.28]`
  had their indentation stripped by the lineage migration and nest under their
  parent again.

## [0.0.43] - 2026-10-20

### Changed

- **Panic Policy Is Enforced, Not Requested**: `[workspace.lints.clippy]` now
  *denies* `unwrap_used`, `expect_used`, `panic`, `todo` and `dbg_macro`. Test
  code opts out only at the test boundary — every crate root carries
  `#![cfg_attr(test, allow(..))]` and every integration-test crate root a plain
  `#![allow(..)]` — so the shipped graph can never inherit an exemption. This
  generalises the pattern thirteen crate roots already used for
  `unwrap_used`/`expect_used`.
- **Qoder COSY Signing Is Fallible**: `encrypt_info`, the pinned-key RSA wrap and
  `prepare_request{,_for_path}` return `Option`, and both signing call sites
  surface `ProviderErrorKind::Authentication` instead of aborting the transport
  task. The base64↔Qoder substitution is a total `const` table rather than a
  search that "must" find a match, and the outer-thirds swap permutes characters
  so it can no longer split a UTF-8 sequence.
- **Broken Built-In Bash Policy Rule Is Inert**: an unparsable compiled-in regex
  is logged and its rule becomes `CompiledMatcher::Inert` instead of taking the
  session down; a unit test still compiles every built-in pattern.
- **TUI Render Degradation**: a rejected component tree (`commit`) or a rejected
  component (`mount`) is logged and skipped, keeping the previous frame, rather
  than aborting the process and destroying the session state on screen.
- **Session Mesh Registration Is Fail-Open**: an unaddressable session id now
  skips ACP mailbox registration and simply wires no collaboration tools, as the
  surrounding fail-open policy already documented; previously it aborted the
  task. `register_session_mailbox` returns `Option<MailboxHandle>` to make that
  visible in the type.
- **Config Fail-Fast Consolidated**: the three fail-fast paths in `Config` route
  through one documented `fatal_config` choke point (`[INV-CONF-04]`, ADR-0031)
  instead of scattered `panic!`s. Behaviour is unchanged; the abort is now a
  single auditable site.
- **Parameter Structs Over Arity**: `register_provider` and `handle_connection`
  take `RegisterProviderParams` / `ConnectionParams`, and `compacted_card_data`
  returns a named `CompactedCardData` instead of a six-tuple.

### Fixed

- **Checkpoint Integrity Manifest Can No Longer Hash Nothing**:
  `source_manifest` is fallible (`CheckpointError::UnserializableFact`); a fact
  that failed to serialize contributed an empty byte string and silently
  misreported which interval the checkpoint covered.
- **Conformance Report Is an Assertion**: `assert_all_passed` formats its report
  only when the sink is non-conformant, keeping the same message without a
  panicking code path.
- **System Prompt Duplicate Id Names the Id**: registration still fails loudly on
  a duplicate, and the assertion now reports the offending section id.
- **`cargo fmt` and `cargo clippy` Are Green Repo-Wide**: `cargo fmt --all
  --check` passes (ten files had never been formatted since the 2024 style
  edition, and the repo has no `rustfmt.toml`, so the default `max_width` /
  `chain_width` / `single_line_if_else_max_width` thresholds and
  `reorder_imports` applied), and `cargo clippy --workspace --all-targets` went
  from 1011 diagnostics to zero — 954 of which were test-target noise that had
  been hiding the twenty real production sites above.
- **Slash-Command Catalog Type Alias**: the completion spec row uses a named
  `RawCommandSpec` alias.

## [0.0.42] - 2026-10-20

### Added

- **Time-Varying Rate Cards and Pure Cost Rating ([ADR-0080](docs/adr/0080-time-varying-rate-cards-and-off-peak-rating.md))**:
  `ModelPricing` now supports scheduled rate cards (`RateSchedule`, `OffPeakPricing`)
  with pure `(TokenUsage, RatingInstant)` evaluation (`[INV-PRICING-04]`). DeepSeek
  V4.1 Flash and Pro rate cards reflect official 50% off-peak pricing across Beijing
  off-peak hours and Chinese statutory holidays.
- **On-Demand Modal Pricing Disclosure**: Both the flat model details modal
  (`/models` -> `i`) and connection details modal (`/connections` -> `Enter` or
  `@connection`) now feature structured rate cards and off-peak schedules
  co-located with account balance, rejecting bottom-bar clutter.
- **DeepSeek Canonical Model Identity ([ADR-0083](docs/adr/0083-deepseek-model-identity-reasoning-toggle-and-responses-dialect-purity.md))**:
  `nuo-provider-deepseek` now seeds exactly the ids `api.deepseek.com` serves —
  `deepseek-flash` (DeepSeek-V4.1-Flash-1017, multimodal, 1M context) and
  `deepseek-v4-pro`. The retired names `deepseek-v4-flash` and
  `deepseek-v4-flash-vision-exp` stay registered (never seeded) with the serving
  model's capabilities; `deepseek-v4.1-flash` was a Novita/OpenRouter *relay* id,
  never a platform id, and is no longer registered. Plan-included `-free` models
  resolve to zero-cost cards.
- **DeepSeek Reasoning Toggle and Alias Tiers**: `effort_ladders::DEEPSEEK_NATIVE`
  declares the platform's full accepted vocabulary, so `none` (thinking off) is
  reachable and is no longer clamped up to `low`, and `medium`/`xhigh` no longer
  clamp down to `low`. A live `/models` `effort.supported_levels` advertisement is
  expanded to the same set, so a catalog sync cannot change the menu.
- **DeepSeek Responses Dialect Purity**: the Responses builder emits
  `reasoning.summary` / `include: ["reasoning.encrypted_content"]` only where the
  dialect declares them (never for DeepSeek); `response.incomplete` and
  `response.failed` are handled as terminal events (truncated turns keep their
  output, replay artifact and usage); Chat Completions replays an assistant
  turn's `reasoning_content` on the DeepSeek dialect, where the vendor requires it.
- **Single Layer-2 Catalog Crate (`nuo-model-routing`) ([ADR-0082](docs/adr/0082-single-catalog-pipeline-definition-in-a-dedicated-layer2-crate.md))**:
  the catalog pipeline (`derive` / `picker` / `sync` plus its test suite) left the
  duplicated `nuo-harness` and `nuo-server` module trees and now lives in exactly
  one Layer-2 crate that both consumers import directly — no re-export shim and no
  local `catalog` module (`[INV-CATALOG-07]`). The composition-root edge
  (`nuo-model-routing` -> `nuo-server`) is a declared test-only dev-dependency, so the
  shipped build graph stays acyclic and `nuo-model-routing` links no `providers/*` crate
  and no presentation crate.
- **Unidirectional Catalog Pipeline ([ADR-0081](docs/adr/0081-unidirectional-catalog-pipeline-structural-normalization-and-relay-noise-hygiene.md))**:
  ingestion is now three strictly decoupled stages — Source -> Normalization ->
  Overwrite (`[INV-CATALOG-04..06]`). Display names are lifted structurally
  (`deepseek-v4.1-flash` -> `DeepSeek V4.1 Flash`) by tokenization, hyphen-to-space
  folding and a brand lexicon instead of a per-model dictionary, and relay
  ephemera (`*-free`, `*-contributor`, `*-preview`) is filtered from primary
  selection surfaces while explicit user overrides still win.
- **Ignore-Aware Workspace Walker (`nuo-tool-fs`)**: `search` now builds a
  ripgrep-style walker that honors `.gitignore` / `.ignore` / global gitignore and
  prunes VCS metadata, dependency trees and build output (`.git`, `node_modules`,
  `target`, caches), so a workspace sweep no longer wades through vendored and
  generated trees.

### Changed

- **DeepSeek Effort Ladder Correction**: the OpenCode Go/Zen DeepSeek rows now
  carry the platform's accepted reasoning vocabulary (shared ids must agree
  across provider tables), and the retired Flash generation is declared
  multimodal there too, matching the model that serves it upstream.
- **Baseline Fidelity Proof Amendments**: capability rows deliberately changed
  after the registry migration are listed explicitly in
  `POST_MIGRATION_AMENDMENTS` instead of being folded into the historical
  pre-migration snapshot.
- **Dispatch-Anchored Request Rating (`[INV-PRICING-05]`)**: `BeginRequestParams`
  and `RequestUsageRecord` carry the provider dispatch epoch timestamp (`started_at_ms`)
  as the definitive temporal anchor for both durable ledger persistence and cost rating.
- **Session Pre-flight Spend Accumulation**: The local spend circuit breaker reads
  monotonically accumulated turn spend rather than re-evaluating historical tokens
  against current time-varying rates.
- **Reference OpenAPI Fixtures Relocated**: the antigravity and commandcode wire
  captures moved under `docs/reference/openapi/`
  (`commandcode-api.yml` -> `commandcode-plan.yml`), the DeepSeek transcript was
  added as `openapi/deepseek.yml`, and every in-tree reference was retargeted.

## [0.0.41] - 2026-10-19

### Added

- **RAII Test Path Sandbox (`paths::TestDirsGuard`)**: a single guard that holds
  the process-wide override lock and restores the default roots on drop,
  including while unwinding. Every test sandbox now uses it.

### Changed

- **Netune Sourced by Git Tag**: `netune` / `netune-trace` now resolve from
  `https://github.com/ming2k/netune.git` tag `v0.0.1` instead of crates.io, whose
  `0.1.x` line is yanked and unmaintained. All crates declare them once through
  `[workspace.dependencies]`. No API change.
- **Fallible Provider Construction**: `build_provider_for_channel` and
  `build_credential_source` return `Option` instead of panicking when the
  composition root has not registered a factory; callers surface the error at
  their own boundary instead of aborting the task.
- **Isolated Test Roots**: test builds resolve an isolated per-process temporary
  root instead of the developer's real XDG directories. An explicit `NUO_HOME`
  (and a production `set_default`) still wins, so spawned servers and end-to-end
  harnesses keep observing their sandbox.

### Fixed

- **Connection Store No Longer Clobbered by Tests**: the spend-circuit-breaker
  fixture rewrote the developer's real `$XDG_STATE_HOME/nuo/connections.toml`;
  the isolated test root makes that whole class of mistake inert.
- **Per-Crate Builds Without Netune**: `WireClient::new` now exists for every
  feature combination, so `cargo test -p nuo-persistence` and similar builds no
  longer fail to compile.

## [0.0.40] - 2026-10-19

### Changed

- **Process-Shared Netune Connection Pool & Request Prewarm (ADR-0005)**:
  - Converged every netune adapter — the provider egress, the `nuo-model-codec` wire client, and the control-plane `Http` handle — onto one process-wide connection pool via `nuo-provider-transport::network::shared_client`. A warm socket is now warm for the whole process instead of being fragmented across per-instance `Pool::default()` caches.
  - Added `TransportClient::prewarm` and raced it against auth resolution in the Anthropic, Google Antigravity, and OpenAI providers, collapsing DNS/TCP/TLS setup into a pool hit by dispatch time; prewarm failures are advisory and logged, never propagated.
  - `NuoNetEgress` and `WireClient` expose `from_shared_client` for callers that own the client configuration; `Http` handles are now cheap clones over the single pool.

### Fixed

- **Byte-Exact SSE Reassembly Across Chunk Boundaries**: `SseDecoder` now buffers raw bytes and decodes only at `\n` line boundaries, reassembling multi-byte UTF-8 sequences (CJK, emoji) split across network chunks. Eliminates the per-chunk lossy-decode `U+FFFD` corruption in streamed non-ASCII deltas, with regression coverage for split UTF-8 and split CRLF frames.
- **Panic-Free Egress Degradation**: `owned_egress` now degrades a failed shared-client initialization to a logged plaintext connector instead of panicking, so the send path reports the genuine error at dispatch.

## [0.0.39] - 2026-10-18

### Added

- **Unified Remote Transport Topology, Secure Endpoint Resolution & Interactive Remote Attach (ADR-0078)**:
  - Introduced the explicit `ClientTarget` abstraction in `nuo-client`, routing every attach flow through one stream-generic handshake with explicit project scoping — whether the target is a locally discovered/spawned server or an explicitly addressed remote server.
  - Hardened remote endpoint resolution in `nuo-provider-transport` and enabled `rustls-tls-native-roots` certificate verification for websocket transport.
  - `nuo server start` is now detached by default, with `--fg` as the sole explicit foreground declaration.

- **OpenCode Provider Channel Bifurcation & Legacy Container Crate Retirement (ADR-0079)**:
  - Bifurcated `nuo-provider-opencode` into dedicated leaf provider channel crates: `nuo-provider-opencode-plan` (OpenCode Plan subscription surface) and `nuo-provider-opencode-zen` (OpenCode Zen relay surface).
  - Enforced `[INV-PROV-06]` Canonical Provider Spec Export and `[INV-PROV-07]` Channel Boundary Segregation, restoring symmetrical `MODEL_PROVIDER_SPEC` registration at the composition root (`nuo-server`).
  - Completely retired and removed the legacy `nuo-provider-opencode` container crate from the workspace.

### Changed

- **Workspace Namespace Pure Surface Topology & Categorized Palette (ADR-0077)**:
  - Pruned legacy strokes from the `C-x …` workspace namespace: the `Quit` scene verb and its `C-x C-c` / `C-x k` spellings are excised, leaving `Leave` bound exclusively to `C-x w`.
  - Categorized command palette entries (`CommandCategory`) with `@` scoping to Navigation / Settings and `>` scoping to Actions / Commands.
- **`nuox` → `nuo` Surface Consolidation**: renamed the terminal application surface to `nuo` across CLI help, shell completions, and client documentation.

## [0.0.38] - 2026-10-18

### Added

- **Dynamic Composer Height Scroll Reflow & Sticky Viewport Underflow Protection**:
  - Unified composer height calculation across the event loop and transcript renderer via `calculate_composer_height`, eliminating geometry drift during multiline editing.
  - Interactive transcript view now adjusts dynamically in real time when multiline input expands or shrinks the composer box, maintaining proper viewport scroll anchors and preventing content jumping.
  - Added sticky collapse underflow guard: collapses transcript scroll to top when total content fits within the viewport.
  - Sanitized connection quota headers in `/connections`: suppressed redundant provider/quota plan names (e.g. `Antigravity Quota`, `google-antigravity`) to keep badge rows clean and uncluttered.
  - Cleaned Google Antigravity quota parser to emit `None` for plan names when upstream responses echo generic service titles rather than actual tier names.

## [0.0.37] - 2026-11-17

### Added

- **Two-Tier Model Detail Inspector and Actionable Tuning View**:
  Integrated model capability inspection and live behavioral tuning directly into the `/models` dialog surface (`ModelsDialog.info_detail`).
  - Added dedicated Model Detail sub-view accessed via <kbd>i</kbd> (and <kbd>Enter</kbd> on isolated unavailable search results), presenting full un-truncated provider refusal reasons, capabilities, context token limits, and multimodal support.
  - Interactive live tuning knobs directly on the inspector card: <kbd>←</kbd> / <kbd>→</kbd> steps reasoning effort ladders, <kbd>Space</kbd> toggles extended thinking, <kbd>Enter</kbd> saves and activates immediately, and <kbd>Esc</kbd> saves and returns to list view.
  - Sanitized `/models` list row status tokens: replaced verbose multi-clause upstream error prose with clean, compact status badges (`locked`), preventing column collisions and ugly ellipsis truncation.
  - Retired the legacy 50-row plaintext models accordion in `/connections` (`ConnectionDetail`) in favor of a 2-line gateway summary and direct <kbd>m</kbd> shortcut to browse models in `/models` pre-filtered.

## [0.0.36] - 2026-11-17

### Added

- **Canonical Unselectable List Item Topology, Inert Skip Navigation, and Gestalt Spacing Firewall (ADR-0076)**:
  Unified disabled and locked list item interactions across dialog surfaces and option pickers.
  - Ratified `[INV-TUI-INERT-01]` Inert Disabled Item Navigation: selection cursors automatically skip unusable items during arrow navigation and wrap-around, and unusable items are strictly inert to mouse clicks and activation inputs.
  - Ratified `[INV-TUI-INERT-02]` Gestalt Spacing Firewall & Text-Join Hygiene: `ListRow::finish` enforces an unconditional minimum separation (`GROUP_GAP`) before trailing badges, eliminating string collisions on narrow viewports. Status reasons strictly follow canonical em-dash grammar (`locked — {reason}`).
  - Subdued visual presentation: unusable rows render uniformly in `theme.dim()` without bold modifiers.

## [0.0.35] - 2026-10-18

### Added

- **Orthogonal Workspace Container Topology and Intra-Tab Scene Discipline (ADR-0075)**:
  Decoupled horizontal workspace containers (Row 1 TabBar: Thread, Dashboard, Settings) from
  vertical intra-tab drill-in depth (Row 3 SceneBar: Thread, Subagent).
  - Enforced `[INV-TAB-10]` Workspace Container Purity: opening Dashboard or Settings strictly
    allocates or focuses its dedicated sovereign Tab container rather than polluting active thread history.
  - Enforced `[INV-SCENE-02]` Container-Scoped Scene Discipline: `ClientTab::push_scene` mechanically
    rejects cross-container scene injections.
  - Ratified `[INV-COMP-01]` Component Nesting Boundary: code diffs and tool execution outputs remain
    encapsulated as components within the active scene canvas, eliminating scene inflation.
  - Regression tests: `surfaces::tests::test_inv_tab_10_and_inv_scene_02_discipline`.

### Fixed

- **Trust gate confirm loop (workspace trust could never persist)**: a
  wedged SQLite WAL state in the daemon — the on-disk `nuo.db-wal`/`-shm`
  pair removed while the daemon was live — made every fresh read-only open
  fail with `disk I/O error`, so workspace-security reads failed closed and
  the `[file asset trust]` pre-attach gate re-presented itself on every
  Enter with no visible cause. Two-sided hardening:
  - *Persistence (reader-wedge self-heal)*: the supervisor gained a
    typed `RebuildEngine` verb with a `RetireEngine` handshake — the live
    engine is drained with an explicit `wal_checkpoint(FULL)` *while still
    fully functional* (an unlinked WAL's frames are recovered
    deterministically, since the fd-backed read and the main-database write
    are both valid inodes), the engine is then closed cleanly, and only
    after that does the fresh generation open and recreate the sidecar
    pair. `PersistenceHandle::reader()` counts consecutive construction
    failures and requests exactly one rebuild per wedge episode at the
    3-failure threshold (CAS latch, cleared by the next successful open);
    non-owner handles never request a rebuild.
  - *TUI (attestation outcome)*: a failed trust-grant round-trip is
    now rendered on the gate itself (the server's `trust_changed` notice
    text), clearing the submitting spinner so the user can retry with full
    knowledge of the cause instead of looping a silent dialog; trust
    notices with no gate mounted keep their normal transcript/toast flow.
  - Regression tests: `supervision::reader_wedge_heals_through_engine_rebuild`
    (wedge → threshold → rebuild → recovery → durability) and
    `tests::pre_attach_gate::*`. Blameless record:
    `docs/dev/postmortems/2026-10-18-trust-gate-loop-persistence-reader-wedge.md`.

## [0.0.34] - 2026-10-18

### Fixed

- **Release-build regression in `QuestionModel::update_mut`**: the in-place
  update helper was gated behind `#[cfg(debug_assertions)]` while its sole
  production caller (`declarative/ask_user.rs`) invokes it unconditionally —
  release builds (e.g. `wright upgrade`) failed with E0599. The erroneous gate
  is removed; the method is now unconditionally available.

## [0.0.33] - 2026-10-17

### Fixed

- **Tab-Aware `/new` Workspace Projection (ADR-0039, ADR-0058)**: Aligned `/new`
  harness command and its canonical `/session new` invocation with the sovereign
  `ClientTab` workspace topology. When invoked in an active thread with dialogue
  history, `/new` preserves the existing tab and transcript intact, opening and
  focusing a fresh sovereign `ClientTab::Thread` (with optional initial prompt
  execution if arguments are provided), eliminating in-place transcript wipes.
  Invoking `/new` in an already-empty thread resets the session in place,
  preventing tab pollution.
- **Antigravity `claude-{opus,sonnet}-5-5` 404** (`Requested entity was not
  found`): the bare 5-5 ids are catalog-side fold targets, not registered
  PredictionService entities. Reverse-engineering the shipped `agy` 1.4.0
  binary and the paid-pro `fetchAvailableModels` snapshot confirmed the wire
  registers only the per-level entities
  `claude-{opus,sonnet}-5-5-{low,medium,high,max}` — the same
  entity-suffix-is-effort pattern as `gemini-4-argon`. Channel effort and bare
  base ids now route onto them through the typed evidence-based
  `WireEntityResolution` mechanism ([ADR-0074](docs/adr/0074-observed-wire-entity-resolution-and-evidence-driven-per-level-model-routing.md)), with the
  parser→persistence→request-builder evidence belt; both 5-5 flagships were
  added to the provider's baseline surface and offline model seed.

## [0.0.32] - 2026-10-17

### Added

- **OpenCode 2026-10 Promotional Free Models**:
  - Ingested `deepseek-v4.1-flash-free` and `glm-5.3-flash-free` into `nuo-provider-opencode` baselines (`plan.rs`, `zen.rs`, `console.rs`) and model seeds (`OPENCODE_GO_MODELS`, `OPENCODE_ZEN_MODELS`, `OPENCODE_CONSOLE_MODELS`).
  - Marked models with `EPHEMERAL: OpenCode Promotional Free Tier` lifecycle tags, restricting context window to 200K (vs 1M paid) and max output to 32K.
  - Expanded OpenCode Go and Zen baselines with latest flagship models (`glm-5.3`, `glm-5.3-flash`, `qwen3.8-max`, `qwen3.8-flash`, `claude-haiku-5-5`, `gemini-4-argon-contributor`, `kimi-k3`, `mimo-v2.6-flash`, `mimo-v2.6-pro`, `grok-4.7`).
- **OpenCode Multi-Protocol Routing**:
  - Configured protocol roots for OpenCode Go and Zen surfaces: routed `AnthropicMessages` to `inference/go/anthropic/v1` and `GoogleGemini` to `inference/go/google/v1beta`.

### Changed

- **Abolished OpenCode OAuth2 Device Flow & Console Subscription**:
  - Removed obsolete `device.rs` and `oauth.rs` modules, along with `nuo-oauth` and `netune` dependencies from `nuo-provider-opencode`.
  - Re-aligned the general `opencode` provider to standard API key and public keyless access over `https://opencode.ai/zen/v1` catalog.
  - Upgraded OpenCode client profile emulation to `opencode/2.0.32`.
- **Cognitive Memory Role Scoping**:
  - Dialogue memory recording is now strictly guarded by presence of `recall_memory` tool (e.g. `philosophist`), permanently excluding `developer` and `ops` roles from recording conversational transcripts.
- **TUI Surface Navigation**:
  - Refined scene and tab transitions for Dashboard, Settings, and Thread views, including mouse click and tab switching.

## [0.0.31] - 2026-11-09

### Added

- **Unified CAS & VFS In-Process Projection Architecture (ADR-0070)**:
  - Established rootless sovereign VFS addressing under `/tmp/nuo/vfs/{sha256}.{ext}`, operating with zero root requirements across workspace-bound (`developer`) and workspace-free (`ops`, `philosophist`) roles.
  - Implemented in-process virtual path resolution in `read_text` and `read_image`, resolving offstream context directly from memory/CAS with 0 disk I/O and zero workspace git pollution.
  - Abolished the legacy `recall_context` meta-tool, unifying all context inspection under standard POSIX tools (`read_text`, `execute_command (grep)`, `read_image`).
  - Added deterministic physical metrics (`lines` + `KB` for multi-line streams; `characters` + `KB` with `cut/jq` guidance for giant single-line blobs), completely replacing volatile local token estimations.

### Changed

- **TUI `execute_command` Presentation Modernization**:
  - Implemented three-tier flush stacking layout (Part 1: Terminal canvas, Part 2: Process exit status, Part 3: Harness governance) with zero gap intervals, differentiated purely by layered surface background colors (`code_surface`, `match_title_surface`, `harness_bg`).
  - Transformed output folding into a 3-row compact negative space gap (`blank` + `  N lines omitted (KB)` + `blank`), eliminating all intrusive glyph symbols and dashed lines.
  - Eliminated decorative middle dots (`·`) from step headers, standardizing on clean typography: `Run cargo (running)`, `Run cargo (120ms)`, `Run cargo (failed 0ms)`.
  - Replaced aggressive yellow-bold markers with an unaggressive, distinct metadata status footer explaining canonical POSIX exit codes (`exit 1 (general error)`, `exit 127 (command not found)`, `exit 137 (killed / SIGKILL)`).

## [0.0.30] - 2026-10-17

### Fixed

- **Thread Picker Tab Overwrite & Ghost Thread Elimination (`/threads`)**:
  - Empty placeholder threads are now overwritten in-place when selecting an existing thread from `/threads` (or clicking via mouse in `ThreadsDialog`), preventing phantom tab proliferation.
  - Automatically emits `AgentRequest::DeleteSession` for abandoned empty threads so they are discarded without persisting to SQLite.
  - Aligned `CreateNewSession` ('N' in `/threads` modal): resets in-place when current thread is empty; arms `switch_to_new` to create a fresh thread in a new tab when current thread has active conversation, preventing in-place transcript wipes.
- **TUI Lifecycle Elevation & Zero-Flicker Tab Switching**:
  - Elevated `nuotc::terminal::Terminal` instance and `EnterAlternateScreen` lifecycle to outer loop in `run_attached`.
  - Switching thread tabs now preserves raw mode and Alternate Screen continuously without dropping back to the host shell, eliminating physical screen flash.
  - Upgraded terminal substrate `nuotc` to `0.0.3`: decoupled DEC Mode 2026 synchronized updates from color depth, introduced uninitialized sentinels for atomic full-screen diffing, and added `StyledClear` to eliminate background color inversion flicker.

### Fixed

- **Google Antigravity 404 Entity Resolution & PredictionService Wire Alignment**:
  - Mapped `gemini-3.8-flash` directly to upstream CloudCode's verified PredictionService entity `gemini-3.8-flash-tiered`, eliminating HTTP 404 `Requested entity was not found` errors.
  - Decoupled reasoning effort from model naming; effort is conveyed orthogonally via Google-native `thinkingConfig` (`thinkingLevel` / `thinkingBudget`).
  - Aligned Claude and GPT-OSS wire entities to `claude-opus-4-6-thinking` and `gpt-oss-120b-medium`.
  - Ingested upstream `tieredModelIds` (`flash`, `pro`, `flashLite`) in `parse_antigravity_catalog` to ensure primary agent flagship models are prioritized in dynamic catalog discovery without omission.
  - Modernized baseline catalog definitions and purged legacy hallucinated models.

## [0.0.28] - 2026-11-06

### Fixed

- **Google Antigravity End-to-End Inference Wire Mapping & Project Routing**:
  - Dynamically mapped canonical `gemini-3.8-flash` with orthogonal reasoning effort depth to concrete wire variants (`gemini-3.8-flash-minimal/low/medium/high`) preventing upstream 404/400 errors.
  - Standardized companion project fallback to `aicode-consumers` across inference execution (`prepare_request_for_auth`) and quota queries (`fetch_usage_with_project`, `retrieve_antigravity_quota_summary`), preventing HTTP 429 `RESOURCE_EXHAUSTED` faults.
  - Preserved curated priority ordering (`[INV-CATALOG-01]`) for `CatalogShape::GoogleCloudCode` in `fetch_remote_catalog` to guarantee top-tier frontier models (`gemini-4-argon`, `gemini-3.8-flash`) lead model selection.
  - Lifted subscription-disabled variants (e.g. `gemini-4-argon-disabled`) into canonical representations with `Availability::locked`.

## [0.0.27] - 2026-11-06

### Added

- **Canonical Model Catalog Ingestion, Semantic Lifting, and Orthogonal Capability Normalization (ADR-0068)**:
  - Curated Agent Surface Primacy (`[INV-CATALOG-01]`): Prioritized upstream curated agent model sets (`agentModelSorts`) while systematically isolating dedicated sub-task lane models (`commandModelIds`, `commitMessageModelIds`, etc.).
  - Orthogonal Capability Lifting (`[INV-CATALOG-02]`): Folded parameter-suffixed wire variants (`-high`, `-medium`, `-low`, `-minimal`, `-max`, `-tiered`) into canonical model identities and lifted implied parameters into first-class `effort_levels`.
  - Abolition of Legacy Blacklists (`[INV-CATALOG-03]`): Eliminated brittle, hardcoded version string heuristics (`starts_with("gemini-3.6-flash")`) in favor of generic, structural filtering.
  - Provider Dialect Encapsulation (`[INV-CATALOG-04]`): Encapsulated Antigravity live catalog parsing in `nuo-provider-google-antigravity::catalog`, purifying `nuo-provider-catalog` as a shape-keyed dispatch engine.
  - Antigravity 1.3.6 Modernization: Added native support for flagship `claude-sonnet-5-5` and `claude-opus-5-5` on Google Antigravity with full `[low, medium, high, max]` effort depth and transparent wire envelope mapping.

## [0.0.26] - 2026-11-06

### Added

- **Multi-Factor Pricing Specification, Dual-Mode Connection Budget, and Spend Circuit Breaker (ADR-0065)**:
  - Multi-factor model pricing specification capturing prompt token tiers (≤128K, >128K), completion tokens, and cache read/creation costs.
  - Dual-mode connection budget enforcement across token counts and currency spend limits with spend circuit breaker halting execution upon budget exhaustion.
  - Granular token classification and cost accounting recorded across connection usage events.
- **Canonical Protocol Nomenclature and Codec Purity (ADR-0066)**:
  - Renamed `crates/nuo-wire` to `crates/nuo-protocol` to reflect canonical IPC nomenclature across client-server boundaries.
  - Decoupled internal East-West IPC structures from external North-South LLM streaming codecs.

### Changed

- **DocGov Decoupling, Invariant Realism, and Documentation Topology Modernization (ADR-0067)**:
  - Decoupled external docgov tooling, retired `.docgov.yml`, and flattened governance structures to `docs/dev/standards/` and `docs/dev/testing.md`.
  - Degazetted pseudo-invariant tagging across presentation components in favor of typed models, Rust compiler invariants, and deterministic tests.
  - Swept legacy citations and resolved references to canonical ADRs.
- **Google Antigravity Provider Alignment**:
  - Synchronized Antigravity User-Agent profile to `agy/cli/1.3.6` (`cl=999748552`).
  - Purged obsolete legacy models and retired synthetic `-tiered` duplicate; cleanly standardized canonical model set to `gemini-4-argon` and `gemini-3.8-flash` with orthogonal reasoning effort depth.

## [0.0.25] - 2026-11-04

### Fixed

- **Tool Execution Slot State Machine and Viewport Argument Isolation**:
  - Eliminated legacy `("raw", ...)` fallback in `parse_arguments_kv` that leaked unclosed streaming JSON arguments into expanded tool steps.
  - Hardened in-flight component state machine preventing incomplete arguments from triggering execution-phase diff projections during the `Ingesting` phase.
  - Enforced atomic JSON validation and Canonical formatting on lowered tool calls, converting truncated/aborted streams into explicit `[Aborted tool ...]` dialogue facts and preventing unparsed syntax debris from leaking into session history.

## [0.0.24] - 2026-11-04

### Added

- **Orthogonal Agent Tool Surface, Meta-Tool Pruning, and Mutation Topology (ADR-0064)**:
  - Pruned meta-tools and stepwise exploration tools (`ask_user`, `todo`, `list_dir`) from developer role capability sets to eliminate turn inflation and stepwise browsing loops.
  - Hardened `write_file` tool parameters and descriptions requiring complete file content and strictly forbidding placeholder truncation comments.
  - Reinforced `edit_text` as the exclusive primitive for surgical source code modifications.
  - Shifted directory inspection guidance exclusively to pattern-based `find_files` and content-based `search_text`.
- **Consolidated Activity Strip, Scene History Navigation, and Diátaxis Documentation Suite**:
  - Integrated header activity strip providing unified real-time feedback for active tool runs, subagent delegations, and model states.
  - Scene history navigation support in interactive terminal sessions.
  - Complete Diátaxis documentation suite restructuring across tutorials, how-to guides, reference specifications, and architectural explanations.
- **Polymorphic Scenebar Projection and Bifurcated Shell Tool Presentation (ADR-0062, ADR-0063)**:
  - Polymorphic scenebar projection dynamically adapting to session context, multi-thread execution, and telemetry feeds.
  - Bifurcated shell tool execution model cleanly separating interactive foreground actions from background streaming processes.

## [0.0.23] - 2026-10-30

### Added

- **Gemini 4 Argon and Gemini 3.1 Flash Lite Model Support**:
  - Registered `gemini-4-argon` and `gemini-3.1-flash-lite` across model codec, provider specs, and catalog discovery.
  - Wire protocol alignment for Google Gemini API handling `thought: true` boolean flags in response parts.
  - Active running thread visual indicator (`[RUNNING]`) rendered in the session picker overlay.
  - Sovereign thread projection and client tab attach when selecting sessions from the session modal.
- **Pure Thread Topology, Headless Unified Entry, and Persistence Modularization (ADR-0061)**:
  - Headless one-shot execution via top-level prompt and `--headless` flags, retiring legacy `run`.
  - Consolidated thread management under pure `nuo thread` CLI topology and retired vestigial subcommands.
  - Modularized `DatabaseEngine` in `nuo-persistence` into clean domain-specific modules.
- **Canonical Thread Persistence Schema and Spatial Header Topology (ADR-0059, ADR-0060)**:
  - Canonical thread persistence schema and zero-legacy clean break (`[INV-PERSIST-01]`, `[INV-PERSIST-02]`).
  - Three-tier spatial header topology, governance band, and clean tab stack (`[INV-HEADER-01]`).

### Added

- **Granular Causal Session Forking and Sovereign Tab Projection (ADR-0058).**
  - **Granular Temporal Addressing (`[INV-FORK-03]`)**: Extended `/fork` command with granular temporal targeting (`/fork <round>` or `/fork <round>.<turn>`) to branch at arbitrary historical decision points.
  - **Sovereign ClientTab Projection (`[INV-FORK-04]`)**: Mounts forked child threads as sovereign `ClientTab::Thread` viewports on Row 1, allowing concurrent multi-branch exploration with `Alt+1..9` tab switching while preserving the parent session intact.

### Changed

- **Retirement of the `/btw` Aside Subsystem (`[INV-DEPR-01]`, ADR-0058).**
  - Retired the legacy `/btw` command, aside modal overlays, and dedicated aside wire routing, subsuming isolated exploration under first-class causal session forks.
  - Non-destructively redirect legacy `/btw` invocations to `/fork` guidance.

## [0.0.21] - 2026-10-28

### Added

- **Tool Output Claim-Check Mechanism and Context Stub Topology (ADR-0057).**
  - **Zero Context Blowup Guarantee (`[INV-CLAIM-01]`)**: Universal Claim-Check gate offloading oversized tool executions to CAS BlobStore while projecting bounded Context Stubs with head/tail anchors into model context.
  - **In-Flight StreamGuard Defense**: Real-time online stream bounds (200 lines / 16 KB) halting runaway or continuous streaming processes early to prevent context and memory flooding.
  - **Non-UTF-8 Binary-Safe Pipe Ingestion**: Lossless byte-level stream ingestion preventing premature aborts on raw profiling or debugging dumps.
  - **Clean Process Harvesting**: Guaranteed process reaping (`wait` following `kill`) preventing zombie process leaks.


### Changed

- **Terminal configuration canonicalization and disclosure pruning (ADR-0031, ADR-0054).**
  - Canonicalize presentation preferences to `$XDG_CONFIG_HOME/nuo/terminal.toml` and eliminate legacy `tui.toml` shims.
  - Prune redundant tool expansion overrides when matching component defaults, and skip empty `[default_expanded]` tables in TOML serialization.
  - Hermetically sandbox presentation persistence tests with `PathsOverride` to prevent host environment pollution.

## [0.0.19] - 2026-10-27

### Changed

- Maintenance release and workspace dependency synchronization.

## [0.0.18] - 2026-10-27

### Added

- **Capability-first orthogonal terminal composition and autonomous archetype projection (ADR-0053).**
  - **Orthogonal Capability Honesty (`[INV-TERM-01]`)**: Replaces brittle emulator brand heuristics with standards-based orthogonal capability dimensions (color depth, sync updates, mouse protocols, charset encoding).
  - **Two-Phase Archetype Projection (`[INV-TERM-02]`)**: Maps detected capabilities into autonomous elevation archetypes (`RichTrueColor`, `ANSI256`, `ANSI16`, `Monochrome`) and unifies surface elevation containers across presentation views.
  - **Autonomous Zero-Config Adaptation (`[INV-TERM-03]`)**: Automatically tunes visual presentation and theme contrast according to the terminal capability ceiling without manual user configuration.
  - **Spatial Cost Accounting (`[INV-TERM-04]`)**: Accounts for explicit spatial margins and border constraints in responsive layout breakpoints for structured framing on degraded terminal profiles.

## [0.0.17] - 2026-10-24

### Added

- **Unified instruction pipeline, pure role topology, and end-to-end cache fidelity (ADR-0052).**
  - **Deterministic Pipeline Structure (`[INV-PROMPT-01]`)**: Implements strict 5-tier instruction bundling (Global Rules -> Runtime Baseline -> Profile Persona -> Project Directives -> Dynamic Directives) with semantic dependency-directed topological ordering and memoization.
  - **Zero Frame Mutation (`[INV-PROMPT-02]`)**: Directs all harness instruction layers into top-level system frames with zero conversational history mutation or synthetic turn injection.
  - **Role Topology Purity (`[INV-PROMPT-03]`)**: Enforces pure `developer`/`system`/`user`/`assistant`/`tool` role fidelity across all provider adapters without mimicked role multiplexing.
  - **Prompt Cache Frontier Preservation (`[INV-PROMPT-04]`)**: Pinpoints and aligns prompt cache breakpoints across Anthropic, Google Antigravity, and OpenAI wire adapters for optimal prefix cache hits.

- **Composer canonical quadrant modality, atomic draft capsule, and in-place recall topology (ADR-0051).**
  - **Canonical Modality Quad-Partition (`[INV-COMP-01]`)**: Establishes four orthogonal, mutually exclusive composer states: `Normal`, `Recall`, `FollowUp`, and `Steer`.
  - **Atomic Draft Capsule (`[INV-COMP-02]`)**: Unifies text buffer, caret position, and staged attachment handles into an atomic snapshot stashed and restored deterministically across modality shifts.
  - **In-Place Recall Topology (`[INV-COMP-03]`)**: Binds history search and ghost preview entirely to the native composer text surface without separate popup input fields.
  - **Zero Mode Ambiguity (`[INV-COMP-04]`)**: Unifies `Enter` / `Esc` semantic dispatch with visual modal indicator badges and distinct tone highlights.

- **Authentic thread title lifecycle, clean scene head, and semantic tab projection (ADR-0050).**
  - **Single Title Source of Truth (`[INV-TITLE-01]`)**: Binds thread titles durably to session identity with automatic cognitive generation on first turn completion and manual lock preservation.
  - **Clean Scene Head (`[INV-HEAD-01]`)**: De-clutters top-level scene headers into distinct identity and scene-status bands, eliminating redundant title and status duplication.
  - **Semantic Tab Projection (`[INV-TAB-01]`)**: Automatically projects authentic session titles and role badges into the top TabBar tabs with graceful middle-truncation.

- **CLI modernization, resource symmetry, and universal state snapshot protocol (ADR-0048, ADR-0049).**
  - **Domain Alignment & Thread Terminology (`[INV-CLI-01]`, `[INV-RES-01]`)**: Modernizes CLI verbs (`nuo thread`, `nuo start`, `nuo stop`) with symmetric subcommands and deprecates legacy commands with actionable hints.
  - **Universal State Snapshot Protocol (`[INV-SNAP-01]`)**: Standardizes JSON/tabular diagnostic outputs across client and server with real-time daemon status monitoring.
  - **Client-Driven Lifecycle & Zero-TCP IPC (`[INV-IPC-01]`)**: Robust local socket communication with instant client-driven daemon lifecycle handoff.

## [0.0.16] - 2026-10-23

### Added

- **Autonomous tool execution slot, fault-tolerant streaming projection, and bifurcated lifecycle architecture (ADR-0046).**
  - **In-Flight Phase Bifurcation (`[INV-TOOL-LIFE-01]`)**: Deconstructs monolithic tool running states into explicit first-class `Ingesting` (model generating parameters) and `Executing` (local host/sandbox execution) stages with dedicated visual channels and theme accent coloring.
  - **Fault-Tolerant Streaming Projection (`[INV-SLOT-02]`)**: Introduces a resilient streaming JSON parser extracting closed parameter fields (`path`, `command`, `query`) while upstream JSON syntax streams, eliminating generic `Edit text` placeholders in favor of instant semantic file targeting (`Edit src/auth.rs`).
  - **Pre-Commit In-Flight Diff Preview (`[INV-SLOT-05]`)**: Automatically projects syntax-highlighted diff previews into expanded tool steps upon argument availability before disk write operations commit.
  - **Streaming Arguments Wire Delivery**: Upgrades wire protocol and harness event channels so `ToolInputProgress` delivers partial argument payloads for real-time frontend projection.

## [0.0.15] - 2026-10-22

### Added

- **Dynamic port sharing palette, orthogonal control plane, and server lifecycle handoff (ADR-0045).**
  - **Intent-Driven Server Handoff (`[INV-LIFECYCLE-08]`)**: Interactive sessions launched with explicit network port declarations (`nuo --port <port>`) decouple server lifecycles from client detachment, printing actionable handoff guidance upon TUI exit while keeping server tasks running.
  - **Port & Remote Sharing Palette (`C-x p`, `[INV-PALETTE-01]`)**: Introduces a dedicated client-level palette modal to hot-enable, hot-disable, or copy connection commands without interrupting ongoing prompts.
  - **Dynamic Endpoint Control Plane**: Extends wire protocol with `OpenTcpListener`, `CloseTcpListener`, and `GetServerEndpoints` verbs with automatic `server.json` synchronization.
  - **Canonical Baseline Port Realignment (`[INV-PORT-01]`)**: Unifies system-wide default TCP port to 9800 across all diagnostic and discovery fallbacks, eliminating historical 9527 drift.
  - **Command Space Purity (`[INV-CMD-02]`)**: Purged `/debug` from conversational slash commands, preserving Thread Command Purity.

## [0.0.14] - 2026-10-21

### Added

- **Composer-native history search, ghost preview, and draft stash topology (ADR-0044).**
  - **Single Input Source of Truth (`[INV-HIST-01]`)**: Establishes Composer as the sole authoritative text input and physical caret owner (`CaretOwner::Composer`) throughout history search, eliminating floating dual-input popups and eye-jumping caret displacement.
  - **Live Ghost Multiline Preview (`[INV-HIST-02]`)**: Dynamically projects selected historical entries into the Composer viewport with full multi-line ghost preview styling, eliminating blind selection of complex prompts.
  - **Atomic Draft Stash & Rollback (`[INV-HIST-03]`)**: Automatically stashes active uncommitted drafts and attachments into `history_draft` upon entering history search, guaranteeing 100% loss-free restoration on `Esc` dismissal.
  - **Zero Dual-Input Chrome (`[INV-HIST-04]`)**: Strips embedded query inputs, fake carets, and prompt noise from the floating history panel, keeping it as a pure candidate drawer.

### Added

- **Thread domain nomenclature unification and compact TabBar affordance (ADR-0043).**
  Standardizes thread entity domain terminology across CLI (`nuo thread`),
  slash commands (`/threads`), and interactive picker surfaces (`ThreadsDialog`)
  while maintaining backward-compatible aliases (`/sessions`, `/resume`).
  Reorganizes the TabBar client menu affordance into a compact "label-first, dim-chord"
  `menu C-x` presentation, and completes the `C-x` Client Global Workspace namespace
  wiring Settings (`C-x ,`), Threads (`C-x s`), and Close Tab (`C-x w`).
- **Client viewport routing ownership, tab-autonomous scene stacks, and domain scene self-projection (ADR-0042).**
  Formalizes Row 1 / Row 2 client shell vs Row 3 / body domain scene ownership.
  Isolates per-tab navigation history with the root `Esc` invariant, and clarifies
  subagent drill-in vs thread fork orthogonality across TUI surfaces.

## [0.0.12] - 2026-10-09

### Added

- **Thread entity taxonomy and server SSOT fan-out (ADR-0038).** Eliminates
  session abstraction ambiguity by strictly separating transport connections, UI
  viewports, and persistent thread business entities. The server is the canonical
  single source of truth for thread state, fanning out updates across attached
  viewports.
- **Client-centric tab workspace and reactive surface sync (ADR-0039).**
  Unified scene and session tab management in the client workspace, with full
  reactive synchronization of surface and dialog states.
- **Cross-domain action matrix and polymorphic TUI architecture (ADR-0040).**
  Introduces domain-scoped action routing, spatial topology, and a redesigned
  three-tier view header cleanly decoupling display layout from input processing.
- **Thread command purity and explicit tab management topology (ADR-0041).**
  Pure thread command boundaries, strict viewport/workspace separation, and
  tab navigation shortcuts (`Alt+W`, `Alt+1..9`).

## [0.0.11] - 2026-10-08

### Added

- **Provider quota aggregation dashboard (ADR-0036, [INV-QUOTA-01..04]).** Nuo
  now separates forward-looking provider *capacity* (`Quota`) from historical
  token *consumption* (`Usage`). New typed wire aggregates
  (`ProviderQuotaSnapshot`, `ConnectionQuotaEntry`) and the
  `QueryProviderQuotas` request/reply pair back three new surfaces: a `/quota`
  TUI dashboard with ambient selectable account rows, and a headless
  `nuo quota [provider] [--refresh]` CLI verb. Quota fetch is type-scoped and
  concurrent across an account pool, reusing pooled connections with a
  memory TTL cache and explicit project-ID propagation.
- **`nuo quota` CLI command.** Fast, headless inspection of provider
  allowances, sliding-window buckets, credit balances, and account pools.
- **Public reference `docs/reference/lifecycle-and-action-semantics.md`.**
- **`edit_text` tool refinements** for terminal-side text editing.

### Changed

- **Session telemetry bifurcated into two surfaces (ADR-0037,
  [INV-STATS-01, INV-TRACE-01, INV-AFFORDANCE-01]).** The former tabbed
  telemetry modal is split into `SessionStats` (`/stats`, `Ctrl+O`) for
  context/token accounting and `SessionTrace` (`/trace`) for the
  round/turn/attempt execution waterfall. Lateral `Left`/`Right` tab chording
  is eradicated; arrow keys now exclusively scroll or select, and `Enter`
  semantics are consistent per surface, with a frictionless cross-surface
  affordance from Stats to Trace.

### Fixed

- **Deterministic pre-bootstrap takeover and lock ordering (ADR-0034
  [INV-LIFECYCLE-07]).** The server runtime now executes conflicting-process
  takeover and acquires the global instance lock (`server.lock`) *before*
  initializing the session registry or any persistence handles. Database
  handles are acquired with bounded-backoff polling and unrecoverable startup
  errors are no longer cached globally, preventing startup race conditions and
  handle poisoning.

## [0.0.10] - 2026-10-07

### Changed

- **Domain-scoped surface architecture completed (ADR-0035).** Every dialog is
  now an encapsulated entity owning its own cursor, scroll, embedded
  `TextInput`, and sub-layer state; the overlay stack owns each open dialog's
  `Box<dyn DialogView>`; dialogs declare a single `DialogScope`, are gated by
  `is_available`, and are evicted only through reverse-LIFO unwinding that runs
  `on_dismiss`. Removed the shared `App` scratchpad fields, the composer-draft
  hijacking, and the blunt `overlay_stack.clear()`.
- **Configuration matrix is the sole runtime source (ADR-0031).** `Config::load`
  reads only `server.toml` / `client.toml` / `agent.toml`; a one-way promotion
  retires a legacy `config.toml` (as does `nuo config migrate`). The schema is
  strict — `deny_unknown_fields`, fail-fast on parse errors — and the legacy
  `[providers]` / `[websearch]` / `daemon` aliases are gone.
- **"Server" replaces "daemon" in the domain vocabulary (ADR-0033).** Canonical
  types (`ServerConfig`, `ServerAction`, `ServerInfo`, …), runtime artifacts
  (`server.json` / `server.sock` / `server.lock`), user-facing strings, and the
  active docs now say "Server".

### Added

- **`nuo server reload` soft reload (ADR-0034 Level 1).** Re-reads the
  configuration matrix and re-syncs MCP servers + skills with zero connection
  drop, completing the three-tier restart architecture.

## [0.0.9] - 2026-10-07

### Added

- **Domain-separated configuration matrix (ADR-0031).** Split monolithic `config.toml` into domain-isolated server, terminal, client, and agent configuration files; added `nuo config migrate`.
- **Credential relocation to state store (ADR-0032).** Relocated authentication credentials and provider keys into the state store beside `auth.toml`, protecting public dotfiles from secret leaks.
- **Canonical Server entity and dual hosting postures (ADR-0033).** Ratified Server as the canonical container entity; separated client-bound posture (pure UDS, zero TCP listeners) from standalone hosted posture (deterministic TCP port 9800 + UDS).
- **Deterministic lifecycle governance (ADR-0034).** Introduced single-flight startup, phased graceful draining, and a tiered restart hierarchy.
- **Encapsulated dialog lifecycle and surface architecture (ADR-0035).** Dialogs refactored into encapsulated entities with context-bound stacks and deterministic LIFO unwinding.
- **MCP presenter and namespaced tool dispatch.** Integrated `McpPresenter` for Model Context Protocol tools (`⚡ server · tool`) and added support for namespaced tool execution resolution.

### Changed

- Renamed crate `providers/nuo-provider-transport` to `nuo-provider-transport`.
- Renamed crate `providers/nuo-provider-google` to `providers/nuo-provider-google-antigravity`.
- Introduced `nuo server <start|stop|restart|status|token>` CLI verbs.

### Changed

- **Client-lifecycle-bound daemon, explicit foreground headless host, and aggressive interface takeover (ADR-0029).**
  Interactive TUI sessions now couple daemon lifecycle directly to connected clients, automatically terminating when the last client disconnects. Foreground execution is enforced by default for headless and service commands (`nuo start`), and endpoint collisions (Unix Domain Socket or TCP port) trigger automatic termination and takeover of conflicting stale instances.
- **`list_dir` steps render as an `ls`-style table (ADR-0030).** The expanded listing no
  longer leads with a count tally, no longer prefixes each row with a type glyph
  (`▸` / `·`), and no longer draws directories in the block's generic `info`
  tone. It now opens with a **`Name` / `Size` column header** and renders each
  entry as **name + aligned size**, colouring the name the way the shell's `ls`
  does — **blue** for a directory, **green** for an executable, **cyan** for a
  symbolic link, and the scheme's normal content tone for a plain file — with a
  directory carrying a trailing `/`. To make the executable/symlink classes
  observable, `list_dir`'s per-row tag became a four-way `[DIR]` / `[EXEC]` /
  `[LINK]` / `[FILE]` class (it previously emitted only `[DIR]` / `[FILE]` and
  so could not distinguish an executable or a link); the renderer colours the
  tool's observed class rather than guessing a type from the name. The `ls`
  hues collapse to the plain content tone under the monochrome (DEC VT100)
  archetype — no colour cue there, the trailing `/` still carries the type — and
  use the terminal's own named slots under ANSI-16. `find_files` keeps its
  count-band + per-directory title-band layout.

## [0.0.7] - 2026-10-06

### Changed

- **Listing blocks (`find_files` / `list_dir`) are now layered, matching the
  search block.** An expanded listing previously dumped every result line — the
  tool's header included — through the path formatter onto one flat surface:
  `Found N matching files:` rendered as a bogus path row, `list_dir`'s `[DIR]` /
  `[FILE]` rows were unknown to the renderer (so *directories*, which carry no
  trailing `/`, were colored as files), and the byte sizes / omission trailer
  were shown raw. A listing now reuses the three-tier contract the search block
  already had (extracted into shared `draw_band_row` / `draw_title_band`
  primitives, so the two blocks stay identical by construction): a brand-tinted
  **count band** parsed from the tool's own header (`Found N files` for a glob
  search, `path · N items` for a directory listing), a per-directory **title
  band** so `find_files` siblings no longer repeat their shared prefix on every
  row, typed `[DIR]` / `[FILE]` rows as a **glyph + name + aligned dim size
  column**, and a dim **omission band** for `... (N additional entries
  omitted)`. Every selectable row's byte range stays anchored in the raw tool
  output.

- **Reasoning milestone summaries no longer inject a leading `the`.** The
  thinking-trace header (`Thinking through …` / `Thought through …`) used to
  prepend an article to every milestone topic unless it already started with a
  determiner, which produced ungrammatical lines for code-like headings
  (`Thinking through the derive(Clone, copy, debug, PartialEq, eq)`). The
  article is now dropped entirely (`Thinking through derive(Clone, copy, debug,
  PartialEq, eq)`); the summary verb supplies the grammatical frame.

### Fixed

- **The transcript reading position is preserved across a terminal resize
  (scroll anchoring).** Scroll was stored as a raw content-line offset, and a
  content line's meaning depends entirely on the wrap width — so after a column
  change the same offset addressed unrelated text and a manually-scrolled
  viewport jumped, drifting further the larger the width delta. The viewport now
  captures the semantic identity of the content at its top (anchored message id
  + row offset) and, on the pass that follows a width change, resolves it back to
  a content-line offset against the new layout before the frame is committed, so
  the same text stays under the viewport top. A steady width never re-anchors
  (so ordinary scrolling is untouched), `follow_bottom` still re-pins to the
  bottom, and the resolve walks the full transcript so an anchor displaced far by
  a large reflow is still found. See
  [ADR-0028](docs/adr/0028-scroll-anchoring-across-terminal-reflow.md).

- **Single-file `search_text` results no longer lose their filename.** Searching
  a *file* (e.g. `path: "nuo-tui/src/event_loop/actions.rs"`) rooted the walker at
  that file, so stripping the search root from each hit produced an empty path
  and the tool emitted a pathless `:2452: pub(super) fn enter_scene(` line —
  wrong for the model's own tool result and, in the TUI, silently degrading the
  expanded step: the count band tallied `0 files` and the per-file title row
  vanished. `search_text`/`find_files` now fall back to the workspace-relative
  path (then the bare filename) when the search root *is* the file, so the real
  path is preserved. The redundant `· N files` segment is also dropped from the
  match count band when a result spans a single file — `Found N matches` alone
  reads cleaner and no longer risks a bogus `0 files`.

## [0.0.6] - 2026-10-06

### Changed

- **Canonical, strongly-typed built-in tool identity (`BuiltinTool`).** The
  native tools are now enumerated once in `nuo_tool::BuiltinTool` (re-exported
  through `nuo-wire`) and tool identity — `Tool::name`, role and subagent
  whitelists, capability admission, and the TUI's verb/expansion tables — keys
  off the enum instead of raw strings. This removes silent misspellings,
  phantom tools, and registration drift across crates. New surface:
  `Tool::builtin`, `Capability::admits`, `ToolScope::admits_builtin` /
  `admits_tool`, `ToolSelection::only_builtin`,
  `SessionRoleManifest::builtin_tools`, and typed `ToolPolicy::allowed_tools`.
- **Tool admission now honours aliases.** A capability is admitted when either
  its canonical name or any registered variant alias matches the scope, so a
  scope that names a compatibility alias still resolves the canonical tool.

### Removed

- **The legacy `run_command`, `bash`, and `read` tool spellings are retired.**
  `execute_command` is the single canonical name; the shell family's old aliases
  no longer resolve, and the trajectory guard, TUI verb/expansion policy,
  session export, and token-pressure heuristics no longer special-case them.

### Fixed

- **Restored source accidentally truncated by the previous commit.** The tails
  of `nuo-tui/src/model/document.rs` (the compaction card, command settlement,
  and all ADR-0026 tool-step methods) and `nuo-tui/src/lib.rs` (the user-logo
  loader and test module) were lost mid-write; the missing code and the
  ADR-0026 announce/collapse methods are restored so the workspace builds and
  the suite runs.

## [0.0.5] - 2026-10-08

### Added

- **Streamed tool-input progress (ADR-0026):** Announce the tool call before its
  arguments finish streaming. Emits `RoundEvent::ToolCallStarted` (name known,
  arguments still streaming) plus count-only `RoundEvent::ToolInputProgress`
  ticks; the full argument object still gates execution, but the UI reflects
  the tool phase and running step immediately.

### Changed

- **`Esc Esc` (interrupt) is now scene-scoped.** Pressing it inside a zoomed
  subagent stops *that subagent* instead of the enclosing primary round — it no
  longer penetrates the scene boundary and cancels the whole outer turn (and
  every sibling subagent). The Subagent scene reads the *viewed child's* own run
  state for the interrupt affordance and arm window, so a finished child under a
  still-running parent no longer advertises an interrupt. The change adds the
  wire verb `AgentRequest::InterruptSubagent { call_id }` (routed by the driver
  into the one child via the shared `SubagentRegistry`; the parent round and its
  siblings are untouched), an `InputAction::InterruptSubagent`, and a
  scene-target dispatch enum shared by the Conversation / Aside / Subagent Esc
  ladders. Adds `[INV-TUI-SCOPE-01..03, INV-WIRE-SCOPE-01]` (ADR-0025).

- **Search-result blocks are now layered instead of a flat run of rows.** An
  expanded `search_text` step draws a top count band (`Found N matches · M
  files`, bold on a brand-tinted surface), a per-file title band carrying the
  path (bold on a raised surface), and the match rows on the code surface with
  the literal query bolded inside each line. The three tiers each sit on their
  own background (`theme::match_count_surface` > `match_title_surface` >
  `code_surface`), so a file heading and the matched text read as distinct from
  the surrounding content rather than blending into it. The count band appears
  only when the tool emitted its `Found N match(es):` header (a structured
  `Matches` payload drops it, so no band is invented); the literal-query
  highlight is skipped when the search ran as a regex. Listings
  (`find_files`/`list_dir`) are unchanged.

- **`ask_user` steps render as a readable question→answer list.** An expanded
  `ask_user` step previously fell through to the generic code renderer, dumping
  the harness's answer JSON (`User answered the question(s). Selected option
  labels:\n[[…]]`) as a line-numbered blob — the questions were unrecoverable and
  the answers unreadable. The step now declares a dedicated `ResultKind::Questions`
  renderer that rejoins the questions (recovered from the call's `arguments`:
  header chip, text, option count, multi-select flag) with the recorded selection
  from the result, drawing each question as `[header]` / `question (N options[,
  multi-select])` with its picks on dim `↳` rows (multi-select continuations
  align under the first label), and a cancelled request as `↳ cancelled — no
  answer` rather than an empty array. The collapsed header is now count-led
  (`Ask N question(s) · <header chips>`) instead of privileging the first
  question. Parsing is defensive: a restored or truncated call degrades to the
  raw result text instead of panicking.

## [0.0.4] - 2026-10-06

### Changed

- **Unified the legacy `muta` / `mutx` on-disk vocabulary into the `nuo`
  namespace.** TUI preferences moved from `$XDG_CONFIG_HOME/mutx/config.toml`
  to `$XDG_CONFIG_HOME/nuo/tui.toml` — a sibling of the daemon's `config.toml`,
  not a field inside it. Themes and the ASCII logo resolve under
  `$XDG_CONFIG_HOME/nuo/`. Runtime environment variables were renamed from
  `MUTA_*` / `NUOX_*` to `NUO_*` (`NUO_HOME`, `NUO_PORT`, `NUO_LOG`,
  `NUO_LOG_RETENTION`, `NUO_BIN`, `NUO_HEADLESS`, …), the daemon log file is
  now `nuo.log`, and user-facing strings plus MCP / OpenRouter identities and
  provider `referrer` / user-agent values no longer carry the old name. The
  pre-rename locations and the one-shot `history.json` legacy import are
  dropped outright — no compatibility shims.
- **Two-row head band: uniform session identity + scene row (ADR-0024):** the
  head band's two rows now have fixed jobs on every scene. Row 1 is always the
  ambient **session identity** (`SESSION` + id tail + `[ROLE]` badge +
  workspace); row 2 is the **scene row**, naming the scene the user stands in in
  plain lowercase (`conversation`, `dashboard`, `settings`, `subagent`,
  `aside`) followed by its context (the chat title, the fleet summary, the
  settings breadcrumb, …). The session's `UNATTENDED` / `UNCONFINED` run-mode
  flags move from the conversation's row 1 to row 2's right edge, beside the
  standing `C-x menu` namespace pair.
- **Command Palette entry is now `C-x p` (ADR-0023):** the palette's sole
  canonical chord is the `Ctrl+X` scene namespace's switcher verb. The former
  `Ctrl-L` binding — and the router special-case that *disabled* it behind other
  modals — are retired, so the palette opens from every context through one
  discoverable entry. `Ctrl-L` is now inert; a user can still remap `palette` in
  `[keybindings]`.
- **Standing `C-x menu` head legend (ADR-0023):** row 2 of every scene's head
  band now always carries the `C-x menu` namespace pair (the scene namespace's
  renamed label), so the palette / switcher entry is visible everywhere. The
  session head's row-1 `Ctrl-l palette` keycap is removed.
- **Borderless floating popups (ADR-0023):** the which-key card, tooltip,
  dropdown, and popover render without edge lines on modern (TrueColor /
  256-color) terminals, separated by an elevated background instead — matching
  the toast's visual language. Hybrid (ANSI-16) and monochrome terminals keep
  their frames.

## [0.0.3] - 2026-10-05

### Added

- **Daemon dev-drift detection by content identity (ADR-0021):** the daemon
  publishes a bounded digest of its own executable image in the discovery
  record, so a client detects a rebuilt (same-version, same-protocol) daemon by
  comparing executable content rather than the Linux-only inode probe.
- **Idle-gated self-heal:** when the running daemon's image differs from the
  installed one and it is provably idle (no active sessions or daemon tasks),
  the client reclaims it through the canonical drain pipeline and respawns the
  fresh build. A busy daemon is refused with a message naming the work that
  would be interrupted.
- `nuo status --diagnostic` now renders a `Core Image` block (installed vs.
  daemon digest) and a rebuilt-binary drift diagnosis.

### Changed

- Comment and documentation drift swept: legacy crate names (`muta-*` → `nuo-*`),
  broken ADR links, and stale module docs.
- User-facing strings aligned with the `nuo` product name (`nuo stop`,
  `nuo client` update recommendations, daemon banner and log prefixes).

### Removed

- Dead duplicate modules `nuo-server/src/{client,identity,supervisor}.rs` and the
  orphan `nuo/src/client.rs`.
- The dead `discovery_path` helper and the unused `supervise` alias.

### Fixed

- An orphaned integration test (`nuo/tests/it/daemon_spawn.rs`) that was never
  compiled; it is now declared and exercises daemon spawn isolation.

## [0.0.2] - 2026-10-04

Initial tagged release: the unified `nuo` binary, the extracted `nuo-server`
container runtime, decoupled capability tools, and the `providers/` namespace.
