---
id: ADR-0272
title: "Help Is a Contextual Card First: Progressive Disclosure Two Views and the Middle-Dot Ban"
status: superseded
date: 2026-12-01
scope: tui/overlays, tui/surfaces, tui/input, ui-primitives, docs/reference
superseded_by: ADR-0288
amends:
  - "[ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md) (§2 `[INV-PLANE-02]`: the modal stays a pure read-only reference, now with an in-modal view toggle; §3 `[INV-PLANE-03]`: one canonical chord per action, now also rendered once per fact)"
  - "[ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md) (extends in-situ progressive disclosure from chrome into the dialog body itself)"
negative_knowledge: true
---

# 0272. Help Is a Contextual Card First: Progressive Disclosure, Two Views, and the Middle-Dot Ban

- **Status**: Superseded by [ADR-0288](0288-help-is-a-contextual-card-and-a-peer-reference-tab.md)
  (the contextual card stands; the in-modal two-view reference is retired in
  favor of the sovereign Help reference tab)
- **Date**: 2026-12-01
- **Amends**: [ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md),
  [ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md)
- **Related**: [ADR-0054](0054-universal-key-affordance-engine-width-adaptive-floor-truncation-and-modeless-f1-topology.md),
  [ADR-0131](0131-help-dialog-architecture-tabbar-status-cluster-and-model-bar-purification.md),
  [ADR-0219](0219-tabbar-carries-no-standing-keycap-and-help-discovery-moves-to-the-empty-state.md)

---

## Context and Problem Statement

`F1` is the client's single shortcut-discovery surface, and by the end of the
ADR-0245 round it had accumulated every binding the client has. Measured on the
`Thread` scene, one press painted **five sections and roughly thirty rows**,
scroll included — before the user had typed a single character:

```text
   Thread #d445
   Alt-o         Notices & diagnostic fault log
   Alt-r         Recall a prompt
   /stats        Context window & token telemetry
   /context      What the next request is made of, block by block
   /connections  Model route & connection details
   Ctrl-n, Space Highlight a transcript entry
   y             Copy the highlighted entry (a folded command: the rows it hides)
   v             Read a command entry's whole log as a scene
   Shift-y       Copy the highlighted entry with its kind, route and timestamp
   …
```

Four independent defects sat behind that screenshot:

1. **Nothing was gated on the frame's own state.** A brand-new single-tab thread
   with an empty transcript and an idle composer was told about `Alt-w` (close
   tab), `Alt-1..9` (tab jump), `Shift-Tab` (focus transcript), `Alt-Enter`
   (steer/follow-up), `Ctrl-r` (history), `y`/`Shift-y`/`v` (operate on a
   highlighted entry), and `Alt-[`/`Alt-]` (scene stack). Every one of those
   keys does nothing at that moment. On `Thread` the same binding also appeared
   twice (`Ctrl-n` under the scene header *and* under `Scene Navigation`), which
   is what a list assembled by accretion looks like.
2. **The descriptions were documentation, not labels.** `"What the next request
   is made of, block by block"`, `"Copy the highlighted entry (a folded command:
   the rows it hides)"`, `"Walk the highlighted transcript entry (↑ / ↓ do the
   same once one is held)"`. A reader scanning for one key must parse a sentence
   to decide whether it is the row they wanted.
3. **It advertised affordances that did not exist.** The footer still read
   `Key/Click  direct action`, but [ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md)
   `[INV-PLANE-02]` had already abolished in-modal direct dispatch two rounds
   earlier: `modal_keys.rs` answered `F1` with scroll and dismissal only. A
   help surface that lies about what a click does is worse than a short one.
4. **The typography contradicted the repository's own visual language.**
   Section titles, value pairs, and provider metric labels were joined with the
   middle dot `·` — the exact glyph
   [`docs/reference/tui/visual-language.md`](../reference/tui/visual-language.md)
   §3 bans, and that [ADR-0221](0221-the-trust-gate-is-composed-from-columns-and-bands.md)
   had already rejected by name. The ban existed as prose with no gate, so the
   glyph kept coming back through new surfaces.

