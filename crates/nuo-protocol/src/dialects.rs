//! Provider/channel catalog: the two-layer abstraction over LLM backends.
//!
//! A [`ProviderEntry`] is a configured provider preset (e.g. `glm-cn`,
//! `kimi-code`) that owns one or more [`Channel`]s — delivery paths
//! distinguished by transport and endpoint. Each channel references a model by
//! its wire id; intrinsic model metadata (context window, capabilities) is
//! resolved from the [`crate::model`] registry, not duplicated per provider.
//!
//! This module owns the *types* and the provider *construction* path. It is
//! deliberately decoupled from any specific config struct: a [`Channel`] already
//! carries resolved credentials and the wire model id, so constructing a
//! provider from it (see `build_provider_for_channel` in the composition root (`nuo_server::provider_registry`))
//! is a pure operation. Resolution (environment variable then config field)
//! lives in the loader, not here, so the same types serve both built-in
//! presets and future user-defined entries.
//!
//! See `docs/adr/0015-dependency-inversion-architecture-for-model-providers.md`
//! for the design (service surface / channel as the first-class provider unit).

use std::fmt;

/// Provider-specific behavior layered on the OpenAI Chat Completions protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenAiChatDialect {
    #[default]
    Standard,
    Copilot,
    /// OpenRouter's normalized Chat Completions surface. It uses the unified
    /// `reasoning` object and returns replayable `reasoning_details` sidecars.
    OpenRouter,
    /// Qoder's COSY-signed SSE surface (`api*.qoder.sh`). The request body is
    /// the standard chat-completions JSON wrapped by QoderEncoding
    /// (custom-alphabet base64 + outer-third swap); headers carry the COSY
    /// signature set; the response is plain SSE whose `data:` payloads are
    /// HTTP-like envelopes (`{"body":"<chat.completion.chunk JSON>",..}`)
    /// terminated by an `event:finish` frame.
    Qoder,
    /// DeepSeek's Chat Completions surface. Standard JSON in/out, but the
    /// thinking contract differs: past assistant turns must carry their
    /// `reasoning_content` back whenever the request carries `tools`, because
    /// upstream concatenates that CoT into the context (Thinking Mode guide,
    /// 2026-10). Dropping it silently shortens the model's reasoning context
    /// across every tool round trip (ADR-0083).
    DeepSeek,
    /// Tencent AI CodeBuddy Chat Completions surface (`copilot.tencent.com/v2`).
    /// Strictly requires streaming (`stream: true`), User-Agent validation,
    /// and client identity headers (`X-Domain`, `X-Product`, `X-IDE-Type`).
    CodeBuddy,
}

/// Provider-specific behavior layered on the OpenAI Responses protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenAiResponsesDialect {
    #[default]
    Standard,
    /// DeepSeek's OpenAI-compatible Responses surface is stateless: it
    /// ignores `store` and does not support `previous_response_id`.
    DeepSeek,
    /// A gateway that mounts `/responses` and *translates* it onto
    /// heterogeneous upstreams — some speaking this protocol natively, others
    /// only chat-completions (OpenCode Go's Console routes every Go model
    /// through one `/responses` URL this way).
    ///
    /// Distinct from [`Standard`](Self::Standard) on three counts, each of them
    /// established by probe rather than assumption (ADR-0142):
    ///
    /// - **Flattened tools.** The gateway validates the OpenAI tool shape; the
    ///   nested form DeepSeek's native platform accepts is rejected here with
    ///   `400 tools[0].function: this tool feature requires a native Responses
    ///   target`.
    /// - **No state.** `store: true` and `previous_response_id` both answer
    ///   `400 … requires a native Responses target; portable routing requires
    ///   the full conversation in input` **on the converted rows**, which is
    ///   most of them. The vendor names the mode "portable", which is where this
    ///   variant's name comes from. A minority of rows behind the same URL are
    ///   true passthroughs that do store responses — so the client's safe
    ///   contract is the intersection (never store), because it cannot know
    ///   which it is talking to until the catalog answers (ADR-0142 §6).
    /// - **Dual-form reasoning replay.** Behind one URL are two replay
    ///   contracts that contradict each other: one upstream 400s when a
    ///   reasoning item carries no `summary` array, another 400s when the
    ///   raw `reasoning_text` is not passed back. Only emitting both parts in
    ///   one item satisfies every upstream behind the URL.
    Portable,
    ChatGpt,
    Copilot,
}

impl OpenAiResponsesDialect {
    /// Whether this backend implements OpenAI's `reasoning.summary` request
    /// field (a *summary* of the chain of thought, streamed as
    /// `response.reasoning_summary_text.*`).
    ///
    /// False where the backend defines `reasoning` as `{effort}` only and
    /// returns the raw CoT as `reasoning_text` content parts instead — DeepSeek
    /// (ADR-0083). Asking such a backend for a summary is a foreign field on
    /// that wire, not a capability negotiation.
    pub const fn reasoning_summary(self) -> bool {
        !matches!(self, OpenAiResponsesDialect::DeepSeek)
    }

