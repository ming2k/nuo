//! Reasoning **depth** — "how hard should the model think before answering?"
//!
//! nuo models every provider's reasoning-depth control as a single
//! provider-independent abstraction: the [`Effort`] enum. This keeps two
//! concerns separate that are easy to conflate, and each lives on its own
//! layer:
//!
//! # Layer A — the abstraction (this module): `Effort` → public API specs
//!
//! [`Effort`] is the **only** depth concept in the codebase. The provider
//! protocol layer translates a chosen [`Effort`] onto each **public API
//! specification** a provider speaks — not onto "a brand", but onto the wire
//! shape the spec defines:
//!
//! | API specification | wire field | form | `Effort` → wire |
//! |-------------------|-----------|------|-----------------|
//! | OpenAI Responses | `reasoning.effort` | enum string | `effort.as_str()` |
//! | OpenAI chat completions | `reasoning_effort` | enum string | `effort.as_str()` |
//! | Anthropic Messages | `output_config.effort` | enum string | `effort.as_str()` |
//! | Google generateContent | `thinkingConfig.thinkingLevel` / `.thinkingBudget` | enum string / int tokens | level / a derived bucket |
//!
//! xAI (Grok), Moonshot (Kimi), DeepSeek and Z.AI (GLM) ride these specs too —
//! they implement the OpenAI Responses / chat-completions specification, so
//! they reuse the OpenAI translation verbatim. Google is the outlier that does
//! not use the word "effort" or the standard ladder, yet it is abstracted here
//! all the same: a Gemini model declares an [`Effort`] ladder like any other,
//! and the Google protocol maps each rung onto `thinkingLevel` (3.x) or a
//! `thinkingBudget` bucket (2.5). No caller outside this module ever sees a
//! provider-specific depth shape — they see [`Effort`].
//!
//! [`Effort`] controls **depth only** and is orthogonal to the reasoning on/off
//! switch ([`crate::reasoning::ReasoningMode`]); see [`crate::reasoning`].
//!
//! # Layer B — model capability ladders and discovery
//!
//! [`Effort`] is the *vocabulary*; a model still needs to know *which rungs it
//! accepts*. That per-model ladder is a **capability**, and — like every other
//! capability (context window, reasoning, vision) — it resolves through one
//! precedence chain (ADR-0068):
//!
//! ```text
//! live discovery (a preset whose RemoteCatalogSource carries effort tiers)
//!        ↓  only Kimi & Copilot advertise tiers here
//! static baseline  ←  model capability ladders in `nuo_provider::effort_ladders`
//!        ↓  the compiled-in fallback when upstream advertises nothing
//! COMMON_LADDER / &[]  (generic conservative fallback / non-reasoning model)
//! ```
//!
//! Specific model family capability ladders (`CLAUDE_*`, `OPENAI_GPT_*`, `GLM_*`, etc.)
//! are housed in the provider registry (`nuo_provider::effort_ladders`).
//! This module defines only the universal abstract vocabulary and the vendor-neutral
//! conservative fallback [`COMMON_LADDER`].
//!
//! **The vocabulary is open, not closed.** The rungs are the words
//! providers use, not a ceiling: a provider may advertise a tier the vocabulary
//! does not name. [`EffortLevel`] is the open companion type — `Known(Effort)`
//! or `Other(String)` — carried on the runtime view
//! ([`crate::model::ModelCapabilities`]) so a live-advertised tier is preserved
//! and stamped through verbatim rather than dropped. [`Effort`] itself stays
//! `Copy` and closed (the static registry depends on that); openness lives only
//! where live discovery lands. See [`EffortLevel`] below.
//!
//! This module is the implementation; the prose reference for users and
//! contributors lives in `docs/reference/effort.md`.
/// How much reasoning effort a model should spend before answering.
///
/// A model accepts only a subset of these levels (its
/// [`crate::model::Model::effort_levels`]); callers must clamp a requested
/// level down to what the model supports rather than sending an unsupported
/// value (which the upstream rejects with 400).
///
/// Ordered ascending by depth:
/// `None < Minimal < Low < Medium < High < Xhigh < Max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    /// Disable reasoning when the provider supports an explicit off value.
    None,
    /// Minimal reasoning. Some providers expose this as a distinct tier below
    /// `low`.
    Minimal,
    /// Minimal reasoning; simple tasks may skip thinking entirely. Fastest and
    /// cheapest. Useful for sub-agents and trivial classification.
    Low,
    /// Moderate reasoning — the **vendor-neutral default depth** a route asks
    /// for when neither the user nor the provider's live catalog states one
    /// ([`Effort::DEFAULT_WHEN_UNSPECIFIED`]). A middle ground that may omit
    /// thinking on simple queries.
    Medium,
    /// Deep reasoning on all but the most trivial tasks. Deeper than the
    /// framework default; the right tier for sustained agentic work.
    ///
    /// On OpenAI and Anthropic wires `high` is also the value those vendors
    /// serve when the field is omitted, so it reads as "the vendor's own
    /// default" — but the framework no longer *assumes* it (see
    /// [`Effort::DEFAULT_WHEN_UNSPECIFIED`]).
    High,
    /// Deeper-than-high reasoning with extended exploration. Only the Fable /
    /// Opus-4.7+ tier supports it; the best setting for most coding and
    /// agentic work on those models.
    Xhigh,
    /// Maximum reasoning with no depth cap. Correctness over cost; use when a
    /// wrong answer is expensive.
    Max,
    /// Ultra-deep reasoning with automatic task delegation (OpenAI GPT-6 / Astra).
    Ultra,
}

