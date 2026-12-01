---
id: ADR-0293
title: "Help Is a Contextual Card and a Peer Reference Tab: The End of the Two-View Modal"
status: accepted
date: 2026-12-01
scope: tui/surfaces, tui/overlays, tui/event-loop, tui/input, presentation/nuo-view, test/visual-regression
superseded_by: null
supersedes: [ADR-0272]
amends:
  - "[ADR-0131](0131-help-dialog-architecture-tabbar-status-cluster-and-model-bar-purification.md) (§3 `[INV-HELP-04]`: chord discovery moves from the Help dialog alone to the Help card plus the Help reference tab)"
negative_knowledge: true
---

# 0293. Help Is a Contextual Card and a Peer Reference Tab

- **Status**: Accepted
- **Date**: 2026-12-01
- **Supersedes**: [ADR-0272](0272-help-is-a-contextual-card-first-progressive-disclosure-two-views-and-the-middle-dot-ban.md)
- **Amends**: [ADR-0131](0131-help-dialog-architecture-tabbar-status-cluster-and-model-bar-purification.md)
  (`[INV-HELP-04]`: the Help card and the Help reference tab are the chord
  discovery surfaces; chrome remains chord-free)
- **Related**: [ADR-0041](0041-thread-command-purity-viewport-workspace-separation-and-tab-management-topology.md),
  [ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md),
  [ADR-0291](0291-retire-the-shadow-key-table-and-declare-every-executable-chord-once.md),
  [ADR-0292](0292-one-name-per-surface-and-one-slash-catalog.md)

---

## Context and Problem Statement

`F1` opens `DialogKind::Help`. ADR-0272 gave that dialog two views: `Now`, a
context-filtered card, and `All`, a two-column list of every keycap-bearing verb
and command (`crates/nuo/src/shell/overlays/help.rs`,
`crates/nuo/src/shell/surfaces/dialogs/entities.rs`). The first view is right.
The second view is a reference pretending to fit in a modal, and the pretense
has three measurable costs.

### 1. The complete reference is larger than the modal

After the declaration work in
[ADR-0291](0291-retire-the-shadow-key-table-and-declare-every-executable-chord-once.md)
and [ADR-0292](0292-one-name-per-surface-and-one-slash-catalog.md), the
reference must contain:

- every keycap-bearing verb of every scene (thread, subagent, command log,
  diff, dashboard, settings, and the new Help scene);
- every bound registry command, including the ordinal range (`Alt-1..9`) and
  the history pair (`Alt-[` / `Alt-]`);
- every dialog verb and every context-gated chord, with its precondition;
- every slash spelling with its owner and reach (manifest, builtin, client
  workspace, console).

That is well over a hundred rows. The modal is sized by content:
`ContentModalSpec::HELP` is 58% wide with a seven-row minimum and a 56-column
ceiling; `HELP_ALL` is 80% wide with a nine-row minimum and a 92-column ceiling
(`crates/nuo/src/shell/overlays/help.rs`). Both are cards. At 44 columns the
`All` view stacks into a single column and loses its two-column reason to exist;
at 120 columns it is still a dialog with a scrollbar, not a page. A reference
that is read by scrolling a card is a demo of completeness, not a usable one.

### 2. The toggle exists only to make the card pretend

The `show_all` state, `InputAction::HelpSetAll`, `ContentModalSpec::HELP_ALL`,
`render_all_lines`, the two-column measurement, and the footer ladder that
switches `→ all shortcuts` / `← relevant` all exist to support the second view.
None of that state survives the card's dismissal. A user who wants to read the
reference must hold the card open, scroll a small viewport, and lose their place
the moment they return to the thread. There is no search, no section index, no
provenance, and no stable scroll position.

### 3. The product already has the right container

The client already distinguishes a **transient card** from a **sovereign
workspace tab**:

- `DialogKind` is a centered, keyboard-trapping, ephemeral overlay.
- `SceneKind` + `ClientTab` is a full-screen workspace with its own footer,
  scroll, and survival across scene switches.
- `Dashboard` and `Settings` are singleton peer tabs
  ([ADR-0041](0041-thread-command-purity-viewport-workspace-separation-and-tab-management-topology.md)
  `[INV-TAB-06]`); `open_tab` already focuses an existing singleton instead of
  allocating a second one.