    /// Whether this backend returns replayable encrypted reasoning state and
    /// therefore understands `include: ["reasoning.encrypted_content"]`.
    ///
    /// That field is how OpenAI hands a stateless client the ciphertext it must
    /// replay to continue a reasoning turn. A backend that returns plaintext
    /// `reasoning` output items (DeepSeek) needs no such grant, and the field is
    /// not part of its documented request schema (ADR-0083).
    pub const fn encrypted_reasoning(self) -> bool {
        !matches!(self, OpenAiResponsesDialect::DeepSeek)
    }

    pub const fn supports_developer_role(self) -> bool {
        !matches!(self, OpenAiResponsesDialect::DeepSeek)
    }

    pub const fn supports_store(self) -> bool {
        !matches!(
            self,
            OpenAiResponsesDialect::DeepSeek | OpenAiResponsesDialect::Portable
        )
    }

    pub const fn nested_tool_definitions(self) -> bool {
        matches!(self, OpenAiResponsesDialect::DeepSeek)
    }

    pub const fn supports_tool_choice(self) -> bool {
        !matches!(self, OpenAiResponsesDialect::DeepSeek)
    }

    /// Whether the `/responses` request schema defines the top-level
    /// `parallel_tool_calls` boolean control field.
    ///
    /// DeepSeek's `/responses` schema omits this control field (ADR-0083) even
    /// though the model natively emits parallel `function_call` items in a
    /// single turn.
    pub const fn emits_parallel_tool_calls_field(self) -> bool {
        !matches!(self, OpenAiResponsesDialect::DeepSeek)
    }

    /// Whether a *replayed* reasoning item must carry the `summary` parts and
    /// the raw `reasoning_text` content parts **together**.
    ///
    /// A translating gateway fronts upstreams with contradictory replay
    /// contracts behind one URL: one 400s with `input[N].summary: expected an
    /// array` when `summary` is absent, another with ``The `reasoning_text` in
    /// the thinking mode must be passed back`` when the content parts are.
    /// Emitting both parts in one item is the only shape every upstream behind
    /// that URL accepts (ADR-0142). Every other dialect has a single contract,
    /// so it keeps its own single-form replay.
    pub const fn dual_form_reasoning_replay(self) -> bool {
        matches!(self, OpenAiResponsesDialect::Portable)
    }
}

/// Provider-specific behavior layered on the Anthropic Messages protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnthropicMessagesDialect {
    #[default]
    Standard,
    Copilot,
}

/// Provider-specific behavior layered on Google's generateContent protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GoogleGenerateContentDialect {
    #[default]
    GenerativeLanguage,
    Antigravity,
}

/// Service-specific behavior inherited independently of a model's wire protocol.
/// Models select the protocol family; the provider supplies its implementation
/// of that family. Uncustomized families retain their standard wire behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderDialect {
    #[default]
    Standard,
    Antigravity,
    ChatGpt,
    Copilot,
    #[serde(rename = "deepseek")]
    DeepSeek,
    #[serde(rename = "openrouter")]
    OpenRouter,
    /// A multi-vendor gateway that translates every protocol family onto
    /// heterogeneous upstreams (OpenCode Go's Console). Its `/responses`
    /// surface is portable-only: flattened tools, no stored state, and a
    /// replay shape that must satisfy both reasoning contracts at once
    /// (ADR-0142).
    #[serde(rename = "portable")]
    Portable,
    Qoder,
    #[serde(rename = "codebuddy")]
    CodeBuddy,
}

/// Errors produced during remote catalog discovery.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModelListError {
    #[error("bad endpoint: {0}")]
    BadEndpoint(String),
    #[error("HTTP error: {0}")]
    Http(String),
    #[error("status {0}: {1}")]
    Status(u16, String),
    #[error("parse error: {0}")]
    Parse(String),
}

impl ModelListError {
    /// Whether the upstream refused the request (401/403).
    pub const fn is_refusal(&self) -> bool {
        matches!(self, Self::Status(401 | 403, _))
    }
}

/// A model entry discovered from a provider's live models list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiscoveredModel {
    pub id: String,
    pub availability: Option<crate::model::Availability>,
    pub advertised: Option<bool>,
    pub protocol: Option<nuo_inference_wire::WireProtocol>,
    pub endpoint: Option<String>,
    pub family: Option<String>,
    pub name: Option<String>,
    pub context_window: Option<usize>,
    pub max_output_tokens: Option<u32>,
    pub reasoning: Option<bool>,
    pub thinking: Option<crate::reasoning::ReasoningSupport>,
    pub tool_call: Option<bool>,
    pub vision: Option<bool>,
    pub effort_levels: Option<Vec<String>>,
    /// The endpoint's advertised **default** depth, as named by the provider,
    /// when its catalogue states one (Kimi and Copilot publish one alongside
    /// their tiers). `None` means it stated none.
    ///
    /// This is the only depth *preference* a live catalogue can contribute; it
    /// is what lets a provider override the framework's neutral default
    /// without a compiled baseline entry ever carrying a hand-written tier
    /// (ADR-0279). Parsed leniently: an unrecognised string is preserved as
    /// `None` rather than failing discovery, because depth is a knob and a
    /// catalogue is not allowed to make a route unusable over it.
    pub default_effort: Option<String>,
    pub catalog_source: Option<String>,
    /// Live catalog **observation**: the concrete effort-parameterized wire
    /// entity ids the upstream registered for this canonical model, in the
    /// order upstream advertises them (shallow→deep for the known tiered
    /// Antigravity families: `gemini-4-argon-{low,medium,high}`,
    /// `claude-{opus,sonnet}-5-5-{low,medium,high,max}`).
    ///
    /// This is **evidence, not policy** (ADR-0068): the parser records what
    /// the upstream actually registered; it never infers a family prefix.
    /// `None`/empty means the canonical id routes verbatim — the common case
    /// for every provider whose wire id equals the id the user selects.
    pub wire_entities: Option<Vec<String>>,
}