The cost is not aesthetic. A discovery surface a user closes without reading has
disclosed nothing, and the safety net [ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md)
built is only worth its columns if pressing `F1` yields an answer small enough
to read.

---

## Decision

### 1. Two views: a contextual card (`Now`) and a full reference (`All`)

`DialogKind::Help` renders **one of two views**, defaulting to the contextual
card on every open.

| View | Default? | Contents | Shape |
| :--- | :--- | :--- | :--- |
| `Now` | yes | only bindings that do something in the current frame state | single column, no scroll, 5–10 rows |
| `All` | no (`→`) | every binding, grouped by domain, plus a slash-command index | two columns on wide bodies, stacked on narrow ones |

`→` shows `All` and `←` returns to `Now` (`InputAction::HelpSetAll { show_all }`);
the footer names the direction that is available (`→  all shortcuts` ↔
`←  relevant`) and `Esc`/`F1` closes. Switching resets the scroll offset, and
`DialogKind::Help` is `RetentionPolicy::Ephemeral`, so `F1` always re-opens on
`Now` — the expanded view is never a state a user gets stuck in.

The set-vs-flip distinction is deliberate: `→` always means "show everything"
and `←` always means "show what applies", so the gesture never depends on the
state it lands on.

**`Tab` is not the toggle**, and this is why: `Tab` is `SurfaceVerb::ToggleSendMode`,
the composer's steer/follow-up verb, and the `All` card prints exactly that row.
A card that documents `Tab  Steer / follow-up` while `Tab` switched its own view
would be the same class of lie as the retired `Key/Click direct action` footer —
and inside this one modal it would be a lie about the one binding a reader is
most likely to test first. In the card, `Tab` is inert.

This stays inside `[INV-PLANE-02]`: the toggle switches *which reference is
painted*. It runs no client command, applies no setting, and dispatches no verb,
so the modal remains a read-only reference card. What it adds is a second page
of the same card.

### 2. `[INV-HELP-05]` Progressive disclosure is a pure function of frame state

`Now` is built from a [`PaletteContext`](../../../crates/nuo/src/shell/palette/context.rs) —
**the same projection the palette and the in-dialog key reference read**. There is
no Help-local snapshot: one struct describes the frame, so three discovery
surfaces cannot disagree about what the frame contains.

A binding is admitted only when its own declared precondition holds:

| Declared precondition (`verbs::Requires`) | What it reads | Hidden until |
| :--- | :--- | :--- |
| `Running` | `state.is_responding` | a round is in flight |
| `ComposerHistory` | `focus == Composer && has_input_history` | there is history to recall |
| `TranscriptPlane` / `FocusedEntry` | plane and highlight | the transcript owns the keyboard / an entry is held |
| `TranscriptEntries` | `has_messages` | the thread has at least one entry |
| `SceneStack` | `can_scene_back \|\| can_scene_forward` | the tab has somewhere to return to |
| `SettingsDetail` | `settings_detail` | the settings detail pane owns focus |
| `TraceRounds` / `TraceList` | `trace_view` | the trace inspector is on the matching level |

The predicate is not new: `Requires::check` is the same function the palette uses
to dim an unavailable row and to explain why, and it is already covered by the
keycap-honesty sweep in `palette::tests`. Help is a *view* of that declaration,
not a second opinion about it.

Two consequences follow, and both are invariants:

- **A precondition is a conjunction, and a conjunction gets a variant.** The
  composer-history verb needs both halves (the recall router declines while the
  transcript owns the keyboard *and* an empty history has nothing to show), so
  the enum names `ComposerHistory` rather than stacking two variants — a
  single-valued enum cannot express `and`, and stuttering it in the renderer is
  how a disclosure rule starts to drift from the routing rule.
- **Nothing is invented.** `Now` is a filtered `scene_verbs(scene)` plus a short,
  editorial list of command **ids**; `All` is the unfiltered same tables. No
  chord, label, or slash trigger is written in this file.


No persistence, no seen-once tracking: the ADR-0245 rejection of graduated tips
stands, and disclosure is recomputed from the frame every paint.

### 3. Labels are labels, and the subtitle is honest

