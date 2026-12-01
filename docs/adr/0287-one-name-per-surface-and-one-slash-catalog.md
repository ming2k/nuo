---
id: ADR-0287
title: "One Name per Surface and One Slash Catalog: Thread Verbs, Tab Verbs, and Provenance-Carrying Spellings"
status: accepted
date: 2026-12-01
scope: tui/keymap, tui/input, tui/palette, tui/overlays, docs/reference
superseded_by: null
amends:
  - "[ADR-0043](0043-thread-domain-nomenclature-unification-compact-tabbar-affordance-and-c-x-namespace-reorganization.md) (extends §1: `New Thread` names the entity, `Close Tab` names the container)"
  - "[ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md) (clarifies §1 `[INV-PLANE-01]`: client-owned workspace routes may exist in the routing table, never as a `CommandSpec.slash`)"
  - "[ADR-0252](0252-one-action-manifest-declared-primitives-and-compositions.md) (completes the retirement of the client registry's `slash:` column)"
negative_knowledge: true
---

# 0287. One Name per Surface and One Slash Catalog

- **Status**: Accepted
- **Date**: 2026-12-01
- **Amends**: [ADR-0043](0043-thread-domain-nomenclature-unification-compact-tabbar-affordance-and-c-x-namespace-reorganization.md),
  [ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md),
  [ADR-0252](0252-one-action-manifest-declared-primitives-and-compositions.md)
- **Related**: [ADR-0041](0041-thread-command-purity-viewport-workspace-separation-and-tab-management-topology.md),
  [ADR-0119](0119-slash-command-admission-thread-scoped-naming-server-authority-and-recoverable-rejection.md),
  [ADR-0286](0286-retire-the-shadow-key-table-and-declare-every-executable-chord-once.md),
  [ADR-0288](0288-help-is-a-contextual-card-and-a-peer-reference-tab.md)

---

## Context and Problem Statement

The product says it has one vocabulary. Measured against the declarations, it has
three partial vocabularies and several names that belong to the wrong noun.

### 1. A creation verb is named after its container

`Alt-t` runs `start_fresh_thread_bare` (`crates/nuo/src/shell/event_loop/actions/tabs.rs`):
it creates a **thread** and mounts it in a new tab. The registry called it
`New Tab` (`crates/nuo/src/shell/keymap/commands.rs`), which teaches the wrong
model: a tab with no thread is not something the user can create, and a reader
who wants a second conversation has no reason to expect “New Tab” to produce
one. The same ambiguity runs through `CommandId::NewTab`, the config key
`new_tab`, and `docs/reference/lifecycle-and-action-semantics.md`.

The container verb is a different verb: `Alt-w` closes the **tab** and detaches
the thread; it does not kill the thread. “Close Tab” is therefore correct while
“New Tab” is not. The asymmetry is real and must be named, not flattened.

### 2. A destination has two names and no owner

`CommandSpec.label` and `DialogKind::label()` / `SceneKind::label()` are
independent strings for the same destination. They have already drifted:

| Command row | Destination label | Same surface? |
| :--- | :--- | :--- |
| `OpenUsage` — “Usage Statistics” | `UsageStats` — “Usage stats” | yes |
| `OpenMcp` — “MCP Servers” | `Mcp` — “MCP servers” | yes |
| `OpenPortShare` — “Port & Remote Sharing” | `PortShare` — “Port & sharing” | yes |
| `OpenModels` — “Switch Model” | `Models` — “Switch model” | yes |
| `OpenThreadStats` — “Thread Stats” | `ThreadStats` — “Thread stats” | yes |
| `OpenSessionTrace` — “Session Trace” | `SessionTrace` — “Session trace” | yes |
| `OpenContextPlan` — “Context Plan” | `ContextPlan` — “Context plan” | yes |
| `NavigateSession` — “Session” | `Thread` — “Thread” | **no: wrong noun** |

No test compares the two tables, so a rename reaches one surface and not the
other. The Help reference, the palette, and the tab title can print three
different names for one place.

### 3. The slash vocabulary has four writers and dead spellings

A slash spelling can currently be declared in four places:

1. `action_routes::ROUTES` — the executable client routing table
   (`crates/nuo/src/shell/action_routes.rs`).
2. `Composition.slash` — the server action manifest
   (`crates/nuo-protocol/src/action.rs`, `crates/nuo-server/src/composition/thread_actions.rs`).
3. `BuiltinCmd` / `from_alias` — the server's built-in vocabulary
   (`crates/nuo-server/src/composition/startup.rs`).