/// Strip parameter/execution-mode annotations like `(Thinking)` or `(thinking)` from model labels.
///
/// Per ADR-0068 [INV-CATALOG-02], model identity and runtime execution parameters (such as
/// reasoning effort or thinking mode) must remain strictly decoupled. Suffixes like
/// `(Thinking)` or `[Thinking]` inside model names are redundant and visually noisy because
/// reasoning is modeled as an orthogonal capability with its own UI controls and tags.
/// Furthermore, hyphenated marketing names (e.g. `DeepSeek-V4.1-Flash` or `GLM-5.3-Flash`)
/// are folded to natural spaces (ADR-0081).
pub fn clean_model_display_name(raw: &str) -> String {
    let mut s = raw.trim();
    loop {
        let mut stripped = false;
        for suffix in &[
            " (Thinking)",
            " (thinking)",
            " (THINKING)",
            "(Thinking)",
            "(thinking)",
            "(THINKING)",
            " [Thinking]",
            " [thinking]",
            " [THINKING]",
            "[Thinking]",
            "[thinking]",
            "[THINKING]",
            " - Thinking",
            " - thinking",
            " - THINKING",
            " (Thinking Mode)",
            " (thinking mode)",
        ] {
            if let Some(rest) = s.strip_suffix(suffix) {
                s = rest.trim();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    if s.contains('-') && should_fold_display_hyphens(s) {
        format_structural_tokens(s)
    } else {
        s.to_string()
    }
}

/// Whether the string is a hyphenated brand name whose hyphens should be folded into spaces.
/// Preserves lowercase raw identifiers (e.g. "k3", "glm-5", "deepseek-chat") so repeating-ID
/// collapse logic remains honest unless explicitly formatted.
fn should_fold_display_hyphens(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_uppercase())
}

/// The closed set of relay service tiers (ADR-0081 [INV-CATALOGPIPE-02]).
///
/// A gateway appends `:<tier>` to select a routing *variant* of the same model
/// (`nex-n2.5-pro:free`, `grok-4.7:nitro`). The tier is routing syntax, never
/// part of a name, so it is split off exactly like a hyphen. Closedness is
/// load-bearing in the other direction: `:` also appears inside authored labels
/// as provenance (`OpenAI: GPT-5.6 Sol`), and stripping blindly would truncate
/// that label to `OpenAI`.
pub const SERVICE_TIERS: &[&str] = &["free", "nitro", "floor", "online", "beta", "extended"];

/// Brand tokens that lead a model id (ADR-0081 [INV-CATALOGPIPE-02]).
///
/// Shared by the casing pass (`capitalize_token`) and the namespace-redundancy
/// test in `format_structural_tokens`, so "does the tail already name the
/// vendor?" and "how is that vendor spelled?" cannot answer differently.
pub const BRAND_LEXICON: &[(&str, &str)] = &[
    ("deepseek", "DeepSeek"),
    ("glm", "GLM"),
    ("qwen", "Qwen"),
    ("claude", "Claude"),
    ("gpt", "GPT"),
    ("openai", "OpenAI"),
    ("gemini", "Gemini"),
    ("grok", "Grok"),
    ("mimo", "MiMo"),
    ("minimax", "MiniMax"),
    ("kimi", "Kimi"),
    ("mistral", "Mistral"),
    ("llama", "Llama"),
    ("hy", "HY"),
    ("step", "Step"),
    ("longcat", "LongCat"),
    ("omen", "Omen"),
];

/// Tier keywords that are title-cased inside a model name (ADR-0081).
pub const TIER_LEXICON: &[&str] = &[
    "flash",
    "pro",
    "max",
    "plus",
    "lite",
    "turbo",
    "exp",
    "vision",
    "code",
    "chat",
    "reasoner",
    "haiku",
    "sonnet",
    "opus",
    "preview",
    "contributor",
    "free",
    "argon",
    "neon",
    "hydrogen",
    "carbon",
    "luna",
];

/// Split the `vendor/` namespace from a relay wire id, if it carries one.
///
/// A namespace is routing syntax: `deepseek/deepseek-v4.1-flash` names one model
/// twice, `meta/muse-spark-1.1` names a vendor the tail omits. Both are handled
/// by the caller, which decides whether to print it.
fn split_namespace(id: &str) -> (Option<&str>, &str) {
    match id.split_once('/') {
        Some((vendor, tail)) if !vendor.is_empty() && !tail.is_empty() => (Some(vendor), tail),
        _ => (None, id),
    }
}

/// Drop a recognised `:tier` suffix, leaving unrecognised colons untouched.
fn strip_service_tier(id: &str) -> &str {
    match id.rsplit_once(':') {
        Some((head, tier))
            if !head.is_empty()
                && SERVICE_TIERS
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(tier)) =>
        {
            head
        }
        _ => id,
    }
}

/// Whether `vendor` states nothing the already-lifted `tail` does not.
///
/// True when the tail's first token is a brand from [`BRAND_LEXICON`] (whether
/// or not it is the same brand), because the model name then already carries a
/// family identity and a redundant `vendor/` prefix would read as a double
/// name: `deepseek/deepseek-v4.1-flash` and `openai/gpt-5.6-sol`.
fn namespace_is_redundant(vendor: &str, tail: &str) -> bool {
    let vendor_key = vendor.to_ascii_lowercase();
    let tail_key = tail.to_ascii_lowercase();
    let tail_head = tail_key
        .split('-')
        .next()
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap_or_default();
    if vendor_key == tail_key || vendor_key == tail_head {
        return true;
    }
    BRAND_LEXICON.iter().any(|(brand, _)| *brand == tail_head)
}

/// Tokenize and structurally format an identifier or brand name into clean typography (ADR-0081).
///
/// Routing syntax is absorbed first: a recognised `:tier` suffix is dropped, and
/// a `vendor/` namespace is printed only when it states something the model name
/// does not.
fn format_structural_tokens(s: &str) -> String {
    let without_tier = strip_service_tier(s.trim());
    match split_namespace(without_tier) {
        (Some(vendor), tail) if !namespace_is_redundant(vendor, tail) => {
            format!("{} {}", lift_hyphenated(vendor), lift_hyphenated(tail))
        }
        (_, tail) => lift_hyphenated(tail),
    }
}

/// Lift one hyphen-and-dot separated identifier fragment into typography.
fn lift_hyphenated(s: &str) -> String {
    let raw_tokens: Vec<&str> = s.split('-').filter(|t| !t.is_empty()).collect();
    let normalized_tokens = normalize_adjacent_version_tokens(&raw_tokens);
    normalized_tokens
        .into_iter()
        .map(|token| capitalize_token(&token))
        .collect::<Vec<String>>()
        .join(" ")
}

fn normalize_adjacent_version_tokens(tokens: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len()
            && tokens[i].chars().all(|c| c.is_ascii_digit())
            && tokens[i + 1].chars().all(|c| c.is_ascii_digit())
        {
            out.push(format!("{}.{}", tokens[i], tokens[i + 1]));
            i += 2;
        } else {
            out.push(tokens[i].to_string());
            i += 1;
        }
    }
    out
}

