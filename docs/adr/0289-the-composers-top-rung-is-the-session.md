---
id: ADR-0289
title: "The Composer's Top Rung Is the Session: Scaffolding Is a CLI Verb"
status: accepted
date: 2026-12-30
scope: server/nuo-server, tui/composer, tui/keymap, cli/nuo, docs/reference
superseded_by: null
negative_knowledge: true
---

# 0289. The Composer's Top Rung Is the Session: Scaffolding Is a CLI Verb

- **Status:** Accepted
- **Date:** 2026-12-30
- **Amends:** [ADR-0287](0287-the-composer-serves-the-threads-scope-ladder.md) §1 — the ladder loses its
  **project** rung, leaving thread ⊆ session. `/skills`, `/mcp` and `/init` leave the vocabulary.
- **Amended by:** [ADR-0290](0290-project-trust-is-a-thread-scoped-manager-not-a-setting.md) §1 — the
  `/trust`/`/untrust` carve-out is closed: both spellings are deleted and their capability moves to a
  thread-scoped **Workspace Trust** dialog, so the ladder has no exceptions left.
- **Related:** [ADR-0041](0041-thread-command-purity-viewport-workspace-separation-and-tab-management-topology.md)
  (workspace operations are not thread commands), [ADR-0286](0286-a-composer-spelling-names-an-operation-on-the-current-thread.md),
  [ADR-0149](0149-command-error-routing-transcript-purity-and-toast-notification.md) `[INV-CMD-12]`,
  [ADR-0045](0045-dynamic-port-sharing-palette-orthogonal-control-plane-and-server-lifecycle-handoff.md) `[INV-CMD-02]`

## Context and Problem Statement

ADR-0287 drew the composer's line at a three-rung ladder: the thread, its session, its project.
That left three spellings on the top rung — `/skills`, `/mcp`, `/init` — and the rung itself is
the problem, not the individual rows.

**A project is not a conversation.** Everything on the project rung mutates the workspace the
thread happens to be bound to: it writes `.nuo/` onto disk, or it grants trust that outlives the
thread. The thread is the *context* for those decisions, never their subject. That is the same
category error ADR-0041 wrote itself against when it evicted `/dashboard` and `/settings`: an
operator typing into a prompt box is talking to one agent, and a workspace mutation is a
different act with a different blast radius.

Two of the three were also the last members of a shape ADR-0287 called out and did not finish:
- `/mcp` was a `record_surface_only` **redirect** — it answered "open the MCP manager in the app
  that owns the modal (the TUI: `/mcp`)" and did nothing. Its real surface is the palette row
  that opens the dialog.
- `/skills` was a handler that rendered the skill catalog into a receipt *and* had a palette row
  that opens the same catalog as a browser. Two renderings, one question.

`/init` is different in kind: it writes files. There was no palette row for it, because a
file-creating operation is not a dialog.

## Decision Drivers

- **One subject per verb.** A workspace mutation's subject is the workspace; a composer spelling's
  subject is the thread. Keeping project rows meant the composer could not state either rule
  cleanly.
- **A redirect is not a command.** `/mcp`'s reply was "try the other window". The dispatcher's
  vocabulary is what a *machine* may ask; an answer that refuses to be a machine answer does not
  belong in it.
- **A file-creating operation belongs where files are created.** Scaffolding `.nuo/` is a host
  action an operator runs once, from a shell, in a directory — not a sentence typed at an agent
  that must already exist (with a session, a ledger, and a response channel) to serve it.
- **Nothing may be lost silently.** Every removal names its replacement, and the refusal hands the
  draft back (`[INV-CMD-12]`).

## Architectural Decisions

### 1. The ladder ends at the session (`[INV-CMD-14]`, revised again)

| Rung | What the composer may address | Spellings |
| :--- | :--- | :--- |
| **thread** | this thread's dialogue, context, model pin, role, history | `/compact` `/context` `/stats` `/trace` `/diff` `/undo` `/export` `/search` `/retry` `/fork` `/tree` `/models` `/language` `/threads` |
| **session** | this thread's runtime posture | `/tools` `/permissions` `/auto-approve` `/confinement` `/jobs` |

Everything else is a chord, a palette row, or a CLI verb. Twenty-two built-ins remain.

