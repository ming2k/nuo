# Local Development: Run, Debug, and Iterate

How to run Nuo from a source checkout, keep it isolated from your installed
instance, iterate without stale binaries, and run the unit tier.

This is a contributor runbook. The user-facing install and usage path is
[How to Build and Run Nuo](../how-to/build-and-run.md).

---

## 1. The Inner Loop

```bash
cargo check --workspace --all-targets
cargo run -p nuo
```

`crates/nuo` is the workspace's default member, so bare `cargo run` selects the
same target. The debug binary is `target/debug/nuo`, and the client spawns that
same path as its server: `server_program()` resolves the sibling `nuo` next to
the running executable before falling back to `PATH`
(`crates/nuo/src/transport/lifecycle.rs`).

Before pushing:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --profile unit
```

Formatting, clippy, and every test tier are hard CI gates; the full mapping is
in [Testing](testing.md) §8.

---

## 2. The Dev Sandbox (ADR-0295)

Every launch calls `nuo::dev_env::init()` (`crates/nuo/src/dev_env.rs`, called
as the very first statement of `crates/nuo/src/main.rs` regardless of features)
before any path, registry, tracing, or Tokio runtime is resolved:

| Behavior | Mechanism |
| :--- | :--- |
| Build-mode-independent isolation (`[INV-DEV-01]`) | Debug builds, `cargo run` (both debug and `--release`), and binaries executed directly from a Cargo `target/` tree auto-isolate. Installed release binaries (e.g. `~/.cargo/bin/nuo`, Homebrew) target production. |
| Checkout-scoped state directory (`[INV-DEV-02]`) | When `NUO_HOME` is unset, it is set to `<state_dir>/nuo-dev/<checkout>-<sha256_8>` (e.g. `~/.local/state/nuo-dev/nuo-dev-a1b2c3d4`), so `cargo run` never touches your installed `~/.config/nuo` or `~/.local/state/nuo`, survives `cargo clean`, and isolates linked worktrees even with a shared `CARGO_TARGET_DIR`. |
| The server is the binary you just built (`[INV-DEV-03]`) | `NUO_BIN` is pinned to the running `nuo` executable (or an existing sibling `nuo`). Never spawns `cargo build` at runtime. |
| First-class observability (`[INV-DEV-04]`) | The TUI Tier 1 TabBar paints a warning-toned `DEV` (`[DEV]` on framed terminals) badge, and `nuo status --diagnostic` reports `Sandbox: dev (...)`. |
| Opt out of the sandbox (`[INV-DEV-05]`) | `NUO_NO_DEV=1` (or `NUO_DEV=0`) |
| Force the sandbox on an installed release binary | `NUO_DEV=1` |

Consequences worth knowing:

- `cargo clean` does **not** delete your dev sandbox; connections, credentials,
  and threads persist across clean rebuilds.
- An explicit `NUO_HOME` always wins: `dev_env::init` leaves it alone and still
  pins `NUO_BIN`.
- `NUO_HOME` must be absolute. A relative value is ignored with a warning rather
  than half-applied (`crates/nuo-host/src/paths.rs`).
- The sandbox lives at `~/.local/state/nuo-dev/<checkout>-<hash>/nuo/…`
  (Linux/macOS, respecting `$XDG_STATE_HOME`): config, state (including
  `connections.toml`, `credentials.toml`, `log/`), data, and instance files.

For a sterile, disposable run that survives nothing:

```bash
NUO_HOME=$(mktemp -d) cargo run -p nuo
```

Add a connection there once through `/connections`; copying that sandbox's
`nuo/state/connections.toml` and `nuo/state/credentials.toml` into a new
`NUO_HOME` skips the UI on later runs.

---

## 3. Running the Server by Hand

The client and the server are the same binary, so a foreground server is just a
different verb on the same `cargo run`:

```bash
cargo run -p nuo -- server start --fg
cargo run -p nuo -- status --diagnostic
cargo run -p nuo -- server token
cargo run -p nuo -- server stop
```

Run it in the foreground when you are debugging startup: the detached path
redirects the child's stderr into `<NUO_HOME>/nuo/state/log/server-startup.log`,
so a failed boot looks like "the client did not attach" unless you read that
file (`startup_log_path()` in `crates/nuo/src/transport/lifecycle.rs`).

`nuo status` observes without spawning a server. `nuo thread ls`, `stop`, and
`rm` need a live one, so start the server (or the TUI) first.

---

## 4. Rebuild → Reload (the Hot-Reload Story)

Nuo has no code hot-swap: a rebuilt Rust binary is a new process. The loop is
**rebuild, relaunch, let the client replace the server**, and three mechanisms
make that cheap:

1. **Relaunch after a rebuild — automatic replacement.** `ensure_server()`
   compares the installed image against the image the running server holds
   (`is_dev_drift()` and `server_image_is_current()` in
   `crates/nuo/src/transport/lifecycle.rs`, [ADR-0021](../adr/0021-daemon-image-content-identity-and-idle-self-heal.md)).
   When the bytes differ, the old server is retired through the graceful stop
   pipeline and the freshly built image takes over, so in-flight work drains
   within the server's grace budget and no manual `stop`/`start` is needed.
   `nuo status --diagnostic` renders the verdict (`Installed sha256` versus
   `Server sha256`, `matches installed` or `REBUILT/STALE`).
2. **Configuration and skills — soft reload.** `nuo server reload` re-reads
   configuration and re-syncs MCP servers and skills without dropping a
   connection ([ADR-0034](../adr/0034-deterministic-lifecycle-governance-phased-draining-and-tiered-restart.md)).
   Use it after editing `server.toml`, `agent.toml`, MCP configuration, or skill
   files.
3. **Terminal scenes — no restart at all.** Render work runs against the
   production renderers through the scene gallery:

   ```bash
   cargo run -p nuo --example scene_gallery
   cargo run -p nuo --example scene_gallery -- --dump --theme all --scene 1 --width 100 --height 28
   cargo run -p nuo --example scene_gallery -- --dump --plain --scene all
   ```

   The interactive workbench switches scenes with `1`–`9` / arrow keys, cycles
   themes with `t`, simulates viewports with `v`, and quits with `q`
   ([ADR-0259](../adr/0259-production-path-scene-gallery-and-authentic-appearance-specimen.md)).

Two limits to plan around:

- **Image attestation is platform-bound.** The digest comes from the image the
  server actually holds, which is reliable on Linux; elsewhere drift detection
  is inert, so make the swap explicit with `nuo server restart`
  ([ADR-0021](../adr/0021-daemon-image-content-identity-and-idle-self-heal.md)).
- **There is no checked-in watch loop.** The repository ships no `xtask`, no
  shell driver, and no file watcher ([ADR-0111](../adr/0111-elimination-of-scripts-and-consolidation-of-workspace-governance-into-rust.md)).
  An external watcher such as `cargo watch -x 'run -p nuo'` works, but each
  restart re-enters the same `NUO_HOME`, so thread state survives the relaunch.

For UI state that normally needs several keystrokes, launch straight into the
surface. These variables are acceptance hooks, deliberately absent from
`nuo --help` (`crates/nuo/src/shell/mod.rs`):

```bash
NUO_STARTUP_VIEW=settings cargo run -p nuo
NUO_STARTUP_VIEW=settings:web cargo run -p nuo
NUO_STARTUP_VIEW=dashboard cargo run -p nuo
NUO_STARTUP_VIEW=sessions cargo run -p nuo
```

---

## 5. Logs, Tracing, and a Debugger

A TUI cannot log to stdout, so every process writes to files under
`<state dir>/log/`:

| File | Writer |
| :--- | :--- |
| `client.log` (daily rotated) | The terminal/headless client (`crates/nuo/src/transport/mod.rs`). |
| `nuo.log` (daily rotated) | The session server (`crates/nuo-server/src/composition/startup.rs`). |
| `server-startup.log` | The detached child's stderr, written by the spawning client. |

Verbosity:

```bash
RUST_LOG=debug cargo run -p nuo
RUST_LOG=nuo_engine=debug,nuo_server=trace cargo run -p nuo
NUO_LOG=off cargo run -p nuo            # no log files at all
NUO_LOG=debug cargo run -p nuo -- server start --fg
```

`RUST_LOG` is the per-target filter and wins wherever it is set. `NUO_LOG`
selects the level on the server and only the `off` switch on the client, whose
default filter is `info`. The server prunes rotated files according to
`NUO_LOG_RETENTION`.

Attaching a debugger:

```bash
rust-lldb target/debug/nuo        # or rust-gdb
RUST_BACKTRACE=1 cargo run -p nuo
```

The dev profile keeps line tables for this workspace (`debug = 1` in the root
`Cargo.toml`) but compiles dependencies at `opt-level = 1` with debug info off,
so stepping into `crates/*` works while stepping into third-party crates
generally does not. For a debugger, build the executable first and launch it
directly (rather than through `cargo run`) so the process you attach to is the
one that spawns the server.

The most reproducible way to chase a runtime bug is the headless path, where
stdout/stderr are not owned by the terminal:

```bash
RUST_LOG=debug cargo run -p nuo -- --headless --auto-approve -p "Reproduce the failure"
```

---

## 6. Unit Tests

Unit tests are the fast tier: pure functions, in-memory state, `tokio::test`
with paused time, no network and no real `NUO_HOME`
([ADR-0178](../adr/0178-layered-test-architecture-and-hermetic-e2e-boundary.md)).

```bash
# The whole L1 tier
cargo nextest run --workspace --profile unit

# One crate
cargo nextest run -p nuo-engine --profile unit

# One test by name, any package
cargo nextest run --workspace --profile unit -E 'test(relink_delay)'

# One test with output
cargo nextest run -p nuo-engine --profile unit -E 'test(name)' --no-capture
```

`cargo test` is not the project runner; `cargo nextest` is required for every
executable tier, and there is no `xtask` or shell fallback
([Testing](testing.md) §5).

Placement is mechanical ([Testing](testing.md) §2):

- Small and medium modules: inline `#[cfg(test)] mod tests { … }`.
- A test block growing past roughly 300 lines: move it to a sibling
  `<module>/tests.rs` and keep `#[cfg(test)] mod tests;`.
- Never add a `tests/` directory to a production crate. Cross-crate and
  user-visible flows belong to the root `nuo-tests` entries.

Snapshots are `insta`; review and accept with:

```bash
cargo insta review
```

The remaining tiers (integration, E2E, governance) are documented in
[Testing](testing.md) §1–§8. When a change touches documentation, run the
governance gate that validates links and crate names:

```bash
cargo nextest run -p nuo-tests --profile integration -E 'test(governance::architecture_convergence::)'
```

---

## 7. Where to Look Next

| Task | Guide |
| :--- | :--- |
| Layered tiers, fixtures, CI mapping | [Testing](testing.md) |
| Co-developing against a local `netune` checkout | [Local netune Development](netune-local-development.md) |
| Workspace topology and crate boundaries | [Subsystem Architecture](subsystems.md) |
| Version bumps, tags, release checklist | [Release & Versioning](release-and-versioning.md) |
| User-facing install and commands | [How to Build and Run Nuo](../how-to/build-and-run.md) |