4. `CommandSpec.slash` — a client registry alias
   (`crates/nuo/src/shell/keymap/commands.rs`), also used as the palette's
   search keyword (`crates/nuo/src/shell/palette/source.rs`).

The fourth writer is not a dispatcher. Several of its spellings are accepted by
neither the client router nor the server:

| `CommandSpec.slash` | In `ROUTES`? | In `BuiltinCmd` / alias? | Reachable from the composer? |
| :--- | :--- | :--- | :--- |
| `/focus` | no | no | **no** |
| `/interrupt` | no | no | **no** (console-only spelling) |
| `/kill` | no | no | **no** (console-only spelling) |
| `/send` | no | no | **no** (`Enter` is the verb) |
| `/steer` | no | no | **no** (`Enter` in steer mode) |
| `/history` | no | no | **no** (`Ctrl-r` is the verb) |
| `/queue` | no | no | **no** (`Ctrl-q` is the verb) |
| `/redraw` | no | no | **no** |
| `/queue block` | no | no | **no** |
| `/queue clear` | no | no | **no** |
| `/permissions clear` | no | no | **no** |
| `/session` | no | **alias → `/threads`** | yes, but as an alias, not a canonical row |

The Help card listed every one of these as if the composer accepted it. The
palette searched them. A user could read a spelling in the authoritative
shortcut surface and get nothing when they typed it.

Conversely, the real client-owned routes `/dashboard`, `/settings`, `/config`,
`/close`, `/logs`, `/ports`, and `/share` exist only in `ROUTES`; the registry
knows none of them, so an index built from `CommandSpec.slash` misses them. The
result is both a false positive and a false negative in the same list.

### 4. The ADRs disagree about client workspace routes

[ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md)
`[INV-PLANE-01]` says client workspace actions MUST NOT declare `slash:` triggers
in `COMMAND_REGISTRY`. [ADR-0252](0252-one-action-manifest-declared-primitives-and-compositions.md)
then introduced `ROUTES` with `RouteSource::ClientOnly` rows precisely so
`/dashboard` and `/settings` could remain client-owned without entering the
server harness. The code contains both: `ROUTES` owns the real client routes,
while `COMMAND_REGISTRY` still carries `/new`, `/exit`, and a dead alias set.
The distinction is sound; the ownership statement is not written down where the
compiler and the reference can read it.

---

## Decision Drivers

- **Name the entity, not the side effect.** `Alt-t` creates a thread; the tab is
  where it lands. `Alt-w` closes the container; the thread detaches. Both are
  correct only when the noun is the one the verb acts on.
- **One owner per name.** A destination owns its name. A command that opens it
  projects that name; it does not author a second one.
- **One owner per spelling.** A slash spelling is declared once, with its
  provenance and its reach. A spelling that no dispatcher accepts is a bug, not
  documentation.
- **Discovery is a projection, not a copy.** The palette, the Help card, the
  Help reference tab, and completions read the same catalog.
- **Break clean.** Delete the dead `slash:` column, delete the dead spellings,
  and make the config parser fail closed with a named replacement. Do not keep a
  silent alias because “someone might have it in a config”.

---

## Architectural Decisions

### 1. Thread verbs and tab verbs are two axes, and each label names its axis

| Axis | Verbs | Canonical labels | Behavior |
| :--- | :--- | :--- | :--- |
| **Thread** (entity) | create, fork, kill, interrupt, steer | `New Thread`, `Fork Thread`, `Kill Thread`, `Interrupt Task`, `Steer Now` | act on the conversation |
| **Tab** (container) | open, close, switch, history | `Close Tab`, `Switch Tab`, `Tab History Back`, `Tab History Forward` | act on the viewport |

`Alt-t` is a **thread** verb whose effect mounts a tab. Its canonical id is
`CommandId::NewThread`, its label is `New Thread`, and its description is
“Start a fresh thread in a new tab (Alt-t / /new)”. `CommandId::NewTab`,
`NewTab` in tests, the `new_tab` config key, and the “New Tab” label are
deleted.

`Alt-w` is a **tab** verb. It remains `CommandId::CloseTab` / `Close Tab`.
Renaming it to “Close Thread” would falsely imply termination; renaming it to
“Detach” would name the side effect instead of the operation the user
recognizes.

### 2. A destination owns its label; a command projects it

`CommandSpec` gains a target:

```rust
pub enum SurfaceTarget {
    Scene(SceneKind),
    Dialog(DialogKind),
}

pub struct CommandSpec {
    // ...
    /// The surface this command opens, when it opens one.
    pub target: Option<SurfaceTarget>,
    // label is a projection when target is Some
    pub label: &'static str,
}
```

The rule is mechanical, not editorial:

