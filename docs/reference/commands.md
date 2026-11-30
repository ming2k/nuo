# Built-in Command Reference

Reference for the built-in slash commands available inside the Nuo terminal interface. The vocabulary is a single declared table in `crates/nuo-server/src/composition/startup.rs` (`BuiltinCmd::ALL`); input completion, the `F1` help index, and dispatch are all generated from it, so a command appears in all three places or the build breaks.

---

## Built-in commands

Type these at the composer to open the corresponding surface or perform the action.

The **Recorded** column states whether an invocation is kept in the thread's history
([ADR-0140](../adr/0140-command-effect-classes-readings-are-receipts-not-records.md),
[ADR-0252](../adr/0252-one-action-manifest-declared-primitives-and-compositions.md)):

- **act** — it changed durable state, so the thread remembers it at the moment it happened.
- **reading** — it reported the state of the world at the moment you asked. It is answered in
  full, and its answer is kept in the client's receipt log for the session, but it is never
  written into the thread: a token count from last Tuesday presented beside live dialogue reads
  as current, and nothing in the row says otherwise.
- **session control** — it changes durable thread *topology* (creating, switching, or ending
  threads) rather than the current thread's content. Like a reading, it files a receipt and
  never occupies a row in the thread it creates or leaves.

| Command | Summary | Recorded |
| :--- | :--- | :--- |
| `/models` | Switch the active model (context preserved) | act |
| `/tools` | Manage session tools (enable/disable) | act |
| `/compact` | Compact older rounds into durable context memory | act |
| `/language` | Declare the language the agent answers in (`/language zh-CN`, `/language off`); rendered as the `agent.language` block in every request | reading (bare) / act (tag) |
| `/permissions` | Show or clear always-allowed tool rules | reading |
| `/auto-approve` | Toggle auto-approve mode (skip interactive permission prompts) | act |
| `/confinement` | Toggle workspace filesystem confinement (confine file tools to workspace) | act |
| `/role` | Switch agent role in place (identity and capability; pass `--new` to start a fresh thread) | reading (bare) / act (role id) |
| `/search` | Semantic search over session history | reading |
| `/threads` | Browse or resume past threads — a lineage forest, newest thread first: branches nest under their trunk at any depth, each labelled with the address it forked at (`⑂r2.1`). `/threads <id>` resumes that thread (an id prefix must be unambiguous) | reading (bare) / session control (`/threads <id>`) |
| `/fork` | Fork thread into a child thread at head, at round (`/fork 2`), or after a turn (`/fork 2.1`); the address is persisted and shown in `/threads`, the dashboard dock, and `nuo thread ls` (ADR-0058, ADR-0120) | act |
| `/tree` | Visual DAG thread tree and branch navigation | reading |
| `/diff` | View what this thread changed in the workspace, grouped by whether the change can be undone | reading |
| `/undo` | Undo the last round's reversible file changes; refuses anything that moved on since | act |
| `/stats` | View context token accounting and thread stats | reading |
| `/context` | Open the context-plan inspector: the request's token layers, every declared block in emission order with its rendered text, every disclosed loss, prefix drift with the comparison it was measured against, and the thread's frozen context epoch (`/context --json` is the machine form) | reading |
| `/context rebase` | Adopt the current workspace files (`AGENTS.md`, `.nuo/instructions/**`, topology) as the thread's next frozen context epoch; the prompt changes at the next request, never silently mid-thread | act |
| `/trace` | Inspect session execution trace and latency waterfall | reading |
| `/jobs` | Inspect and manage background processes and sub-subagents | reading (bare) / act (`kill`) |
| `/trust` | Trust project-authored asset domains | act (`status` is a reading) |
| `/trust deny` | Refuse the current content of a domain (recorded; not asked again until it changes) | act |
| `/untrust` | Revoke every project asset grant | act |
| `/export` | Export thread to clipboard as Markdown | reading |
| `/retry` | Retry last failed model request | act |

---

## Subcommands

A verb carries its own class: it mutates or reads independently of its parent command.

