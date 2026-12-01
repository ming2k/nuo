//! The `copilot-oauth` provider preset: GitHub Copilot subscription models
//! over OpenAI-compatible chat completions against `api.githubcopilot.com`.

use nuo_inference_wire::WireProtocol;
use nuo_protocol::Model;
use nuo_protocol::reasoning::ReasoningSupport;

use nuo_protocol::surface::RemoteCatalogSource;
use nuo_provider::*;

/// The minimal model seed for a fresh GitHub Copilot instance, before its
/// first live catalog sync completes. A Copilot instance uses a remote-catalog
/// source pointing at `api.githubcopilot.com/models` (see the [`copilot-oauth`
/// preset](crate::oauth::preset)), so its real channel set is populated from
/// that endpoint at runtime — this seed only needs one universally available
/// id so a brand-new instance activates without a 400. `gpt-4o-mini` is
/// unlocked on every Copilot plan (incl. Free/Student).
pub use nuo_protocol::model_providers::COPILOT_SEED_MODELS;

/// Baseline capability metadata for the models this provider serves,
/// submitted to `nuo_inference_wire`'s registry at link time (see
/// [`nuo_protocol::model::BaselineModels`]).
pub const MODELS: &[Model] = &[Model {
    id: "gpt-4o-mini",
    family: "gpt",
    context_window: 128_000,
    thinking: ReasoningSupport::None,
    tool_call: true,
    vision: true,
    effort_levels: &[],
    wire_entities: None,
}];

inventory::submit!(nuo_protocol::model::BaselineModels(MODELS));

pub const COPILOT_CLIENT_HEADERS: &[(&str, &str)] = &[
    ("Copilot-Integration-Id", "vscode-chat"),
    ("Editor-Version", "vscode/1.107.0"),
    ("Editor-Plugin-Version", "copilot-chat/0.35.0"),
];

pub const MODEL_PROVIDER_SPEC: ModelProviderSpec = ModelProviderSpec {
    dialect: nuo_protocol::ProviderDialect::Copilot,
    protocol_roots: std::borrow::Cow::Borrowed(&[(
        WireProtocol::AnthropicMessages,
        std::borrow::Cow::Borrowed("https://api.githubcopilot.com/v1"),
    )]),
    catalog_root_url: None,
    prompt_cache: nuo_provider::PromptCachePolicy::Compiled(nuo_provider::unsupported_prompt_cache),
    id: std::borrow::Cow::Borrowed(nuo_protocol::model_providers::PROVIDER_GITHUB_COPILOT.id),
    baselines: MODELS,
    root_url: std::borrow::Cow::Borrowed(
        nuo_protocol::model_providers::PROVIDER_GITHUB_COPILOT.root_url,
    ),
    user_agent: nuo_protocol::model_providers::PROVIDER_GITHUB_COPILOT.user_agent_cow(),
    default_headers: std::borrow::Cow::Borrowed(COPILOT_CLIENT_HEADERS),
    // Copilot speaks the OpenAI chat-completions wire family against
    // api.githubcopilot.com. The endpoint is the preset's remote-catalog
    // source, so the instance tracks the user's actual plan-unlocked model
    // set (which varies by plan: Free/Student get only the GPT-4o chat
    // family, Pro+ unlocks GPT-5) without a hardcoded model list — every
    // advertised id the client registry does not know is overlaid with its
    // advertised capability metadata, mirroring the kimi-code flow.
    protocol: nuo_protocol::model_providers::PROVIDER_GITHUB_COPILOT.protocol,
    model_protocols: &[],
    catalog_source: RemoteCatalogSource::Custom(crate::CATALOG_SOURCE_ID),
    quota: None,
    display_policy: nuo_provider::DisplayPolicy::Native,
    responses_state: nuo_protocol::ResponsesState::Stateless,
    retry_profile: nuo_protocol::RetryProfile::Conservative,
    // Minimal seed: the id a fresh Copilot instance activates before the
    // first live catalog sync completes. `gpt-4o-mini` is universally
    // available across every Copilot plan, so the seed never 400s.
    models: nuo_protocol::model_providers::PROVIDER_GITHUB_COPILOT.models,
};