fn capitalize_token(token: &str) -> String {
    let lower = token.to_ascii_lowercase();
    if let Some((_, canonical)) = BRAND_LEXICON.iter().find(|(brand, _)| *brand == lower) {
        return (*canonical).to_string();
    }
    if let Some(canonical) = TIER_LEXICON
        .iter()
        .find(|tier| **tier == lower)
        .map(|tier| {
            let mut chars = tier.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
    {
        return canonical;
    }
    let stripped = lower
        .strip_prefix('v')
        .filter(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(|rest| format!("V{rest}"));
    if let Some(model) = stripped {
        return model;
    }
    for (prefix, emitter) in [("k", "K"), ("m", "M")] {
        if let Some(rest) = lower
            .strip_prefix(prefix)
            .filter(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()))
        {
            return format!("{emitter}{rest}");
        }
    }
    for (prefix, emitter) in [("qwen", "Qwen"), ("glm", "GLM")] {
        if let Some(rest) = lower
            .strip_prefix(prefix)
            .filter(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()))
        {
            return format!("{emitter} {rest}");
        }
    }
    let mut chars = token.chars();
    match chars.next() {
        Some(first) => {
            let mut res = first.to_uppercase().to_string();
            res.extend(chars);
            res
        }
        None => String::new(),
    }
}

/// Rule-based structural display name normalizer (ADR-0081 [INV-CATALOGPIPE-02]).
///
/// Lifts raw model identifiers or uncurated remote labels into polished,
/// human-readable typography:
/// - `"deepseek-v4.1-flash"` -> `"DeepSeek V4.1 Flash"`
/// - `"DeepSeek-V4.1-Flash"` -> `"DeepSeek V4.1 Flash"`
/// - `"glm-5.3-flash"` -> `"GLM 5.3 Flash"`
/// - `"GLM-5.3-Flash"` -> `"GLM 5.3 Flash"`
/// - `"claude-haiku-5-5"` -> `"Claude Haiku 5.5"`
/// - `"qwen3.8-max"` -> `"Qwen 3.8 Max"`
pub fn format_model_display_name(raw_name: Option<&str>, model_id: &str) -> String {
    if let Some(name) = raw_name {
        let trimmed = name.trim();
        if !trimmed.is_empty() && trimmed != model_id {
            return clean_model_display_name(trimmed);
        }
    }
    format_structural_tokens(model_id)
}

/// Whether this model identifier represents ephemeral relay noise (ADR-0081 [INV-CATALOGPIPE-03]).
///
/// Prunes ephemeral promotional tiers, unstable preview snapshots, and partner contributor
/// nodes from default listing surfaces on multi-model aggregation relays. Both tier
/// spellings are read (`-free` and `:free`) because they are the same routing fact
/// (ADR-0081 [INV-CATALOGPIPE-02]): a gateway that suffixes `:free` must not slip a
/// promotional tier past a valve that only recognises `-free`.
pub fn is_relay_promotional_noise(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    let tier = lower.rsplit_once(':').map(|(_, tier)| tier);
    let carries = |needle: &str| tier.is_some_and(|tier| tier.eq_ignore_ascii_case(needle));
    lower.ends_with("-free")
        || carries("free")
        || lower.ends_with("-preview")
        || lower.ends_with("-contributor")
        || lower.starts_with("alpha-")
        || lower.ends_with("-alpha")
        || carries("alpha")
        || lower == "test"
}

impl DiscoveredModel {
    /// Convert live provider facts into the persisted channel-scoped snapshot.
    pub fn remote_metadata(&self) -> crate::model::RemoteModelMetadata {
        crate::model::RemoteModelMetadata {
            protocol: self.protocol,
            endpoint: self.endpoint.clone(),
            family: self.family.clone(),
            name: self
                .name
                .as_deref()
                .map(clean_model_display_name)
                .filter(|name| !name.is_empty() && *name != self.id.as_str()),
            context_window: self.context_window,
            max_output_tokens: self.max_output_tokens,
            thinking: self.thinking.or_else(|| {
                self.reasoning.map(|reasoning| {
                    if reasoning {
                        crate::reasoning::ReasoningSupport::ReasoningContent
                    } else {
                        crate::reasoning::ReasoningSupport::None
                    }
                })
            }),
            tool_call: self.tool_call,
            vision: self.vision,
            effort_levels: self.effort_levels.as_ref().map(|levels| {
                levels
                    .iter()
                    .map(|level| crate::effort::EffortLevel::parse(level))
                    .collect()
            }),
            catalog_source: self.catalog_source.clone(),
            availability: self.availability.clone(),
            advertised: self.advertised,
            default_effort: None,
            wire_entities: self
                .wire_entities
                .as_ref()
                .filter(|entities| !entities.is_empty())
                .cloned(),
        }
    }
}

impl std::str::FromStr for ProviderDialect {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        // Decode through the same serde representation the wire uses, so the
        // accepted strings can never drift from the serialized form. A hand
        // written match did drift: `codebuddy` deserialized but failed to parse.
        let quoted = serde_json::to_string(value).map_err(|error| error.to_string())?;
        serde_json::from_str(&quoted).map_err(|_| format!("unsupported provider dialect `{value}`"))
    }
}