A row is a **verb title** taken verbatim from the declaration (`Copy entry`,
`Copy with metadata`, `Toggle steer / follow-up`) plus the chord that fires it.
Nothing is paraphrased: a description written in this file would be a second,
unowned claim about what a key does. Section titles are `SceneKind::label()`
(the client's own vocabulary, shared with the palette title), `Tabs`,
`Workspace`, and `Slash`, painted in `theme.muted()` so the eye lands on the
keycap first.

The header subtitle reads the thread's **authentic title** or says nothing
extra. It never prints an id fragment: [ADR-0268](0268-zen-thread-scenebar-chromatic-role-token-and-uuid-free-untitled-chrome.md)
retired UUID tails from chrome, and a byte-sliced `id[len - 4..]` is worse than
that — it is a chrome defect *and* a panic waiting for a non-ASCII id.

### 4. Zero indentation, dynamic key column, zero `·`

Inside the modal body the join grammar of
[`docs/reference/tui/visual-language.md`](../reference/tui/visual-language.md)
is applied literally:

- **No leading indent.** `modal_frame` already insets the body by
  `MODAL_INNER_H_PADDING` (3 columns). A second two-column indent spent width
  and detached rows from the section titles above them; the section boundary is
  carried by a blank row and the muted title tone instead.
- **The key column is measured, not hardcoded.** Each column pads its keycaps to
  the widest key it actually paints (floor 8) instead of a fixed `{:<12}`, so
  `Ctrl-Shift-p` is never truncated and `y` is never followed by ten columns of
  air.
- **Peers are separated by whitespace** (`JOIN_ENUMERATE_COLS`), a cause by
  `JOIN_CAUSE`, a secondary measure by parentheses. The middle dot is banned —
  see §6.

### 5. The modal is sized by its content, in both views

`ContentModalSpec::HELP` (58% wide, 7 min rows, ceiling 56 columns, floor 40)
and `ContentModalSpec::HELP_ALL` (80% wide, 9 min rows, ceiling 92, floor 40)
let the card be small when the answer is small. `DialogKind::Help` therefore
left `FixedModalSpec::PROVIDER` (76% × 80%), a slab sized for a provider list
that painted mostly empty rows behind a ten-line cheat sheet. The in-dialog key
reference (`?` inside Help) tracks the same spec instead of the parent's fixed
geometry.

Both specs also carry a `min_width_cols` floor, which `ContentModalSpec` did not
have. A percentage-only width is a preference, not a measurement: 58% of
`MIN_TERMINAL_COLS` (44) is 25 columns, which is narrower than a key column plus
a readable label, so at the tool's own minimum size the compact card rendered
clipped labels with no ellipsis. The floor is declared in columns because that is
the unit the content is measured in, clamped by the viewport so a minimum-size
frame still gets a full-width modal. Descriptions yield first (`fit_desc` trims
to the measured budget and marks the loss with `…`), never a keycap: a clipped
chord is a wrong chord.

`modal_spec_for` reports the `Now` spec because it is the open-with default; the
`All` spec is reached through `ContentModalSpec::HELP_ALL` inside the renderer.

### 6. The middle dot is prohibited, and the ban is gated

`·` (U+00B7) asserts a relationship without naming it. Two fields joined by it
force the reader to guess whether they are same-rank peers, a cause, a
hierarchy, or a secondary measure — and every one of those already has an exact
join form. It is therefore banned in shipped code, tests, snapshot fixtures,
examples, reference docs, and READMEs. Code that must name the character uses
the escape `'\u{00B7}'`; prose writes `U+00B7`.

The rule is a **repository gate**, not a convention:
`tests/integration/governance/middle_dot_ban.rs` walks `crates/**/*.rs`,
`docs/reference/**/*.md`, and the two READMEs. ADRs and `CHANGELOG.md` are
deliberately outside its scope — they are the historical record and the negative
knowledge that justify the rule, and rewriting a rejected example would delete
the evidence.

---

## Normative Invariants Established

- **`[INV-HELP-05]` Stateless Progressive Disclosure From One Projection**: The
  card MUST be derived per frame from `PaletteContext` — the projection the
  palette and the in-dialog key reference also read — MUST admit a binding only
  when that binding's own `Requires` predicate reports `Available` (never a
  second, Help-local test), MUST render each binding at most once per view, and
  MUST NOT persist any disclosure state across opens. Enforced by
  `help::tests::now_hides_every_verb_whose_precondition_is_unmet`,
  `now_never_lists_a_binding_that_cannot_act` (every scene × focus plane × run
  state), `now_admits_a_verb_once_its_precondition_holds`, and
  `surfaces::tests::help_reopens_on_the_contextual_now_card`.