Help is client-global, read-only, and unrelated to any thread's history. It has
exactly the shape of a peer tab, not the shape of a modal. The fact that the
first screen should be contextual does not require the complete reference to
live in the same surface.

### 4. The first screen being recommendations is correct

The contextual `Now` card is the right first screen: it answers “what can I press
*right now*?” and filters out bindings whose declared precondition is unmet
(`[INV-HELP-05]`). The defect is not that the first screen is contextual; it is
that the only way to go deeper is a toggle inside a transient card. Deep
reference needs a place, not a view flag.

---

## Decision Drivers

- **The card stays transient; the reference gets a home.** A modal is the right
  surface for “what can act now?” and the wrong surface for a searchable
  reference.
- **One model, two surfaces.** The card and the tab must render the same pure
  projection of the declarations; neither authors a row.
- **The reference is total and explains, not hides.** It lists unmet
  preconditions with their reason instead of filtering them out. The card
  filters; the reference teaches.
- **F1 must keep working over anything.** A tab cannot open from inside a
  permission sheet or a trust review without destroying the foreground. F1
  therefore stays the card.
- **No second complete surface.** Keeping the modal's `All` and adding a tab
  would create two implementations of completeness and two places to drift.
- **No historical baggage.** Delete `show_all`, `HelpSetAll`, `HELP_ALL`,
  `render_all_lines`, and the `←` / `→` view toggle. The card does not keep a
  vestigial “all” mode.

---

## Architectural Decisions

### 1. Two surfaces, one reference

| Surface | Type | Entry | Contents | Lifecycle |
| :--- | :--- | :--- | :--- | :--- |
| **Contextual card** | `DialogKind::Help` | `F1` / `Alt-h`, TabBar help portal | `Now` only: the verbs and commands whose declared precondition holds, plus a footer link to the reference | Ephemeral overlay; `Esc`/`F1` dismiss |
| **Reference tab** | `SceneKind::Help` in `TabKind::Help` | `→` from the card, palette “Help”, or `CommandId::OpenHelpReference` | The total reference: context snapshot, tabs, global chords, every scene, every dialog, every slash spelling with provenance | Sovereign singleton tab; `Alt-w` closes; survives scene switches |

The card remains `DialogScope::Global`. The tab is a peer workspace like
Settings and Dashboard. They share one pure model
(`shell/help/model.rs`) and one row vocabulary; they differ only in selection
and density.

### 2. The card loses the second view

`DialogKind::Help` keeps:

- the `Now` rows from `scene_verbs` + the editorial `NOW_WORKSPACE` command ids;
- the measured key column, zero leading indent, one canonical chord per row,
  whitespace join, and the middle-dot ban;
- the header subtitle (scene, or the thread's authentic title, never an id
  tail);
- `Esc` / `F1` dismissal and `↑` / `↓` scrolling.

It loses:

- `HelpDialog::show_all` and every read of it;
- `InputAction::HelpSetAll`;
- `ContentModalSpec::HELP_ALL`;
- `render_all_lines` and the two-column layout;
- the `← relevant` / `→ all shortcuts` footer toggle.

In its place, the footer carries one action:

```text
→  full help
```

`Right` is still modal navigation (it is not a printable key), so
`[INV-PLANE-02]` is preserved. What changes is the destination: `Right` now
opens or focuses the reference tab and dismisses the card, instead of flipping a
boolean. The card's `Now` content is unchanged, and the footer's `Esc/F1 close`
rung remains the last thing to drop (`[INV-HELP-07]`).

`Right` is offered only when opening a tab cannot discard a pending
interaction. `SurfaceRouter::open_tab` takes and dismisses every sheet bound to
the current tab; that is correct for ordinary tab switching and unacceptable as
a side effect of reading help. The card therefore computes:

```text
can_open_reference =
    no sheet
    && no trust_review
    && every dialog in the overlay stack is Palette or Help
```

The Palette is excluded because it is a launcher, not a pending interaction: the
row is evaluated while the palette is open, and `run_selected` pops the palette
before executing. Help is excluded because it is the card the user is looking
at. Any other dialog, even one underneath the palette, blocks the entry.

