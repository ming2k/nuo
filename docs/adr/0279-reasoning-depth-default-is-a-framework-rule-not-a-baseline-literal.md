---
id: ADR-0279
title: "Reasoning Depth Default Is a Framework Rule, Not a Baseline Literal"
status: accepted
date: 2026-04-21
scope: protocol/effort, protocol/model, provider/*/spec, provider-catalog/list_models, model-routing/sync, persistence/config/routes
superseded_by: null
supersedes:
  - "`Model::default_effort` as a field on the compiled capability record (158 hand-written literals across 20 baseline tables)"
  - "downward-only clamping of a route's *default* depth (`Effort::clamp_to` in `channel_default`)"
  - "`Effort::High` as the vendor-neutral fallback depth"
amends: []
negative_knowledge: true
---

# 0279. Reasoning Depth Default Is a Framework Rule, Not a Baseline Literal

- **Status**: Accepted
- **Date**: 2026-04-21
- **Related**: [ADR-0068](0068-canonical-model-catalog-normalization-and-semantic-lifting.md), [ADR-0083](0083-deepseek-model-identity-reasoning-toggle-and-responses-dialect-purity.md), [ADR-0126](0126-provider-owned-model-tunables-closed-shape-vocabulary-over-open-knob-namespace.md)
- **Amends**: ADR-0126 §"default travels with the ladder it belongs to"

---

## Context and Problem Statement

ADR-0126 made reasoning depth a provider declaration: each `Model` baseline entry carries
`default_effort: Option<Effort>`, and `Effort::channel_default(preferred, ladder)` clamps that
declared preference onto the declared ladder. The intent — "the framework never picks a tier of its
own" — was right. The implementation accumulated four defects that only became visible once models
shipped real ladders.

### 1. The baseline carried a *policy* in a *capability* record

An audit of the workspace found **158 hand-written `default_effort` literals across 20 baseline
tables**, in three mutually inconsistent tiers with no rule behind any of them:

| Literal | Occurrences | Examples |
| :--- | ---: | :--- |
| `High` | 111 | every Anthropic family, every GLM-CN model, `deepseek-v4-pro` |
| `Medium` | 24 | ChatGPT-plan, Copilot, CodeBuddy-Intl, one OpenAI model |
| `Low` | 19 | `deepseek-flash`, four CommandCode DeepSeek lanes, one CodeBuddy-CN model |

Three tiers is not a declaration; it is 158 independent opinions, each of which had to be
re-litigated whenever a model shipped. Nothing in the codebase could answer "why is this model
`Low` and that one `High`", because there was no rule — only literals.

### 2. The literals contradicted the vendor's own published contract

`crates/nuo-provider-deepseek/src/spec.rs` declared `default_effort: Low` for every Flash model,
with a unit test asserting exactly that
(`"{id} must default to Low rather than Medium (which server maps to High)"`).

The vendor's own reference document checked into this repository disagrees:

```yaml
# docs/reference/openapi/deepseek.yml
deepseek-flash:
  effort_levels: [none, minimal, low, medium, high, xhigh, max, ultra]
  distinct_effort_levels: [low, high, max]
  default_effort: high
  thinking_default: enabled
```

Combined with ADR-0083's alias table (`medium` → `high`, `high` → `high`), the baseline was
commanding the model to think **two rungs shallower than its documented default**, while every
Claude route in the same session ran at `high`. The user-visible symptom was not "the model is
worse" but "this model takes twice the turns and four times the tokens":

- A shallower plan decomposes a task into more, smaller probe steps.
- Each step is a full round trip; a stateless surface (DeepSeek ignores `store` and
  `previous_response_id`, ADR-0083) re-sends the whole conversation every step.
- Session token accounting sums **every request** (`crates/nuo/src/shell/overlays/telemetry/model.rs`),
  so `rounds × context` grows super-linearly. A 2× round count reads as a 4× token count.

The `Low` literal was therefore not a cost optimisation. It was a cost *regression* that also
produced a quality regression, and the alias table meant the intended saving (`Medium` instead of
`High`) could never have materialised anyway.

### 3. A gapped ladder silently degraded the default

`Effort::channel_default` resolved the default with `Effort::clamp_to`, which filters to rungs
**≤** the request and returns the deepest of those. On a ladder with no `medium`:

```
LOW_HIGH_MAX  = [low, high, max]
channel_default(None, LOW_HIGH_MAX)
  -> High.clamp_to([low, high, max])        // old fallback was High
  -> high                                    // fine
channel_default(Some(Medium), LOW_HIGH_MAX)
  -> Medium.clamp_to([low, high, max])
  -> low                                     // ← degraded, silently
```

A *default* is the one value that must never resolve **shallower** than intended: the user did not
choose it, so a downward snap is a decision nobody made. The clamp direction was inherited from the
user-choice path, where downward is exactly right ("never send more than the user asked for").

### 4. The `High` fallback was itself an opinion

"Provider said nothing" resolved to `High` — the second-deepest rung on most ladders. That is a
policy choice with no evidence behind it, and because 158 baselines overrode it anyway, its real
effect was invisible: it looked like a rule while functioning as a default-for-the-forgotten.

---

## Architectural Decisions

### 1. `Model` carries a ladder, never a depth preference (clean break)

`Model::default_effort` is **deleted**. The compiled capability record answers *what a model can
do* — context window, thinking encoding, tool calling, vision, and the accepted effort ladder. It
does not answer *how deep this route should think by default*, which is a policy that changes with
the account, the catalog, and the user.

All 158 baseline literals are removed. A provider that wants a specific default expresses it where
the data actually lives: its **live `/models` advertisement**.

### 2. Depth preference has exactly two sources, and both are declarations

```
user's stored choice            (TunableSettings "effort")        — explicit, clamped DOWN
        ↓ absent
live catalog advertisement      (RemoteModelMetadata::default_effort) — declared, clamped UP
        ↓ absent
Effort::DEFAULT_WHEN_UNSPECIFIED = Medium                         — framework rule, clamped UP
```

- `Effort::clamp_to` (**down**) remains the user-choice clamp: a request never sends more than was
  asked for. Unchanged.
- `Effort::clamp_up_to` (**up**) is new and is the *default-resolution* clamp: a default never
  lands shallower than the intended tier. A gapped ladder resolves the midpoint **up** to the next
  supported rung, never down.
- `Effort::channel_default` now uses `clamp_up_to`, and its fallback is
  `Effort::DEFAULT_WHEN_UNSPECIFIED` (`Medium`), not `High`.

The two clamps are deliberately not interchangeable, and a test
(`clamp_to_and_clamp_up_to_disagree_only_in_the_gap`) pins the exact property: they agree on every
rung present in a ladder, and disagree only in a gap, in the direction each exists to guarantee.

### 3. A live catalog may declare a default; no compiled table may

`DiscoveredModel` gains `default_effort: Option<String>` (lenient parse — an unrecognised string
becomes `None`, because a knob must not make a route undiscoverable), persisted in
`FittedModelInfo::default_effort` so a restart keeps the catalog's statement without a network
round trip.

Because `Model` no longer has the field, the runtime-fitted overlay stores it beside the resolved
view (`FittedEntry::default_effort`) and exposes it through a **separate lookup**,
`model::resolve_default_effort(id)`. Splitting the lookup is the structural guarantee against
regression: a capability record physically cannot carry a policy again.

The catalog parser reads both shapes upstream actually publishes, so neither is silently dropped:

```jsonc
{ "think_efforts":  { "valid_efforts": ["max"], "default_effort": "max" } }   // Moonshot / Kimi
{ "reasoning":      { "supported_efforts": ["high","medium","none"], "default_effort": "high" } } // OpenRouter
```

### 4. `Medium` is the neutral midpoint, and the choice is stated once

`Effort::DEFAULT_WHEN_UNSPECIFIED = Medium`. Depth is a cost/quality dial; its neutral position is
the honest place to stand when nobody has an opinion. Deeper is an **explicit** choice — one
`/effort high` stores it on the route — and a provider whose vendor contract names a deeper
default states it in its catalog.

This is not a claim that `Medium` is better for every task. It is a claim that the framework has no
evidence for `High` as a universal default, and that inventing one (as the `High` fallback did)
produces exactly the per-model inconsistency this ADR removes.

### 5. The resolved default is observable and identical in the picker and on the wire

`ModelCapabilities::default_effort()` and `Channel::effective_effort()` remain the **single**
resolution point (ADR-0126's invariant). The picker shows the tier the request will stamp; neither
re-clamps nor infers. Verified by `channel_model_info_effort_ladders_survive`, which now asserts
the picker reports `medium` for an unconfigured route — the same value the wire carries.

---

## Invariants

- **`[INV-EFFORT-01]` A Capability Record Carries No Policy**: `Model` has no depth-preference
  field. Depth preference can only come from the user's stored tuning or a trusted live catalog
  advertisement. Enforced structurally: `model::resolve_default_effort` is a separate lookup from
  `model::resolve`.
- **`[INV-EFFORT-02]` Defaults Clamp Up, Choices Clamp Down**: `channel_default` resolves with
  `clamp_up_to`; a user's stored choice resolves with `clamp_to`. A default never lands shallower
  than `min(intended, ladder_floor)`; a choice never lands deeper than requested.
- **`[INV-EFFORT-03]` The Neutral Default Is the Midpoint**: with no stored choice and no catalog
  declaration, a route with a non-empty ladder resolves to `DEFAULT_WHEN_UNSPECIFIED` snapped up
  onto that ladder — never to a literal in a provider table, and never below the midpoint when the
  ladder has a gap.
- **`[INV-EFFORT-04]` Vendor Aliasing Is Not a Ladder Narrowing**: a ladder lists the rungs the
  surface **accepts**, not the rungs it distinguishes. Where the vendor alias-maps
  (`medium`→`high`), the ladder keeps `medium` so a request naming it is honored rather than
  clamped to something shallower (ADR-0083).

---

## Rejected Alternatives

### 1. Change the 19 `Low` literals to `Medium` and keep the field

This was the minimal fix and it was rejected as insufficient. It repairs DeepSeek Flash but leaves
the structure that produced the bug: 158 unauditable literals, a gap-clamp that degrades any
ladder without `medium`, and a `High` fallback that means nothing. The next model ships and the
same three-way inconsistency returns.

### 2. Keep `default_effort` on `Model` but make every baseline write `None`

Superficially equivalent to deletion and materially worse: the field survives, so the next
contributor fills it in. Deletion is the enforcement mechanism for `[INV-EFFORT-01]`.

### 3. Resolve gapped ladders by *skipping* the default to the nearest rung in either direction

Ambiguous at the boundary (`low`/`high`/`max` is equally near `low` from `medium` if distance is
measured to the nearest, and that answer is wrong for a default). Upward is not a heuristic; it is
the stated contract: a default may over-deliver depth and may never under-deliver it, because
under-delivering is the failure mode that costs more rounds, more tokens, and worse answers.

### 4. Make the framework default per-family (e.g. `High` for `claude*`, `Medium` otherwise)

ADR-0126 already rejected family-name branching in the framework core, and the 158 literals are
what that branching looks like after a decade of accumulation. Depth is not a property of a family
name.

---

## Negative Knowledge

- **A per-model default depth is not a capability.** It belongs with the account-scoped, live,
  revocable facts (catalog advertisement, user tuning), not with the compiled facts (ladder,
  window, vision). Storing it with the capabilities is what made 158 literals look legitimate.
- **"Cost optimisation" defaults can invert their own intent.** `Low` for DeepSeek Flash was
  written to save tokens and instead produced more rounds, more full-context replays, and a larger
  bill. Depth and cost are not monotonic in a multi-turn agent; measuring the *round count* is the
  only honest way to evaluate a depth default.
- **Downward-only clamping is correct for exactly one of the two inputs.** A choice and a default
  are different questions with opposite safety directions, and sharing one clamp between them is a
  silent-degradation bug, not a simplification.