impl Effort {
    /// All levels in ascending order of depth.
    pub const ORDER: [Effort; 8] = [
        Effort::None,
        Effort::Minimal,
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::Xhigh,
        Effort::Max,
        Effort::Ultra,
    ];

    /// The depth a route asks for when **neither the user nor the provider's
    /// live catalog** states one.
    ///
    /// `Medium` rather than `High` because depth is a cost/quality dial whose
    /// neutral midpoint is the honest place to stand when nobody has an
    /// opinion. `High` was the old fallback and it was defensible only while
    /// models advertised no ladder; once a route declares one, silently
    /// choosing its second-deepest rung is a policy decision the framework has
    /// no evidence for. A user who wants deeper says so once (`/effort high`
    /// stores it on the route); a provider whose vendor contract names a
    /// deeper default says so in its live catalog
    /// ([`crate::model::RemoteModelMetadata::default_effort`]).
    ///
    /// This is the *requested* depth, not necessarily the served one: it is
    /// snapped **up** onto the route's ladder by
    /// [`clamp_up_to`](Self::clamp_up_to), so a gapped ladder never resolves
    /// shallower than the midpoint.
    pub const DEFAULT_WHEN_UNSPECIFIED: Effort = Effort::Medium;

    /// The wire string sent in the provider's effort field
    /// (`output_config.effort` for Anthropic).
    pub const fn as_str(self) -> &'static str {
        match self {
            Effort::None => "none",
            Effort::Minimal => "minimal",
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::Xhigh => "xhigh",
            Effort::Max => "max",
            Effort::Ultra => "ultra",
        }
    }

    /// The level's position in [`Effort::ORDER`], for comparison/clamping.
    /// Crate-private but exposed via `pub(crate)` so the wire-entity
    /// resolution (`model.rs`, ADR-0074) shares the **same total order** —
    /// a single rank table, never per-site duplicates.
    pub(crate) fn rank(self) -> usize {
        Self::ORDER.iter().position(|e| *e == self).unwrap_or(2)
    }

    /// A short, human-facing description of the tier, shown next to the
    /// segmented effort selector in the model-settings editor so each rung of
    /// the ladder reads as a meaningful choice rather than a bare label. Keep
    /// each to one line — the picker renders it as a caption under the row.
    pub const fn description(self) -> &'static str {
        match self {
            Effort::None => "reasoning off — direct answers only",
            Effort::Minimal => "barely thinks — fastest, simplest tasks",
            Effort::Low => "light reasoning — quick, cheap, simple work",
            Effort::Medium => "balanced — the default depth when nothing is set",
            Effort::High => "deep reasoning — deeper than default, for real work",
            Effort::Xhigh => "very deep — extended exploration for hard problems",
            Effort::Max => "maximum depth — no cap; correctness over cost",
            Effort::Ultra => "ultra depth — maximum reasoning with delegation",
        }
    }

    /// Parse a lowercase effort string (`"none"`/`"minimal"`/`"low"`/
    /// `"medium"`/`"high"`/`"xhigh"`/`"max"`/`"ultra"`) into the typed [`Effort`].
    /// Returns `None` for
    /// anything else so an unrecognized config value is silently ignored
    /// rather than treated as an error — the caller keeps its default.
    pub fn parse(s: &str) -> Option<Effort> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" => Some(Effort::None),
            "minimal" => Some(Effort::Minimal),
            "low" => Some(Effort::Low),
            "medium" => Some(Effort::Medium),
            "high" => Some(Effort::High),
            "xhigh" => Some(Effort::Xhigh),
            "max" => Some(Effort::Max),
            "ultra" => Some(Effort::Ultra),
            _ => None,
        }
    }

    /// Clamp `self` down to the highest allowed level ≤ `self` (so a requested
    /// `xhigh` on a model that tops out at `high` becomes `high`, never an
    /// unsupported value). When nothing allowed ranks ≤ the request, snap **up**
    /// to the ladder's shallowest tier — the ladder is authoritative, so
    /// emitting an unsupported `high` would earn a 400 (Kimi K3's
    /// `low`/`high`/`max` ladder clamps a legacy `medium` override up to
    /// `low`).
    pub fn clamp_to(self, allowed: &[Effort]) -> Effort {
        let req = self.rank();
        allowed
            .iter()
            .copied()
            .filter(|e| e.rank() <= req)
            .max_by_key(|e| e.rank())
            .unwrap_or_else(|| {
                allowed
                    .iter()
                    .copied()
                    .min_by_key(|e| e.rank())
                    .unwrap_or(Effort::DEFAULT_WHEN_UNSPECIFIED)
            })
    }

    /// Snap `self` **up** to the nearest allowed level ≥ `self` (the ladder's
    /// deepest rung when every allowed level is shallower).
    ///
    /// This is the **default-resolution** clamp and it is deliberately the
    /// opposite direction from [`clamp_to`](Self::clamp_to):
    ///
    /// | caller | wants | clamp |
    /// |---|---|---|
    /// | a user's or a catalog's explicit choice | never *more* than it asked | [`clamp_to`](Self::clamp_to) (down) |
    /// | a *default* that must land somewhere sensible | never *less* than the midpoint | `clamp_up_to` (up) |
    ///
    /// Going down on a default is how a gapped ladder quietly degrades a
    /// route's depth: `LOW_HIGH_MAX` (Kimi K3, the CommandCode DeepSeek lanes)
    /// has no `medium`, so [`channel_default`](Self::channel_default) under
    /// [`clamp_to`](Self::clamp_to) resolved the vendor-neutral default to
    /// `low` — shallower than every other route, and shallower than the
    /// vendor's own documented default. `clamp_up_to` resolves it to `high`
    /// instead, which is what "at least the midpoint" means.
    ///
    /// An empty ladder yields [`DEFAULT_WHEN_UNSPECIFIED`](Self::DEFAULT_WHEN_UNSPECIFIED)
    /// (callers that must distinguish "no ladder" check emptiness first, as
    /// [`channel_default`](Self::channel_default) does).
    pub fn clamp_up_to(self, allowed: &[Effort]) -> Effort {
        let req = self.rank();
        allowed
            .iter()
            .copied()
            .filter(|e| e.rank() >= req)
            .min_by_key(|e| e.rank())
            .unwrap_or_else(|| {
                allowed
                    .iter()
                    .copied()
                    .max_by_key(|e| e.rank())
                    .unwrap_or(Effort::DEFAULT_WHEN_UNSPECIFIED)
            })
    }

    /// The channel-level default effort tier for a model that advertises an
    /// effort ladder.
    ///
    /// `preferred` is the depth a trusted provider's **live catalog** declared
    /// for this model (or `None` when it declared none). The framework's whole
    /// contribution is to take that preference — falling back to the
    /// vendor-neutral [`DEFAULT_WHEN_UNSPECIFIED`](Self::DEFAULT_WHEN_UNSPECIFIED)
    /// when there is none — and snap it **up** onto the ladder the provider
    /// declared ([`clamp_up_to`](Self::clamp_up_to)). It never emits a tier the
    /// ladder does not contain; a model with an empty ladder has no default
    /// (`None`), and the request must not stamp an effort field at all.
    ///
    /// # Why upward, and why `Medium`
    ///
    /// Both halves were wrong before and the damage was visible in the wire:
    ///
    /// - **Downward snapping** degraded every gapped ladder. `LOW_HIGH_MAX`
    ///   has no `medium`, so a default of `Medium` resolved to `low`. That is
    ///   how DeepSeek Flash was served at *light* reasoning while Claude was
    ///   served at *deep* — a two-rung gap nobody chose, on a model whose own
    ///   OpenAPI document states `default_effort: high`.
    /// - **The `High` fallback** was a per-model opinion in disguise. It made
    ///   "the provider said nothing" mean "the second-deepest rung", and it
    ///   was silently overridden for every model whose baseline entry
    ///   hand-wrote a different value — 158 such literals existed, in three
    ///   different tiers, with no rule behind any of them.
    ///
    /// Compiled baselines therefore no longer carry a default at all; they
    /// declare a **ladder** (capability, which is observable) and stop there.
    /// Depth preference is either the live catalog's declaration or the
    /// framework rule, and there is no third place for it to rot.
    ///
    /// Single source of truth for **both** the picker's display fallback and
    /// the request-boundary default in the provider factory. Before it was
    /// shared, the picker showed `high` while the wire sent nothing (the raw
    /// channel override was `None`), so an always-thinking endpoint gated
    /// only by `reasoning_effort` (Zhipu GLM-5.x) fell back to its
    /// server-side default — far deeper than the tier the UI promised.
    pub fn channel_default(preferred: Option<Effort>, effort_levels: &[Effort]) -> Option<Effort> {
        if effort_levels.is_empty() {
            return None;
        }
        Some(
            preferred
                .unwrap_or(Effort::DEFAULT_WHEN_UNSPECIFIED)
                .clamp_up_to(effort_levels),
        )
    }

    /// Resolve this known requested effort against a channel's **open** effort
    /// ladder ([`EffortLevel`], which may carry provider-advertised tiers the
    /// vocabulary does not name). Returns the wire string to stamp.
    ///
    /// Known rungs clamp by rank exactly as [`clamp_to`](Self::clamp_to) does.
    /// [`EffortLevel::Other`] rungs cannot be ranked, so they participate only
    /// by **exact name match**: if the request's wire string equals an `Other`
    /// rung, it passes through verbatim (the provider named it, so the provider
    /// honors it); otherwise `Other` rungs are invisible to the ranking. When
    /// no ranked rung fits, the ladder's shallowest **known** rung is used
    /// (`Other` is never a fallback default — its depth is unknowable).
    ///
    /// This keeps the flexibility honest: a tier outside the vocabulary reaches
    /// the wire when the request names it, but never pretends to a rank it
    /// cannot have. A request for an `Other` tier is expressed via
    /// [`EffortLevel`] directly, not through a known [`Effort`].
    pub fn clamp_to_levels(self, allowed: &[EffortLevel]) -> EffortLevel {
        // Exact-name passthrough: a request whose wire string an `Other` rung
        // matches wins verbatim. (The request is a known Effort, so this only
        // fires when an `Other` rung happens to reuse a known name — rare, but
        // keeps the contract total.)
        let req_str = self.as_str();
        for level in allowed {
            if let EffortLevel::Other(s) = level
                && s == req_str
            {
                return EffortLevel::Other(s.clone());
            }
        }
        // Ranked clamp over the known rungs only.
        let req = self.rank();
        let known: Vec<Effort> = allowed.iter().filter_map(EffortLevel::as_known).collect();
        let clamped = known
            .iter()
            .copied()
            .filter(|e| e.rank() <= req)
            .max_by_key(|e| e.rank())
            .unwrap_or_else(|| {
                known
                    .iter()
                    .copied()
                    .min_by_key(|e| e.rank())
                    .unwrap_or(Effort::DEFAULT_WHEN_UNSPECIFIED)
            });
        EffortLevel::Known(clamped)
    }

    /// Return the shallowest non-[`Effort::None`] known rung in `levels`, or
    /// `None` if `levels` contains no thinking rung. Used when an always-on
    /// thinking endpoint receives a disable request and must drop to its
    /// minimum active tier.
    pub fn shallowest_nonzero(levels: &[EffortLevel]) -> Option<Effort> {
        levels
            .iter()
            .filter_map(EffortLevel::as_known)
            .filter(|e| *e != Effort::None)
            .min_by_key(|e| e.rank())
    }
}