| Command | Subcommand | Effect | Recorded |
| :--- | :--- | :--- | :--- |
| `/permissions` | `clear` | Clear all always-allowed tool rules | act |
| `/permissions` | *(anything else)* | List the current rules | reading |
| `/auto-approve` | `on` / `off` | Enable / disable auto-approve mode (not persisted to allowlist) | act |
| `/confinement` | `on` / `off` | Enable / disable workspace filesystem confinement | act |
| `/jobs` | `kill` | Terminate an active background job | act |
| `/jobs` | `logs` | Show a background job's recent output | reading |
| `/skills` | `list` / `status` | List discovered skills / show health and trust state | reading |
| `/trust` | `all`, `instructions`, `ex-workspace`, `mcp`, `skills`, `hooks`, `revoke`, `deny [domain]` | Trust, revoke, or refuse a project asset domain | act |
| `/trust` | `status` | Show the trust state of every asset domain | reading |

An argument that is not a declared verb takes the command's own fallback class, which states what
the handler does with it: `/jobs whatever` lists jobs, so an unrecognised `/jobs` argument is a
reading.

---

## Aliases

Aliases resolve at dispatch but are not listed by the `F1` help index, which keeps to the canonical names
above. They *are* offered by input completion under their own spelling — selecting one commits
the canonical command, so the transcript only ever records the canonical form.

| Alias | Canonical |
| :--- | :--- |
| `/unattended`, `/auto`, `/delegate`, `/autopilot`, `/yolo` | `/auto-approve` |
| `/unconfine`, `/unconfined`, `/jail`, `/escape` | `/confinement` |

The table is declared once, in `crates/nuo-server/src/composition/startup.rs` (`BuiltinCmd::from_alias`),
and the completion catalog is generated from that same declaration — so an alias cannot be
documented, or offered in the popup, without being dispatchable.

---

## Mistyped commands

A `/`-prefixed draft is always a command: the client ships it to the dispatcher rather than
guessing, so a name that is not in the vocabulary is answered with a typed error instead of
being appended to the transcript as a prompt (ADR-0119, `[INV-CMD-02]`).

```
Unknown command: /modles. Did you mean /models? (Prefix the input with a space to send it as text.)
```

- The nearest built-in is named when there is one (prefix match, then a bounded edit distance).
- The rejected invocation is handed back to the composer, so fixing a typo costs one
  keystroke rather than a retype. If you have already typed something else, your text is
  untouched.
- To send text that merely *starts* with `/`, prefix it with a space: ` /etc/hosts` is prose
  and goes to the model. The marker space is consumed, not sent: the model receives
  `/etc/hosts`. Two or more leading spaces are ordinary indentation and are sent verbatim.

---

## Retired spellings

Four spellings named things a command cannot do, and were removed (ADR-0286). They are not
typos: they are **known names with no command behind them**, so the client refuses them with
the gesture that replaced them instead of asking "did you mean …?".

| Retired | Meaning it used to have | Use instead |
| :--- | :--- | :--- |
| `/new`, `/thread` | start a fresh thread (and, with arguments, forward them as its opening prompt) | `Alt-t` — or `Ctrl-Shift-p` → New Tab. An empty thread is recycled in place, so the tab count does not grow |
| `/exit` | quit the client | `Ctrl-c` (twice, inside a thread) — or `Ctrl-Shift-p` → Quit. To *end the thread* as well, use `Ctrl-Shift-p` → Kill Thread |
| `/resume`, `/session`, `/sessions` | aliases of `/threads` | `/threads`, or `Alt-s` for the picker |
| `/clear`, `/reset` | wipe the transcript in place (already retired in favour of a fresh thread) | `Alt-t`, which keeps this thread on disk |
| `/dashboard` | open the cluster dashboard | `Alt-0` |
| `/settings`, `/config` | open the settings workspace | `Alt-,` |
| `/close` | close the active tab | `Alt-w` |
| `/notices`, `/logs` | open the client's notice log | `Alt-o` |
| `/port`, `/ports`, `/share` | inspect host ports and sharing | palette → Port / Share |
| `/help` | the command list and keymap | `F1` / `Alt-h` |
| `/usage` | cross-session token usage | palette → Usage Statistics. The thread's own accounting is `/stats` |
| `/quota`, `/quotas` | the provider quota dashboard | palette → Provider Quotas |
| `/connections` | provider endpoints and credentials | palette → Connections, or `a` in the model picker |
| `/skills` | the skill catalog and its trust state | palette → Skills |
| `/mcp` | MCP servers (status, reconnect) | palette → MCP |
| `/init`, `/setup` | scaffold `.nuo/` from inside a session | `nuo init [dir]` in a shell |