When `can_open_reference` is false, the footer omits `→ full help`, the
`OpenHelpReference` palette row is unavailable with the reason “finish or
dismiss the pending prompt first”, and the card remains a read-only card. The
same predicate gates the palette entry. A reference tab must never be the
reason a permission request, a question, or a trust decision disappeared.

The predicate is a frame fact, not a second derivation: `AppContext` gains
`has_pending_interaction` (a sheet, the trust review, or any overlay in the
stack other than the Palette and the Help card), filled by the same projection
that already fills `has_overlay`. The card footer, the palette availability
function, and `open_help_reference` all read that one boolean.

### 3. The reference tab is a sovereign singleton

The new variants:

```rust
// nuo-view::view_header
pub enum SceneKind {
    // ...
    Help,
}

pub enum TabKind {
    Thread(String),
    Dashboard,
    Settings,
    Help,
}
```

Rules:

- `ClientTab::help()` has `kind: TabKind::Help`, title `"Help"`, and history
  `[SceneKind::Help]`.
- `ClientTab::accepts_scene` for a Help tab admits only `SceneKind::Help`.
  Help is never pushed into a thread's scene history; it is not a sub-scene of
  a conversation.
- `SurfaceRouter::open_tab` treats `TabKind::Help` like `Settings`: an existing
  Help tab is focused, never duplicated.
- Help is opened **beside** an existing workspace, never as the sole tab. The
  entry points all run from a frame that already has a tab (the card's frame,
  the palette, or a chord), so a Help tab can be closed with `Alt-w` and return
  through tab MRU. Closing the last tab still means “leave the client”; Help
  must never be the reason that rule fires.
- `SceneKind::Help.is_chat_pane()` is `false`: the reference owns the whole
  viewport and its own footer; no composer, no transcript, no hint bar.
- Closing the Help tab follows the normal tab MRU return. `Alt-w` is the
  canonical close; `Esc` clears the filter first and closes the tab only when
  the filter is already empty.

`SceneKind::Help` and `TabKind::Help` are exhaustive-match additions: the
compiler forces every scene projection, renderer, input scheme, palette verb
table, and scene-gallery fixture to decide what Help looks like. That is the
cost of a peer tab, and it is the reason the tab cannot silently degrade into a
dialog.

### 4. One pure model, two renderers

The shared model is built from declarations, never from literals:

```rust
pub(crate) struct ReferenceRow {
    pub chord: ChordToken,        // exact key or range token (`Alt-1..9`)
    pub label: &'static str,      // verb title or destination label
    pub owner: RowOwner,          // scene / dialog / global / slash
    pub requires: Option<Requires>,
    pub detail: &'static str,
}

pub(crate) struct ReferenceSection {
    pub title: &'static str,
    pub rows: Vec<ReferenceRow>,
}
```

`shell/help/model.rs` owns:

- `now_rows(&PaletteContext) -> Vec<ReferenceSection>` — the card's filtered
  view; it keeps the existing `Requires::check` predicate;
- `reference_rows(&PaletteContext) -> Vec<ReferenceSection>` — the total view;
  it does **not** filter on `Requires`; it attaches the reason;
- `slash_rows()` — `SlashCatalog::all()`, grouped by owner/reach
  ([ADR-0292](0292-one-name-per-surface-and-one-slash-catalog.md));
- `chord_token(...)` — the one place a chord or range is formatted.

