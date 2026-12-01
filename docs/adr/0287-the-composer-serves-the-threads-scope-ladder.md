---
id: ADR-0287
title: "The Composer Serves the Thread's Scope Ladder: Thread, Session, Project"
status: accepted
date: 2026-12-30
scope: protocol/nuo-protocol, server/nuo-server, tui/composer, tui/keymap, tui/event-loop, docs/reference
superseded_by: null
negative_knowledge: true
---

# 0287. The Composer Serves the Thread's Scope Ladder: Thread, Session, Project

- **Status:** Accepted
- **Date:** 2026-12-30
- **Amends:** [ADR-0286](0286-a-composer-spelling-names-an-operation-on-the-current-thread.md) §1 —
  "the current thread is the subject" becomes a **ladder** (thread ⊆ session ⊆ project) with a
  closed list above it; §5's roster of surface spellings shrinks accordingly.
  [ADR-0041](0041-thread-command-purity-viewport-workspace-separation-and-tab-management-topology.md)
  `[INV-CMD-01]` and `[INV-ROUTER-01]` become a refusal table rather than an interception table.
- **Amended by:** [ADR-0289](0289-the-composers-top-rung-is-the-session.md) §1 — the ladder loses its
  **project** rung: `/skills`, `/mcp` and `/init` leave the vocabulary (scaffolding becomes
  `nuo init`), and `/trust`/`/untrust` are reclassified onto the session rung with a named gap.
- **Related:** [ADR-0045](0045-dynamic-port-sharing-palette-orthogonal-control-plane-and-server-lifecycle-handoff.md)
  `[INV-CMD-02]` (host networking is never a slash command — until now it was `/port`),
  [ADR-0131](0131-help-dialog-architecture-tabbar-status-cluster-and-model-bar-purification.md) (`F1`),
  [ADR-0140](0140-command-effect-classes-readings-are-receipts-not-records.md),
  [ADR-0149](0149-command-error-routing-transcript-purity-and-toast-notification.md) `[INV-CMD-12]`

## Context and Problem Statement

ADR-0286 deleted thread lifecycle from the composer vocabulary and left everything else alone.
The rule it stated — *a spelling must name an operation whose subject is the current thread* —
was enough to condemn `/new` and `/exit`, and it left an uncomfortable remainder: the client's
own chrome was still spellable.

Measured on the tree at that point, the composer's table claimed **fourteen** rows, and five of
them named nothing about the thread:

| Row | What it actually addresses |
| :--- | :--- |
| `/dashboard`, `/settings` (+`/config`) | another **tab kind** — the thread is gone when it runs |
| `/close` | the **viewport** (ADR-0038: a close is a detach) |
| `/notices`, `/logs` | the **client's** disclosure log (ADR-0121) |
| `/port`, `/ports`, `/share` | the **host's** networking — already forbidden by ADR-0045 `[INV-CMD-02]`, and shipped anyway |
| `/help` | the **client's** keymap and command index |
| `/usage`, `/quota`, `/quotas` | the **account's** telemetry |
| `/connections` | **host-wide** credentials |

Three of those are worse than "off-scope": they are stubs. The server handlers for `/usage` and
`/quotas` only answered "open the terminal app and run `/usage` there"; `/connections` and
`/models` are `record_surface_only` shells that exist so a non-TUI client is not silently
ignored. A vocabulary half of which is a redirect is not a vocabulary.

The remaining question is where the line actually is. "The current thread" is too narrow: a
thread is bound to a session (its model pin, tool enablement, permission rules, posture) and to
a project (its workspace, skills, MCP servers, trust). An operator working inside a thread
legitimately reaches all three. It is not bound to the client's tab strip, the account's
invoice, or the host's listening ports.

## Decision Drivers

