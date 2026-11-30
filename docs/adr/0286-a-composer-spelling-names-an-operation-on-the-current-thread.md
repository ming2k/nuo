---
id: ADR-0286
title: "A Composer Spelling Names an Operation on the Current Thread"
status: accepted
date: 2026-12-28
scope: protocol/nuo-protocol, tool/completion, server/nuo-server, tui/composer, tui/input, tui/event-loop, tui/keymap, docs/reference
superseded_by: null
negative_knowledge: true
---

# 0286. A Composer Spelling Names an Operation on the Current Thread

- **Status:** Accepted
- **Date:** 2026-12-28
- **Amends:** [ADR-0252](0252-one-action-manifest-declared-primitives-and-compositions.md) §5 and §7
  (the five "create a thread" triggers collapse to three; the manifest's `slash` for
  `thread.start_fresh` goes away), §2 (`SessionControl` keeps one producer, `/fork`);
  [ADR-0119](0119-slash-command-admission-thread-scoped-naming-server-authority-and-recoverable-rejection.md) §2b
  (the alias axis joins the "one owner" rule);
  [ADR-0041](0041-thread-command-purity-viewport-workspace-separation-and-tab-management-topology.md)
  `[INV-CMD-01]` (thread purity is now a *subject* test, not a list of exemptions)
- **Amended by:** [ADR-0287](0287-the-composer-serves-the-threads-scope-ladder.md) §1, §5 — the subject
  test becomes a scope ladder (thread ⊆ session ⊆ project), and nine client-chrome spellings leave the
  roster this ADR left behind (`/dashboard`, `/settings`, `/close`, `/notices`, `/port`, `/help`,
  `/usage`, `/quotas`, `/connections`).
