---
id: ADR-0286
title: "Retire the Shadow Key Table: Every Executable Chord Is Declared Once"
status: accepted
date: 2026-12-01
scope: tui/input, tui/keymap, tui/overlays, ui-primitives, docs/reference
superseded_by: null
amends:
  - "[ADR-0040](0040-cross-domain-action-matrix-and-polymorphic-tui-spatial-topology.md) (`[INV-KEY-01]`: tab ordinals stay `Alt-1..9`; `[INV-KEY-02]`: history chords are corrected to `Alt-[` / `Alt-]`)"
  - "[ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md) (`[INV-PLANE-03]` / `[INV-PLANE-04]`: the canonical chord set becomes a declaration the resolver and the reference both read)"
negative_knowledge: true
---

# 0286. Retire the Shadow Key Table: Every Executable Chord Is Declared Once

- **Status**: Accepted
- **Date**: 2026-12-01
- **Amends**: [ADR-0040](0040-cross-domain-action-matrix-and-polymorphic-tui-spatial-topology.md),
  [ADR-0151](0151-command-domain-orthogonality-sovereign-tab-navigation-and-help-modal-purification.md)
- **Related**: [ADR-0092](0092-uncompromising-scenebar-breadcrumb-topology-bidirectional-navigation-and-symmetric-keybindings.md),
  [ADR-0131](0131-help-dialog-architecture-tabbar-status-cluster-and-model-bar-purification.md),
  [ADR-0287](0287-one-name-per-surface-and-one-slash-catalog.md),
  [ADR-0288](0288-help-is-a-contextual-card-and-a-peer-reference-tab.md)

---

## Context and Problem Statement

The client has two key tables that can both answer “what does this chord do?”:

1. **The declaration** — `keymap::COMMAND_REGISTRY`, whose `CommandSpec.bindings`
   are what `GlobalOverrides::effective_binding`, the palette, and the Help card
   read. A user remap lands here.
2. **The shadow table** — `input::router::hard_bound_global_action`
   (`crates/nuo/src/shell/input/router.rs:490`), a literal `match` on the raw
   `KeyEvent` that runs **before** the registry
   (`crates/nuo/src/shell/input/router.rs:360`).

The shadow table currently resolves eight chord families:

| Chords | Shadow action | Also declared in `COMMAND_REGISTRY`? |
| :--- | :--- | :--- |
| `Alt-0` | `NavigateDashboard` | yes |
| `Alt-,` | `NavigateSettings` | yes |
| `Alt-w` | `CloseTab` | yes |
| `Alt-t` | `NewTab` | yes |
| `Alt-o` | `OpenNotices` | yes |
| `Alt-1..9` | `SelectTab(n)` | **no** |
| `Alt-[` / `Alt-]` | `TabHistoryBack` / `TabHistoryForward` | **no** |

Five families are declared twice; three families are declared only in a
resolver that carries no label, no description, and no id. That split produces
six concrete defects:

1. **A remap does not revoke the old chord.** `Alt-w` is handled by the shadow
   table before `registered_global_action` runs, so rebinding `close_tab` to
   `Alt-x` leaves `Alt-w` closing the tab. The same is true for `Alt-t`,
   `Alt-0`, `Alt-,`, and `Alt-o`. The keymap reports one effective chord; the
   terminal still accepts two.
2. **The Help reference cannot be total.** `Alt-1..9`, `Alt-[`, and `Alt-]`
   have no `CommandId`, no label, and no row source. No renderer can print them
   without inventing text, which `[INV-AFFORDANCE-08]` forbids.
3. **One chord has two owners.** A change to `canonical_global_chord` moves the
   registry answer while the shadow table keeps the old one; the two can
   disagree without a compile error.
4. **The resolver is not enumerable.** Tests can assert over
   `COMMAND_REGISTRY`; they cannot assert over a `match` arm. “Every chord is
   discoverable” is therefore unprovable.
5. **Range bindings are inexpressible.** `Alt-1..9` is one action with nine
   chords. `CommandSpec.bindings: &'static [Key]` can say that as nine entries,
   but a keyless command id cannot tell the handler which ordinal fired.
6. **The documentation has already drifted.** `docs/reference/lifecycle-and-action-semantics.md`
   and `docs/explanation/terminal-shortcuts-and-conflicts.md` describe
   `Alt-1..9`, `Alt-[`, and `Alt-]` as first-class workspace chords; the
   registry cannot name them.

This is not a rendering problem. It is a declaration problem: the product has
one key vocabulary and two implementations, and the one the user can remap is
not the one that runs first.

---

## Decision Drivers

- **One fact, one declaration.** A chord that can execute is either in the
  declaration or it does not exist. There is no shadow path.