Why they are not commands: **a composer spelling must name an operation inside this thread's
scope ladder — the thread and its session** (`[INV-CMD-14]`, ADR-0286/0287/0289).
Remove the current thread from the sentence and the command must stop making sense. `/compact`,
`/fork`, `/undo`, `/role` take *this* thread — its history, model, role, permissions — as their
argument and `/tools`, `/permissions`, `/auto-approve` shape this session. Above that line sits
everything that is not the conversation — the project (a palette browser for skills and MCP;
`nuo init` for scaffolding), the client itself (the tab strip `/dashboard` `/settings` `/close`,
its own log and keymap `/notices` `/help`), the host (`/port`), and the account (`/usage`
`/quotas` `/connections`). Those are chords, palette rows and CLI verbs, not spellings.

The two earlier families were removed for the same reason at a finer grain. `/new` had no
subject (there was no current thread in the operation; it minted one) and `/exit`'s payload was
an instruction to the front end. The `/resume` family was an alias set split across two layers:
the client answered `/threads` and `/sessions` locally while `/resume` and `/session` travelled
to the server, so one action had two mechanisms depending on which layer saw the draft first.

The refusal is non-destructive: nothing is dispatched, nothing reaches the model, and the
draft — arguments included — is handed straight back to the composer.

---

## Undoing changes (`/diff`, `/undo`)

Every tool call that changed state outside the conversation is recorded in a
durable workspace journal (`workspace_effects`, ADR-0125). `/diff` projects it and
`/undo` acts on it, and both are honest about the boundary:

- **Reversible** — `write_file`, `edit_text`: the journal captured the file's
  bytes *before* the call, so `/undo` can put them back exactly.
- **Irreversible** — `execute_command` and every network or MCP tool. These are
  recorded as receipts (what ran, when, what it left on disk) but can never be
  undone: a shell command may have written anything, published anything, or
  changed a database, and the harness cannot tell which from the command text.
  `/undo` names them and refuses rather than pretending.
- **Unknown** — a call that was journaled but never completed (the process died
  between the write and its result). The journal cannot say whether these
  changed anything, so `/diff` lists them separately and `/undo` leaves them.

`/undo` restores byte-for-byte, and **only** when the file still holds exactly
what this thread wrote. If you (or a later round, or a formatter) changed the
file since, it is left alone and reported:

```
Not restored (the file changed after this thread wrote it):
- src/lib.rs
  the file changed after this thread wrote it; restoring the old content would discard that work
```

That refusal is the point. An `/undo` that overwrote your own edits would be
worse than one that declines.

## Approving a change

When a write needs your authority, the prompt shows the change itself, not just the
path — a unified diff with `+N -M` counts, computed from the file's current bytes
against what the call would write.

An approval prompt whose most decision-relevant content is hidden behind a toggle is
a prompt that gets approved without being read, so the diff is always visible; the
`Details` expansion adds the full argument JSON.

Two honest non-answers are also shown explicitly:

- *"No change: this call rewrites the file with identical content."* — an idempotent
  write.
- *"This call's effect cannot be shown in advance."* — `execute_command`, a network
  fetch, a subagent. No preview is possible without causing the effect, and a prompt
  that implied otherwise would be inventing confidence.

Previews are pure: they read the workspace and nothing else. The diff you approve is
computed by the same function that performs the edit, so what you see is what gets
written.

## Seeing a whole turn before it runs

When the model issues several writes in one turn, each tool card shows its diff
**before anything executes** — the turn's entire footprint is visible as a set, not
as N separable approvals. A batch of five writes is one reviewable change, not five
questions asked one at a time.

This is display-only. A preview appearing in the transcript is *not* evidence that a
change happened: no bytes are written until the tool runs, and a preview is never
persisted, so a resumed session never replays a diff that was never applied. The
authoritative record of what changed is `/diff`.

---

## Related

- [Terminal UI Reference](tui/index.md): the composer and chrome these commands drive.
- [Lifecycle and Action Semantics Reference](lifecycle-and-action-semantics.md): the cross-domain action matrix.