- **Related:** [ADR-0140](0140-command-effect-classes-readings-are-receipts-not-records.md),
  [ADR-0149](0149-command-error-routing-transcript-purity-and-toast-notification.md)
  (`[INV-CMD-12]` supplies the refusal's recovery rule),
  [ADR-0251](0251-multiplexed-thread-sessions-and-resident-per-thread-workspaces.md),
  [ADR-0253](0253-one-owner-per-field-thread-instance-and-viewport.md) §5

## Context and Problem Statement

ADR-0252 gave the composer one table (`action_routes::ROUTES`) and one rule per row: a
spelling either projects a manifest composition, or the client owns it, or it crosses the wire
with no local surface. That was a real improvement over a hand-written `match`, and it left
one question unasked: **which capabilities may be spelled at all?**

The question was already answered in practice, three different ways, for the same three
capabilities.

### 1. `/new` — one action, three mechanisms, no subject

`thread.start_fresh` is a `SessionControl` composition with four declared steps
(`create → bind_workspace → inherit_posture → switch_foreground`). `Composition::steps` has no
executor: it is read only by the class-derivation in the protocol's tests. The actual behaviour
was:

| Trigger | Mechanism | Opening prompt |
| :--- | :--- | :--- |
| `Alt-t` / `TabBar +` / palette / help portal, non-empty thread | `Subscribe(New)` over the multiplex (ADR-0251) | dropped |
| Same triggers, empty thread | `SlashCommand("/new")` → server `session.reset()` in place | dropped |
| Composer `/new <prompt>` | the **client** split the arguments, subscribed, and queued the prompt on `pending_prompts` | carried |
| Composer `/new <prompt>` from any other client | server `start_fresh_session` recorded the command and **ignored the argument** | silently lost |

So one action had two execution paths, chosen by a client-side emptiness test, plus a third
shape that only the TUI's composer could produce. The server — which ADR-0252 §1 says owns
every composition — could not perform `thread.start_fresh` at all: `session.reset()` is not
`create + switch_foreground`, and `/new <prompt>` from a web or ACP client discarded the
prompt because the *client* was the only implementation of the argument form.

### 2. `/exit` — a command whose payload was an instruction to the front end

The composer route answered `/exit` with `InputAction::Quit` → `ActionFlow::Exit`: a
non-destructive client detach that leaves the thread running (ADR-0038 `[INV-ACTION-02]`).
The server's `/exit` handler emitted `AgentResponse::Exit`, a wire frame whose entire content
is "client, stop". The manifest declared `/exit` as `thread.end_foreground` with steps
`[thread.end]`, and nothing performed `thread.end`.

Three layers, three meanings, one spelling — and the gate that should have caught it
(`a_manifest_route_names_its_own_composition`) compares only the action id and the canonical
spelling, so the client's *behaviour* was never checked against the declaration.

### 3. `/resume` — an alias set split across layers

`BuiltinCmd::from_alias` mapped `/resume | /session | /sessions → /threads`, and the client's
route table claimed `/threads` and `/sessions`. Therefore:

- `/sessions` was answered locally (`OpenSessions`), producing **no wire frame**;
- `/resume` and `/session` travelled to the server, which answered with
  `ThreadsOverview` + `OpenThreadsPanel`.

One action, two mechanisms, decided by which layer saw the draft first. This is precisely the
drift ADR-0119 §2b removed for command *names*, reappearing on the alias axis, invisible
because the gates compare canonical spellings only.

A fourth defect fell out of the same audit: `/threads <id>` — a documented signature
(`usage: ["/threads", "/threads <id>"]`, implemented in the handler as `SessionRoute::Open`) —
could never reach the handler from the composer, because the route was `ArgsPolicy::Any` with a
target that discarded the draft. The only working "open thread by id" input was `/resume <id>`,
through a client-side special case in `handle_send_slash`.

### Why "the client may own it" was not enough

ADR-0199-style allowances (`ClientOnly { reason }`) answer *who performs it*. They do not
answer *whether the composer is the right surface*, and the three defects above all trace to
that missing question. Meanwhile the same audit found a **fourth** copy of the vocabulary:
`keymap::CommandSpec::slash`, the palette's "you can also type this" hint, advertised
`/kill`, `/send`, `/steer`, `/history`, `/focus`, `/interrupt`, `/queue`, `/queue block`,
`/queue clear`, `/redraw` and the retired `/session` — eleven spellings that no dispatcher
admits and no route claims. It is presentation-only, which is exactly why it drifted: nothing
dispatches through it, so nothing failed when it lied.

## Decision Drivers

- **A command needs a subject.** The composer's `/` grammar is a sentence about the thread you
  are in. If removing "this thread" from the operation leaves the operation meaningful, the
  grammar is being misused.
- **One action, one mechanism.** A spelling whose outcome depends on which layer saw it is
  worse than an absent spelling: it makes the client an invisible parameter of semantics.
- **A removed capability must still be answerable.** Muscle memory is a real interface. The
  question "what happened to `/new`?" must have an answer in the product, not a changelog hunt.
- **Presentation may not invent vocabulary.** A palette hint, a help index, or a completion row
  is a promise that the spelling exists.
- **Errors are recoverable when nothing happened** (ADR-0119 §3, `[INV-CMD-12]`).

## Architectural Decisions

### 1. The line: a composer spelling names an operation on the current thread (`[INV-CMD-14]`)

A `/`-prefixed name may be admitted by the composer **iff** the operation it names takes the
current thread — its history, model, context, tools, role, permissions, or session — as its
subject, and the server can execute it with no client-specific knowledge.

| Spelling | Subject | Verdict |
| :--- | :--- | :--- |
| `/compact`, `/undo`, `/retry`, `/fork`, `/role`, `/trust`, `/search`, `/export`, `/tree` | this thread | **admitted** |
| `/models`, `/tools`, `/connections`, `/permissions`, `/skills`, `/mcp`, `/usage`, `/quota`, `/stats`, `/trace`, `/context` | this thread's model / tools / config, presented by a client surface | **admitted** (`Authority::Surface`) |
| `/threads` | the thread **set** | admitted as the one listing/resume surface; its argument form is honoured |
| `/new` | none — it *mints* the subject | **retired** |
| `/exit` | none — the payload was an instruction to the client | **retired** |
| `/resume`, `/session`, `/sessions` | another thread, as aliases of `/threads` | **retired** |

`/threads` is the deliberate exception and it is stated as one: it is a *reading over the
thread set* with a *resume* verb, the rows come from a server query, and the picker is a client
dialog — the `Authority::Surface` shape ADR-0252 §1 already declares. It stays because a
terminal operator must be able to jump to a thread by a prefix they already know, and because
the alternative (a chord plus a fuzzy picker) cannot express "the id I pasted".

### 2. Retirement is a declared refusal, not an unknown command

`RouteSource::Retired { guidance }` + `RouteTarget::Refused` produce
`InputAction::RetiredSlash { draft, guidance }`. The client:

1. dispatches **nothing** (no wire frame, no transcript row, no model turn);
2. records a `ClientNotice::RetiredSlash` naming the gesture that replaced the spelling;
3. hands the **whole draft** back to the composer through `[INV-CMD-12]`'s recovery rule, so
   `/new optimize memory allocations` loses neither the word nor the arguments.

A refusal is not a typo, so it is not answered with "did you mean …?": `/new` is a *known*
name that was *removed*, and a did-you-mean would steer at nothing.

### 3. The alias set is one fact, checked in one place (`[INV-VERB-03]`, extended)

A client route that presents a command must claim **every** alias the dispatcher declares for
that command. This is the gate that would have caught `/sessions`-local/`/resume-remote`, and it
is checked by `a_route_covers_every_alias_of_the_command_it_presents`. The alias family for
`/threads` was deleted rather than projected, because an alias is a *dispatch* spelling and the
client's route already owns the surface.

`/threads <id>` is now `ArgsPolicy::Any` with an argument-aware target
(`InputAction::OpenThreadById`), sharing one implementation with the picker's Enter key
(`switch_to_thread`). ADR-0252 §4's "arguments are never silently dropped" is thereby true for
the row, instead of true for the manifest and false for the client.

The TUI and a headless client reach that destination by different mechanisms, and that is the
one asymmetry this ADR keeps: the TUI *subscribes* the target as a second resident thread and
leaves the source tab open (ADR-0251 multiplexing), while the server command *opens* it into the
single hosted session and emits `ConversationReplaced`. Both mean "I am now looking at that
thread"; only the TUI can afford to keep the one it left. Collapsing them would mean giving up
resident tabs, so the asymmetry is declared here rather than removed.

### 4. `thread.start_fresh` becomes the client's, fully

Deleting the spelling left the composition with no server-side implementation at all, so it is
now performed by one mechanism: `Subscribe(New)` on the resident multiplexed connection. An empty
foreground thread is *recycled* — its id is parked on `SessionState::replace_empty_thread` and
consumed by `apply_thread_subscribed`, which hands the tab to the new thread and discards the
empty one. The delete cannot precede the subscribe: a refused subscribe would otherwise leave
the operator with no thread at all — and the parked id is re-checked against the emptiness
predicate before it is discarded, because a keystroke can land in the window between the
subscribe and its acknowledgement.

`session.reset()` survives in exactly one place: `/role <id> --new`, where minting a thread is a
consequence of re-staffing the agent and the client rebases the tab from `ConversationCleared`.
That path is server-executed, client-independent, and already declared (`SessionControl` on the
`--new` verb), so it is not the shape this ADR removes.

The `Composition::slash` of both `thread.*` compositions is now `None`. `RouteSource::Manifest`
survives as a shape with no rows, documented as such: the next namespace that publishes a
spellable composition writes one, and the gate starts checking again.

### 5. Presentation is a projection, and a gate says so

`keymap::CommandSpec::slash` is checked against the live vocabulary: every hint must be a
client route or a dispatcher-admitted command, and must not be a retired spelling
(`every_palette_slash_hint_names_a_real_command`). The eleven phantom hints are gone; the
`/session` entry (`CommandId::NavigateSession`) lost its hint entirely, because returning to the
thread scene is navigation, not a command.

`/threads` gained the chord it never had (`Alt-s`, `CommandId::OpenSessions`), and the refusal
guidance names that exact chord — asserted by
`the_threads_picker_chord_is_bound_and_steers_the_retired_spellings`, so a retired spelling can
never point at a gesture that does not exist.

Registering a chord is only half of shipping one: the keymap decides *which command* a chord
means, and `registered_global_action` decides *which action* the router produces. Those are two
tables, and the first revision of this change had `Alt-s` in the first and not the second — the
chord resolved in `resolve_global_key` and did nothing when pressed, while
`every_global_binding_has_a_resolver_handler` passed because it only checks the keymap half.
`every_remappable_global_chord_reaches_an_action` now drives both halves for every remappable
chord, and `every_canonical_global_chord_reaches_its_action` drives the whole keyboard for the
canonical set.

### 6. `SessionControl` keeps exactly one producer

`/fork` — the one topology-changing command whose subject *is* this thread (it branches this
thread's history). `CommandEffect::SessionControl` therefore remains closed with a producer,
which is the condition ADR-0232 places on a classifier: no variant survives on an empty set.

## Normative Invariants Established

- **`[INV-CMD-14]` A Composer Spelling Names an Operation on the Current Thread** — a `/`-name
  may be admitted only if the operation's subject is the current thread and the server can
  execute it without client-specific knowledge. Lifecycle gestures (creating, quitting,
  switching) are chords, palette entries and typed requests, never spellings. Enforced by
  `no_thread_composition_is_spellable_from_the_composer`,
  `retired_lifecycle_spellings_are_not_admitted`, and
  `every_palette_slash_hint_names_a_real_command`.
- **`[INV-VERB-03]` (revises ADR-0252) Checked Trigger Routing** — the client's route table
  claims **every** alias the dispatcher declares for a command it presents, and a retired row
  is refused with guidance and is not itself admitted. Enforced by
  `a_route_covers_every_alias_of_the_command_it_presents`, `a_refusal_names_its_replacement`,
  and `a_retired_spelling_is_not_admitted_by_the_dispatcher`.

## Consequences & Trade-offs

- **Positive**: one mechanism per action. `/new` has one implementation and one outcome on
  every trigger; `/exit` no longer means two different things depending on the front end;
  `/threads <id>` does what its usage line says.
- **Positive**: a `/`-prefixed draft can no longer silently become a model turn on a spelling
  the harness removed — the refusal is a receipt, not a prompt (and `[INV-CMD-02]`'s
  admission authority is untouched: the client still never decides what a *live* spelling
  means).
- **Positive**: the palette/help hint is now a projection of the vocabulary instead of a fourth
  copy, and the threads picker finally has a chord.
- **Negative & incurred**: the "new thread with this draft as its opening prompt" gesture is
  gone. It was TUI-only, it dropped its own argument on any other client, and re-adding it
  properly means a wire shape (`ThreadTarget::New` carrying an initial prompt), not a spelling.
  Recorded here as a deliberate capability loss rather than papered over with a `ClientOnly`
  row that only one client can honour.
- **Negative & incurred**: four spellings now cost a round trip through the client's refusal
  rather than reaching the dispatcher. That is the point — but it means the client holds a
  five-row table of *retired* names. It is bounded, declared, and each row names its
  replacement; `a_retired_spelling_is_not_admitted_by_the_dispatcher` keeps it from growing
  over a live command.
- **Neutral**: `RouteSource::Manifest` has no rows today. The variant, its gates and the
  projection rule remain, because ADR-0252 §6's namespaces are still coming.

## Discarded Alternatives & Negative Knowledge

### Alternative A — Keep `/new` as a `ClientOnly` row with its arguments

- **Why considered**: zero capability loss, and `ClientOnly { reason }` already exists for
  `/dashboard`.
- **Why rejected**: `/dashboard` is an *interception* of a gesture that lives on a chord; it
  performs nothing the server cannot do without. `/new <prompt>` performs a sequence (mint,
  bind, inherit, switch, dispatch) that only the TUI implements, which is the failure ADR-0252
  §1 names ("the client re-learns create → bind → inherit → switch"). Declaring it `ClientOnly`
  would have made the divergence official instead of removing it.

### Alternative B — Keep `/exit` and make the TUI send `EndThread` first

- **Why considered**: `/exit` is in muscle memory, and "end the thread, then detach" is a
  coherent single gesture.
- **Why rejected**: it merges two decisions with different reversibility. Detach is
  non-destructive by construction (ADR-0038); ending a thread is a topology change that the
  palette already owns (`Kill Thread`). One spelling for both forces every future client to
  guess which one an operator meant.

### Alternative C — Keep the `/resume`/`/session`/`/sessions` aliases and project them

- **Why considered**: backward compatibility, and the alias mechanism is already first-class in
  completion.
- **Why rejected**: projecting them means the client's row lists three spellings for a surface
  it already owns, and `/session` carries a second, older grammar
  (`open|resume|list|new|fork|status`) whose only implementation was a translation table in the
  handler. Retiring the family deleted that table, the `SessionRoute` enum, and the client-side
  `/resume <id>` special case in `handle_send_slash` — three copies of one idea.

### Alternative D — Answer a retired spelling with the existing unknown-command error

- **Why considered**: one code path, no new `InputAction` variant, no new notice kind.
- **Why rejected**: the error says "Unknown command: /new. Did you mean …?", which is false in
  both halves — the name is known, and there is nothing to suggest. It would also route the
  draft through the dispatcher, spending a round trip to say something the client already knows.

### Alternative E — Delete `RouteSource::Manifest` now that it has no rows

- **Why considered**: ADR-0232's "a tombstone over an empty population is tax on every match".
- **Why rejected**: the variant is not a residue, it is the contract ADR-0252 §4 requires for
  the namespaces that follow; and it is not a tombstone because its two gates stay live and
  start checking the moment a composition declares a `slash` again. The *convenience
  constructor* `manifest_row` was deleted, because that is the part with no producer.

## Implementation

| # | Step | Invariant / gate |
| :--- | :--- | :--- |
| 1 | Delete `New`, `Exit` builtins, the `/resume`/`/session`/`/sessions` aliases, and the two trigger-word steers that pointed at `/new` | `retired_lifecycle_spellings_are_not_admitted`, `no_trigger_word_suggests_a_retired_spelling` |
| 2 | Delete `commands::exit`, `commands::new_session`, `session_route` (the legacy grammar), and `start_fresh_session` (now unreachable) | `[INV-PROV-07]` wired-or-deleted |
| 3 | `/threads` becomes argument-aware: `open_thread` + `resolve_thread_target` (exact id, or an unambiguous prefix) | `threads_carries_its_id_argument` |
| 4 | `thread.start_fresh` / `thread.end_foreground` lose their `slash`; the latter is deleted | `no_thread_composition_is_spellable_from_the_composer` |
| 5 | `RouteSource::Retired` + `RouteTarget::Refused` + `InputAction::RetiredSlash` + `ClientNotice::RetiredSlash`; the draft comes back whole | `a_refusal_names_its_replacement`, `retired_new_hands_back_the_whole_draft` |
| 6 | `start_fresh_thread_bare` had one mechanism; `SessionState::replace_empty_thread` recycled the empty thread on `ThreadSubscribed` | `all_triggers_agree_on_an_empty_thread` |
| 7 | `Alt-s` binds `OpenSessions` in the keymap **and** in the router's registry arm; eleven phantom `CommandSpec::slash` hints removed | `every_palette_slash_hint_names_a_real_command`, `the_threads_picker_chord_is_bound_and_steers_the_retired_spellings`, `every_remappable_global_chord_reaches_an_action`, `every_canonical_global_chord_reaches_its_action` |
| 8 | `handle_send_slash` loses its two client-side lifecycle special cases; `runtime` is no longer a parameter; `InputAction::Quit` is deleted (its only producer was the `/exit` route) | `enter_with_a_retired_spelling_is_a_refusal_not_a_command`, `[INV-PROV-07]` |

Verification:

```bash
cargo check --workspace --all-targets
cargo test -p nuo-protocol -p nuo-server -p nuo
cargo test -p nuo-tests --test integration governance
cargo clippy --workspace --all-targets
```

## Links

- Amends: [ADR-0252](0252-one-action-manifest-declared-primitives-and-compositions.md) §2, §5, §7,
  [ADR-0119](0119-slash-command-admission-thread-scoped-naming-server-authority-and-recoverable-rejection.md) §2b,
  [ADR-0041](0041-thread-command-purity-viewport-workspace-separation-and-tab-management-topology.md) `[INV-CMD-01]`
- Applies: [ADR-0149](0149-command-error-routing-transcript-purity-and-toast-notification.md) `[INV-CMD-12]`,
  [ADR-0232](0232-a-classifier-is-only-closed-if-its-members-have-producers.md),
  [ADR-0179](0179-one-capability-one-producer-and-no-ghost-builtins.md),
  [ADR-0253](0253-one-owner-per-field-thread-instance-and-viewport.md) §5
- Reference: `docs/reference/commands.md` (the retired-spellings table),
  `crates/nuo/src/shell/action_routes.rs`
