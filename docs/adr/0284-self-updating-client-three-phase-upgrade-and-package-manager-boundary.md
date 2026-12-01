---
id: ADR-0284
title: "Self-Updating Client: Three-Phase Decoupled Upgrade and Package Manager Boundary"
status: accepted
date: 2026-06-01
scope: cli/update, host/install, tui/update, release
superseded_by: null
supersedes: []
amends:
  - "[ADR-0048](0048-cli-architecture-modernization-resource-symmetry-and-application-observability-topology.md) (adds top-level `nuo update [--check | <version>]` verb to the canonical CLI topology)"
negative_knowledge: true
---

# 0284. Self-Updating Client: Three-Phase Decoupled Upgrade and Package Manager Boundary

- **Status**: Accepted
- **Date**: 2026-06-01
- **Amends**: [ADR-0048](0048-cli-architecture-modernization-resource-symmetry-and-application-observability-topology.md)
- **Related**: [ADR-0004](0004-federated-cluster-semver-and-release-topology.md), [ADR-0005](0005-unified-binary-and-concentric-runtime-architecture.md), [ADR-0021](0021-daemon-image-content-identity-and-idle-self-heal.md), [ADR-0034](0034-deterministic-lifecycle-governance-phased-draining-and-tiered-restart.md), [ADR-0085](0085-universal-outbound-egress-substrate-and-provider-decoupling.md), [ADR-0282](0282-entry-scoped-bench-continuity-and-resume-by-default.md), [ADR-0283](0283-protocol-compatibility-window-soft-image-drift-and-in-place-handoff-restart.md), [ADR-0295](0295-build-mode-independent-dev-sandbox-state-residency-and-observability.md)

---

## Context and Problem Statement

Nuo is distributed as a single self-contained native binary (`nuo`). Today, users have no built-in way to check for, verify, or install updates from the CLI (`nuo update`) or from inside the TUI (`/update`). Updating requires manually downloading release archives, replacing the binary, and manually coordinating `nuo server restart` — creating friction and version lag across the user base.

Self-updating a binary that simultaneously acts as a long-lived background server and an interactive TUI has three classic failure modes that must be prevented by design:

1. **Interrupting live work**: killing `nuo-server` or active TUI sessions during `nuo update` destroys in-flight agent turns.
2. **Corrupting package-manager trees**: blindly overwriting a binary installed by Homebrew, Cargo, Nix, Winget, or an OS package manager breaks package manifests, permissions, and future upgrades.
3. **Partial or unverified writes**: downloading directly over the running executable or skipping cryptographic checksum verification risks bricking the user's installation or executing tampered artifacts.

---

## Architectural Decisions

### 1. Canonical CLI and TUI Surface

Extend Nuo's table-driven CLI (`crates/nuo/src/cli.rs`) with a single top-level lifecycle verb:

- `nuo update` — check latest release, download, verify, atomically replace the binary, and opportunistically restart an idle local server.
- `nuo update --check` — check for a newer release and report status without modifying disk (exit `0` on up-to-date or available, structured human output; suitable for scripts).
- `nuo update <version>` — install or roll back to an explicit SemVer tag (e.g., `0.0.107` or `v0.0.107`) through the exact same verified pipeline, serving as a first-class escape hatch.

Inside the TUI:
- `/update` triggers an in-TUI check/download/install (`Staged -> Installed`) without blocking the event loop, then offers `/restart` (`Activated`, ADR-0283).

### 2. Three-Phase Decoupled Lifecycle: `Staged -> Installed -> Activated`

Every update progresses through three strictly decoupled phases, serialized across concurrent invocations by a single advisory lock (`$XDG_STATE_HOME/nuo/update.lock`):

1. **`Staged` (Download & Verify — zero impact on running processes)**:
   - Fetch release metadata and the target-triple archive over `netune` (ADR-0085 outbound egress substrate — no `curl` / shell-out dependency).
   - Fetch the companion `SHA256SUMS` manifest from the same release.
   - Verify the downloaded archive's SHA-256 digest **before** extraction and **before** touching the destination path. Verification is mandatory and fail-closed.
   - Extract the verified `nuo` binary into a temporary sibling file **in the same directory** as the target executable (guaranteeing same-filesystem atomic rename) with executable permissions (`0755` on Unix).

2. **`Installed` (Atomic Swap — zero impact on running processes)**:
   - **Unix (Linux / macOS)**: `rename(staged_tmp, target_exe)` atomically replaces the directory entry. Every currently running `nuo` TUI and `nuo-server` keeps its open inode and continues running without interruption.
   - **Windows**: Windows forbids unlinking a running `.exe` but permits renaming it. Rename `target_exe` to `nuo.exe.old.<pid>` in the same directory, then rename `staged_tmp` to `target_exe`. If the second rename fails, roll back the first rename immediately. Stale `*.old.*` images from dead PIDs are swept opportunistically on subsequent `nuo` startups.

3. **`Activated` (Decoupled Cutover — never kills active turns)**:
   - After `Installed` succeeds, `nuo update` probes the local `nuo-server`:
     - **No server running**: done; the next `nuo` invocation runs the new binary.
     - **Server running and provably idle** (zero active rounds, zero attached clients): run the canonical budget-aware `stop` + respawn (ADR-0034) so the background server immediately cuts over to the new image.
     - **Server busy or clients attached**: **do not stop or signal the server**. Print a concise notice that the new binary is installed and active sessions will pick it up via `/restart` or on next launch (powered by ADR-0283 `SoftDrift` detection).

### 3. Installation-Method Detection & Package-Manager Sovereignty

