# Nuo (傩)

[English](README.md) | [简体中文](README-zh.md)

> The project name **Nuo** derives from the Chinese Pinyin for **傩** (*Nuó*). Nuo was originally a traditional Chinese ritual for expelling perils and disasters, later regarded as a ceremony for communing with the divine. Following traditional Nuo ritual practices, the priest dons a Nuo mask (傩面) to convey intent according to the image and persona embodied by the mask. Nuo draws its core inspiration from this tradition: using a harness system to employ different identities to communicate with intelligence.

Nuo is a high-performance, modular AI session server and semantic terminal system built in Rust. It provides a long-lived background service, an interactive terminal UI, and first-class multi-agent coordination over the **Agent Coordination Protocol (ACP)**.

---

## Features

- **Semantic Terminal UI**: Rich, flicker-free terminal interface powered by `nuo-view` and `nuo-ui-primitives` over the retained-mode `graticule` engine (`graticule-canvas` + `graticule-tty`) with sub-millisecond differential updates, timeout-disambiguated VT input parsing, and flawless CJK alignment.
- **Session Server (`nuo`)**: Detached background server hosting multi-client sessions across workspaces, serving local IPC (Unix Domain Sockets) and WebSocket control planes.
- **Cognitive Engine (`nuo-engine`)**: Runs the streaming ReAct loop, assembles model requests, and coordinates subagents. The separate `nuo-guardrails` policy layer enforces hazard controls (`RiskProfile`), human confirmation checkpoints, and loop detection.
- **Multi-Agent Coordination (ACP)**: Native Agent Coordination Protocol supporting peer-to-peer task delegation (`agent://`) and collaborative multi-subscriber channels (`acp://`).
- **Typed Tool Contract**: one `execute` entry point with compiled JSON Schema validation/coercion, immutable per-request tool snapshots, typed structured/media results, deferred `tool_search` discovery, and native Model Context Protocol (MCP) **client** integration (tools plus resources; Nuo consumes MCP servers and does not export itself as one — ADR-0230, ADR-0234).

---

## Quick Start

### 1. Build

```bash
cargo build --release -p nuo
```

### 2. Start the Server (Optional / Headless & Container)

```bash
# Start background server
./target/release/nuo server start

# Or run foreground server service (containers / systemd)
./target/release/nuo server start --fg

# Inspect system status and active sessions
./target/release/nuo status

# Print connection bearer token
./target/release/nuo server token
```

### 3. Launch the Terminal Interface

```bash
# Launch interactive TUI (auto-starts/attaches to server)
./target/release/nuo

# Open the interactive thread picker, or attach to a thread by id (`-t` is the shorthand)
./target/release/nuo thread open
./target/release/nuo thread open <thread_id>
./target/release/nuo -t <thread_id>

# Run a headless one-shot prompt
./target/release/nuo --headless -p "Explain the Nuo project structure"
```

---

## CLI Cheatsheet

| Command | Description |
| :--- | :--- |
| `nuo` | Open interactive terminal interface (default) |
| `nuo -t [thread_id]` | Open the interactive thread picker, or attach to a thread by id |
| `nuo --resume` | Resume the most recent matching thread |
| `nuo --headless -p "<prompt>"` | Execute a headless one-shot agent task and stream the result |
| `nuo status [--watch\|--json\|--all\|--diagnostic]` | Check health, hosted threads, endpoint discovery, and diagnostics |
| `nuo server start [--fg] [--port <n>]` | Start the session server (detached background, or `--fg` for foreground) |
| `nuo server stop` | Gracefully drain and stop the session server |
| `nuo server reload` | Soft reload configuration and MCP/skills |
| `nuo server restart` | Restart or replace the session server instance |
| `nuo server status` | Show session server status and active sessions |
| `nuo server token` | Display current bearer authentication token |
| `nuo thread ls [--role <id>] [--workspace <path>]` | List thread history, optionally filtered by role and/or workspace |
| `nuo thread open [id]` | Open the interactive thread picker or attach by id |
| `nuo thread stop <id>` | Stop a hosted thread; history remains on disk |
| `nuo thread rm <id>` | Permanently delete a thread and its transcript |
| `nuo completions <shell>` | Print a shell completion script (bash, zsh, fish) |

---

## Documentation

- **[Getting Started](docs/tutorials/getting-started.md)**: build the workspace and run your first agent turn.
- **[How-To Guides](docs/how-to/index.md)**: build and run the binary, connect a provider, manage threads, and inspect usage.
- **[Architecture Overview](docs/explanation/architecture-overview.md)**: entity tiers, crate topology, and design rationale.
- **[Reference](docs/reference/lifecycle-and-action-semantics.md)**: lifecycle and action semantics.
- **[Terminal UI Reference](docs/reference/tui/index.md)**: viewport layout, visual language, modals, and input pipeline.
- **[Local Development](docs/dev/local-dev.md)**: run from source, the debug sandbox, rebuild/reload, and the unit tier.
- **[Subsystem Architecture](docs/dev/subsystems.md)**: workspace topology, crate boundaries, and architectural invariants.