impl ProviderDialect {
    /// Reject protocol families that cannot use this service's required envelope.
    pub fn supports(self, protocol: nuo_inference_wire::WireProtocol) -> bool {
        use nuo_inference_wire::WireProtocol;
        match self {
            Self::Antigravity => protocol == WireProtocol::GoogleGenerateContent,
            Self::ChatGpt => protocol == WireProtocol::OpenAiResponses,
            Self::Qoder => protocol == WireProtocol::OpenAiChatCompletions,
            Self::CodeBuddy => {
                protocol == WireProtocol::OpenAiChatCompletions
                    || protocol == WireProtocol::OpenAiResponses
            }
            Self::Copilot => {
                protocol != WireProtocol::GoogleGenerateContent
                    && protocol != WireProtocol::GoogleInteractions
            }
            Self::Standard | Self::DeepSeek | Self::OpenRouter | Self::Portable => true,
        }
    }

    pub fn google(self) -> GoogleGenerateContentDialect {
        match self {
            Self::Antigravity => GoogleGenerateContentDialect::Antigravity,
            _ => GoogleGenerateContentDialect::GenerativeLanguage,
        }
    }

    pub fn google_generate_content(self) -> GoogleGenerateContentDialect {
        self.google()
    }

    pub fn google_interactions(self) -> GoogleInteractionsDialect {
        GoogleInteractionsDialect::Standard
    }

    pub fn openai_chat(self) -> OpenAiChatDialect {
        match self {
            Self::Copilot => OpenAiChatDialect::Copilot,
            Self::OpenRouter => OpenAiChatDialect::OpenRouter,
            Self::Qoder => OpenAiChatDialect::Qoder,
            Self::DeepSeek => OpenAiChatDialect::DeepSeek,
            Self::CodeBuddy => OpenAiChatDialect::CodeBuddy,
            _ => OpenAiChatDialect::Standard,
        }
    }

    pub fn openai_responses(self) -> OpenAiResponsesDialect {
        match self {
            Self::ChatGpt => OpenAiResponsesDialect::ChatGpt,
            Self::Copilot => OpenAiResponsesDialect::Copilot,
            Self::DeepSeek => OpenAiResponsesDialect::DeepSeek,
            Self::Portable => OpenAiResponsesDialect::Portable,
            _ => OpenAiResponsesDialect::Standard,
        }
    }