- **Responsibility, not convenience.** The failure mode being prevented is the composer becoming
  a launcher for the whole application, which is what `/dashboard` in a prompt box already was
  (ADR-0041's own recorded complaint).
- **A shell is not a command.** A spelling whose server handler only tells the user to try
  elsewhere is a redirect, and a redirect in the command table teaches the wrong mental model.
- **Chords must be first-class, not fallbacks.** `Alt-0`, `Alt-,`, `Alt-w`, `Alt-o`, `F1` are the
  designed surfaces for the client's own planes; a spelling that duplicates them splits the
  discovery story in two.
- **Nothing may be silently lost.** Every removal names the gesture that replaced it, and the
  refusal hands the draft back (`[INV-CMD-12]`).

## Architectural Decisions

### 1. The ladder: thread ⊆ session ⊆ project (`[INV-CMD-14]`, revised)

A `/`-prefixed spelling may be admitted by the composer **iff** the operation it names lands
inside one of these three scopes of the thread in this tab, **and** the server can execute it
with no client-specific knowledge:

| Rung | What the composer may address | Spellings |
| :--- | :--- | :--- |
| **thread** | this thread's dialogue, context, model pin, role, history | `/compact`, `/context`, `/stats`, `/trace`, `/diff`, `/undo`, `/export`, `/search`, `/retry`, `/fork`, `/tree`, `/models`, `/language`, `/threads` |
| **session** | this thread's runtime posture | `/tools`, `/permissions`, `/auto-approve`, `/confinement`, `/jobs` |
| **project** | the workspace this thread is bound to | `/skills`, `/mcp`, `/trust`, `/untrust`, `/init` |

Everything above the project rung is **out**: the client's tab strip, the client's own log and
keymap, the host, the account. Those are chords and palette rows.

`/threads` is on the ladder deliberately: it is the only spelling that addresses *which thread
this tab is hosting*, which is the tab's thread identity rather than its chrome. Its `<id>`
argument (ADR-0286 §3) keeps the "jump to the id I pasted" affordance that a picker cannot
express.

### 2. Nine spellings retired, each naming its gesture

| Retired | Scope it belonged to | Replacement |
| :--- | :--- | :--- |
| `/dashboard` | tab kind | `Alt-0` / palette |
| `/settings`, `/config` | tab kind | `Alt-,` / palette |
| `/close` | viewport | `Alt-w` |
| `/notices`, `/logs` | client log | `Alt-o` |
| `/port`, `/ports`, `/share` | host | palette (and `[INV-CMD-02]` finally holds) |
| `/help` | client keymap | `F1` / `Alt-h` |
| `/usage` | account | palette (thread accounting is `/stats`) |
| `/quota`, `/quotas` | account | palette |
| `/connections` | host-wide credentials | palette, or `a` in the model picker |

They are **deleted from `define_builtin_commands!` as well as from the route table**. Keeping a
server command the TUI refuses would make the client hold an opinion the dispatcher does not
(`a_retired_spelling_is_not_admitted_by_the_dispatcher`), and the four that survive as server
builtins would be exactly the redirect shells this ADR condemns.

`/models` stays, and the distinction is the point: it opens the picker for *this thread's* model
pin (ADR-0277), while `/connections` manages host-wide credentials. Same modal family, different
scope.

### 3. Refusal is the mechanism, and it is already built

No new machinery: `RouteSource::Retired { guidance }` + `RouteTarget::Refused` produce
`InputAction::RetiredSlash`, which dispatches nothing, records a notice naming the replacement,
and hands the draft back whole (`[INV-CMD-12]`). ADR-0286 built it for three spellings; this ADR
adds nine rows to the same table. `[INV-ROUTER-01]`'s "non-destructive interception with
guidance" is now the *only* behaviour a client-owned workspace spelling can have.

### 4. Presentation stops advertising what the composer refuses

Every removed spelling loses its `CommandSpec::slash` hint (`/notices`, `/port`, `/usage`,
`/quotas`, `/connections`) and its on-screen guidance. The model picker's empty state said
`Add a connection via /connections`; it now says `Add a connection with a`. The two
"no provider configured" messages the server emits became client-neutral ("Add a provider
connection"), because the same string is rendered by clients that have no palette.

`every_palette_slash_hint_names_a_real_command` is what forces this: a hint is a promise that
the spelling works.

## Normative Invariants Established

- **`[INV-CMD-14]` (revises ADR-0286) The Composer Serves the Thread's Scope Ladder** — a
  `/`-name may be admitted only if its operation lands inside the thread, its session, or its
  project, and the server executes it without client-specific knowledge. The client's planes
  (tab strip, notice log, help/keymap), the host, and the account are named as outside the
  ladder. Enforced by `client_chrome_spellings_are_neither_completed_nor_routed`,
  `retired_lifecycle_spellings_are_not_admitted`, and
  `every_palette_slash_hint_names_a_real_command`.
- **`[INV-ROUTER-01]` (restates ADR-0041) A Refused Spelling Is Never Silent** — a client-owned
  workspace spelling is refused with guidance that names its chord, never executed and never
  forwarded as prose. Enforced by `a_refusal_names_its_replacement` and
  `retired_lifecycle_spellings_point_at_their_chord`.

## Consequences & Trade-offs

- **Positive**: the composer's vocabulary is now a statement about the thread. Anything an
  operator types into a prompt box lands in the thread, its session, or its project — and the
  refusal says where the rest went.
- **Positive**: `[INV-CMD-02]` finally holds. `/port` shipped for as long as it did because no
  gate connected that invariant to the route table; the retired table is now where a
  "host infrastructure" spelling would have to declare itself.
- **Positive**: four redirect shells are gone from the dispatcher, so a non-TUI client no longer
  gets "open the terminal app and run `/usage` there" for a command that does nothing.
- **Negative & incurred**: a headless or web client loses `/usage`, `/quotas`, `/connections`
  and `/help` as spellings. Each had a *client surface* as its only real answer, so nothing
  becomes unreachable that was not already unreachable there — but the redirect is gone too, and
  a client that cannot render the overlay now has no answer at all. Accepted: the honest answer
  to "show me usage" is an overlay this process does not have.
- **Negative & incurred**: nine more rows in the retired table. The table is the retirement
  registry, and it is bounded by the client's chrome, which does not grow quickly.
- **Neutral**: `InputAction::NavigateDashboard`, `NavigateSettings`, `CloseTab`, `OpenNotices`,
  `OpenPortPalette`, `OpenHelp`, `OpenUsage`, `OpenQuotas`, `OpenConnections` all keep their
  producers (chords and palette), so no action was orphaned by the deletion.

## Discarded Alternatives & Negative Knowledge

### Alternative A — Keep the spellings as `ClientOnly` interceptions

- **Why considered**: zero capability loss, and ADR-0041 `[INV-ROUTER-01]` explicitly asked for a
  *non-destructive interception* of workspace spellings rather than a hard failure.
- **Why rejected**: an interception that *executes* is not an interception — and executing is
  what these rows did. `/dashboard` in a prompt box navigated, which is exactly the "context
  eviction" ADR-0041 was written against. The refusal table is the mechanism `[INV-ROUTER-01]`
  actually described.

### Alternative B — Retire the client spellings but keep the server builtins

- **Why considered**: a non-TUI client has no palette, so `/usage` may be its only entry point.
- **Why rejected**: the four server handlers are `record_surface_only` redirects. Keeping them
  to serve a client that cannot render the surface is keeping a message that says "not here".
  The completion catalog is the machine-readable vocabulary; a command that answers "install the
  other client" is not.

### Alternative C — Move `/help` to forwarding, not refusal

- **Why considered**: the server's `/help` reply is a plain command list, which is useful to any
  client; refusing it in the TUI while leaving it dispatchable would need a gate exception.
- **Why rejected**: the TUI has a strictly better surface (`F1`/`Alt-h` renders the keymap *and*
  the command index), and an exception to
  `a_retired_spelling_is_not_admitted_by_the_dispatcher` would be the first hole in the rule
  that keeps a client refusal from shadowing a live command.

### Alternative D — Keep `/usage` because operators type it constantly

- **Why considered**: it is muscle memory, and the overlay it opens is real.
- **Why rejected**: the palette row is one keystroke away (`Ctrl-Shift-p`, then "usage"), and
  typing a command whose *scope* is the account from a prompt box that talks to one thread is
  the exact category error this ADR exists to remove — the same argument that retired `/dashboard`.

## Implementation

| # | Step | Invariant / gate |
| :--- | :--- | :--- |
| 1 | Delete `Connections`, `Usage`, `Quotas`, `Help` from `define_builtin_commands!`; their handlers (`commands::usage`, `commands::quota`, `commands::help`) go with them | `retired_lifecycle_spellings_are_not_admitted`, `commands_reference_table_matches_builtin_registry` |
| 2 | Nine retired rows in `action_routes`, each naming its chord or palette row | `a_refusal_names_its_replacement`, `retired_lifecycle_spellings_point_at_their_chord` |
| 3 | Five `CommandSpec::slash` hints and the model picker's empty-state copy stop advertising them | `every_palette_slash_hint_names_a_real_command` |
| 4 | The two "no provider configured" messages become client-neutral | — (wording is a contract; no gate can decide it) |
| 5 | `docs/reference/commands.md` loses four rows and gains nine retired ones | `commands_reference_table_matches_builtin_registry` |

Verification:

```bash
cargo nextest run --workspace --profile unit
cargo nextest run --workspace --profile integration
cargo nextest run -p nuo-tests --profile e2e
cargo clippy --workspace --all-targets
```

## Links

- Amends: [ADR-0286](0286-a-composer-spelling-names-an-operation-on-the-current-thread.md) §1, §5
- Applies: [ADR-0045](0045-dynamic-port-sharing-palette-orthogonal-control-plane-and-server-lifecycle-handoff.md) `[INV-CMD-02]`,
  [ADR-0131](0131-help-dialog-architecture-tabbar-status-cluster-and-model-bar-purification.md),
  [ADR-0149](0149-command-error-routing-transcript-purity-and-toast-notification.md) `[INV-CMD-12]`
- Reference: `docs/reference/commands.md` (the retired table), `crates/nuo/src/shell/action_routes.rs`