The card renderer (`shell/overlays/help.rs`) calls `now_rows`. The reference
renderer (`shell/render/help_scene.rs` or the scene's module) calls
`reference_rows` + `slash_rows`. Neither builds a row from a string literal.
The existing `build_help_lines(ctx, show_all, ...)` is split; `show_all` is
deleted, not defaulted.

### 5. The reference is total and explains availability

The reference's sections, in order:

1. **Where you were** — the `Now` rows for the `PaletteContext` captured when the
   tab was opened (scene, focus plane, running state, highlighted entry, thread
   title, tabs). This is the same content the card showed, so the transition
   from card to tab does not lose the user's context.
2. **Tabs** — `Alt-1..9`, `Alt-[`, `Alt-]`, `Alt-w`, `Alt-t` (`New Thread`), and
   the tab-history pair, from the key declarations.
3. **Global** — every bound registry command that is not a tab/destination verb:
   palette, notices, quit, copy, help, focus, interrupt, send/steer modes.
4. **Scenes** — one section per `SceneKind`, every keycap-bearing verb, including
   verbs whose `Requires` is unmet. An unmet verb is painted with its reason
   (`only while a round runs`, `focus the transcript first (Shift-Tab)`) in the
   muted detail position. The reference never says “nothing here” for a verb the
   product owns.
5. **Dialogs** — every `DialogKind`, every dialog verb, including the same
   precondition reasons.
6. **Slash** — every catalog entry, grouped by owner (manifest, builtin, client
   workspace, console) and marked canonical/alias. Multi-word spellings
   (`/queue block`, `/permissions clear`) are printed as their own rows; they
   are not folded into a single-word index that hides their arguments.

This is the difference between the two surfaces:

- the card is a **filter**: only what can act now;
- the reference is a **catalog**: everything the product owns, with the reason
  when it cannot act.

A row carries no action. Selecting it with `Enter` expands its detail
(description, owner, precondition reason); it does not execute the verb. A
reference that runs destructive actions would be a second command palette with
worse ranking and no confirmation. `y` may copy the row's chord, which is safe
and useful; executing stays in the palette and on the chord itself.

### 6. Search, facets, and scroll

The reference tab has a query line and facets, because that is what a tab buys:

- `/` focuses the filter; typing filters rows by label, chord, owner, detail,
  and section. Matching is the same pure ranker the palette uses, over
  `ReferenceRow` rather than `Entry`. Empty query shows the full catalog.
- `Tab` cycles facets: `All`, `Tabs`, `Global`, `Scene`, `Dialogs`, `Slash`.
  `Tab` is safe here because the Help scene owns its own keys; it is not the
  composer's steer/follow-up chord.
- `↑`/`↓`/`j`/`k`, `PgUp`/`PgDn`, `Home`/`End` scroll.
- `Esc` order: clear a non-empty query; clear a non-`All` facet; close the tab.
  `Alt-w` closes immediately.
- `F1` while the reference tab is active is inert. The user is already in Help;
  opening the contextual card for the Help scene would be recursive and would
  have nothing useful to say. The footer names `Esc close` so the exit is never
  a trap.

The state is per Help tab:

```rust
pub(crate) struct HelpReferenceState {
    /// The frame captured when the tab was opened; never re-derived from the
    /// Help scene itself.
    pub snapshot: PaletteContext,
    pub query: String,
    pub facet: HelpFacet,
    pub scroll: usize,
    pub expanded: Option<usize>,
}
```

The snapshot is taken by `open_help_reference(&PaletteContext)` on every
explicit open (card `→`, palette, or a new `OpenHelpReference`). Focusing an
already-open Help tab with `Alt-1..9` does not refresh it: a reference must not
silently change under the reader. A new open is the refresh gesture. This is the
same pure-state discipline as `[INV-HELP-05]`, applied to a captured frame
instead of a live one.

### 7. Rendering and visual language

The reference tab uses the full viewport:

- one column, not two. The card's two-column packing was a way to fit more into
  a 92-column dialog; a page with a sticky section header and a measured key
  column reads better and survives the 44-column floor.
- section titles in `theme.muted()`, rows flush left at column 0 (the frame's
  padding is the only inset), keycaps padded to the widest chord actually
  painted, one canonical chord or range per row, whitespace joins, no `·`
  ([`docs/reference/tui/visual-language.md`](../reference/tui/visual-language.md)).
- the provenance (owner/reach) and the unmet reason are muted detail text, not a
  second key column. A keycap never truncates; detail yields first.
- the first screen begins at scroll 0 with “Where you were”. The full catalog
  follows immediately, so the first screen is contextual *and* the beginning of
  the complete reference. There is no mode in which the tab shows only
  recommendations.
- the footer ladder is `Esc close` (last to drop), `/ filter`, `Tab facet`,
  `↑↓ scroll`, `Enter details`, each dropped by priority on narrow terminals.
  It never prints `F1 more` inside Help (`[INV-HELP-07]`).

The typography rules of ADR-0272 §4 and §6 survive this supersession: zero
leading indent, a measured key column, whitespace peer separation, one canonical
chord or range per row, and the middle-dot ban apply to **both** surfaces. Only
the two-view modal is retired. The disposition is explicit:

| ADR-0272 rule | Disposition |
| :--- | :--- |
| `[INV-HELP-05]` stateless progressive disclosure | reaffirmed for the card |
| `[INV-HELP-06]` two-view reference integrity | **revoked**; the reference is the tab |
| `[INV-HELP-07]` footer names only what it does | reaffirmed for both surfaces |
| §4 / §6 typography and middle-dot ban | retained for both surfaces |

### 8. Lifecycle and entry points

- `CommandId::OpenHelp` remains the card (`F1` / `Alt-h`). It is the only
  chord-bearing Help command, and it is chord-only
  (`DisclosurePriority::L3Reference`): it does not occupy a palette row, because
  the palette row would be a second "Help" entry with no chord to teach.
- `CommandId::OpenHelpReference` is the palette entry
  (`DisclosurePriority::L2Palette`) and the card's `→` target. It has no
  default chord: `F1` already names the fast surface, and a second chord would
  make “help” ambiguous. The palette label is “Help” (projected from the
  destination, [ADR-0292](0292-one-name-per-surface-and-one-slash-catalog.md)
  §2), with `shortcuts` / `keybindings` as search keywords.
- The TabBar help portal continues to open the card
  ([ADR-0245](0245-tabbar-elastic-help-portal-and-in-situ-progressive-disclosure.md)).
  It does not navigate to the tab; a hover/click on chrome must not allocate a
  tab.
- The reference tab is not persisted across process restarts. It is a reading
  surface, not a workspace; the bench restores threads/tabs, and a Help tab that
  reappears after an upgrade would be a stale snapshot. `[INV-CONT-*]` applies
  to thread tabs, not to this reference.
- `DialogKind::Help` remains `RetentionPolicy::Ephemeral`; `TabKind::Help` is a
  singleton workspace, not an ephemeral overlay. Closing it discards the
  snapshot.

---

## Normative Invariants

- **[INV-HELP-08] Two Help surfaces, one reference**: `DialogKind::Help` is the
  contextual, state-gated card; `SceneKind::Help` in `TabKind::Help` is the
  total reference. Both MUST render the same pure `shell/help/model.rs`
  projection; neither renderer may author a chord, label, or section row. F1 /
  Alt-h MUST open the card, never the tab. Enforced by
  `governance::help::card_and_reference_share_one_model`,
  `governance::help::f1_opens_the_card`, and
  `governance::help::no_literal_rows_in_renderers`.
- **[INV-HELP-09] The reference is total and explains availability**: the
  reference tab MUST list every declared chord, every scene and dialog verb
  (including verbs whose `Requires` is unmet, with the declared reason), and
  every catalogued slash spelling with its owner and reach. It MUST NOT filter
  a row out because it cannot act. Enforced by
  `governance::help::reference_lists_every_declared_chord`,
  `governance::help::reference_lists_every_verb_with_reason`, and
  `governance::help::reference_lists_every_slash_with_provenance`.
- **[INV-TAB-21] Help is a sovereign singleton reference tab**: `TabKind::Help`
  MUST be opened through `open_tab(ClientTab::help())`, MUST focus an existing
  Help tab instead of allocating a second one, MUST accept only
  `SceneKind::Help` in `accepts_scene`, MUST NOT be pushed into a thread tab's
  scene history, and MUST NOT be the sole tab. Enforced by
  `governance::help::help_tab_is_a_singleton_peer`,
  `governance::help::help_is_never_a_thread_sub_scene`, and
  `governance::help::help_is_never_the_only_tab`.
- **[INV-HELP-06] (revokes ADR-0272) Two-View Reference Integrity**: the
  in-modal `Now`/`All` toggle, `HelpSetAll`, `ContentModalSpec::HELP_ALL`, and
  the `render_all_lines` two-column complete view are retired. A complete
  reference MUST be the Help tab, not a modal view.
- **[INV-HELP-05] (reaffirms ADR-0272) Stateless Progressive Disclosure From
  One Projection**: the card's `Now` rows MUST be a pure function of the
  frame's `PaletteContext`; no seen-once tracking, no persistence, no graduated
  tips.
- **[INV-HELP-07] (reaffirms ADR-0272) Chrome Renders Only What It Does**: the
  card and the tab footer MUST name only actions that work in that surface.
  Neither may degrade to `F1 more`; `Esc close` is the last rung to drop.
- **[INV-HELP-03] (reaffirms ADR-0131) Non-Printable Dual Activation**: `F1`
  and `Alt-h` MUST both open the contextual card.
- **[INV-HELP-04] (revises ADR-0131) Sole Chord Discovery Surface**: the Help
  card and the Help reference tab are the only surfaces that print a chord for
  a remappable binding; every chord they print MUST be resolved from the live
  keymap, and a range MUST be printed as its declared token (`Alt-1..9`), never
  as a plausible literal. Chrome still renders affordances, not chord literals.

---

## Consequences & Trade-offs

- **Positive**
  - The complete reference finally has a surface that can hold it: full
    viewport, filter, facets, stable scroll, section index, provenance, and
    precondition reasons.
  - The card gets simpler: no `show_all`, no second layout, no second footer
    mode, no two-column measurement. The transient surface stays transient.
  - One model feeds both surfaces, so the card and the tab cannot disagree
    about a row. The “All is complete” claim becomes a testable property of the
    tab, not a hopeful label on a toggle.
  - The transition is one key: `→` from the card. The user keeps the fast card
    for “what now?” and gets a page for “what else?”.
  - F1 keeps working over any scene, sheet, dialog, and the trust review, which
    a tab navigation cannot.
- **Negative & Incurred Costs**
  - Adding `SceneKind::Help` and `TabKind::Help` touches the closed sets and
    every exhaustive projection/render/input/palette match. The compiler is the
    migration guide, but the diff is wide.
  - The Help tab needs a snapshot because the live `PaletteContext` of an active
    Help tab describes Help, not the thread the user came from. The snapshot can
    go stale; the rule is “refresh on explicit open, never on focus”. That is a
    documented limitation, not a silent one.
  - Users who liked the in-card `→ all shortcuts` toggle lose it. The
    replacement is one key to a better surface, and `Alt-w` returns to the
    previous tab via MRU. The card's footer names the new destination.
  - The scene gallery and coverage ledger grow a fixture; the reference tab
    must be painted deterministically at the 44-column floor and at a wide
    terminal.
- **Migration**
  1. Add `SceneKind::Help`, `TabKind::Help`, `ClientTab::help()`;
     update `ALL`, `label`, `scene_label`, `is_chat_pane`, `accepts_scene`,
     `current_scene`, `open_tab`, projection, render dispatch, input scheme,
     palette `scene_verbs`, and the scene gallery ledger.
  2. Extract `shell/help/model.rs` from `overlays/help.rs`; split
     `build_help_lines` into `now_rows` and `reference_rows`; delete
     `show_all` and `render_all_lines`.
  3. Delete `HelpSetAll`, `ContentModalSpec::HELP_ALL`, and the card's `←`/`→`
     view toggle. Repurpose `Right` to `OpenHelpReference`.
  4. Add `CommandId::OpenHelpReference` and its palette row; add
     `HelpReferenceState` and `open_help_reference(&PaletteContext)`.
  5. Add the reference renderer with the six sections, filter, facets, scroll,
     and details.
  6. Add the Help scene verbs (`help.filter`, `help.facet`, `help.top`,
     `help.bottom`, `help.close`) to `palette::verbs`; make the palette and the
     footer read the same table.
  7. Add the governance tests and the visual fixture; run the scene gallery
     gate.
  8. Update ADR-0272 to `superseded_by: ADR-0293`; update living references
     that describe the two-view modal.

---

## Rejected Alternatives & Negative Knowledge

1. **Keep the two-view modal and add the tab.** Rejected: two complete surfaces,
   two renderers, two completeness claims. The card's `All` would immediately
   drift from the tab, and the user would have to guess which “all” is complete.
2. **Make F1 open the Help tab directly.** Rejected: F1 is the only discovery
   key that works over a permission sheet, a trust review, or any dialog. A tab
   navigation would destroy the foreground the user was looking at. The card is
   the context-preserving surface; the tab is the destination.
3. **Push `SceneKind::Help` into the active thread's scene history (like
   `CommandLog` / `Diff`).** Rejected: Help is client-global, not thread-scoped.
   Pushing it would put a Help entry in every thread's back stack, close it with
   the thread tab, and make the same reference exist once per thread.