/// Per-request adjustment to the route's configured [`Effort`].
///
/// Separates **upper-bounding** lightweight/maintenance requests from
/// **unconditional override**:
/// - [`Cap`](Self::Cap) ensures reasoning does not exceed the given tier,
///   without ever turning thinking back on (`Effort::None`) or escalating a
///   route already configured shallower (for example `Effort::Minimal`).
/// - [`Override`](Self::Override) forces the specified tier regardless of the
///   route's configuration (for example `Override(Effort::None)` on pure
///   text-in/text-out classification tasks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", content = "effort", rename_all = "snake_case")]
pub enum ReasoningEffortControl {
    /// Upper-bound the route's effort; never escalates a shallower or disabled setting.
    Cap(Effort),
    /// Unconditionally replace the route's configured effort.
    Override(Effort),
}

impl ReasoningEffortControl {
    /// Resolve `control` against an optional single-knob route effort.
    ///
    /// When the route has no explicit effort (`None`) and a [`Cap`](Self::Cap)
    /// is applied, `Some(cap)` is returned so endpoints whose server default is
    /// deep/dynamic reasoning remain bounded (callers gate emission on the
    /// model's declared effort ladder).
    pub fn resolve(control: Option<Self>, route: Option<Effort>) -> Option<Effort> {
        match (control, route) {
            (None, route) => route,
            (Some(Self::Override(effort)), _) => Some(effort),
            (Some(Self::Cap(cap)), None) => Some(cap),
            (Some(Self::Cap(cap)), Some(base)) => {
                if base.rank() <= cap.rank() {
                    Some(base)
                } else {
                    Some(cap)
                }
            }
        }
    }

