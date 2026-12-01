//! The built-in `deepseek` provider preset: DeepSeek V4.1 Flash and V4 Pro over
//! the official Responses API, one key (`DEEPSEEK_API_KEY`).
//!
//! # Model ids
//!
//! The official platform serves exactly two wire ids (ADR-0083):
//!
//! - `deepseek-flash` — DeepSeek-V4.1-Flash-1017, 1M context, native multimodal
//!   vision. This is the id the vendor tells every caller to use.
//! - `deepseek-v4-pro` — DeepSeek-V4-Pro-0813, 1M context, text only.
//!
//! The V4 Flash generation is retired: `deepseek-v4-flash` and
//! `deepseek-v4-flash-vision-exp` are still *accepted* as legacy aliases, but
//! their requests are served by DeepSeek-V4.1-Flash-1017 at the Flash price.
//! They stay registered as baselines (never seeded) so a config written by an
//! older Nuo keeps resolving its capabilities instead of falling back to the
//! conservative default.
//!
//! `deepseek-v4.1-flash` is **not** a model id on this platform — it is a
//! Novita/OpenRouter *relay* id (ADR-0014) that Nuo previously mistook for the
//! official one; the provider stopped registering it in ADR-0083.
//!
//! # Wire
//!
//! All models natively speak the OpenAI **Responses API**
//! (`https://api.deepseek.com/v1/responses`), so this preset's channels use the
//! Responses transport. The surface is stateless — responses are not stored and
//! `previous_response_id` does not exist — so continuation rides Nuo's own
//! opaque output-artifact replay. Chat Completions remains available upstream
//! but is no longer what the preset seeds.
//!
//! # Reasoning depth
//!
//! Thinking is **on by default** at effort `high`. Depth is driven on the wire
//! by `reasoning.effort` (Responses) / `reasoning_effort` (Chat Completions),
//! and `none` is the off switch. The official backend accepts the entire closed
//! [`nuo_provider::effort_ladders::DEEPSEEK_NATIVE`] vocabulary and maps the
//! tiers it does not distinguish itself, so the ladder is declared in full.
//!
//! See `docs/reference/openapi/deepseek.yml` for the full OpenAPI 3.1
//! specification.

use nuo_protocol::Model;
use nuo_protocol::reasoning::ReasoningSupport;

use nuo_protocol::surface::RemoteCatalogSource;
use nuo_provider::*;

/// The model ids the built-in `deepseek` provider seeds. Each id exists in the
/// model registry and floats with the upstream latest.
pub use nuo_protocol::model_providers::DEEPSEEK_BUILTIN_MODELS;

/// Baseline capability metadata for the models this provider serves,
/// submitted to `nuo_inference_wire`'s registry at link time (see
/// [`nuo_protocol::model::BaselineModels`]).
///
/// The seeded ids come first; the retired V4 Flash aliases follow so an older
/// config keeps its capabilities without being offered to new users.
pub const MODELS: &[Model] = &[
    // DeepSeek V4.1 Flash — DeepSeek-V4.1-Flash-1017, the current Flash line
    // with multimodal vision integrated (ADR-0080). Default `medium` effort
    // keeps interactive tool-calling turns responsive while allowing users and
    // callers to step up to `high` or down to `low`/`none` per channel/request.
    Model {
        id: "deepseek-flash",
        family: "deepseek",
        context_window: 1_000_000,
        thinking: ReasoningSupport::ReasoningContent,
        tool_call: true,
        vision: true,
        effort_levels: effort_ladders::DEEPSEEK_NATIVE,
        wire_entities: None,
    },
    // DeepSeek V4 Pro — DeepSeek-V4-Pro-0813, the pure-text reasoning
    // flagship. Vision is not supported on this model.
    Model {
        id: "deepseek-v4-pro",
        family: "deepseek",
        context_window: 1_000_000,
        thinking: ReasoningSupport::ReasoningContent,
        tool_call: true,
        vision: false,
        effort_levels: effort_ladders::DEEPSEEK_NATIVE,
        wire_entities: None,
    },
    // Retired V4 Flash generation. The name is still accepted upstream and is
    // served by DeepSeek-V4.1-Flash-1017, so the capability row is V4.1
    // Flash's (1M, vision); registered for existing configs only.
    Model {
        id: "deepseek-v4-flash",
        family: "deepseek",
        context_window: 1_000_000,
        thinking: ReasoningSupport::ReasoningContent,
        tool_call: true,
        vision: true,
        effort_levels: effort_ladders::DEEPSEEK_NATIVE,
        wire_entities: None,
    },
    // The retired experimental vision name, likewise served by V4.1 Flash.
    Model {
        id: "deepseek-v4-flash-vision-exp",
        family: "deepseek",
        context_window: 1_000_000,
        thinking: ReasoningSupport::ReasoningContent,
        tool_call: true,
        vision: true,
        effort_levels: effort_ladders::DEEPSEEK_NATIVE,
        wire_entities: None,
    },
];