- When `target` is `Some`, `spec.label` MUST equal `target.label()`.
- When `target` is `None` (a verb, not a destination: `SendPrompt`,
  `CopySelection`, `Quit`, `NewThread`), the registry owns the label.
- `SceneKind::label()` and `DialogKind::label()` are the only definitions of a
  destination name. A dialog and its opening command cannot drift because there
  is only one string.

`NavigateSession` becomes `NavigateThread` (target `SceneKind::Thread`, label
“Thread”); the scene is a thread, not a session. “Session” remains the word for
the dashboard's multi-thread view and for network/auth sessions, where it is
accurate ([ADR-0043](0043-thread-domain-nomenclature-unification-compact-tabbar-affordance-and-c-x-namespace-reorganization.md)
§1 already draws that line).

The two Help surfaces illustrate the rule rather than excepting it:
`DialogKind::Help` and `SceneKind::Help` both label themselves `Help`. The card
and the reference tab are the same destination in two postures, so they share
one name; “shortcuts” and “keybindings” are search keywords, not a second label
([ADR-0288](0288-help-is-a-contextual-card-and-a-peer-reference-tab.md) §1).

### 3. Delete `CommandSpec.slash`; introduce one slash catalog

The catalog is a pure projection of the declarations that actually dispatch:

```rust
pub struct SlashEntry {
    pub spelling: &'static str,
    /// Exactly one canonical spelling per owner; aliases are canonical: false.
    pub canonical: bool,
    pub owner: SlashOwner,
    /// Every surface/layer that accepts this spelling.
    pub reach: &'static [SlashReach],
    pub summary: &'static str,
    /// Present when the spelling belongs to a client command.
    pub command: Option<CommandId>,
}

pub enum SlashOwner {
    /// A composition in the action manifest.
    Manifest(ActionId),
    /// A server built-in (canonical name; aliases point at their target).
    Builtin(BuiltinCmd),
    /// A client-owned workspace route with no server meaning.
    Client(CommandId),
    /// A dashboard-console command; never a composer spelling.
    Console(ConsoleCommand),
}

pub enum SlashReach {
    /// `action_routes::ROUTES` intercepts before the wire.
    ComposerRoute,
    /// The server's `BuiltinCmd::dispatch` answers it.
    ServerBuiltin,
    /// The dashboard console parser answers it.
    DashboardConsole,
}
```

`ROUTES` stays the executable client routing table. It is not duplicated: the
catalog reads its spellings and sources. `Composition.slash` and
`BuiltinCmd` stay the server's declarations. The catalog is the **discovery**
projection over all of them, not a fourth dispatcher.

Placement: `shell::slash_catalog` lives in the `nuo` client. It reads
`nuo_server::composition::startup::BuiltinCmd` exactly as the composer's
completion adapter already does; this introduces no new crate dependency and no
server-side awareness of the client. If the dependency direction is ever
tightened, the catalog's `Builtin` projection can move to a shared protocol
crate without changing its consumers.

The catalog obeys three rules:

1. **One owner per spelling.** A spelling appears once. `/models` has owner
   `Builtin(Models)` and reach `[ComposerRoute, ServerBuiltin]` because the
   client intercepts it and the server answers the surface handoff; the owner
   does not change. `/dashboard` has owner `Client(NavigateDashboard)` and reach
   `[ComposerRoute]`.
2. **Every advertised spelling resolves.** An entry with an empty `reach` is a
   compile-time or test-time failure. The dead spellings in the table above are
   either given a route or deleted.
3. **Aliases are entries, not second owners.** `/session` is
   `owner: Builtin(Threads), canonical: false`; it never appears as a canonical
   row and never as a `CommandSpec.slash`.

`CommandSpec.slash` is deleted. The palette's search keyword for a command is
composed from the catalog (`SlashCatalog::spellings_for(command)`), so search
still finds `/new` and `/exit` without a second authored field.
`keymap::find_by_slash` is deleted. It was a test-only command lookup fed by
the field this ADR removes; keeping it would require deleting the field and
leaving a function with nothing to read. The catalog is the discovery surface,
not a command registry, and no caller should mistake one for the other.

### 4. The dead spellings are resolved explicitly