    /// A conservative stand-in for "how deep the vendor will go when the
    /// request carries no effort at all".
    ///
    /// This is **not** the framework's default depth
    /// ([`Effort::DEFAULT_WHEN_UNSPECIFIED`]); it answers the opposite question
    /// and must stay pessimistic. A [`Cap`](Self::Cap) exists to *bound* a
    /// route, so when nobody knows what the server would serve, assuming the
    /// deeper value is the safe error: it makes the cap fire and sends an
    /// explicit tier, whereas assume-shallow would send nothing and let the
    /// vendor pick something deeper than the cap allowed.
    ///
    /// In practice the branch is dormant — a routed channel now resolves
    /// [`Channel`](crate::dialects::Channel)'s effective effort to a concrete
    /// tier whenever it declares a ladder, so `configured_effort` is `Some`.
    const CAP_BASE_ASSUMPTION: Effort = Effort::High;

    /// Resolve `control` against a two-knob switchable thinking route where
    /// `thinking_active` indicates whether thinking is currently on (via
    /// opt-in or an always-on capability) and `configured_effort` holds any
    /// explicit effort. `None` means the route configured none, and the cap is
    /// compared against the private `CAP_BASE_ASSUMPTION` (documented on the
    /// constant above) rather than against the framework's default depth.
    ///
    /// Returns `(keep_thinking_on, resolved_effort)`. When `Cap` encounters an
    /// inactive route (`!thinking_active`), thinking stays disabled with no
    /// explicit effort so no effort config is leaked onto a disabled request.
    pub fn resolve_switchable(
        control: Option<Self>,
        thinking_active: bool,
        configured_effort: Option<Effort>,
    ) -> (bool, Option<Effort>) {
        match control {
            None => (thinking_active, configured_effort),
            Some(Self::Override(Effort::None)) => (false, None),
            Some(Self::Override(effort)) => (true, Some(effort)),
            Some(Self::Cap(_)) if !thinking_active => (false, None),
            Some(Self::Cap(Effort::None)) => (false, None),
            Some(Self::Cap(cap)) => {
                let effective_base = configured_effort.unwrap_or(Self::CAP_BASE_ASSUMPTION);
                if effective_base.rank() <= cap.rank() {
                    (true, configured_effort)
                } else {
                    (true, Some(cap))
                }
            }
        }
    }
}