4. **Make the card full-screen on `→` (a “zoom” mode) instead of a tab.**
   Rejected: a full-screen modal still traps input, is dismissed by `Esc`, and
   cannot survive navigation. It buys rows but not a place. If the goal were
   only “read a few more rows once”, zoom would be enough; the goal is a durable
   reference, so it is a tab.
5. **Keep the two-column layout in the tab.** Rejected: it was a compression
   technique for a 92-column dialog. On a page it forces truncation at the
   44-column floor and turns provenance into a third column. One column with a
   measured key cell is the readable form.
6. **Recompute “Where you were” live from the active Help scene.** Rejected:
   once the Help tab is active, the live context describes Help. A reference
   that rewrites its own first section would be a mirror of itself. Snapshot on
   explicit open is honest; stale is visible and refreshable.
7. **Let `Enter` on a reference row execute the verb.** Rejected: a reference
   is not a palette. Executing from a list of destructive verbs with no
   confirmation and weaker ranking is a safety regression. `Enter` expands
   detail; the chord remains the execution path.
8. **Persist the Help tab and its scroll across restarts.** Rejected: the bench
   restores the user's work, not a reading position. A persisted snapshot would
   describe a frame that no longer exists; a persisted tab would consume a slot
   for a surface the user can reopen in one key.
