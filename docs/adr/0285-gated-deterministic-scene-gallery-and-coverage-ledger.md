---
id: ADR-0285
title: "The Scene Gallery Becomes a Gated, Deterministic Catalog of Every Reachable Surface"
status: accepted
date: 2026-11-30
scope: tui/devtools, presentation/nuo-view, test/visual-regression
superseded_by: null
amends:
  - "[ADR-0259](0259-production-path-scene-gallery-and-authentic-appearance-specimen.md) (expands the catalog, makes the artifact deterministic, and adds the missing regression gate)"
negative_knowledge: true
---

# 0285. The Scene Gallery Becomes a Gated, Deterministic Catalog of Every Reachable Surface

- **Status**: Accepted
- **Date**: 2026-11-30
- **Amends**: [ADR-0259](0259-production-path-scene-gallery-and-authentic-appearance-specimen.md)
- **Related**: [ADR-0185](0185-storybook-retirement-and-single-presentation-path.md), [ADR-0145](0145-composer-and-transcript-are-peer-focus-planes.md), [ADR-0178](0178-layered-test-architecture-and-hermetic-e2e-boundary.md), [ADR-0263](0263-session-trace-orthogonal-navigation-and-deterministic-round-inspector.md), [ADR-0270](0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md)

---

## Context and Problem Statement

[ADR-0185](0185-storybook-retirement-and-single-presentation-path.md) retired the
declarative storybook because it was a second implementation rather than a
verification mechanism, and [ADR-0259](0259-production-path-scene-gallery-and-authentic-appearance-specimen.md)
answered the resulting gap with a *production-path* gallery: a Cargo example that
paints real renderers over domain fixtures, plus an authentic Appearance
specimen. That decision was right and is kept. Its execution left four holes,
each found by auditing the shipped catalog rather than its description:

1. **The catalog covered a fraction of the surfaces.** The example painted eight
   scenes, but the shell exposes 33 `pub fn draw_*` entry points. Nothing
   recorded the difference, so the uncovered set was invisible: the entire
   thread-context family (Tools, MCP, Skills, Permissions), the question modal,
   stdin injection, the trust review, the follow-up queue, the context-plan
   inspector, Thread Stats, Session Trace, the port share, the armed/copy toasts
   and four of the five settings categories had no frame at all.
2. **The artifact was not reproducible.** `--dump` passed `Instant::now()` as the
   round start, so the activity strip's elapsed label depended on when the
   process ran, and every label derived from a fixture timestamp was formatted
   through the host's time zone. A gallery whose output changes per invocation
   cannot be asserted, which is why it had no assertions.
3. **There was no gate.** CI compiled the example (`clippy --all-targets`) but
   never ran it. A renderer could lose its background banding, its selected row
   or its entire body and CI stayed green: the gallery proved "it renders",
   never "it still looks the same".
4. **The documentation had drifted from the code.** The decision section of
   ADR-0259 listed eight scenes while its consequences section claimed six, and
   the example's own module header claimed six.

A gallery that is neither complete nor run by CI is a demo, not a verification
substrate. This ADR makes it a catalog with a ledger and a gate.

---

## Architectural Decisions

### 1. The catalog is a registry, and it covers every reachable surface

`crates/nuo/examples/scene_gallery/` becomes a module tree:

- `main.rs` — CLI, the interactive workbench, and the headless dump;
- `gallery/mod.rs` — the `SceneDef` registry, the deterministic `SceneCtx`, and
  the artifact renderers (`render_ink`, `render_ansi`, `blit_grid`);
- `gallery/fixtures.rs` — domain fixtures only (`TranscriptMessage`,
  `MonitoredThread`, `ContextPlanView`, `TokenSourceReport`,
  `ThreadContextSnapshot`, `WebConfigView`, `DiffViewerState`, …);
- `gallery/scenes/{transcript,fleet,settings,overlays,telemetry}.rs` — one
  production renderer call per scene, grouped by surface family.

The registry carries 26 scenes across six domains: transcript (running, focus &
browse, trust review), diff, dashboard, all five settings categories, the overlay
family (permission sheet, question modal, stdin injection, `ask_user`, thread
picker, follow-up queue, context plan, Tools, MCP, Skills, Permissions, port
share, armed toast, copy-failure toast), and telemetry (Thread Stats, Session
Trace). Every scene is a `fn(&mut Frame, &SceneCtx)` that calls a shipped
renderer; no scene owns a painter of its own.

`SceneDef` also carries a stable kebab-case `id`, which is simultaneously the
`--scene` selector and the snapshot name, so a scene cannot exist in one place
and be missing from the other.

### 2. The artifact is deterministic

- `SceneCtx::new` fixes the animation phase and reports the round as started
  exactly `FIXED_ELAPSED` ago. Because elapsed labels round to whole seconds
  (`nuo_view::chrome::common::format_elapsed`), the painted number is always the
  same.
- Fixture timestamps are constants, and the test binary runs with `TZ=UTC`
  (`.config/nextest.toml` setup script), because those labels are formatted
  through the system time zone.
- The artifact is one function's output, shared by the workbench (`--dump --ink`)
  and the gate: the trimmed text grid, a sorted **style fingerprint** (every
  distinct `fg`/`bg`/modifier combination with its cell count), and a per-row
  **background map** with a sorted legend. Text alone cannot see a palette change;
  a positional full-style map would need one symbol per colour pair and the
  Appearance specimen legitimately paints ninety of them.

### 3. The catalog is gated by snapshots