    pub fn anthropic(self) -> AnthropicMessagesDialect {
        match self {
            Self::Copilot => AnthropicMessagesDialect::Copilot,
            _ => AnthropicMessagesDialect::Standard,
        }
    }
}

impl OpenAiChatDialect {
    /// Whether assistant turns must carry their `reasoning_content` back on
    /// this surface.
    ///
    /// DeepSeek concatenates a replayable CoT into the context whenever the
    /// request carries `tools`, so omitting the field silently narrows the
    /// model's reasoning context on every tool round trip (ADR-0083). Other
    /// surfaces either never expose a replayable CoT (Standard/Copilot/Qoder)
    /// or replay a structured sidecar instead (OpenRouter's
    /// `reasoning_details`).
    pub const fn replays_reasoning_content(self) -> bool {
        matches!(self, OpenAiChatDialect::DeepSeek)
    }

    /// The declarative wire surface for this chat dialect, when it has one.
    ///
    /// A surface is the *data* form of a dialect: inference path, envelope,
    /// model carriers, emulated identity, and live catalog. Plain,
    /// self-describing dialects (Standard, Copilot, OpenRouter, DeepSeek) have
    /// `None` here; a dialect with a bespoke signed surface returns its table.
    /// The executor reads the table, never the enum key (ADR-0027 [INV-PROV-10]).
    pub fn surface(self) -> Option<&'static crate::wire_surface::DialectSurface> {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GoogleInteractionsDialect {
    #[default]
    Standard,
}

/// Whether a Responses endpoint persists turn state on the server, i.e. whether
/// a turn may anchor on `previous_response_id` (ADR-0114).
///
/// This is a declared property of the *endpoint*, independent of the wire
/// dialect: a relay can speak Standard (flattened OpenAI) tool definitions and
/// still keep no state of its own. `Stateless` makes every request
/// self-contained — the client replays the full local context and never asks
/// the endpoint to recall a prior response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResponsesState {
    /// The endpoint stores responses and accepts `previous_response_id`.
    Stored,
    /// The endpoint keeps no state. `store` is sent as `false` and
    /// `previous_response_id` is never emitted.
    #[default]
    Stateless,
}

impl ResponsesState {
    /// Whether turns may be anchored on a server-side response id.
    pub const fn is_stored(self) -> bool {
        matches!(self, Self::Stored)
    }
}

/// How a [`Channel`] speaks to its model. Determines which `Provider`
/// implementation is constructed for it (in the composition root).
///
/// Variants carry **only** the endpoint shape intrinsic to the transport:
/// where requests go, how the body is framed, and which dialect reads it.
///
/// In particular they carry **no user tuning**. Reasoning depth and the
/// thinking switch used to live here, welded into the variant that happened to
/// speak the right protocol — which meant a new knob had to be threaded
/// through every variant, every destructuring site, and the picker's
/// per-protocol match arms. A tuning choice is a *user setting on a route*,
/// not a property of the pipe, so it lives on [`Channel::tunings`] where a
/// route — any route — can carry any knob its provider declares (ADR-0126).
///
/// Per-call credentials and the wire model id likewise live on the [`Channel`],
/// so the same transport serves a built-in preset and a user-defined relay.
#[derive(Debug, Clone)]
pub enum Transport {
    /// OpenAI-compatible chat-completions endpoint at `base_url`.
    OpenAiChatCompletions {
        base_url: String,
        dialect: OpenAiChatDialect,
        user_agent: String,
        headers: Vec<(String, String)>,
    },
    /// Anthropic-compatible `/messages` endpoint at `base_url`.
    AnthropicMessages {
        base_url: String,
        dialect: AnthropicMessagesDialect,
        user_agent: String,
        headers: Vec<(String, String)>,
    },
    /// Google native GenerateContent API (`generativelanguage.googleapis.com` or Antigravity).
    GoogleGenerateContent {
        base_url: String,
        dialect: GoogleGenerateContentDialect,
        user_agent: String,
        headers: Vec<(String, String)>,
    },
    /// Google native Interactions API (`generativelanguage.googleapis.com/v1beta/interactions`).
    GoogleInteractions {
        base_url: String,
        dialect: GoogleInteractionsDialect,
        user_agent: String,
        headers: Vec<(String, String)>,
    },
    /// OpenAI **Responses** API (`/responses` endpoint).
    OpenAiResponses {
        base_url: String,
        dialect: OpenAiResponsesDialect,
        /// Whether this endpoint persists response state (ADR-0114).
        state: ResponsesState,
        user_agent: String,
        headers: Vec<(String, String)>,
    },
}