/// A reasoning-depth level **as a channel knows it** — either a known rung of
/// the [`Effort`] vocabulary or an opaque wire string a provider advertises that
/// nuo has no name for yet.
///
/// This is the **open** companion to the closed [`Effort`] enum. [`Effort`] is
/// the ordered vocabulary clamp/UI/config key off of; it must stay small and
/// `Copy` (the static `Model` registry is `Copy`). But a provider's live
/// `/models` may advertise a tier the vocabulary does not name (e.g. a future
/// `"turbo"`), and [ADR-0068] makes that advertisement authoritative. Dropping
/// it would silently downgrade a live capability — so the runtime, per-channel
/// view ([`crate::model::ModelCapabilities`] / [`crate::model::RemoteModelMetadata`])
/// carries [`EffortLevel`] to preserve unknown tiers verbatim and stamp them
/// through to the wire.
///
/// ### Where each type lives
///
/// | Type | Lifetime | Carries unknowns? |
/// |------|----------|-------------------|
/// | `Effort` (`&'static [Effort]`) | static registry (`Model`, `Copy`) | **no** — vetted compile-time vocabulary |
/// | `EffortLevel` (`Vec<EffortLevel>`) | runtime view (`ModelCapabilities`, `Clone`) | **yes** — live-advertised tiers preserved |
///
/// ### Ordering
///
/// [`Effort::clamp_to`] orders by the known ladder; an [`EffortLevel::Other`]
/// has **no rank**. When a request resolves to `Other`, the clamp cannot
/// compare it and passes it through verbatim (the provider named it, so the
/// provider honors it); the request path logs the unranked passthrough rather
/// than silently snapping. A `Known` level clamps against `Known` rungs as
/// before. This keeps the flexibility honest: a tier outside the vocabulary
/// reaches the wire, but never pretends to a depth it cannot be ranked at.
///
/// [ADR-0068]: ../adr/0068-canonical-model-catalog-normalization-and-semantic-lifting.md
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum EffortLevel {
    /// A rung of the known [`Effort`] vocabulary. Serializes as its wire
    /// string (`"high"`), so existing persisted TOML round-trips unchanged.
    Known(Effort),
    /// A provider-advertised wire string the vocabulary does not name.
    /// Serialized as the raw string and stamped through to the wire verbatim.
    Other(String),
}

