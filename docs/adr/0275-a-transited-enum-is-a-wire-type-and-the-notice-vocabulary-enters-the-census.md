---
id: ADR-0275
title: "A Transited Enum Is A Wire Type: The Notice Vocabulary Enters The Census"
status: accepted
date: 2026-12-29
scope: protocol/events, tool/events, protocol/version, test-support/dev, docs/adr
superseded_by: null
supersedes:
  - "the `wire-census.txt` surface list, which covered only the containers and not the enums they carry"
negative_knowledge: true
---

# 0275. A Transited Enum Is A Wire Type: The Notice Vocabulary Enters The Census

- **Status**: Accepted
- **Date**: 2026-12-29
- **Amends**: [ADR-0136](0136-wire-drift-is-a-frame-not-a-disconnect.md) (`[INV-WIRE-10]`
  now covers transited enums), [ADR-0134](0134-two-track-notice-architecture-sovereign-notice-center-dialog-and-footer-dock-eradication.md)
  (the notice vocabulary is a wire surface, not internal presentation state)
- **Derives from**: [ADR-0273](0273-a-thread-freezes-its-project-context-at-birth-and-restores-it-on-open.md)

## Context and Problem Statement

`wire-census.txt` records the shape of `Wire`, `AgentRequest`, `AgentResponse`,
`MonitorEvent`, `RoundEvent`, `RoundScope`, `TurnContext`, `ServerPhase`,
`ServerInitStage`, `ThreadPhase`, and `ThreadTarget`. It did **not** record
`NoticeKind`, `NoticeSeverity`, `NoticeSource`, or `AgentNotice`.

Those four are not internal. `RoundEvent::Notice(AgentNotice)` carries them across
the IPC boundary, and the transcript persists them. The census saw
`RoundEvent`'s variant list — which spells the word `Notice` — and nothing about
what a `Notice` *is*.

Two variants were added under that hole: `ImageInputWithheld` and
`PayloadRelief`. Neither moved `PROTOCOL_VERSION`. A peer that predates either
one can only discover it at decode time, mid-session, as an unreadable frame —
which ADR-0136 exists to prevent and which no gate was watching for.

ADR-0273 adds `NoticeKind::ContextBaseline`, and would have been the third such
addition. The rule `[INV-WIRE-10]` states ("a wire-surface change and a
protocol-number change ship together") was never wrong; the census that enforces
it simply could not see these types. **A rule whose gate cannot observe the
violation is a rule held up by memory.**

## Architectural Decisions

### 1. Transit is membership

A type is part of the wire surface when it can appear inside a wire frame —
directly, as a variant payload, or as a field of such a payload. `AgentNotice` is
inside `RoundEvent::Notice`, so all four notice types are members.

This is a *reachability* rule, not a list someone maintains by taste. It is
stated in the census source beside the entries so the next addition has a reason
to consult rather than a precedent to imitate.

### 2. The census covers the enum, the severity, the source, and the container

All four are now in `CENSUS_TYPES`:

| Type | Why it is wire |
| :--- | :--- |
| `NoticeKind` | A variant the receiver cannot name is a frame it cannot classify |
| `NoticeSeverity` | Drives client-side escalation; a new level changes behaviour |
| `NoticeSource` | Drives which surface speaks; a new producer changes routing |
| `AgentNotice` | The container: its field set is the decoded shape |

The shape digest already normalizes comments and layout and preserves container
serde attributes, so this costs no new machinery — the census is a list.

### 3. `PROTOCOL_VERSION` moves to 38

The bump covers both the new `NoticeKind::ContextBaseline` and the new
`ContextPlanView` fields (`drift_basis`, `baseline_drift`, `epoch`), which reach
`AgentResponse::ContextPlan`. A v37 peer decodes neither, so the floor moves with
the ceiling — the same clean-break policy every earlier bump states.

### 4. The census comment states the rule it enforces

The entries carry the reason inline, because the failure mode this ADR fixes is a
reader who looked at the list, saw a type absent, and concluded it was not wire.
A bare list documents its own contents; a list with a stated membership rule
documents how to extend it.

## Normative Invariants

- **[INV-WIRE-11] A Transited Type Is A Census Member**: any type reachable inside
  a wire frame's declaration is a member of `CENSUS_TYPES`. The four notice types
  are the currently-known closure of `RoundEvent::Notice`; a peer-visible type
  added to that path without a census entry is the defect this ADR names.
  Enforced by `test_inv_wire_census_matches_protocol_version` — it now fails when
  `NoticeKind` changes without a bump, which it previously could not.

## Consequences & Trade-offs

- **Positive**: `NoticeKind`, `NoticeSeverity`, `NoticeSource`, and `AgentNotice`
  are gated from now on, so the next variant either moves the number or fails CI.
  The hole that let two earlier variants through is closed rather than documented.
  The census stays a list, with no new parsing machinery.
- **Negative & Incurred Costs**: `PROTOCOL_VERSION` 37 → 38 forces a clean break
  with any deployed v37 peer for a change that is additive on the wire — which is
  the policy, but it is a real cost paid for a real hole. `wire-census.txt` grows
  by four types and eight lines.
- **Neutral**: no runtime behaviour changes; no new crate; the notice routing and
  presentation paths are untouched.

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Leave the notice vocabulary out and rely on review

- **Why considered**: The census is about framing; a notice is "just a payload".
- **Why rejected**: That is the reasoning that let `PayloadRelief` and
  `ImageInputWithheld` through. A receiver that cannot decode a variant does not
  experience it as "just a payload" — it experiences an unreadable frame
  mid-session, and ADR-0136's whole point is that such a frame must be named, not
  discovered.

### Alternative B — A blanket "every public enum in nuo-tool is wire" rule

- **Why considered**: One rule instead of a reachability argument.
- **Why rejected**: `nuo-tool` holds plenty of genuinely internal vocabulary
  (`TodoStatus`, tool-output shapes that never leave the process). A blanket rule
  would force protocol bumps for changes no peer can observe, which is the
  "bump that says nothing" failure the census already rejects.

### Alternative C — Bump the protocol for the variant, defer the census

- **Why considered**: Fixes today's violation with the smallest diff.
- **Why rejected**: It fixes the instance and preserves the defect. The next
  notice variant would repeat this ADR, and the one after that would repeat it
  again — which is exactly what happened between `PayloadRelief` and today.

## Links

- [ADR-0136](0136-wire-drift-is-a-frame-not-a-disconnect.md) — the census and
  `[INV-WIRE-10]`
- [ADR-0134](0134-two-track-notice-architecture-sovereign-notice-center-dialog-and-footer-dock-eradication.md) — the notice architecture these types serve
- [ADR-0273](0273-a-thread-freezes-its-project-context-at-birth-and-restores-it-on-open.md) — the change that surfaced the hole
- `crates/nuo-test-support/src/dev/wire_census.rs` — `CENSUS_TYPES` and the
  membership rationale
- `crates/nuo-test-support/src/dev/wire-census.txt` — the renewed surface at
  protocol 38