`crates/nuo/tests/scene_gallery_snapshot.rs` includes the gallery module through
`#[path]` — so the workbench and the gate are literally the same code — renders
every scene in `zen` and `paper`, and asserts the artifact with `insta`.

Two palettes rather than seven: `zen`/`paper` straddle the polarity boundary
where surface and specimen defects live, palette *values* are already governed by
the color-purity firewall (`[INV-COLOR-01]`), and the seven-palette matrix stays
a one-command human review (`--dump --theme all`).

The per-scene snapshots are accompanied by structural tests: ids are unique and
slug-shaped, `--scene` resolves by id and by index, and every scene paints at
least five non-empty rows with a non-empty style fingerprint (a scene that
stopped feeding its renderer fails even if its snapshot is "stable").

### 4. Coverage is a ledger, not a claim

The gate also scans `crates/nuo/src/shell/overlays`, `src/shell/render/mod.rs` and
`nuo-view/src/views/settings` for every `pub fn draw_*` entry point and requires
each one to be **called from the gallery source** or named in `NOT_GALLERIED`
with a reason. The gallery side is mechanical, so replacing a production call
with a hand-written painter fails the test. An exclusion that is in fact
galleried fails too, so the list cannot rot into a set of stale excuses.

Seventeen entry points remain excluded, and they share one cause: their input is
a projection assembled by the harness, the durable store, the readiness probe or
a live OAuth flow (`ThreadTree`, `UsageStatsReport`, `ProviderQuotaSnapshot`, the
provider connection system, `LandingGuidance`), or crate-private state captured
from a live `App` (the help card's `PaletteContext`). Synthesizing one inside the
gallery would create a second source of truth for that projection — the exact
failure ADR-0185 retired. Those surfaces are verified by the unit snapshots
beside their own renderers, and the ledger names them so the gap is stated rather
than assumed away.

### 5. Invariants

- **`[INV-TUI-PREVIEW-03]` Deterministic, Gated Gallery Artifact**: every gallery
  scene MUST render deterministically from domain fixtures, MUST be asserted by
  a checked-in snapshot in at least a dark and a light palette, and MUST be
  rendered by the same code path the interactive workbench uses.
- **`[INV-TUI-PREVIEW-04]` No Silent Coverage Gap**: every `pub fn draw_*`
  presentation entry point MUST be invoked by a gallery scene or listed in
  `NOT_GALLERIED` with a reason, and the ledger MUST NOT list a renderer that is
  in fact galleried.

---

## Consequences & Trade-offs

- **Positive**: 26 scenes instead of 8 cover every reachable overlay, all five
  settings categories and both telemetry surfaces; a visual regression in any of
  them now fails CI with a reviewable text+palette diff; the catalog and the
  workbench cannot drift because they are one module; adding a surface forces an
  explicit decision about how it is verified.
- **Negative & Incurred Costs**: 52 snapshot files (~216 KB) must be reviewed on
  an intentional visual change; a renderer whose props change requires touching
  its fixture (fails at compile time, by design); a scene that is legitimately
  local-only must be added to the ledger, and reviewers must reject an exclusion
  reason that describes a projection the gallery could actually synthesize.

---

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Snapshot the example by spawning `cargo run` from the test

- **Why considered**: asserts the exact shipped artifact with no refactor.
- **Why rejected**: a nested Cargo invocation inside the test runner borrows the
  build lock, cannot run hermetically on a read-only target directory, and
  returns wall-clock-dependent output anyway. Sharing the registry module between
  the example and the test asserts the same code with no process boundary.

### Alternative B — Restore the `dev-storybook` feature and gate the gallery on it

- **Why considered**: keeps the code inside the crate, where `pub(crate)`
  renderers are reachable.
- **Why rejected**: rejected for the reason ADR-0185/ADR-0259 already recorded.
  A feature gate moves the code into the shipped crate and its documentation
  surface without changing what it can verify; the Cargo-example placement is the
  part of ADR-0259 that was right.

### Alternative C — A full positional style map as the artifact

- **Why considered**: maximal fidelity — every cell's colour and weight in place.
- **Why rejected**: the Appearance specimen paints ninety distinct colour pairs,
  so a positional map needs ninety symbols and every inserted colour renumbers
  the rest, which makes a diff unreadable. The fingerprint asserts the same
  information (which combinations exist, and how much of the frame each covers)
  while the background map keeps the positional banding signal.

### Alternative D — Snapshot only the Appearance category

- **Why considered**: it is the only settings pane with a design-specimen
  contract (`[INV-TUI-PREVIEW-01]`).
- **Why rejected**: the other four categories own the only surfaces that describe
  provider readiness, credentials and component defaults. They had already drifted
  unnoticed once; leaving them out reintroduces the gap this ADR exists to close.

---

## Links

- [ADR-0259: Production-Path Scene Gallery and Authentic Appearance Specimen](0259-production-path-scene-gallery-and-authentic-appearance-specimen.md)
- [ADR-0185: The Offline Storybook Is Retired](0185-storybook-retirement-and-single-presentation-path.md)
- [ADR-0147: Semantic Color Governance Firewall](0147-semantic-color-governance-firewall-and-first-class-palette-specimen-topology.md)
- [ADR-0263: Session Trace Orthogonal Navigation](0263-session-trace-orthogonal-navigation-and-deterministic-round-inspector.md)
- [ADR-0270: The Trust Review Is a Thread Body](0270-the-trust-review-is-a-thread-body-and-a-mandatory-two-verb-decision.md)