Before entering `Staged`, `nuo_host` inspects the canonicalized path of `std::env::current_exe()` (resolving symlinks) to classify the installation owner:

| Detected Owner | Detection Signal | `nuo update` Behavior |
| :--- | :--- | :--- |
| **Self-managed** | Standalone user binary (e.g., `~/.local/bin/nuo`, `~/.nuo/bin/nuo`, or any user-writable non-managed path) | Execute full `Staged -> Installed -> Activated` pipeline. |
| **Homebrew** | Canonical path under `/Cellar/` or `/homebrew/` | Refuse direct overwrite; print `brew upgrade nuo`. |
| **Cargo** | Canonical path under `/.cargo/bin/` | Refuse direct overwrite; print `cargo install nuo --locked` (or source rebuild hint). |
| **Nix** | Canonical path under `/nix/store/` | Refuse direct overwrite; print Nix flake/profile upgrade hint. |
| **System / OS PM** | `/usr/bin/`, `/usr/sbin/`, WinGet/Scoop managed trees, or read-only parent directory | Refuse direct overwrite; print the native package manager command. |
| **Local dev build** | `target/debug/` or `target/release/` inside a Cargo workspace | Refuse direct overwrite; print `git pull && cargo build`. |

`nuo update` **never** invokes external package managers silently on the user's behalf and never overwrites a package-manager-owned path.

### 4. Non-Intrusive Background Update Check Policy

- Interactive TUI startup may perform an asynchronous, rate-limited (at most once per 24 hours) release check cached in `$XDG_STATE_HOME/nuo/update-check.json`.
- **Zero startup blocking**: the check runs strictly off the attach/render critical path and fails silently on offline/timeout errors.
- **Opt-out**: disabled automatically in headless/CI runs (`nuo run`, non-TTY), dev sandboxes (`nuo::dev_env::is_active()`, unified in [ADR-0295](0295-build-mode-independent-dev-sandbox-state-residency-and-observability.md)), or when `NUO_NO_UPDATE_CHECK=1` / `config.update.check = false` is set.
- **No silent auto-install by default**: background checks only surface a dismissible notice; downloading and installing (`Staged -> Installed`) happen only on explicit `nuo update` or `/update`.

### Normative Invariants Established

- **`[INV-UPD-01]` Mandatory checksum verification**: `nuo update` MUST verify the SHA-256 digest of the downloaded release artifact against the release checksum manifest before extracting or replacing the binary; verification failure MUST abort with zero modification to the installed executable.
- **`[INV-UPD-02]` Native egress only**: release metadata and artifact downloads MUST use `netune` (ADR-0085); `nuo update` MUST NOT shell out to `curl`, `wget`, `sh`, or PowerShell installers.
- **`[INV-UPD-03]` Same-filesystem atomic swap**: the staged binary MUST be placed in the target executable's directory before replacement so Unix `rename()` is atomic and Windows `.old` rename-and-swap is rollback-safe; `nuo update` MUST NEVER truncate or write in place to the live executable.
- **`[INV-UPD-04]` Single-flight update lock**: concurrent `nuo update` / `/update` executions MUST serialize on `$XDG_STATE_HOME/nuo/update.lock` so two updaters can never race on the target binary.
- **`[INV-UPD-05]` Package-manager sovereignty**: `nuo update` MUST detect externally managed installations (Homebrew, Cargo, Nix, Winget/Scoop, system paths, dev builds) and refuse in-place overwrite, returning an actionable native upgrade command instead.
- **`[INV-UPD-06]` Never kill active work on update**: `nuo update` MUST NOT terminate a busy `nuo-server` or attached TUI sessions; automatic server cutover is permitted ONLY when the server is provably idle with zero attached clients.
- **`[INV-UPD-07]` Zero-latency, opt-outable background check**: background update checks MUST be rate-limited (<= 1 per 24 h), off the TUI startup critical path, silent on network failure, and disabled in headless/dev/opt-out modes.

---

## Consequences & Trade-offs

- **Positive**:
  - One-command `nuo update` (and rollback via `nuo update <version>`) with cryptographic integrity and zero disruption to running sessions.
  - Complete compatibility with OS and third-party package managers without fighting their state.
  - Zero external runtime dependencies (no `curl`, no shell scripts, no sidecar updater daemon).
- **Negative & Incurred Costs**:
  - Release CI must consistently publish per-target archives alongside a canonical `SHA256SUMS` manifest (already standard release hygiene).
  - Self-managed users on Windows may briefly see a `nuo.exe.old.<pid>` sibling file until the next `nuo` launch sweeps it.

---

## Discarded Alternatives (Negative Knowledge)

1. **Shelling out to `curl | sh` installer scripts**: rejected because it violates ADR-0085 (`netune` egress), breaks on Windows, bypasses structured error reporting, and introduces shell-injection surface.
2. **Silently running `brew upgrade` / `npm` / `winget` subprocesses inside `nuo update`**: rejected under KISS — wrapping heterogeneous package managers creates fragile output parsing, auth/sudo hangs, and unexpected side upgrades; printing the exact native command is simpler, safer, and transparent.
3. **Force-restarting `nuo-server` immediately after binary replacement**: rejected because it aborts in-flight agent turns across all connected terminals; decoupling `Installed` from `Activated` (ADR-0283) achieves zero interruption.
4. **Silent background auto-install without user consent**: rejected because mutating executables behind the user's back surprises developers, breaks reproducible environments, and violates the principle of least surprise.
5. **Skipping SHA-256 verification or adding `--insecure` bypass flags**: rejected as an unacceptable supply-chain regression.