inventory::submit!(nuo_protocol::model::BaselineModels(MODELS));

fn prompt_cache_for_model(_: &str) -> nuo_protocol::PromptCacheSpec {
    nuo_protocol::PromptCacheSpec {
        modes: &[nuo_protocol::PromptCacheMode::Implicit],
        default_mode: Some(nuo_protocol::PromptCacheMode::Implicit),
        supported_retentions: &[],
        default_retention: None,
        disable_supported: false,
        routing_key_supported: false,
        max_breakpoints: None,
        min_cacheable_tokens: None,
        reports_reads: true,
        reports_writes: false,
        reports_misses: true,
    }
}

pub const MODEL_PROVIDER_SPEC: ModelProviderSpec = ModelProviderSpec {
    dialect: nuo_protocol::ProviderDialect::DeepSeek,
    protocol_roots: std::borrow::Cow::Borrowed(&[]),
    catalog_root_url: None,
    prompt_cache: nuo_provider::PromptCachePolicy::Compiled(prompt_cache_for_model),
    id: std::borrow::Cow::Borrowed(nuo_protocol::model_providers::PROVIDER_DEEPSEEK.id),
    baselines: MODELS,
    root_url: std::borrow::Cow::Borrowed(nuo_protocol::model_providers::PROVIDER_DEEPSEEK.root_url),
    user_agent: nuo_protocol::model_providers::PROVIDER_DEEPSEEK.user_agent_cow(),
    default_headers: std::borrow::Cow::Borrowed(&[]),
    protocol: nuo_protocol::model_providers::PROVIDER_DEEPSEEK.protocol,
    model_protocols: &[],
    models: nuo_protocol::model_providers::PROVIDER_DEEPSEEK.models,
    catalog_source: RemoteCatalogSource::Custom(crate::CATALOG_SOURCE_ID),
    quota: Some(nuo_provider::QuotaPort::DeepSeekBalance),
    display_policy: nuo_provider::DisplayPolicy::Native,
    responses_state: nuo_protocol::ResponsesState::Stateless,
    retry_profile: nuo_protocol::RetryProfile::Standard,
};

#[cfg(test)]
mod tests {
    use super::{DEEPSEEK_BUILTIN_MODELS, MODEL_PROVIDER_SPEC, MODELS};
    use nuo_provider::effort_ladders;