| Spelling | Decision |
| :--- | :--- |
| `/focus` | **add** `ClientOnly` route → `ToggleFocusPlane` (focus is client state) |
| `/history` | **add** `ClientOnly` route → `OpenHistory` |
| `/queue` | **add** `ClientOnly` route → `OpenQueue` |
| `/redraw` | **add** `ClientOnly` route → `RedrawScreen` |
| `/queue block` | **add** `ClientOnly` route, `ArgsPolicy::ExactOnly` → `ToggleQueueBlock` |
| `/queue clear` | **add** `ClientOnly` route, `ArgsPolicy::ExactOnly` → `ClearQueue` |
| `/permissions clear` | **add** `ClientOnly` route, `ArgsPolicy::ExactOnly` → `PermissionsClearAll` |
| `/session` | keep as `Builtin(Threads)` alias; remove the registry slash and the canonical “Session” label |
| `/interrupt` | **delete** from the composer catalog; the dashboard console keeps its own `/interrupt` entry under `Console(ConsoleCommand::Interrupt)` |
| `/kill` | **delete** from the composer catalog; the console keeps `/kill` |
| `/send` | **delete** (`Enter` is the verb; a slash adds nothing) |
| `/steer` | **delete** (`Enter` in steer mode is the verb) |

Every other `CommandSpec.slash` is replaced by its manifest/builtin/route
projection. The migration table is the audit: after it, the set of
`CommandSpec.slash` values is empty, and the catalog is the only list.

### 5. Config keys follow the canonical name, and fail closed

`command_id_from_name` accepts `new_thread` / `new-thread` for
`CommandId::NewThread`. `new_tab` is **not** a silent alias: the config parser
returns a typed diagnostic naming `new_thread`, so a user who upgrades sees the
fix instead of a binding that quietly stopped working. The same rule applies to
every renamed command: the canonical name is the only accepted spelling; a
retired name is an error with a replacement, never a fallback.

### 6. Every consumer reads the catalog

- **Palette**: command entries use `spec.target` for the title when present, and
  `SlashCatalog::spellings_for(spec.id)` for keywords.
- **Help card / reference tab**: the Slash section is `SlashCatalog::all()`,
  grouped by owner and reach
  ([ADR-0288](0288-help-is-a-contextual-card-and-a-peer-reference-tab.md)).
- **Completion**: the composer asks the same catalog (the server-owned
  completion list remains the wire authority; the catalog's `ServerBuiltin`
  reach is the client-side projection of it).
- **Docs**: the living reference's chord and slash tables are generated from,
  or compared against, the declarations. No hand-written third list.

---

## Normative Invariants

- **[INV-CMD-14] One slash catalog with provenance and reach**: every slash
  spelling the client can display MUST have exactly one owner
  (`Manifest`, `Builtin`, `Client`, or `Console`) and at least one declared
  reach (`ComposerRoute`, `ServerBuiltin`, or `DashboardConsole`). A spelling
  with no reach MUST NOT be displayed. A spelling MUST NOT have two owners.
  `CommandSpec` MUST NOT declare a slash spelling. Enforced by
  `governance::slash_catalog::one_owner_per_spelling`,
  `governance::slash_catalog::every_advertised_spelling_resolves`, and
  `governance::slash_catalog::no_command_spec_declares_slash`.
- **[INV-CMD-15] One label owner per surface**: a destination's name is owned by
  `SceneKind::label()` or `DialogKind::label()`. A `CommandSpec` with a
  `target` MUST project that label; it MUST NOT contain an independent copy.
  A command without a target owns its own label. Enforced by
  `governance::labels::command_labels_project_their_destination` and
  `governance::labels::destination_labels_are_unique`.
- **[INV-CMD-04] (reaffirms ADR-0119) One owner for the vocabulary**: the slash
  vocabulary has one owner per spelling; aliases are entries that point at a
  canonical owner, never a second declaration.
- **[INV-CMD-01] (reaffirms ADR-0041, as amended by ADR-0252) Hermetic Thread
  Slash Commands**: client workspace routes (`/dashboard`, `/settings`,
  `/close`, `/help`) are `RouteSource::ClientOnly` routes. They MUST NOT enter
  the server harness or `BuiltinCmd`, and they MUST NOT be authored as
  `CommandSpec.slash`.
- **[INV-THREAD-02] (reaffirms ADR-0043) Canonical Thread Nomenclature**:
  “thread” is the conversation entity; “tab” is the viewport container.
  Creation is `New Thread`; closure of the container is `Close Tab`. The two
  words are not interchangeable.

---

## Consequences & Trade-offs

- **Positive**
  - The Help reference and the palette can no longer advertise a spelling that
    does nothing. The dead `/interrupt`, `/kill`, `/send`, `/steer`, `/history`,
    `/queue`, `/redraw`, and multi-word aliases are either routed or gone.
  - Destination names cannot drift: “Usage stats” is one string, printed by the
    dialog, the palette, and the reference.
  - `Alt-t` teaches the right model. A user asking “how do I start another
    conversation?” finds “New Thread”, not “New Tab”.
  - The catalog carries provenance, so the reference can say *who* answers a
    spelling (manifest, builtin, client workspace, or console) instead of
    implying every `/` word is a thread command.
  - Deleting `CommandSpec.slash` removes one entire writer and its stale rows.