9. **Put Help inside Settings as a category.** Rejected: Settings is mutable
   configuration; Help is a read-only reference. They have different lifecycle,
   different input, and different footer contracts. Sharing a tab would make
   “Settings” mean two things.
10. **Model the reference as `DialogKind::Help` with a `FullScreen` flag.**
    Rejected: a dialog is ephemeral and traps input by construction. A flag
    would leave every dialog rule (retention, dismissal, overlay purity) with an
    exception, and the tab identity would still be missing.

---

## Acceptance Gates

- `card_and_reference_share_one_model`: the card and the tab both call
  `shell/help/model.rs`; a source scan rejects a chord, label, or section title
  literal in either renderer.
- `reference_lists_every_declared_chord`: from ADR-0291's declaration set; the
  reference contains every exact chord and every range token.
- `reference_lists_every_verb_with_reason`: for every scene and dialog verb
  whose `Requires` is unmet under the snapshot, the reference contains the verb
  title and `Requires::reason()`.
- `reference_lists_every_slash_with_provenance`: from ADR-0292's catalog; every
  entry appears once, with its owner and reach.
- `f1_opens_the_card`: F1/Alt-h open `DialogKind::Help` from every scene, the
  trust review, and a sheet; neither opens the tab.
- `reference_entry_never_discards_a_pending_decision`: with a sheet, the trust
  review, or any non-Help dialog active, `Right` is inert, the footer omits
  `→ full help`, and the palette row is unavailable with the stated reason.
- `help_tab_is_a_singleton_peer`: opening Help twice yields one tab; focusing
  it does not duplicate it; `Alt-w` closes it and returns via MRU.
- `help_is_never_a_thread_sub_scene`: `accepts_scene` rejects every scene except
  `SceneKind::Help`; a thread tab's history never contains `Help`.
- `help_is_never_the_only_tab`: opening Help from any entry point leaves at
  least one non-Help tab in the router; a test that removes every other tab
  fails the entry rather than leaving Help alone.
- `two_view_modal_is_gone`: `HelpSetAll`, `show_all`, `HELP_ALL`, and
  `render_all_lines` are absent; a source scan fails if any returns.
- `help_reference_renders_at_the_floor_and_wide`: the scene gallery fixture
  paints the tab at 44 and 120 columns with no leading indent, no `·`, no
  truncated keycap, and a footer that keeps `Esc close`.