    fn model(id: &str) -> &'static nuo_protocol::Model {
        MODELS
            .iter()
            .find(|model| model.id == id)
            .unwrap_or_else(|| panic!("{id} must be a registered baseline"))
    }

    #[test]
    fn seeds_the_two_official_ids_only() {
        assert_eq!(
            DEEPSEEK_BUILTIN_MODELS,
            &["deepseek-flash", "deepseek-v4-pro"],
            "the platform serves exactly these two wire ids (ADR-0083)"
        );
        assert!(MODELS.iter().any(|model| model.id == "deepseek-flash"));
        assert!(MODELS.iter().any(|model| model.id == "deepseek-v4-pro"));
    }

    #[test]
    fn relay_id_is_not_registered_as_an_official_model() {
        // `deepseek-v4.1-flash` is a Novita/OpenRouter relay id, never an
        // `api.deepseek.com` model id (ADR-0083).
        assert!(!MODELS.iter().any(|model| model.id == "deepseek-v4.1-flash"));
        assert!(!DEEPSEEK_BUILTIN_MODELS.contains(&"deepseek-v4.1-flash"));
    }

    #[test]
    fn canonical_flash_is_seeded_with_multimodal_vision() {
        let model = model("deepseek-flash");
        assert!(model.vision, "V4.1 Flash accepts image input");
        assert!(model.tool_call);
        assert_eq!(model.context_window, 1_000_000);
        assert_eq!(
            MODEL_PROVIDER_SPEC.model_protocol("deepseek-flash"),
            nuo_inference_wire::WireProtocol::OpenAiResponses
        );
    }

    #[test]
    fn retired_aliases_keep_the_capabilities_of_the_model_that_serves_them() {
        // Both retired names are served by DeepSeek-V4.1-Flash-1017, so they
        // inherit its 1M window and vision — the earlier text-only metadata
        // predates the retirement.
        for id in ["deepseek-v4-flash", "deepseek-v4-flash-vision-exp"] {
            let model = model(id);
            assert!(model.vision, "{id} is served by the multimodal Flash model");
            assert_eq!(model.context_window, 1_000_000);
            assert!(!DEEPSEEK_BUILTIN_MODELS.contains(&id), "{id} is not seeded");
        }
    }

    #[test]
    fn pro_model_has_no_vision() {
        assert!(!model("deepseek-v4-pro").vision);
    }

    #[test]
    fn reasoning_depth_declares_the_whole_upstream_vocabulary() {
        for model in MODELS {
            assert_eq!(
                model.effort_levels,
                effort_ladders::DEEPSEEK_NATIVE,
                "{} must declare every rung the platform accepts, including `none`",
                model.id
            );
        }
        assert_eq!(
            effort_ladders::DEEPSEEK_NATIVE.first(),
            Some(&nuo_protocol::Effort::None),
            "`none` is the thinking off switch and must survive the clamp"
        );
    }

    /// The `low`-default bug this guards against: the baseline used to
    /// hand-write `default_effort: Low`, which served DeepSeek Flash at *light*
    /// reasoning while every Claude route served *deep* — a two-rung gap no one
    /// chose, and one that contradicted the vendor's own
    /// `docs/reference/openapi/deepseek.yml` (`default_effort: high`).
    ///
    /// A compiled baseline now declares only the **ladder**. `DEEPSEEK_NATIVE`
    /// carries `medium` verbatim (the alias table above shows the server serves
    /// it *as* `high`), so the neutral midpoint resolves to `medium` here and
    /// the wire still lands on the vendor's documented `high`. The retired
    /// CommandCode lanes declare `LOW_HIGH_MAX` instead, where the same neutral
    /// midpoint snaps **up** to `high` — see the ladder test below.
    #[test]
    fn baseline_declares_a_ladder_and_the_resolved_default_is_the_vendor_default() {
        for id in [
            "deepseek-flash",
            "deepseek-v4-flash",
            "deepseek-v4-flash-vision-exp",
            "deepseek-v4-pro",
        ] {
            let entry = model(id);
            // The ladder is the baseline's job…
            assert_eq!(entry.effort_levels, effort_ladders::DEEPSEEK_NATIVE);
            // …and the resolved default is the framework rule, not a literal.
            assert_eq!(
                nuo_protocol::Effort::channel_default(None, entry.effort_levels),
                Some(nuo_protocol::Effort::Medium),
                "{id}: the neutral midpoint is on this ladder, so it is used \
                 verbatim — and api.deepseek.com serves `medium` as `high`, \
                 which is exactly the vendor's documented default. The old \
                 hand-written `Low` was served as `low`, two rungs below the \
                 rest of the fleet."
            );
            // The gap case: a ladder without `medium` must snap UP, not down.
            assert_eq!(
                nuo_protocol::Effort::channel_default(None, effort_ladders::LOW_HIGH_MAX),
                Some(nuo_protocol::Effort::High),
                "{id}: on the relay lanes' `low`/`high`/`max` ladder the \
                 midpoint must resolve to `high`; resolving to `low` is the \
                 exact degradation this replaced"
            );
        }
    }
}
