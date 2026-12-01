---
id: ADR-0295
title: "Build-Mode-Independent Dev Sandbox, State-Directory Residency, and First-Class Observability"
status: accepted
date: 2026-12-01
scope: cli/startup, host/paths, tui/chrome, cli/status, cli/update
superseded_by: null
supersedes: []
amends:
  - "[ADR-0284](0284-self-updating-client-three-phase-upgrade-and-package-manager-boundary.md) (unifies background update-check dev detection onto `nuo::dev_env::is_active()` instead of re-checking `cfg!(debug_assertions)` and `NUO_DEV`)"
negative_knowledge: true
---

# 0295. Build-Mode-Independent Dev Sandbox, State-Directory Residency, and First-Class Observability

- **Status**: Accepted
- **Date**: 2026-12-01
- **Amends**: [ADR-0284](0284-self-updating-client-three-phase-upgrade-and-package-manager-boundary.md)
- **Related**: [ADR-0005](0005-unified-binary-and-concentric-runtime-architecture.md), [ADR-0021](0021-daemon-image-content-identity-and-idle-self-heal.md), [ADR-0029](0029-client-lifecycle-bound-daemon-foreground-headless-and-interface-takeover.md), [ADR-0131](0131-help-dialog-architecture-tabbar-status-cluster-and-model-bar-purification.md), [ADR-0187](0187-documentation-governance-is-mechanical.md), [ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md), [ADR-0268](0268-zen-thread-scenebar-chromatic-role-token-and-uuid-free-untitled-chrome.md), [ADR-0281](0281-local-sibling-repositories-are-co-developed-in-a-linked-worktree.md)

---

## Context and Problem Statement

Local development runs `nuo` from a source checkout alongside a live, host-installed production `nuo` instance. The previous sandbox helper (`shell::runner::ensure_dev_environment`) proved the value of zero-ceremony isolation, but carried six structural flaws that fall short of industrial reliability:

1. **The Debug/Release Cliff**: Activation hinged on `cfg!(debug_assertions)`. Running `cargo run -p nuo` isolated itself, while `cargo run --release -p nuo` or `./target/release/nuo` silently targeted the host production `NUO_HOME`. Combined with automatic daemon takeover (ADR-0029), a single release profiling run could silently terminate and replace the user's live production server.
2. **State Stored Inside Build Artifacts (`target/nuo-dev`)**: `target/` is a disposable compiler cache, not a state directory. Every `cargo clean` destroyed dev provider connections, credentials, and debugging threads. Worse, when `CARGO_TARGET_DIR` is shared across git worktrees (ADR-0281), multiple checkouts collided on the exact same `<target>/nuo-dev` directory.
3. **Feature-Gated & Misordered Bootstrap**: `ensure_dev_environment()` lived inside `shell::runner` behind `#[cfg(feature = "interactive")]` and ran *after* `nuo_server::api::provider_registry::init()` in `main.rs`. Lean headless builds (`--no-default-features`) bypassed isolation altogether, and mutating `NUO_HOME` after other initializers risked path skew and unsafe concurrent environment mutation.
4. **Implicit Runtime `cargo build` Fallback**: `ensure_dev_environment()` invoked `Command::new("cargo").args(["build", "-p", "nuo"])` at process startup if a sibling binary was absent — a fragile script-like fallback inside a unified binary (ADR-0005).
5. **Split Truth for Dev Detection**: `update::check::enabled()` re-implemented its own `cfg!(debug_assertions)` + `NUO_DEV` check instead of consulting a single process-wide authority.
6. **Zero Visual or Diagnostic Observability**: Neither the TUI chrome nor `nuo status --diagnostic` indicated whether a process was running inside an auto-isolated dev sandbox or against production, making side-by-side windows indistinguishable.

---

## Architectural Decisions

### 1. Build-Mode-Independent Dev Detection (`[INV-DEV-01]`)

Whether a process enters the dev sandbox is determined by **provenance and explicit intent**, never solely by compiler optimization level:

