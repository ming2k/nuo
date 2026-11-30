# Local netune Development

This guide defines how to develop and integrate Nuo against a local sibling
**netune** checkout without weakening the canonical build.

netune is the owned network substrate every outbound surface runs on: provider
egress, the control plane, web tools, MCP, and remote skills
([ADR-0085](../adr/0085-universal-outbound-egress-substrate-and-provider-decoupling.md)).
It is consumed from a pinned GitHub tag, never from crates.io, because the
registry `0.1.x` line is yanked and `0.0.1` is a stale stub (root `Cargo.toml`,
`[workspace.dependencies]`). The dual-worktree scheme below is the same one the
Tessera and Terse repositories use for their `optics` substrate, adapted to a
pure-Rust dependency: a linked `dev` worktree carries an untracked `[patch]`,
the primary `main` worktree owns the canonical `Cargo.lock`, and a read-only
pre-commit hook keeps the two apart
([ADR-0281](../adr/0281-local-sibling-repositories-are-co-developed-in-a-linked-worktree.md)).

---

## 1. Architecture and Invariants

| Concern | Primary worktree (`main`) | Development worktree (`dev`) |
| :--- | :--- | :--- |
| Directory | `../nuo/` | `../nuo-dev/` |
| Branch | `main` | `dev` |
| `Cargo.toml` | Identical; netune pinned to a Git tag | Identical |
| `Cargo.lock` | Canonical, committed | Rewritten locally with path entries; never committed |
| Cargo config | `.cargo/config.toml` absent | Copied from [`.cargo/local-siblings.toml`](../../.cargo/local-siblings.toml) |
| netune resolution | Pinned tag + `Cargo.lock` commit | `../netune/crates/netune` working copy |
| Target cache | Primary `target/` | Worktree-local `target/` |

### Core invariants

1. **The patch lives in an untracked file.** `.cargo/config.toml` is ignored by
   `/.cargo/*` and is refused by `.githooks/pre-commit` even if it is forced into
   the index. The committed artifact is the template, so the override is
   reviewable without ever being active in CI.
2. **The primary `main` worktree owns the canonical `Cargo.lock`.** A local
   `[patch]` makes Cargo rewrite the lockfile with path entries. That drift is
   an expected, isolated trade-off of `dev`; `[INV-WS-01]` skips in that mode
   after naming it, and every CI run and the primary worktree still enforce it.
3. **Identical manifests.** `main` and `dev` never diverge on `Cargo.toml`. The
   tag pin and the local override are never expressed in the same file.
4. **netune upstream first.** `main` depends only on an immutable, publicly
   tagged netune release. Every commit on `main` must pass
   `cargo metadata --locked`.
5. **Target isolation.** Each worktree has its own `target/` by construction. Do
   not share `CARGO_TARGET_DIR` between canonical and local builds.

---

## 2. Workspace Setup

```text
projects/
├── nuo/       # primary worktree on main (canonical, pinned tag)
├── nuo-dev/   # linked worktree on dev (local netune checkout)
└── netune/    # sibling netune checkout
```

1. **Create the linked worktree** from `projects/nuo/`:

   ```bash
   git worktree add -b dev ../nuo-dev main
   ```

2. **Enable the local override and the hook** inside `projects/nuo-dev/`:

   ```bash
   cd ../nuo-dev
   cp .cargo/local-siblings.toml .cargo/config.toml
   git config core.hooksPath .githooks
   ```

   `core.hooksPath` is repository configuration, so setting it once from either
   worktree covers both.

3. **Resolve the local checkout**:

   ```bash
   cargo tree -i netune     # must print ../netune/crates/netune
   cargo check --workspace
   ```

   When `../netune` has moved past the tag pinned in `Cargo.toml`, refresh the
   local resolution first:

   ```bash
   cargo update -p netune -p netune-trace
   ```

   Leave the resulting `Cargo.lock` change unstaged.

---

## 3. Daily Development

```bash
# Rust work against the local netune checkout
cargo check --workspace
cargo nextest run --workspace --profile unit
cargo nextest run --workspace --profile integration

# Read a failed provider attempt's netune diagnosis from the binary
DEEPSEEK_API_KEY="sk-..." cargo run -p nuo -- --headless -p "Say hello"
```

Because Cargo rewrites the lockfile under `[patch]`, `git status` in `nuo-dev`
normally shows `M Cargo.lock`. Leave it unstaged; if it is staged by mistake,
`.githooks/pre-commit` refuses the commit and prints the `git restore --staged`
command. Do not run `cargo update --workspace` here: it would drift every
dependency, not only netune.

`[INV-WS-01]` prints a one-line notice and returns in this worktree. That is not
a hole in the gate: CI has no `.cargo/config.toml` and no sibling checkout, so
the canonical lockfile is still verified on every run
([Testing](testing.md) §1).

---

## 4. Manual Verification Before a Release

The layered tiers pin the transport contracts that can be asserted in-process.
They cannot pin what the substrate looks like on the wire, so a netune change
that reaches an app-visible behavior needs one manual pass. What each layer
already proves automatically:

