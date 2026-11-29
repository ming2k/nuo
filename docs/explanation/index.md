# Explanation

Discursive documentation that explains how and why Nuo is built the way it is. Read these to understand design rationale and boundaries, not to complete a task.

---

## Articles

| Article | Explains |
| :--- | :--- |
| [Architecture Overview](architecture-overview.md) | The entity tiers, crate topology, and subsystem boundaries behind the CLI and terminal. |
| [Context Engineering](context-engineering.md) | How the model's context is declared, measured, and kept honest: the five lifecycles, how to add a source, and what every guard enforces. |
| [The Terminal UI](tui.md) | The rendering philosophy, retained canvas diffing, and zero-layout-jitter zone design. |
| [The Security Model](security-model.md) | Why admission and enforcement are two phases, why policy is synchronous, and why the census counts lies rather than guaranteeing correctness. |
| [Terminal Shortcuts and Conflicts](terminal-shortcuts-and-conflicts.md) | Keyboard shortcut design trade-offs, POSIX line discipline collisions, and terminal emulator configurations. |
| [Interrupt Semantics](interrupt-semantics.md) | Signal propagation, turn interruption, and cooperative cancellation lifecycle. |
| [Command Records and Receipts](command-records-and-receipts.md) | Why only commands that change state are remembered, and where a report of the world's state goes instead. |
| [OpenCode Provider Integration](opencode-provider-integration.md) | Protocol contracts, session continuation, and tool execution topology. |

For the *why* behind each ratified decision, consult the [Architectural Decision Records](../adr/).