impl Transport {
    /// The wire-protocol name for this transport.
    pub fn protocol_label(&self) -> &'static str {
        match self {
            Transport::OpenAiChatCompletions { .. } => "openai-chat-completions",
            Transport::OpenAiResponses { .. } => "openai-responses",
            Transport::AnthropicMessages { .. } => "anthropic-messages",
            Transport::GoogleGenerateContent { .. } => "google-generate-content",
            Transport::GoogleInteractions { .. } => "google-interactions",
        }
    }

    /// The base URL endpoint for this transport.
    pub fn base_url(&self) -> &str {
        match self {
            Transport::OpenAiChatCompletions { base_url, .. }
            | Transport::AnthropicMessages { base_url, .. }
            | Transport::GoogleGenerateContent { base_url, .. }
            | Transport::GoogleInteractions { base_url, .. }
            | Transport::OpenAiResponses { base_url, .. } => base_url,
        }
    }

    /// The resolved User-Agent for this transport.
    pub fn user_agent(&self) -> &str {
        match self {
            Transport::OpenAiChatCompletions { user_agent, .. }
            | Transport::AnthropicMessages { user_agent, .. }
            | Transport::GoogleGenerateContent { user_agent, .. }
            | Transport::GoogleInteractions { user_agent, .. }
            | Transport::OpenAiResponses { user_agent, .. } => user_agent,
        }
    }

    /// The resolved custom HTTP headers for this transport.
    pub fn headers(&self) -> &[(String, String)] {
        match self {
            Transport::OpenAiChatCompletions { headers, .. }
            | Transport::AnthropicMessages { headers, .. }
            | Transport::GoogleGenerateContent { headers, .. }
            | Transport::GoogleInteractions { headers, .. }
            | Transport::OpenAiResponses { headers, .. } => headers,
        }
    }

    /// Whether this transport needs an API key at all.
    pub fn needs_api_key(&self) -> bool {
        match self {
            Transport::OpenAiChatCompletions { .. }
            | Transport::AnthropicMessages { .. }
            | Transport::GoogleGenerateContent { .. }
            | Transport::GoogleInteractions { .. }
            | Transport::OpenAiResponses { .. } => true,
        }
    }
}

/// One delivery path for a [`ProviderEntry`].
///
/// A channel pairs a [`Transport`] with a [`crate::CredentialSource`] and
/// the wire `model` id. Built-in presets materialize exactly one channel per
/// entry (id `"default"`); user-defined entries may declare several channels
/// per model (e.g. Gemini via Studio, Vertex, or a relay), with the entry's
/// `default_channel` selecting one. See ADR-0002.
#[derive(Clone)]
pub struct Channel {
    /// Stable identifier within the model (e.g. `"studio"`, `"vertex"`).
    /// Built-in presets use `"default"`.
    pub id: String,
    /// Endpoint shape and provider implementation selector.
    pub transport: Transport,
    /// The dynamic or static credential source for this channel.
    pub credentials: std::sync::Arc<dyn crate::CredentialSource>,
    /// Resolved wire model id sent to the provider.
    pub model: String,
    /// Provider-scoped live capability metadata. A trusted provider's remote
    /// catalogue owns the fields it explicitly supplies; the static model
    /// registry remains the fallback for omitted or offline data.
    pub remote: Option<crate::RemoteModelMetadata>,
    /// The user's explicit capability overrides for this route — the top
    /// layer of the capability resolution order (ADR-0068), applied after
    /// the remote overlay in [`Channel::capabilities`]. `None` means the
    /// user has no opinion and the two lower layers decide.
    pub user_overrides: Option<crate::model::CapabilityOverrides>,
    /// The user's **tuning choices** for this route, keyed by the provider's
    /// own knob ids — the single writable shape for per-route tuning
    /// (ADR-0126). Depth and the thinking switch are read through the typed
    /// accessors ([`crate::tuning::TunableSettings::effort`] /
    /// [`crate::tuning::TunableSettings::thinking`]); every other knob a
    /// provider declares travels here untouched.
    ///
    /// This is deliberately *not* on [`Transport`]: a tuning choice is a user
    /// setting on a route, not a property of the pipe that carries it.
    pub tunings: crate::tuning::TunableSettings,
    /// Prompt-cache controls and telemetry declared by this concrete route.
    /// This is intentionally independent of model-family capabilities: a
    /// relay speaking the same wire protocol may expose none of them.
    pub prompt_cache: crate::PromptCacheCapabilities,
    /// User-selected cache intent for this route.
    pub prompt_cache_preference: crate::PromptCachePreference,
    /// Declarative retry-sensitivity profile inherited from the provider spec.
    pub retry_profile: crate::RetryProfile,
}

impl fmt::Debug for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Channel")
            .field("id", &self.id)
            .field("transport", &self.transport)
            .field("credentials", &self.credentials)
            .field("model", &self.model)
            .field("remote", &self.remote)
            .field("user_overrides", &self.user_overrides)
            .field("tunings", &self.tunings)
            .field("prompt_cache", &self.prompt_cache)
            .field("prompt_cache_preference", &self.prompt_cache_preference)
            .field("retry_profile", &self.retry_profile)
            .finish()
    }
}

impl Channel {
    /// Return the active credential source for this channel.
    pub fn credentials_source(&self) -> std::sync::Arc<dyn crate::CredentialSource> {
        self.credentials.clone()
    }