`/trust` and `/untrust` are reclassified onto the **session** rung rather than deleted (superseded
by [ADR-0290](0290-project-trust-is-a-thread-scoped-manager-not-a-setting.md), which deletes both
and builds the manager this paragraph's gap called for): the
handler's effect is `agent.set_workspace_security(…)` plus an MCP reconfigure — this running
agent's admission gate — and the durable grant is that posture's persisted form. They are also
the only surface for pre-emptive grant, `status`, and blanket revoke: the trust *review* scene
covers pending decisions only, so deleting the spelling would delete a security capability rather
than a word. That is a capability decision, and it is recorded here as one.

### 2. Three spellings retired, each naming where it went

| Retired | What it was | Replacement |
| :--- | :--- | :--- |
| `/skills` | the skill catalog as a receipt | palette → Skills (a browser over the same catalog) |
| `/mcp` | a redirect to the MCP dialog | palette → MCP |
| `/init`, `/setup` | wrote `.nuo/` from inside a session | **`nuo init [dir]`** — the same `init_nuo_config` helper, with no session at all |

`/setup` was `/init`'s compatibility alias; it retires with its target.

### 3. Scaffolding moves to the CLI, where it needs no session

`Mode::Init { dir }` parses `nuo init [dir]` and calls `nuo_server::product::project::init_nuo_config`
directly. The slash handler used to wrap that helper only to render "Created: …" into a
`CommandResult` — a session, a ledger row, and a `resp_tx` in service of printing two lines.

This is the general rule the ladder implies: **a workspace or host operation gets a CLI verb or a
palette surface; a conversation gets only what the conversation is about.** `/init` was the last
spelling that needed the exception.

### 4. Three palette rows lose their spelling hints

`OpenSkills`, `OpenMcp` (and the two `CommandSpec`s that exist for the MCP/skills dialogs) keep
their rows and their actions; `slash` becomes `None`. `every_palette_slash_hint_names_a_real_command`
already forces this — a hint that names a retired spelling fails the build's tests.

## Normative Invariants Established

- **`[INV-CMD-14]` (revises ADR-0287) The Composer Serves the Thread and Its Session** — a
  `/`-name may be admitted only if its operation lands inside this thread or its session's runtime
  posture, and the server executes it without client-specific knowledge. The project is addressed
  by the CLI or by a palette surface, never by a composer spelling. Enforced by
  `client_chrome_spellings_are_neither_completed_nor_routed`,
  `retired_lifecycle_spellings_are_not_admitted`, and
  `every_palette_slash_hint_names_a_real_command`.

## Consequences & Trade-offs

- **Positive**: the composer's vocabulary now has a one-line answer — *it addresses this agent*.
  Nothing on it can write a file or change a workspace.
- **Positive**: two redirects and one session-wrapping-a-`println!` are gone from the dispatcher;
  `nuo init` works with no server running.
- **Positive**: the ladder is short enough to state without a table.
- **Negative & incurred**: a TUI operator who wants the skill catalog or MCP list types one more
  step (palette). Accepted: both are browsers that were never thread operations, and their palette
  rows are one chord away.
- **Negative & incurred**: `/trust` and `/untrust` keep their spellings, which is an exception to
  the two-rung ladder. The follow-up that closes it is a **Project pane** in Settings (domain list,
  state, grant / deny / revoke); that is a surface to build, not a word to delete, and this ADR
  records the gap rather than papering over it.
- **Neutral**: `AgentResponse`/`AgentRequest` are unchanged; the `init` helper keeps its single
  definition in `nuo-server::product::project`.

## Discarded Alternatives & Negative Knowledge

### Alternative A — Keep the project rung

- **Why considered**: all three spellings were useful from inside a thread, and removing a rung is
  larger than removing three words.
- **Why rejected**: the rung is what makes the rule unstatable. "Thread ⊆ session ⊆ project" needs
  a paragraph and a rationale for why a *session* can mutate a *project*; "thread ⊆ session" needs
  one sentence, and the counter-examples (`/dashboard`, `/settings`) are already retired for the
  same reason.

### Alternative B — Retire `/skills` and `/mcp`, keep `/init` as the exception

- **Why considered**: `/init` writes files the thread's agent will read, so it looks thread-adjacent.
- **Why rejected**: adjacency is not subject-hood. The scaffold does not depend on any thread, and
  the helper it calls never needed a session — the slash command was a wrapper. Moving it to the
  CLI made the operation *smaller*.

### Alternative C — Delete `/trust` and `/untrust` too, for a two-rung ladder with no exception

- **Why considered**: the ladder would then be closed with no carve-out.
- **Why rejected**: it would delete the only surface for pre-emptive grants, `status`, and blanket
  revoke — a security capability, not a vocabulary entry. A carve-out with a named closure plan is
  better engineering than a closed rule with a hole in the product.

## Implementation

| # | Step | Invariant / gate |
| :--- | :--- | :--- |
| 1 | `Skills`, `Mcp`, `Init` (+ the `/setup` alias) leave `define_builtin_commands!`; their handlers and `surface()` arms go | `retired_lifecycle_spellings_are_not_admitted`, `commands_reference_table_matches_builtin_registry` |
| 2 | `Mode::Init { dir }` + `nuo init [dir]` calls `init_nuo_config` with no session | `init_verb_takes_an_optional_directory` |
| 3 | Three retired rows (`/skills`, `/mcp`, `/init`+`/setup`) naming the palette row and the CLI verb | `a_refusal_names_its_replacement`, `retired_lifecycle_spellings_point_at_their_chord` |
| 4 | `OpenSkills` / `OpenMcp` lose their `slash` hints | `every_palette_slash_hint_names_a_real_command` |
| 5 | `docs/reference/commands.md` loses four rows (three plus the `/setup` alias) and gains three retired ones | `commands_reference_table_matches_builtin_registry` |

Verification:

```bash
cargo nextest run --workspace --profile unit
cargo nextest run --workspace --profile integration
cargo nextest run -p nuo-tests --profile e2e
cargo clippy --workspace --all-targets
```

## Links

- Amends: [ADR-0287](0287-the-composer-serves-the-threads-scope-ladder.md) §1
- Applies: [ADR-0286](0286-a-composer-spelling-names-an-operation-on-the-current-thread.md),
  [ADR-0041](0041-thread-command-purity-viewport-workspace-separation-and-tab-management-topology.md),
  [ADR-0149](0149-command-error-routing-transcript-purity-and-toast-notification.md) `[INV-CMD-12]`
- Reference: `docs/reference/commands.md`, `crates/nuo/src/cli.rs`, `crates/nuo/src/shell/action_routes.rs`