1. **Explicit opt-out (`NUO_NO_DEV` truthy)**: Always disables the dev sandbox (targeting an explicit `NUO_HOME` or host production).
2. **Explicit opt-in (`NUO_DEV` truthy)**: Always enables the dev sandbox (`DevReason::ExplicitEnv`).
3. **Automatic dev provenance** (when neither flag opts out):
   - `cfg!(debug_assertions)` (`DevReason::DebugBuild`);
   - Launched by Cargo (`CARGO` or `CARGO_MANIFEST_DIR` present in the environment) (`DevReason::CargoRun`);
   - Executable (after symlink resolution) resides inside a Cargo build output tree — walking ancestors from `current_exe()` finds a Cargo `target` directory (marked by `CACHEDIR.TAG` or a `target` directory whose parent contains `Cargo.toml`) (`DevReason::WorkspaceTarget`).

**Boolean parsing is total and case-insensitive** (`parse_env_bool`): an unset or empty value is *absent*; `0`, `false`, `no`, and `off` are *false*; every other non-empty value is *true*. A bare negated value therefore means what it says — `NUO_DEV=false` does not enter dev mode, and `NUO_NO_DEV=0` does not opt out of it. The previous `!= "0"` comparison treated `false` as enablement, which is exactly the class of surprise this ADR exists to delete.

**Symlinks are resolved before provenance is judged** (`std::fs::canonicalize`), so a `nuo` symlink in `~/bin` pointing at `target/release/nuo` still isolates.

Release binaries installed to `~/.cargo/bin/nuo`, Homebrew, Nix, or system paths satisfy none of these provenance signals and target production by default. `cargo run -p nuo`, `cargo run --release -p nuo`, `./target/debug/nuo`, and `./target/release/nuo` all isolate cleanly.

### 2. State-Directory Residency & Per-Checkout Keying (`[INV-DEV-02]`)

The dev sandbox root moves permanently out of `target/` into the platform-native state namespace:

