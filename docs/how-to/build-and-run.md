# How to Build and Run Nuo

Install the `nuo` binary, connect one model provider, and run it as an interactive terminal, a headless one-shot runner, or a background session server.

---

## Before You Start

- **A model provider credential.** Every turn routes through a named connection; [step 2](#2-connect-a-provider-on-first-run) creates the first one.
- **A Unix-family host for the full surface.** Linux and macOS are the primary targets. Windows compiles and ships a binary, but the local server's process-group and Unix-socket lifecycle is Unix-first.
- **Rust 1.100 — only when building from source.** The pinned toolchain in `rust-toolchain.toml` installs automatically through `rustup`.

---

## 1. Install

### Option A: Prebuilt archive

Every `v*` tag publishes `nuo-<tag>-<target>` archives (Linux x86_64, macOS aarch64, Windows x86_64) on the repository's GitHub Releases page:

```bash
tar xzf nuo-v0.0.108-x86_64-unknown-linux-gnu.tar.gz
mkdir -p ~/.local/bin
install -m 755 nuo ~/.local/bin/nuo
```

### Option B: Build from source

```bash
cargo build --release -p nuo
mkdir -p ~/.local/bin
install -m 755 target/release/nuo ~/.local/bin/nuo
```

The workspace produces exactly one executable. `nuo` is the terminal interface, the headless runner, and the server control plane at once ([ADR-0005](../adr/0005-unified-binary-and-concentric-runtime-architecture.md)).

For a container or a headless host that never opens the terminal interface, build the lean link. It drops the terminal driver and every interactive/headless entrypoint, keeping `nuo server …`, `nuo thread ls|stop|rm`, and `nuo status`:

```bash
cargo build --release -p nuo --no-default-features
```

Confirm the binary is usable:

```bash
nuo --version
nuo --help
```

---

## 2. Connect a Provider on First Run

Nuo is connection-oriented ([ADR-0087](../adr/0087-model-wire-aperture-purification-and-provider-connection-orthogonality.md)): a thread routes to one named connection, and its model list comes from that connection's catalog.

```bash
nuo
```

Open the model picker (`/models`) and press `a`, or use palette → Connections, to add your provider, then activate the connection. The key you paste is written to `credentials.toml` under the state directory with mode `0600`; a project file or a config file never holds it ([ADR-0032](../adr/0032-relocation-of-credentials-to-state-store-and-dotfiles-secret-leaks-prevention.md)). OAuth lanes keep their token sets in `auth.toml` the same way.

The connection persists, so later launches resume dialogue without repeating this. Lanes, provider-specific login shapes, and verification steps are in [Connect a Model Provider](connect-a-provider.md).

### Keep the key in the environment

To resolve the credential from an environment variable instead of the state store, declare the variable name on the connection. Resolution order is `api_key_env` first, then `credentials.toml`:

```toml
[[connections]]
name = "deepseek"
provider = "deepseek"
api_key_env = "DEEPSEEK_API_KEY"
```

Add that line to the entry the Connections surface already wrote in `connections.toml` (state directory). Relay channels with a built-in fallback need no declaration: `opencode-go` and `opencode-zen` read `OPENCODE_API_KEY`, and `commandcode-goat` reads `COMMANDCODE_API_KEY`.

---

## 3. Run the Interactive Terminal

```bash
nuo                    # open the interface; starts a local server if none is live
nuo -t                 # thread picker
nuo -t <thread_id>     # attach to one thread
nuo --resume           # most recent matching thread
```

Inside the interface:

- `F1` (or `Alt-h`) opens the help card: the keymap and the command index.
- `/models` switches this thread's model, preserving its context.
- `/tools`, `/permissions`, `/auto-approve`, `/confinement` shape this thread's session; `/trust`, `/untrust` shape what its agent may read.
- Skills and MCP are palette browsers (`Ctrl-Shift-p`); scaffolding `.nuo/` is `nuo init [dir]` in a shell.
- The palette (`Ctrl-Shift-p`) reaches the client's own surfaces: Connections, Usage, Quotas,
  Notices, Ports. Those are **not** composer spellings — the composer serves the thread.
- `Ctrl-c` leaves and restores the terminal (twice inside a thread; `Ctrl-Shift-p` → Quit does the same). Ending the thread as well is `Ctrl-Shift-p` → Kill Thread.
- `/new`, `/dashboard`, `/settings`, `/help` and their kin are not commands: a fresh thread is `Alt-t`, the dashboard `Alt-0`, settings `Alt-,`, the help card `F1` (ADR-0286/ADR-0287).

There is no separate step for starting a server: the client discovers a local instance, or spawns one and attaches ([ADR-0029](../adr/0029-client-lifecycle-bound-daemon-foreground-headless-and-interface-takeover.md)). Thread surfaces are covered in [Manage Threads and Sessions](manage-threads.md).

---

## 4. Run Headless

Execute one turn without the terminal interface, streaming the result to stdout:

```bash
# One-shot prompt
nuo --headless -p "Explain the workspace structure in two sentences"

# Operate on a specific project
nuo --project ~/src/app --headless -p "Summarize the open TODOs"

# Pipe context from stdin
git diff | nuo --headless -p "Review this diff"

# Execute tools without interactive confirmation
nuo --headless --auto-approve -p "Run the test suite and report failures"

# Structured output
nuo --headless --json -p "List the files you changed"
```

A headless run needs a connection but no terminal: it discovers the local server, starts one if necessary, and exits when the turn ends. `--auto-approve` removes the approval barrier, so use it only where the workspace is trusted or throwaway.

To drive a server elsewhere, name it explicitly:

```bash
nuo --remote wss://host:9800 --token "$NUO_TOKEN" --headless -p "What changed today?"
```

---

## 5. Drive the Session Server

The server hosts every thread across every project. The terminal interface and headless runs start one on demand; these commands manage it directly:

```bash
nuo server start                    # detached background server
nuo server start --fg --port 9820   # foreground server for containers/service managers
nuo status                          # health, hosted threads, endpoints (never spawns one)
nuo status --diagnostic             # instance paths, discovery record, core image identity
nuo server token                    # bearer token clients authenticate with
nuo server reload                   # re-read configuration, re-sync MCP servers and skills
nuo server restart                  # replace the running instance
nuo server stop                     # budget-aware graceful drain
```

`reload` is the soft path: it re-reads configuration and re-syncs MCP servers and skills without dropping connections. `restart` is the hard path and goes through the tiered drain ([ADR-0034](../adr/0034-deterministic-lifecycle-governance-phased-draining-and-tiered-restart.md)).

---

## 6. Manage Threads

```bash
nuo thread ls                                   # history for the current workspace
nuo thread ls --role coder --workspace /repo-a  # independent filters
nuo thread stop <thread_id>                     # end the driver, keep the transcript
nuo thread rm <thread_id>                       # permanently remove history
```

Thread commands read or mutate server-owned state, so they need a live server (`nuo` or `nuo server start`). Filters, bulk `--all`, `--dry-run`, and `--force` are documented in [Manage Threads and Sessions](manage-threads.md).

---

## 7. Environment Variables

| Variable | Effect |
| :--- | :--- |
| `NUO_HOME` | Instance root. Everything lives under `<dir>/nuo/{config,state,data,cache,instance}`. Must be absolute; a relative value is ignored with a warning. Always wins over the automatic dev sandbox ([ADR-0295](../adr/0295-build-mode-independent-dev-sandbox-state-residency-and-observability.md)). |
| `NUO_DEV` | Force the isolated developer sandbox on any binary (`1`/`true`/`yes`/`on`); `0`/`false`/`no`/`off` disables it. A source build isolates automatically without this ([ADR-0295](../adr/0295-build-mode-independent-dev-sandbox-state-residency-and-observability.md)). |
| `NUO_NO_DEV` | Opt out of the automatic developer sandbox so a source build targets your real instance (`1`/`true`/`yes`/`on`). |
| `NUO_PORT` | Default server TCP port (default `9800`). An explicit `--port` still wins. |
| `NUO_TOKEN` | Fallback bearer token for `--remote`. |
| `RUST_LOG` | Per-target tracing filter, e.g. `RUST_LOG=nuo=debug`. Takes precedence over the built-in defaults. |
| `NUO_LOG` | `off` disables log files. The server also reads it as its log level (`error`, `warn`, `info`, `debug`, `trace`). |
| `NUO_LOG_RETENTION` | Number of rotated log files kept. |

Provider credentials are per connection, not a global environment contract — see [step 2](#2-connect-a-provider-on-first-run).

Boolean flags are parsed case-insensitively and totally: unset or empty means *absent*, `0`/`false`/`no`/`off` mean *off*, and any other non-empty value means *on*.

---

## 8. Run an Isolated Instance

`NUO_HOME` moves the whole footprint, including the server's runtime files, discovery record, and log directory, so a second instance never collides with your primary one:

```bash
NUO_HOME=/tmp/nuo-sandbox nuo
NUO_HOME=/tmp/nuo-sandbox NUO_PORT=9900 nuo status
```

This is the supported shape for a second account, a test workspace, or a throwaway run. Deleting the directory removes all of that instance's state.

An installed release binary targets your real instance unless `NUO_HOME` says otherwise. A **source build never does**: `cargo run -p nuo`, `cargo run --release -p nuo`, and `./target/{debug,release}/nuo` all resolve an isolated per-checkout sandbox under the platform state directory, so a local build can never take over a running production daemon ([ADR-0295](../adr/0295-build-mode-independent-dev-sandbox-state-residency-and-observability.md)).

---

## 9. Where Nuo Keeps Its Files

| Location | Contents |
| :--- | :--- |
| `$XDG_CONFIG_HOME/nuo/` | Declarative configuration: `server.toml`, `client.toml`, `agent.toml`, `terminal.toml` ([ADR-0031](../adr/0031-domain-separated-configuration-matrix-and-legacy-retirement.md)). |
| `$XDG_STATE_HOME/nuo/` | `connections.toml`, `credentials.toml` (`0600`), `auth.toml`, thread history, `log/`. |
| `$XDG_DATA_HOME/nuo/` | Databases and derived indexes, usage records, user skills. |
| `$XDG_CACHE_HOME/nuo/` | Rebuildable caches and remote catalogs. |
| `$XDG_RUNTIME_DIR/nuo/` (or `<NUO_HOME>/nuo/instance`) | `server.json` discovery record, instance lock, local socket. |

On Linux, state and data default under `~/.local/state/nuo` and `~/.local/share/nuo`.

---

## 10. Troubleshooting

| Symptom | Cause and fix |
| :--- | :--- |
| `no server is running` from `nuo thread …` | The server is not live. Start it with `nuo` or `nuo server start`. |
| Port `9800` is unavailable | The server binds an ephemeral port instead, so CLI clients still work but a browser cannot find the well-known endpoint. Pin one with `--port <n>` or `NUO_PORT`. |
| Server starts and exits immediately | Read `<state dir>/log/server-startup.log`; the detached startup path writes failures there. |
| The interface attaches to an old server after an upgrade | `nuo status --diagnostic` shows the installed versus server image digest; `nuo server restart` replaces the instance. |
| You need detailed logs | `RUST_LOG=debug` (or a per-target filter); logs are in `<state dir>/log/client.log` and `nuo.log`. |
| Tokens or tool calls behave unexpectedly | Inspect the current thread with `/stats`, `/context`, and `/trace` before reaching for the logs. |

---

## Related

- [Connect a Model Provider](connect-a-provider.md)
- [Manage Threads and Sessions](manage-threads.md)
- [Inspect Token Usage](inspect-usage.md)
- [Getting Started](../tutorials/getting-started.md)