| Contract | Mechanically pinned by |
| :--- | :--- |
| Trace schema and event kinds | `crates/nuo-provider/src/transport/client/tests.rs` (`TRACE_SCHEMA_VERSION`, `EventKind`) |
| Diagnostic code, phase, retry verdict | `crates/nuo-provider/src/error.rs`, `client/tests.rs` |
| Preset names, ALPN offer, HTTP/1.1 pairing | `crates/nuo-provider-google-antigravity/src/tests.rs` |
| Shared client budgets (head, body idle, gzip, keepalive) | `crates/nuo-provider/src/transport/network.rs` |
| WebSocket session liveness and bearer auth | `crates/nuo/src/transport/tests.rs` |

What remains manual, and how to check it:

1. **Transport diagnostics in the app.** Force a failure (wrong key, unroutable
   host, proxy that accepts TCP and stalls) and confirm the transcript shows a
   stable `[NET-E-…]` code beside the message, and that `/trace` still renders
   the latency waterfall with its DNS/TCP/TLS segments.
2. **Streaming behavior on a real provider.** A non-streaming answer must not be
   cut by the head bound, and a streaming turn must survive an idle gap shorter
   than the body-idle bound.
3. **Wire identity for profile-driven channels.** The Antigravity lanes are the
   only surfaces whose value depends on byte-level shape. Capture them through a
   transparent relay (CONNECT proxy, locally trusted CA, live upstream
   forwarding) and compare against the recorded JA3/JA4, ALPN, and header
   identity in [`docs/reference/openapi/antigravity.yml`](../reference/openapi/antigravity.yml).
4. **Reachability transitions.** Switch networks or toggle a VPN mid-session; a
   retry after a connection-level failure must evict stranded sockets instead of
   waiting for the body-idle bound ([ADR-0224](../adr/0224-bounded-reachability-failure-keepalive-and-owned-client-websocket.md)).
5. **Quota and usage surfaces.** `/quotas` and `/usage` drive real control-plane
   calls through the same client; a transport change that breaks them is
   invisible to the hermetic tiers.

Record the manual pass in the `CHANGELOG.md` entry for the dependency bump: name
the surface, the method, and the date. A bump whose entry says only "aligned"
does not tell the next reader what was verified.

---

## 5. Promoting a netune Release to `main`

1. Tag and push the release in `../netune`.
2. In the primary `../nuo` worktree (no `.cargo/config.toml`), bump the tag in
   `[workspace.dependencies]` and regenerate the canonical lockfile:

   ```bash
   cargo update -p netune -p netune-trace
   cargo metadata --locked --format-version 1 >/dev/null
   ```

3. Update the pinned-version commentary in `Cargo.toml` and the `CHANGELOG.md`
   entry, including the manual verification from §4.
4. Run the release checklist in
   [Release & Versioning](release-and-versioning.md) §6.
5. Reset `nuo-dev` onto `main` once the bump lands:

   ```bash
   cd ../nuo-dev
   git restore Cargo.lock
   git reset --hard main
   cargo check --workspace
   ```

---

## 6. Pre-Commit Hook

[`.githooks/pre-commit`](../../.githooks/pre-commit) is strictly read-only; it
never unstages files or mutates the index:

- always refuses a staged `.cargo/config.toml`;
- in local-patch mode (`.cargo/config.toml` declares an active `[patch.*]`
  table), refuses staged `Cargo.lock` changes and release-shaped version bumps
  in `Cargo.toml`;
- in canonical mode, validates `cargo metadata --locked` whenever any
  `Cargo.toml` or `Cargo.lock` is staged.

Disable it with `git config --unset core.hooksPath` if a different hook manager
owns the repository, but keep the CI gate: the hook is feedback, not the
boundary.

---

## 7. Troubleshooting

| Symptom | Cause | Fix |
| :--- | :--- | :--- |
| `patch for netune ... was not used in the crate graph` | The local checkout's version no longer satisfies a manifest requirement | Run `cargo update -p netune -p netune-trace` in `nuo-dev` |
| `cargo metadata --locked` fails in `main` | The lockfile was regenerated in a patched worktree and promoted | Regenerate it in `main` and commit that file |
| `[INV-WS-01]` fails in CI | A patched lockfile or a `path = "../"` dependency was committed | Remove the override and pin the upstream tag |
| A netune subcrate resolves from the tag while `netune` is local | The workspace depends on that subcrate directly and the template omits it | Extend `.cargo/local-siblings.toml`; `[INV-WS-02]` fails until then |

---

## 8. Related

- [ADR-0281](../adr/0281-local-sibling-repositories-are-co-developed-in-a-linked-worktree.md): the binding decision and its rejected alternatives.
- [Release & Versioning](release-and-versioning.md): dependency clusters, tag playbooks, and the pre-release checklist.
- [Testing](testing.md): the layered tiers and the governance base this guide relies on.
- [Local Development](local-dev.md): the source-checkout loop, the debug sandbox, rebuild/reload, and the unit tier.