- **`[INV-HELP-06]` Two-View Reference Integrity**: both views MUST be generated
  from the declarations that own the facts — `palette::verbs::scene_verbs` and
  `keymap::COMMAND_REGISTRY` — MUST NOT contain a chord or label literal of
  their own, and `All` MUST therefore print every bound chord the declaration
  holds. It MUST lay out as two columns only when the narrower measurement
  proves they fit and stack otherwise. `→`/`←` MUST change nothing but the
  painted view (no verb dispatch, `[INV-PLANE-02]`), while `Tab` and `BackTab`
  MUST stay inert — the card itself documents `Tab` as the steer/follow-up
  verb. Enforced by `all_lists_every_keycap_bearing_verb_of_the_scene`,
  `all_lists_every_bound_registry_command`,
  `all_lists_every_single_word_slash_trigger`,
  `all_and_now_follow_the_live_keymap`,
  `every_row_carries_exactly_one_canonical_chord`,
  `all_view_uses_two_columns_when_wide_and_stacks_when_narrow`, and
  `help_dialog_keyboard_navigation_and_scrolling`.
- **`[INV-HELP-07]` Chrome Renders Only What It Does**: a footer hint MUST name
  an affordance the modal actually honours. The retired `Key/Click direct
  action` hint MUST NOT return, `↑↓ scroll` MUST appear only when the body
  overflows, and the footer MUST NOT degrade to the shared ladder's `F1 more`
  token — inside this card `F1` closes, so that token would contradict the
  dismissal printed beside it. Optional hints yield instead, and the decision
  MUST be taken by asking the ladder (`keycap::AffordanceLayout::has_overflow`,
  surfaced as `footer::footer_overflows`) rather than by re-measuring labels or
  matching painted text. Enforced by
  `help_modal_renders_compactly_and_drops_the_retired_click_hint`,
  `help_dialog_body_click_is_inert_and_footer_dismisses`,
  `footer_never_degrades_to_the_f1_overflow_token`,
  `footer_names_the_view_toggle_that_is_available`, and
  `narrow_terminal_paints_the_card_whole`.
- **`[INV-TYPO-01]` The Middle Dot Is Prohibited** (reaffirms
  [ADR-0221](0221-the-trust-gate-is-composed-from-columns-and-bands.md)):
  no shipped source, fixture, reference doc, or README may contain U+00B7, and
  prose that discusses it MUST spell it `U+00B7`. Enforced by
  `governance::middle_dot_ban`.

---

## Consequences & Trade-offs

- **Positive**:
  - `F1` on a fresh single-tab thread paints a card that fits on screen unread
    for nobody: the answer is short enough to read before closing it.
  - Discovery is not lost: `→` reaches the complete table, so no binding is
    reachable only by already knowing it exists.
  - The eliminated rows were not merely hidden — the duplicated `Ctrl-n`, the
    invented click affordance, and the `Enter`/`F1` restatements are gone from
    every view, including `All`.
  - The `·` that leaked into the palette header, the context-plan inspector, the
    landing phases, the model bar's spend peer, the provider metric labels, and
    the scene gallery is gone, and the gate stops the next one.