- **Base directory**: `nuo_host::paths::StandardLayout::for_app("nuo-dev").state_dir` (e.g. `~/.local/state/nuo-dev` on Linux/macOS, `%LOCALAPPDATA%\nuo-dev\state` on Windows, respecting `$XDG_STATE_HOME`).
- **Checkout-scoped subdirectory**: `<base>/<slug>-<sha256_8>`, where `<anchor>` is the workspace/worktree root (resolved from `CARGO_MANIFEST_DIR` workspace root, the parent of the detected `target/` directory, or the executable's directory as fallback), `<slug>` is its sanitized directory basename, and `<sha256_8>` is the first 8 hex characters of the canonical path's SHA-256 digest.

Consequences:
- `cargo clean` never destroys dev connections, credentials, or threads.
- Linked git worktrees sharing `CARGO_TARGET_DIR` receive distinct, collision-free sandboxes.
- Explicit `NUO_HOME` always wins for path resolution (`[INV-DEV-05]`), while `dev_env` still records dev provenance and pins `NUO_BIN`.

### 3. Unconditional First-Line Initialization & Single Source of Truth (`[INV-DEV-03]`)

- Create a dedicated, unconditional top-level module `crates/nuo/src/dev_env.rs` exported from `crates/nuo/src/lib.rs` (zero `#[cfg(feature = "interactive")]` gate).
- Delete `shell::runner::ensure_dev_environment()` completely (break clean; no compatibility wrapper).
- Call `nuo::dev_env::init()` as the **absolute first statement** of `main()` in `crates/nuo/src/main.rs` — before `provider_registry::init()`, tracing initialization, or Tokio runtime creation (strictly single-threaded).
- Store the resolved `SandboxMode` directly in a process-wide `OnceLock<SandboxMode>` (no single-field `DevEnv` wrapper — Occam's razor: `SandboxMode` already carries reason, home, and explicitness) queried by `nuo::dev_env::current()` and `nuo::dev_env::is_active()`.
- Delete `shell::runner::run_main()`, the second entrypoint that duplicated `main()`'s bootstrap; `crates/nuo/src/main.rs` is the sole `nuo` entrypoint.
- `update::check::enabled()` delegates dev detection exclusively to `crate::dev_env::is_active()`.
- Remove the runtime `Command::new("cargo").args(["build", "-p", "nuo"])` fallback completely. In dev mode, when `NUO_BIN` is unset, pin `NUO_BIN` to `current_exe()` (if it is the `nuo` executable) or an existing sibling `nuo` binary — never spawn `cargo` from inside `nuo`.

### 4. First-Class Observability Across TUI and CLI (`[INV-DEV-04]`)

- **TUI Tier 1 TabBar**: `TabBarProps` gains `pub dev_badge: bool` (default `false`, preserving zero impact on production layouts and existing snapshots). When `true`, the right-aligned status cluster paints a compact warning-toned badge (`DEV` on chromatic surfaces, `[DEV]` on framed fallback — matching ADR-0268 `[INV-HEAD-11]`) ahead of `[!N]` and the elastic help portal (`[INV-TAB-19]`). The cluster's three affordances and their budgets live in one place — `StatusCluster::plan` in `crates/nuo-view/src/view_header/tab_bar.rs`, painted by `paint_status_cluster` — so `draw_tab_bar`'s own arithmetic stays under the function-size ceiling (`[INV-SIZE-01]`, ADR-0186). `tab_hover_projection()` populates `dev_badge: crate::dev_env::is_active()`.
  - **Degradation ladder** (`[INV-TAB-19]` extended): `help Expanded → help Compact → help Hidden → DEV badge hidden`. The dev badge is *informational*, so it is the first element dropped once showing it would leave less than `TAB_PILL_MIN_WIDTH` for the active pill; the `[!N]` unread-fault badge is a correctness signal the operator must act on and never yields at this rung.
- **CLI Diagnostics (`nuo status --diagnostic`)**: `ServerDiagnostics` includes `sandbox: String` (e.g. `dev (debug build)`, `dev (cargo run)`, `dev (workspace target)`, `dev (NUO_DEV=1)`, `dev (…, explicit NUO_HOME)`, `isolated (NUO_HOME)`, or `production`), rendered directly beside `Instance:` in human output and included in `--json`.
- **Per-frame cost is zero after bootstrap**: `current()` and `is_active()` read one `OnceLock`; callers that never ran `init()` (unit tests, `scene_gallery`) share a memoized read-only fallback probe, so a per-repaint badge query never performs a `canonicalize` or an ancestor walk.

---

## Normative Invariants

- **`[INV-DEV-01]` Build-Mode-Independent Isolation**: Debug builds, `cargo run` invocations, and binaries executing from a Cargo `target/` tree MUST isolate into the dev sandbox regardless of `--release` unless explicitly opted out via `NUO_NO_DEV`.
- **`[INV-DEV-02]` State-Directory Residency**: Default dev sandboxes MUST reside under the platform state directory (`StandardLayout::for_app("nuo-dev").state_dir`) keyed by checkout identity, never inside `target/`.
- **`[INV-DEV-03]` Unconditional First-Line Bootstrap & Single Source of Truth**: `nuo::dev_env::init()` MUST execute as the first statement of `main()` without feature gates, MUST NOT invoke `cargo build` at runtime, and MUST be the sole dev-mode authority across the binary (including `update::check`).
- **`[INV-DEV-04]` Explicit Dev Observability**: Active dev sandboxes MUST surface a `DEV` badge in the TUI TabBar and a `Sandbox:` field in `nuo status --diagnostic`.
- **`[INV-DEV-05]` Explicit Override Precedence**: An explicit `NUO_HOME` always governs the instance directory; `NUO_NO_DEV` always disables automatic dev isolation; `NUO_DEV` forces dev isolation.

---

## Design Constraints (Occam's Razor & KISS)

The whole subsystem is deliberately four things and nothing else: one probe struct, one pure resolver, one hashing key function, and one memoized `OnceLock`. Everything that did not pay its rent was deleted rather than deprecated.

- **One authority, one call site.** Dev detection used to exist twice (`shell::runner` and `update::check`, each re-deriving `cfg!(debug_assertions)`). It now exists once; every consumer asks `dev_env`.
- **One entrypoint.** `shell::runner::run_main` was a second `main()` that re-ran bootstrap and had no callers. Dead code is not "kept for symmetry" — it is removed.
- **No wrapper types.** The resolved posture *is* `SandboxMode`. A `DevEnv { mode }` newtype carried nothing the enum did not, so it is gone.
- **No hidden side effects.** `init()` sets `NUO_HOME`/`NUO_BIN` exactly when it resolves a sandbox and only while the process is single-threaded. `current()`/`is_active()` never mutate anything, so they are safe to call from anywhere, including tests and `scene_gallery`.
- **Pure decision, testable decision.** `resolve_sandbox(&EnvProbe)` takes a plain data struct, so every provenance branch has a unit test with zero global-state mutation and zero test ordering hazards.
- **Total parsing, no magic strings.** `parse_env_bool` handles the full boolean vocabulary once instead of each call site inventing `!= "0"`.
- **Cheap on the hot path.** The badge query is a `OnceLock` read; the filesystem work happens once per process, not once per frame.
- **Delete, don't shim.** No `#[deprecated]` alias, no `cfg`-gated legacy helper, no migration shim. Retired paths are unrepresentable.

---

## Consequences & Trade-offs

- **Positive**:
  - `cargo run --release -p nuo` and `./target/release/nuo` can never accidentally hijack or corrupt the host's production daemon.
  - `cargo clean` no longer wipes developer credentials, provider connections, or test threads.
  - Multiple worktrees sharing `CARGO_TARGET_DIR` stay isolated from one another.
  - Headless (`--no-default-features`) and server-only builds obey the exact same isolation contract as the TUI.
  - Developers can tell at a glance whether a window or diagnostic report targets dev or production.
- **Negative & Incurred Costs**:
  - Existing developers who had configured connections inside `target/nuo-dev` will start once with a fresh sandbox under `~/.local/state/nuo-dev/<checkout>-<hash>` (or copy `connections.toml` / `credentials.toml` over). This break-clean migration is deliberate: state never belonged in `target/`.
  - `TabBar` spends 3–5 columns (plus a 2-column separator when paired) in dev builds when `dev_badge` is active; production builds and the scene gallery spend 0 columns.
  - A server spawned by a dev client inherits `NUO_HOME`, so *its own* `dev_env` probe reports `explicit NUO_HOME` rather than the parent's provenance. That is literally true for that process and requires no extra environment channel; the client's report carries the real reason.
  - A relative `NUO_HOME` is ignored by `nuo-host`'s resolver, so `dev_env` treats it as absent and assigns the checkout sandbox. That silently repairs a broken value instead of half-applying it — the resolver's own warning still names the ignored path.

---

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Keep `target/nuo-dev` and Only Add a Warning on Release

- **Why considered**: Zero migration for existing dev sandboxes.
- **Why rejected**: Leaves `cargo clean` data loss and shared-`CARGO_TARGET_DIR` worktree collisions unresolved, and relies on humans reading a warning *after* a release build may already have contacted production.

### Alternative B — External `cargo xtask dev` Wrapper Only

- **Why considered**: Keeps dev-sandbox logic completely outside the `nuo` binary.
- **Why rejected**: The workspace explicitly prohibits checked-in wrapper scripts and `xtask` drivers (ADR-0111), and developers routinely invoke `cargo run -p nuo` or `./target/release/nuo` directly. Isolation must protect the actual command developers run.

### Alternative C — Single Shared `~/.local/state/nuo-dev` Without Per-Checkout Keying

- **Why considered**: Simpler path with no hashing.
- **Why rejected**: Breaks side-by-side worktree development (ADR-0281): two branches running incompatible schema or wire versions concurrently would fight over the same daemon socket and SQLite store.