- **Remaps are total.** Rebinding a command must retire the old chord
  everywhere, including the chords that used to be “hard-bound”.
- **The reference must be generated, not copied.** The Help card and the Help
  reference tab must read the same table the router reads
  ([ADR-0287](0287-one-name-per-surface-and-one-slash-catalog.md),
  [ADR-0288](0288-help-is-a-contextual-card-and-a-peer-reference-tab.md)).
- **Ranges are first-class.** `Alt-1..9` is a range binding, not nine
  near-identical commands and not a string literal in a renderer.
- **Break clean.** Delete the shadow table; do not mirror it into the
  reference or keep it “for compatibility”.

---

## Architectural Decisions

### 1. Delete `hard_bound_global_action`; one resolver remains

`input::router` resolves every global chord through exactly one path:

```text
KeyEvent -> keymap::resolve_global_key_with(key, GlobalOverrides)
         -> ResolvedCommand { id, key }
         -> InputAction
```

`hard_bound_global_action` is deleted. Its eight chord families move into
`COMMAND_REGISTRY`, including the three families that only existed in the
shadow table. The router no longer contains a literal chord match. The
`resolve_global_key` / `resolve_global_key_with` pair remains the only
translation from a key to a command.

The match is over `CommandId`, not over `KeyCode`:

- `CommandId::NavigateDashboard`, `NavigateSettings`, `CloseTab`,
  `NewTab`/`NewThread`, and `OpenNotices` keep their existing rows and chords.
- `CommandId::SwitchTab` is added with an ordinal range binding.
- `CommandId::TabHistoryBack` and `CommandId::TabHistoryForward` are added with
  exact bindings.

The registry row is the only place that names the chord; the router only
dispatches the id.

### 2. Bindings are patterns, not only keys

`CommandSpec.bindings` changes from `&'static [Key]` to
`&'static [Binding]`:

```rust
pub enum Binding {
    /// One chord, one command.
    Exact(Key),
    /// One command, a contiguous ordinal range (`Alt-1..9`).
    OrdinalRange { first: Key, last: Key },
}
```

`Binding::OrdinalRange` is deliberately narrow: it exists for the tab ordinal
family, not as a general key-pattern language. The range renders as one
canonical token (`Alt-1..9`), not nine rows. The palette may still project one
entry per open tab with its concrete `Alt-N` keycap; that is a *destination
projection*, not a second declaration.

`ResolvedCommand` carries the matched `Key`:

```rust
pub struct ResolvedCommand {
    pub id: CommandId,
    /// The exact chord that fired, so a range command can derive its argument.
    pub key: Key,
}
```

`CommandId::SwitchTab` derives its ordinal from `key` inside the executor. No
caller re-parses the chord, and no handler guesses.

### 3. The registry is total; the reference is total

Two mechanical claims follow, and both are invariants:

- Every chord the router can resolve appears in `COMMAND_REGISTRY` with a
  label, a description, and a command id.
- Every declared chord appears in the Help reference, including ranges
  (`Alt-1..9`) and the history pair (`Alt-[` / `Alt-]`).

“Hard-bound” stops being a category. A chord is either declared or
non-existent.

### 4. `Alt-[` / `Alt-]` replace `Alt-Left` / `Alt-Right` as the history pair

`[INV-KEY-02]` in [ADR-0040](0040-cross-domain-action-matrix-and-polymorphic-tui-spatial-topology.md)
declared `Alt+Left` / `Alt+Right` for history. That chord never shipped: the
router resolves `Alt-[` / `Alt-]`, and the living reference documents them.
`Alt-Left` / `Alt-Right` remain Readline word-skip in a text field and are not
stolen by the client. The declaration records the shipped chords; the old ADR
is corrected by this one.

### 5. Range commands and remap policy

`SwitchTab` is a range command. It has one canonical binding family
(`Alt-1..9`). A user may not remap it to a single chord: a single chord cannot
express nine destinations, and accepting one would silently collapse the range.
`GlobalOverrides::from_config` rejects a single-chord remap for `SwitchTab` with
a diagnostic that names the range. The exact-bound commands remain freely
remappable.

### 6. Documentation follows the declaration

`docs/reference/lifecycle-and-action-semantics.md`,
`docs/explanation/terminal-shortcuts-and-conflicts.md`, and the ADR-0151 chord
table are projections of the registry. A chord list written by hand in a living
document is a second copy; the migration replaces it with a generated table or
a test that compares the two.

---

## Normative Invariants

- **[INV-KEY-03] Every executable chord is declared exactly once**: a chord the
  input router can resolve MUST appear in `COMMAND_REGISTRY` (for a global
  command) or in the surface verb declaration (for a scene/dialog verb) with a
  label and an owning id; a declared chord MUST appear in the Help reference.
  No resolver may contain a literal chord match that is absent from the
  declaration. Enforced by
  `governance::key_reference::every_executable_chord_is_declared` and
  `governance::key_reference::reference_lists_every_declared_chord`.