- **Negative & Incurred Costs**:
  - A user who wants to see a binding before its precondition holds must press
    `→`; the default view is deliberately incomplete.
  - Row-click dispatch from the Help body is removed (`HelpActionKind`,
    `pending_help_action`, `execute_help_action` are deleted). This completes
    `[INV-PLANE-02]` rather than changing it — the modal had already stopped
    dispatching keys — but a mouse user who learned the click loses it.
  - `PaletteContext` carries five fields the palette itself never reads
    (`has_messages`, `unread_faults`, `has_input_history`, `can_scene_back`,
    `can_scene_forward`, `thread_label`), so the projection is wider than any one
    consumer needs. That is the price of one owner: the alternative — each
    surface keeping its own snapshot — is how `is_running` came to have two
    sources (the palette read `viewed_chrome().responding`, a Help-local struct
    read `running_sessions`) and how the two would have silently diverged.
  - `Verb` gained a `now` flag, so the contextual card's editorial choice lives
    in the verb table. It is one bool per verb and no behavior changes when it
    flips; the alternative is the second list this ADR set out to delete.

---

## Discarded Alternatives (Negative Knowledge)

### Alternative A: Keep One Long Scrollable List, Just Tighter Copy (Rejected)

- **Why considered**: Zero new state, zero new key, and the copy defect is the
  cheapest of the four to fix.
- **Why rejected**: It fixes the wording and leaves the structure. A
  fresh-thread user still meets `Alt-w`, `Alt-1..9`, `Shift-Tab`, `Alt-Enter`,
  `Ctrl-r`, `y`, `Shift-y`, `v`, `Alt-[`, and `Alt-]` on first press; scrolling a
  list of inapplicable keys is not disclosure, it is a manual.

### Alternative B: Three Or More Top-Level Tabs (`Now` / `All` / `Commands`) (Rejected)

- **Why considered**: Splitting slash commands into their own page keeps the
  quick-reference card purely about keys.
- **Why rejected**: Each tab costs a chrome row, and the modal's whole budget is
  the thing being defended — at `MIN_TERMINAL_ROWS` a tab strip buys nothing and
  costs a row of body. Two views are one binary question ("just what applies, or
  everything?"); a third is a taxonomy the user has to learn. The slash index is
  one compact line at the foot of `All` instead.

### Alternative C: Remember The Last View (Persisted Or In-Memory) (Rejected)

- **Why considered**: A user who prefers the full table would only press `→`
  once.
- **Why rejected**: It contradicts [ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md)'s
  rejection of graduated state and creates a modal a user cannot predict: the
  first press on a new thread would open a different card than the last. `Help`
  is `Ephemeral` for exactly this reason — `F1` opens on `Now`, always.

### Alternative D: Keep Row-Click Dispatch Behind The Expanded View (Rejected)

- **Why considered**: Mouse users lose a shortcut, and `All` is already the
  "advanced" view.
- **Why rejected**: `[INV-PLANE-02]` abolished in-modal dispatch because a modal
  that both documents chords and acts on clicks cannot be an authoritative
  reference — the reader cannot tell whether a row is a fact or a button. Making
  the behaviour depend on which view is open makes that ambiguity worse, not
  better: the same row would be inert in `Now` and live in `All`.

### Alternative E: A Bare `?` Key To Open Help (Reaffirmed Rejected)

Already rejected by [ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md)
Alternative B, and worth restating here because `?` is the obvious shortcut for
a "more detail" affordance: in a chat-first TUI whose composer holds focus,
advertising `?` teaches users to type question marks into their prompt.

### Alternative F: Renaming The Middle-Dot Rule Into A Lint In `design.rs` (Rejected)

- **Why considered**: A `clippy` lint or a const-level assertion is closer to
  the offending line, and `design.rs` is where the join tokens live.
- **Why rejected**: The glyph reaches output through format strings, provider
  payloads, doc examples, and test fixtures — not through the token block — so
  the only place a scan can see all of it is the repository. A doc/README scan
  is also a check no compiler pass can perform.

---

## Links

- Amends: [ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md),
  [ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md)
- Related: [ADR-0054](0054-universal-key-affordance-engine-width-adaptive-floor-truncation-and-modeless-f1-topology.md),
  [ADR-0131](0131-help-dialog-architecture-tabbar-status-cluster-and-model-bar-purification.md),
  [ADR-0221](0221-the-trust-gate-is-composed-from-columns-and-bands.md)
- Reference: [TUI Visual Language](../reference/tui/visual-language.md),
  [TUI Modals](../reference/tui/modals.md)