- **Negative & Incurred Costs**
  - `CommandId::NewTab` → `NewThread` touches tests, config parsing, docs, and
    the palette's entry keys. The compiler finds most of it; the docs need the
    same sweep.
  - The catalog adds a projection module and a set of governance tests. That is
    the price of one owner; the alternative is four writers that already
    disagree.
  - `new_tab` configs fail closed with a diagnostic. Users must edit one line.
    That is deliberate: a silent fallback would hide the rename and preserve the
    wrong noun in the config forever.
  - Some verbs lose a slash spelling (`/send`, `/steer`, `/interrupt`, `/kill`).
    They keep their canonical chords (`Enter`, `Esc`, `Esc Esc`) and their
    scene-verb rows; the slash was a second spelling of the same action, not a
    second action.
- **Migration**
  1. Rename `CommandId::NewTab` → `NewThread`; update labels, tests, config
     names, and living docs.
  2. Add `SurfaceTarget` to `CommandSpec`; make dialog/scene-opening commands
     project `target.label()`; correct every drifted label.
  3. Add `SlashCatalog`; project `ROUTES`, manifest compositions,
     `BuiltinCmd`, and console commands; delete `CommandSpec.slash`.
  4. Apply the dead-spelling disposition table; add the seven client routes.
  5. Move palette keywords to the catalog; remove the `slash` field from every
     spec and test fixture.
  6. Add the governance tests; update `docs/reference/commands.md` to point at
     the catalog rather than restating it.

---

## Rejected Alternatives & Negative Knowledge

1. **Keep `New Tab` because the tab is what the user sees.** Rejected: the user
   sees a tab *because* a thread was created in it. Naming the creation after
   its container hides the only noun that explains what the action is for.
2. **Rename `Close Tab` to `Close Thread` for symmetry.** Rejected: closing a
   tab detaches; it does not terminate. “Close Thread” would promise a kill
   that does not happen, and the real kill verb (`Kill Thread`) already exists.
3. **Keep `CommandSpec.slash` and union it in the Help/palette renderer.**
   Rejected: that is the current four-writer defect. A renderer-local union
   cannot prove reachability, and it hides dead spellings inside a list that
   looks authoritative.
4. **Add `/interrupt`, `/kill`, `/send`, and `/steer` to `BuiltinCmd` so the
   existing labels become true.** Rejected: these are chords/modes, not
   thread-domain slash commands. Adding server handlers would grow the
   vocabulary to preserve a documentation mistake and would blur
   `[INV-CMD-01]`.
5. **Extend the old `find_by_slash` so one lookup serves both discovery and
   execution.** Rejected: it was a command lookup fed by the deleted
   `CommandSpec.slash`; client workspace routes have no `CommandSpec` and no
   server meaning. Making it return a command would either invent a spec or
   conflate the discovery catalog with the command registry.
6. **Keep `new_tab` as a silent config alias.** Rejected: it preserves the
   wrong noun in the one place a user is most likely to copy. A fail-closed
   diagnostic with the replacement is the clean break.
7. **Let aliases be canonical rows (`/session` next to `/threads`).** Rejected:
   two canonical spellings for one command make the reference ambiguous and
   make “canonical” meaningless. Aliases stay visible as aliases.

---

## Acceptance Gates

- `one_owner_per_spelling`: the catalog map is `spelling -> owner`; a duplicate
  owner fails.
- `every_advertised_spelling_resolves`: every catalog entry has at least one
  reach; a route source resolves to a live route; a manifest owner resolves to
  a composition whose `slash` is the spelling; a builtin owner resolves through
  `BuiltinCmd::from_slash`.
- `no_command_spec_declares_slash`: a source scan fails if `slash:` reappears in
  `COMMAND_REGISTRY`.
- `command_labels_project_their_destination`: every `CommandSpec` with a
  `target` has `label == target.label()`.
- `destination_labels_are_unique`: no two distinct `SceneKind`/`DialogKind`
  variants share a label.
- `removed_spellings_are_not_advertised`: `/send`, `/steer`, `/interrupt`, and
  `/kill` are absent from the composer catalog; `/interrupt` and `/kill` remain
  present with `Console` reach.
- `renamed_config_keys_fail_closed`: `new_tab` is rejected with a diagnostic
  naming `new_thread`; `new_thread` resolves.