- **[INV-KEY-01] (reaffirms ADR-0040) Tab Navigation Uniformity**:
  `Alt-1..9` MUST exclusively navigate tabs by ordinal index; `Alt-w` MUST
  close the active tab.
- **[INV-KEY-02] (revises ADR-0040) Bi-Directional History Chords**: `Alt-[`
  MUST step backward in the active tab's navigation stack; `Alt-]` MUST step
  forward. `Alt-Left` / `Alt-Right` MUST remain Readline word-skip and MUST NOT
  be claimed by the client.

---

## Consequences & Trade-offs

- **Positive**
  - One resolver and one declaration. A remap is total: the old chord stops
    working because the shadow table that used to keep it alive is gone.
  - The reference can print `Alt-1..9`, `Alt-[`, and `Alt-]` without inventing
    text, so “all shortcuts” becomes a checkable claim.
  - The registry becomes enumerable: tests can assert totality, uniqueness, and
    remap behavior over data instead of over control flow.
  - The range is expressed once, so the palette, the reference, and the router
    cannot disagree about what `Alt-7` means.
- **Negative & Incurred Costs**
  - `CommandSpec` gains a non-`Copy` binding type; every consumer that assumed
    `Key` needs a projection (`Binding::canonical_key()` for the common case).
  - The router’s return type grows from `CommandId` to `ResolvedCommand`; the
    config parser, palette keycap projection, and tests move with it.
  - A range cannot be partially remapped. That is a deliberate limit, not a
    missing feature: nine destinations need nine chords.
  - Users who relied on a remap leaving the old chord alive will see the old
    chord stop. That is the bug being fixed, not a regression.
- **Migration**
  1. Introduce `Binding` and `ResolvedCommand`; keep `Key`-only helpers as
     projections.
  2. Move the eight shadow families into `COMMAND_REGISTRY`; add
     `SwitchTab`, `TabHistoryBack`, and `TabHistoryForward`.
  3. Delete `hard_bound_global_action` and the literal `match`.
  4. Add the `SwitchTab` executor that reads the matched `Key`; reject
     single-chord remaps with a diagnostic.
  5. Add the two governance tests and the reference-totality test.
  6. Delete every hand-written chord table from living docs; generate or
     compare.

---

## Rejected Alternatives & Negative Knowledge

1. **Keep the shadow table and mirror it into Help.** Rejected: that is the
   second-copy defect this ADR exists to remove. A mirror has to be updated on
   every remap and cannot be proven complete.
2. **Print `Alt-1..9` / `Alt-[` / `Alt-]` as literal strings in the Help
   renderer.** Rejected by `[INV-AFFORDANCE-08]`: a chord the caller cannot
   resolve from the keymap is a plausible keycap, and a plausible keycap is a
   lie after the first remap.
3. **Declare nine `SelectTab` commands, one per ordinal.** Rejected: the action
   is one command with a range, not nine commands. Nine ids would multiply the
   palette, the reference, and every exhaustive `CommandId` match.
4. **Declare `SwitchTab` with nine exact bindings and no key parameter.**
   Rejected: the executor would receive `CommandId::SwitchTab` with no way to
   know which tab fired. A keyless range is a command that cannot do its job.
5. **Keep `Alt-Left` / `Alt-Right` and translate them to `Alt-[` / `Alt-]`.**
   Rejected: `Alt-Left` / `Alt-Right` are Readline word-skip in the composer;
   claiming them would break text editing, the exact collision the terminal
   conflict matrix forbids.
6. **Leave the shadow table for “compatibility”.** Rejected: the compatibility
   it preserves is a remap that silently keeps the old chord. There is no user
   contract that says a retired chord must keep firing.

---

## Acceptance Gates

- `every_executable_chord_is_declared`: builds the set of chords the router can
  resolve (by exercising the resolver over the declaration) and the set of
  declared chords; the two sets are equal.
- `reference_lists_every_declared_chord`: the Help reference contains every
  declared chord, including the ordinal range token and the history pair.
- `remap_revokes_the_old_chord`: remapping `CloseTab`, `NewThread`,
  `NavigateDashboard`, `NavigateSettings`, and `OpenNotices` makes the old
  chord inert and the new chord active.
- `switch_tab_derives_its_ordinal_from_the_matched_key`: every `Alt-1..9`
  selects the corresponding tab; a single-chord remap of `SwitchTab` is
  rejected.
- `no_shadow_chord_match_exists`: a source scan fails if
  `hard_bound_global_action` or an equivalent literal chord match reappears.