    /// The model's catalog provenance: `(source, display_name)`.
    ///
    /// `source` is the provider's own label for the catalog the model came from
    /// (Qoder's `system` / `custom`); `display_name` is the presentation label.
    /// Both are empty when the catalog advertises none. A dialect whose surface
    /// declares a matching `CatalogSource`/`DisplayName` carrier stamps them
    /// into the request; the wire id stays the identity (ADR-0027).
    pub fn catalog_provenance(&self) -> (String, String) {
        let remote = self.remote.as_ref();
        (
            remote
                .and_then(|metadata| metadata.catalog_source.clone())
                .unwrap_or_default(),
            remote
                .and_then(|metadata| metadata.name.clone())
                .unwrap_or_default(),
        )
    }

    /// Whether this channel has a usable API key or valid credential.
    pub fn key_ready(&self) -> bool {
        if !self.transport.needs_api_key() {
            return true;
        }
        self.credentials.is_ready()
    }

    /// Resolve effective capabilities for this delivery path. The provider's
    /// remote snapshot overlays only its explicit fields onto the static model
    /// baseline, preventing a global model id from overwriting account-specific
    /// routes or capabilities.
    pub fn capabilities(&self) -> crate::ModelCapabilities {
        let merged = crate::ModelCapabilities::for_channel(&self.model, self.remote.as_ref());
        match &self.user_overrides {
            Some(user) => merged.apply_overrides(user),
            None => merged,
        }
    }

    /// The **effective reasoning depth** this route would stamp, or `None` when
    /// the route exposes no depth knob (so the request omits the field).
    ///
    /// The precedence is the user's stored choice, then the provider's declared
    /// default clamped onto the provider's declared ladder. The framework never
    /// picks a tier of its own beyond the vendor-neutral fallback inside
    /// [`crate::ModelCapabilities::default_effort`]. A stored choice is clamped
    /// to the ladder here — the single clamp point shared by the picker and the
    /// request boundary, so the tier the UI shows is the tier the wire carries.
    pub fn effective_effort(&self, caps: &crate::ModelCapabilities) -> Option<crate::Effort> {
        let known: Vec<crate::Effort> = caps
            .effort_levels
            .iter()
            .filter_map(crate::effort::EffortLevel::as_known)
            .collect();
        if known.is_empty() {
            return None;
        }
        self.tunings
            .effort()
            .map(|requested| requested.clamp_to(&known))
            .or_else(|| caps.default_effort())
    }

    /// The **effective thinking switch** for this route: `Some` only when the
    /// provider declares a separate on/off knob, carrying the user's choice or
    /// the route's default. `None` means the route has no switch (a depth-only
    /// surface expresses "off" with its shallowest rung instead).
    pub fn thinking_state(&self, caps: &crate::ModelCapabilities) -> Option<bool> {
        // Whether a switch exists is a property of the route's declared
        // reasoning **encoding** — not a parallel boolean. A depth-only surface
        // expresses "off" with its shallowest rung, so it has no switch.
        caps.thinking
            .has_thinking_switch()
            .then(|| self.tunings.thinking().unwrap_or(false))
    }
}

/// A catalog entry: a provider preset with one or more channels. Each channel
/// references a model by wire id; model metadata (context window, capabilities)
/// is resolved from the [`crate::model`] registry.
#[derive(Debug, Clone)]
pub struct ProviderEntry {
    /// Canonical stable identifier — the provider/preset id
    /// (`"glm-cn"`, `"kimi-code"`, ...).
    pub id: String,
    /// Display name (e.g. `"GLM Coding Plan CN"`).
    pub name: String,
    /// Short human-readable description.
    pub description: String,
    /// Delivery paths for this provider. Phase 1: exactly one per entry.
    pub channels: Vec<Channel>,
    /// Index into `channels` of the preferred path.
    pub default_channel: usize,
    /// `true` for the built-in presets; `false` for user-defined entries.
    pub builtin: bool,
}

impl ProviderEntry {
    /// The preferred channel, or `None` if the entry has no channels.
    pub fn default_channel(&self) -> Option<&Channel> {
        self.channels.get(self.default_channel)
    }

    /// Whether the entry has a usable API key on its default channel. Built-in
    /// keyless entries (local server) always report ready.
    pub fn key_ready(&self) -> bool {
        self.default_channel()
            .map(Channel::key_ready)
            .unwrap_or(true)
    }

    /// The context window (in tokens) of the model on the default channel,
    /// resolved from the model registry. Returns `0` when the entry has no
    /// default channel or the model is not in the registry.
    pub fn context_window(&self) -> usize {
        self.default_channel()
            .map(|ch| ch.capabilities().context_window)
            .unwrap_or(0)
    }

    /// The channel carrying `model_id`, if any. A multi-model provider (e.g.
    /// `opencode-go`) exposes one channel per model — each with the transport
    /// matching that model's [`crate::model::WireProtocol`] — so selecting a
    /// model is selecting a channel. Returns `None` when the entry does not
    /// serve that model id.
    pub fn channel_for_model(&self, model_id: &str) -> Option<&Channel> {
        self.channels.iter().find(|ch| ch.model == model_id)
    }

    /// Whether this entry serves `model_id` on any of its channels.
    pub fn offers_model(&self, model_id: &str) -> bool {
        self.channel_for_model(model_id).is_some()
    }
}

#[cfg(test)]
mod tests;