impl EffortLevel {
    /// The wire string to stamp onto the request (`"high"`, or the opaque
    /// provider string for [`Other`](Self::Other)).
    pub fn as_str(&self) -> &str {
        match self {
            EffortLevel::Known(e) => e.as_str(),
            EffortLevel::Other(s) => s,
        }
    }

    /// The known rung, when this is one. `None` for [`Other`](Self::Other).
    pub fn as_known(&self) -> Option<Effort> {
        match self {
            EffortLevel::Known(e) => Some(*e),
            EffortLevel::Other(_) => None,
        }
    }

    /// `true` when this is a known rung of the vocabulary.
    pub const fn is_known(&self) -> bool {
        matches!(self, EffortLevel::Known(_))
    }

    /// Parse a wire string into a level: a known rung when the vocabulary
    /// names it, else [`Other`](Self::Other) carrying the raw string. This is
    /// the **non-dropping** parse — unlike [`Effort::parse`], it never returns
    /// `None`, so a provider-advertised tier is always preserved.
    pub fn parse(s: &str) -> EffortLevel {
        match Effort::parse(s) {
            Some(e) => EffortLevel::Known(e),
            None => EffortLevel::Other(s.trim().to_string()),
        }
    }
}

impl From<Effort> for EffortLevel {
    fn from(e: Effort) -> EffortLevel {
        EffortLevel::Known(e)
    }
}

// Baseline value-sets (Layer B).
//
// Each const is the **seed ladder** for the model family named in its doc.
// The precedence is live discovery → these baselines → `&[]` (see the module
// doc). The first doc line of each const states whether upstream advertises
// tiers (so the baseline is just a pre-fetch seed) or advertises nothing (so
// the baseline *is* the effective ladder, sourced from prose docs).

/// Universal conservative fallback ladder: `low`/`medium`/`high`.
///
/// Safe default subset for any model whose deeper tiers (`xhigh`/`max`) are
/// unknown. Concrete vendor/model family capability ladders are maintained in
/// `nuo_provider::effort_ladders`.
pub const COMMON_LADDER: &[Effort] = &[Effort::Low, Effort::Medium, Effort::High];

#[cfg(test)]
mod tests;
