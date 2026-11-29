---
id: ADR-0281
title: "Local Sibling Repositories Are Co-Developed in a Linked Worktree, Never in the Canonical Lock"
status: accepted
date: 2026-05-30
scope: workspace/dependencies, docs/dev, governance/architecture_firewall
superseded_by: null
supersedes: []
amends: []
negative_knowledge: true
---

# 0281. Local Sibling Repositories Are Co-Developed in a Linked Worktree, Never in the Canonical Lock

- **Status**: Accepted
- **Date**: 2026-05-30
- **Related**: [ADR-0004](0004-federated-cluster-semver-and-release-topology.md), [ADR-0085](0085-universal-outbound-egress-substrate-and-provider-decoupling.md), [ADR-0169](0169-netune-failure-evidence-crosses-the-transport-boundary.md), [ADR-0223](0223-graticule-substrate-vt-input-parser-and-all-motion-hover.md)

---

## Context and Problem Statement

Nuo consumes two substrates it does not own: `graticule` from crates.io and
`netune` from a pinned GitHub tag (the crates.io `0.1.x` line is yanked). Both
are developed in sibling checkouts, so a change that spans the boundary has to be
verified here before a release tag exists.

The repository had a mechanism for that and had no procedure around it. The
override template (`.cargo/config.toml.example`) carried a commented `[patch]`
block, `.cargo/config.toml` was git-ignored, and `[INV-WS-01]` failed when a
patched lockfile reached CI. Everything else was folklore:

- **There was no isolated place to run a patched build.** Enabling the patch in
  the primary checkout rewrote the canonical `Cargo.lock` in place, so the
  local resolution and the release artifact competed for one file.
- **The gate had no verdict for the legitimate case.** `[INV-WS-01]` read the
  working-tree lockfile, so a patched build could not run the integration tier
  at all. The only workarounds were to skip the suite or to remember an
  exclusion filter, and neither is recorded anywhere a reviewer can see.
- **The template could silently rot.** `netune` and `netune-trace` were patched
  by name. If the workspace ever depended on a third netune crate directly, the
  patched build would mix a local `netune` with a tagged `netune-http2`, and no
  diff would say so.

A workflow whose steps live in memory is not a workflow; it is a habit that
survives until the next contributor.

## Architectural Decisions

### 1. The development build lives in a linked worktree

A patched build runs in `../nuo-dev`, a `git worktree` on a `dev` branch. The
primary `../nuo` checkout stays on `main` with no `.cargo/config.toml`, so it
always resolves the pinned tags and always owns the canonical `Cargo.lock`. The
two worktrees share the repository but not their working files, their lockfiles,
or their `target/` directories.

This mirrors the Tessera and Terse `optics` scheme, with the native-linkage half
removed: `netune` is pure Rust, so there is no `-sys` crate, C header, or shared
library whose version has to be co-varied.

### 2. The override is a committed template, enabled by copying

`.cargo/local-siblings.toml` is committed and reviewed; `.cargo/config.toml` is
git-ignored and is created only by copying the template inside `dev`. The
template patches the two entry crates (`netune`, `netune-trace`); netune's own
subcrates are `path` + `version` dependencies inside its workspace, so they
follow the same local commit without a second entry.

### 3. The hook protects the canonical lock; CI remains the boundary

`.githooks/pre-commit` is read-only. In local-patch mode it refuses a staged
`Cargo.lock` and a release-shaped `Cargo.toml` version bump; in canonical mode it
validates `cargo metadata --locked` whenever a manifest or the lockfile is
staged. The hook is feedback for the person committing, not the enforcement
boundary: CI never has `.cargo/config.toml` or a sibling checkout, so
`[INV-WS-01]` still fails there if a patched lock is committed.

### 4. The gate names the one legitimate exception

`test_inv_ws_01_lockfile_has_no_unpinned_external_path_overrides` detects an
active `[patch.*]` table, prints the local-mode notice, and returns. The
invariant it states is unchanged: external packages in the **canonical**
`Cargo.lock` resolve to a registry or Git source. A patched worktree simply does
not hold a canonical lockfile, and pretending otherwise would force contributors
to either skip the tier or disable the gate by hand.

### Normative Invariants Established

- **`[INV-WS-02]` Local patches are untracked and complete**: a local sibling
  override exists only in the git-ignored `.cargo/config.toml` of a linked
  `dev` worktree, and its patch table lists exactly the crates the workspace
  resolves from that Git source. *Enforced by*:
  `governance::architecture_firewall::test_inv_ws_02_local_sibling_template_matches_git_dependencies`,
  which fails when the template's netune table and `[workspace.dependencies]`
  Git-sourced entries diverge, or when `.gitignore` stops excluding the live
  config.

## Consequences & Trade-offs

- **Positive**:
  - A patched build and a release build can exist at the same time, on the same
    machine, without either corrupting the other.
  - The integration tier runs unmodified in the development worktree; the
    local-mode notice is printed, not silenced.
  - The template cannot drift from the dependency table: `[INV-WS-02]` compares
    the two mechanically.
  - The release step gains a written procedure and a place to record manual
    verification (`docs/dev/netune-local-development.md` §4).
- **Negative & Incurred Costs**:
  - One more worktree to create and keep reset; `dev` must be reset onto `main`
    after every promotion.
  - The hook is per-repository configuration (`core.hooksPath`), so a checkout
    that has not run the setup command gets no local feedback. CI still covers
    it.
  - `[INV-WS-01]` is weaker in `dev` by construction. That is the point, and it
    is why the skip is printed and why the gate still runs everywhere else.

## Discarded Alternatives (Negative Knowledge)

### Alternative A: Uncomment the patch in the primary checkout when needed

- **Why considered**: Zero new files, zero new concepts; the template already
  existed.
- **Why rejected**: It rewrites the canonical `Cargo.lock` in the checkout that
  produces releases, so a forgotten `git restore` ships a lockfile resolved from
  a path. It also has no `dev` branch, so a multi-day netune experiment blocks
  every other use of the main checkout.

### Alternative B: Make `[INV-WS-01]` read `git show HEAD:Cargo.lock`

- **Why considered**: It would keep the gate at full strength in every worktree,
  including `dev`, with no exemption at all.
- **Why rejected**: It turns a pure file-read governance test into a `git`
  subprocess, and it fails in an exported source tree or a tarball checkout,
  where `HEAD` is not a meaningful reference. The invariant is about the
  committed lock, and CI is the place that can prove it.

### Alternative C: Pin `netune` from crates.io

- **Why considered**: A registry dependency has a stable version requirement and
  needs no Git source in `deny.toml`.
- **Why rejected**: The published `0.1.x` line is yanked and `0.0.1` is a stale
  stub, so the registry coordinate resolves to something the workspace does not
  use. `Cargo.lock` already records the exact commit behind the tag, which is
  the reproducibility property the registry was wanted for.

### Alternative D: Vendor netune into the workspace

- **Why considered**: Removes the cross-repository boundary entirely, so there is
  no patch, no tag, and no lockfile drift.
- **Why rejected**: It dissolves the boundary that makes the substrate
  independently testable and releasable, and it turns every upstream commit into
  a Nuo commit. [ADR-0085](0085-universal-outbound-egress-substrate-and-provider-decoupling.md)
  keeps netune a separate owned substrate on purpose.

## Links

- [Local netune Development](../dev/netune-local-development.md): the operating procedure this decision authorizes.
- [Release & Versioning](../dev/release-and-versioning.md): dependency clusters and the tag-bump playbooks.
- [Testing](../dev/testing.md): the tiers that run in the development worktree.
