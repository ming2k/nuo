//! Tests for the provider composition root: spec uniqueness, route
//! derivation, factory dispatch, and typed quota-port resolution.

use std::borrow::Cow;

use super::*;
use nuo_protocol::RemoteCatalogSource;

fn route_for_model(
    provider_id: &str,
    model_id: &str,
) -> Option<(
    nuo_inference_wire::WireProtocol,
    String,
    Option<Cow<'static, str>>,
)> {
    let spec = model_provider_spec(provider_id)?;
    let protocol = spec.model_protocol(model_id);
    Some((
        protocol,
        spec.endpoint(protocol).ok()?,
        spec.user_agent.clone(),
    ))
}

#[test]
fn model_provider_specs_have_unique_nonempty_ids() {
    let mut ids: Vec<&str> = MODEL_PROVIDER_SPECS
        .iter()
        .map(|spec| spec.id.as_ref())
        .collect();
    ids.sort_unstable();
    assert!(
        ids.iter().all(|id| !id.is_empty()),
        "provider ids must be non-empty"
    );
    let dups: Vec<&[&str]> = ids.windows(2).filter(|pair| pair[0] == pair[1]).collect();
    assert!(dups.is_empty(), "duplicate provider ids: {dups:?}");
}

#[test]
fn model_provider_spec_resolves_each_known_id() {
    for spec in MODEL_PROVIDER_SPECS {
        let resolved = model_provider_spec(&spec.id).expect("id resolves");
        assert_eq!(resolved.id, spec.id);
    }
    assert!(model_provider_spec("does-not-exist").is_none());
}

#[test]
fn user_declared_provider_can_be_registered_and_resolved() {
    let test_id = "test-corp-relay";
    let custom_spec = ModelProviderSpec {
        dialect: nuo_protocol::ProviderDialect::Standard,
        protocol_roots: Cow::Borrowed(&[]),
        catalog_root_url: None,
        prompt_cache: PromptCachePolicy::Compiled(unsupported_prompt_cache),
        id: Cow::Borrowed(test_id),
        baselines: &[],
        root_url: Cow::Borrowed("https://relay.example.com/v1"),
        user_agent: None,
        protocol: nuo_inference_wire::WireProtocol::OpenAiChatCompletions,
        model_protocols: &[],
        models: &[],
        catalog_source: RemoteCatalogSource::None,
        default_headers: Cow::Borrowed(&[]),
        quota: None,
        display_policy: nuo_provider::DisplayPolicy::Native,
        responses_state: nuo_protocol::ResponsesState::Stateless,
        retry_profile: nuo_protocol::RetryProfile::Standard,
    };
    register_user_declared_provider(custom_spec).unwrap();
    let resolved = model_provider_spec(test_id).expect("dynamic spec resolves");
    assert_eq!(resolved.id, test_id);
    assert_eq!(resolved.root_url, "https://relay.example.com/v1");
}

#[test]
fn user_declared_provider_uses_the_shared_registry() {
    // The server kept its own user-declared table, empty after a restart, so
    // Add/EditConnection rejected a provider the catalog still resolved. There
    // is now one table: registering through the server helper is immediately
    // visible to the substrate, and the server lookup reads it back.
    let id = "test-shared-registry-relay";
    register_user_declared_provider(ModelProviderSpec {
        id: Cow::Borrowed(id),
        root_url: Cow::Borrowed("https://shared.example.com/v1"),
        protocol_roots: Cow::Borrowed(&[]),
        catalog_root_url: None,
        prompt_cache: PromptCachePolicy::Compiled(unsupported_prompt_cache),
        user_agent: None,
        baselines: &[],
        protocol: nuo_inference_wire::WireProtocol::OpenAiChatCompletions,
        model_protocols: &[],
        dialect: nuo_protocol::ProviderDialect::Standard,
        models: &[],
        catalog_source: RemoteCatalogSource::None,
        default_headers: Cow::Borrowed(&[]),
        quota: None,
        display_policy: nuo_provider::DisplayPolicy::Native,
        responses_state: nuo_protocol::ResponsesState::Stateless,
        retry_profile: nuo_protocol::RetryProfile::Standard,
    })
    .unwrap();

    assert!(
        nuo_provider::user_declared_provider_spec(id).is_some(),
        "the substrate registry must hold the provider",
    );
    assert_eq!(
        model_provider_spec(id).unwrap().root_url,
        "https://shared.example.com/v1",
        "the server lookup must read the same registry",
    );
}

#[test]
fn registry_covers_the_contract_provider_id_vocabulary() {
    let mut registry: Vec<&str> = MODEL_PROVIDER_SPECS
        .iter()
        .map(|spec| spec.id.as_ref())
        .collect();
    let mut contract: Vec<&str> = nuo_protocol::model_providers::MODEL_PROVIDER_IDS.to_vec();
    registry.sort_unstable();
    contract.sort_unstable();
    assert_eq!(registry, contract);
}

#[test]
fn exactly_one_spec_per_contract_provider_id() {
    // `[INV-PROV-06]`: each provider id has exactly one authoritative spec.
    for id in nuo_protocol::model_providers::MODEL_PROVIDER_IDS {
        let count = MODEL_PROVIDER_SPECS
            .iter()
            .filter(|spec| spec.id == *id)
            .count();
        assert_eq!(count, 1, "provider `{id}` must have exactly one spec");
    }
}

#[test]
fn shared_baseline_ids_are_identical_across_provider_tables() {
    use std::collections::HashMap;

    fn signature(m: &nuo_protocol::Model) -> String {
        format!(
            "{}|{:?}|{:?}|{}|{}|{:?}|{:?}",
            m.family,
            m.context_window,
            m.thinking,
            m.tool_call,
            m.vision,
            m.effort_levels,
            m.wire_entities.map(|wf| wf.entities.len()),
        )
    }

    let mut seen: HashMap<&str, (&str, String)> = HashMap::new();
    for spec in MODEL_PROVIDER_SPECS {
        for m in spec.baselines {
            let sig = signature(m);
            if let Some((first_provider, first_sig)) = seen.insert(m.id, (spec.id.as_ref(), sig)) {
                assert_eq!(
                    first_sig,
                    seen[&m.id].1,
                    "{id}: baseline declared by {first_provider} and {} disagree \
                     (context_window/thinking/tool_call/vision/format/effort)",
                    spec.id,
                    id = m.id
                );
            }
        }
    }
}

#[test]
fn provider_models_are_covered_by_the_local_baseline_table() {
    for spec in MODEL_PROVIDER_SPECS {
        let baseline_ids: std::collections::HashSet<&str> =
            spec.baselines.iter().map(|m| m.id).collect();
        for id in spec.models {
            assert!(
                baseline_ids.contains(id),
                "{} preset model {id} has no entry in the local baseline table",
                spec.id
            );
        }
    }
}

#[test]
fn provider_dialect_protocol_baselines_are_service_scoped() {
    let google = model_provider_spec("google-antigravity").unwrap();
    assert_eq!(
        google.model_protocol("claude-sonnet-4-6"),
        nuo_inference_wire::WireProtocol::GoogleGenerateContent
    );
    for (id, model) in [
        ("deepseek", "deepseek-v4-pro"),
        ("openai-subscription", "gpt-5.6-sol"),
    ] {
        let spec = model_provider_spec(id).unwrap();
        assert_eq!(
            spec.model_protocol(model),
            nuo_inference_wire::WireProtocol::OpenAiResponses
        );
    }
    for spec in MODEL_PROVIDER_SPECS {
        assert!(spec.dialect.supports(spec.protocol), "{} default", spec.id);
        for model in spec.baselines {
            assert!(
                spec.dialect.supports(spec.model_protocol(model.id)),
                "{}/{}",
                spec.id,
                model.id
            );
        }
    }
}

#[test]
fn opencode_go_baselines_route_by_inference_go_surface() {
    let (wire, endpoint, _) = route_for_model("opencode-go", "minimax-m3").unwrap();
    assert_eq!(wire, nuo_inference_wire::WireProtocol::AnthropicMessages);
    assert_eq!(
        endpoint,
        "https://opencode.ai/inference/go/anthropic/v1/messages"
    );
    let (wire, endpoint, _) = route_for_model("opencode-go", "qwen3.6-plus").unwrap();
    assert_eq!(wire, nuo_inference_wire::WireProtocol::AnthropicMessages);
    assert_eq!(
        endpoint,
        "https://opencode.ai/inference/go/anthropic/v1/messages"
    );
    // The Go gateway's whole fleet rides its portable Responses surface; the
    // endpoint is the relay root with the `/responses` suffix, not the
    // chat-completions route the relay used to be driven through (ADR-0142).
    let (wire, endpoint, _) = route_for_model("opencode-go", "glm-5.2").unwrap();
    assert_eq!(wire, nuo_inference_wire::WireProtocol::OpenAiResponses);
    assert_eq!(endpoint, "https://opencode.ai/zen/go/v1/responses");
}

#[test]
fn commandcode_baselines_route_by_surface() {
    let (wire, endpoint, _) = route_for_model("commandcode", "claude-sonnet-5-5").unwrap();
    assert_eq!(wire, nuo_inference_wire::WireProtocol::AnthropicMessages);
    assert_eq!(endpoint, "https://api.commandcode.ai/provider/v1/messages");
    let (wire, endpoint, _) = route_for_model("commandcode", "deepseek/deepseek-v4-flash").unwrap();
    assert_eq!(wire, nuo_inference_wire::WireProtocol::OpenAiResponses);
    assert_eq!(endpoint, "https://api.commandcode.ai/provider/v1/responses");
}

#[test]
fn commandcode_deepseek_siblings_have_baselines_and_effort_ladders() {
    for id in [
        "deepseek/deepseek-v4-flash",
        "deepseek/deepseek-v4-flash-fast",
        "deepseek/deepseek-v4.1-flash",
        "deepseek/deepseek-v4.1-flash-fast",
        "deepseek/deepseek-v4-pro",
    ] {
        let baseline = nuo_protocol::model::model_by_id(id)
            .unwrap_or_else(|| panic!("{id} is not a registered baseline"));
        assert_eq!(
            baseline.family, "deepseek",
            "{id}: family must group under deepseek"
        );
        assert_eq!(
            baseline.effort_levels,
            nuo_provider::effort_ladders::LOW_HIGH_MAX,
            "{id}: the effort ladder is what makes depth adjustable"
        );
        let (wire, endpoint, _) =
            route_for_model("commandcode-goat", id).unwrap_or_else(|| panic!("{id} routes"));
        assert_eq!(wire, nuo_inference_wire::WireProtocol::OpenAiResponses);
        assert_eq!(endpoint, "https://api.commandcode.ai/provider/v1/responses");
    }
}

#[test]
fn opendesign_go_catalog_routes_over_chat_completions() {
    let (wire, endpoint, _) = route_for_model("opendesign-go", "deepseek-v4.1-flash").unwrap();
    assert_eq!(
        wire,
        nuo_inference_wire::WireProtocol::OpenAiChatCompletions
    );
    assert_eq!(
        endpoint,
        "https://amr-link.open-design.ai/v1/chat/completions"
    );
    let spec = model_provider_spec("opendesign-go").unwrap();
    assert_eq!(spec.display_policy, nuo_provider::DisplayPolicy::Structural);
    assert!(
        spec.quota.is_none(),
        "the inference key exposes no quota API"
    );
}

#[test]
fn opencode_zen_baselines_route_by_inference_surface() {
    let (wire, endpoint, _) = route_for_model("opencode-zen", "claude-sonnet-4-6").unwrap();
    assert_eq!(wire, nuo_inference_wire::WireProtocol::AnthropicMessages);
    assert_eq!(
        endpoint,
        "https://opencode.ai/inference/anthropic/v1/messages"
    );
    let (wire, endpoint, _) = route_for_model("opencode-zen", "glm-5.2").unwrap();
    assert_eq!(
        wire,
        nuo_inference_wire::WireProtocol::OpenAiChatCompletions
    );
    assert_eq!(endpoint, "https://opencode.ai/zen/v1/chat/completions");
}

#[test]
fn endpoint_for_applies_root_algebra_per_protocol() {
    use nuo_inference_wire::WireProtocol;
    use nuo_protocol::{ApiRoot, ProviderDialect};

    let root = ApiRoot::parse("https://opencode.ai/inference/anthropic/v1").unwrap();
    assert_eq!(
        endpoint_for(
            ProviderDialect::Standard,
            &root,
            WireProtocol::AnthropicMessages
        ),
        "https://opencode.ai/inference/anthropic/v1/messages"
    );
    let google_root = ApiRoot::parse("https://opencode.ai/inference/google/v1beta").unwrap();
    assert_eq!(
        endpoint_for(
            ProviderDialect::Standard,
            &google_root,
            WireProtocol::GoogleGenerateContent
        ),
        "https://opencode.ai/inference/google/v1beta"
    );
}

// ── Typed quota port (`[INV-PROV-08]`) ──────────────────────────────────────

#[test]
fn kimi_code_connection_resolves_a_quota_port() {
    // Regression guard for the two-definitions Kimi defect: a `kimi-code`
    // connection must resolve its quota capability through the typed port, not
    // a substring match on the provider id / base URL.
    let spec = model_provider_spec("kimi-code").expect("kimi-code resolves");
    assert_eq!(spec.quota, Some(QuotaPort::KimiBalance));
}

#[test]
fn every_declared_quota_port_is_reachable_from_the_dispatch() {
    // Guards `[INV-PROV-07]`/`[INV-PROV-08]` for `QuotaPort` in both
    // directions, because either half alone is satisfiable while the feature is
    // broken:
    //
    //   * a port declared by a spec but absent from the dispatch is dead data —
    //     the connection advertises quota and can never answer it;
    //   * a port in the dispatch that no spec declares is dead code (and the
    //     `QuotaPort::ALL` match below stops the vocabulary drifting out of
    //     sight of this test when a variant is added).
    let declared: Vec<QuotaPort> = MODEL_PROVIDER_SPECS
        .iter()
        .filter_map(|spec| spec.quota)
        .collect();

    for port in QuotaPort::ALL {
        let specs: Vec<&str> = MODEL_PROVIDER_SPECS
            .iter()
            .filter(|spec| spec.quota == Some(*port))
            .map(|spec| spec.id.as_ref())
            .collect();
        assert!(
            !specs.is_empty(),
            "`QuotaPort::{port:?}` is dispatched but no provider spec declares it"
        );
    }

    for port in declared {
        assert!(
            QuotaPort::ALL.contains(&port),
            "`QuotaPort::{port:?}` is declared by a spec but has no dispatch arm"
        );
    }
}

#[test]
fn opencode_go_resolves_its_allowance_through_the_typed_port() {
    // OpenCode Go meters rolling allowances (`/zen/go/v1/usage`). The binding is
    // the spec's own declaration, so the `/quotas` dashboard, the connection
    // detail block, and the batch inspection all reach it without matching on
    // the provider id or the base URL (`[INV-PROV-08]`).
    let spec = model_provider_spec("opencode-go").expect("opencode-go resolves");
    assert_eq!(spec.quota, Some(QuotaPort::OpencodeGo));

    // Zen is a different surface with no allowance route of its own; it must not
    // inherit the Go port.
    let zen = model_provider_spec("opencode-zen").expect("opencode-zen resolves");
    assert_eq!(
        zen.quota, None,
        "the Zen relay publishes no allowance endpoint"
    );
}

// ── Factory dispatch ────────────────────────────────────────────────────────

#[test]
fn build_provider_stamps_entry_id_on_openai_compat() {
    let channel = Channel {
        id: "default".to_string(),
        transport: Transport::OpenAiChatCompletions {
            base_url: "https://api.openai.com/v1/chat/completions".to_string(),
            dialect: Default::default(),
            user_agent: "agent".to_string(),
            headers: Vec::new(),
        },
        credentials: nuo_protocol::static_credential("k"),
        model: "gpt-4o".to_string(),
        remote: None,
        user_overrides: None,
        tunings: Default::default(),
        prompt_cache_preference: nuo_protocol::PromptCachePreference::default(),
        retry_profile: nuo_protocol::RetryProfile::Standard,
        prompt_cache: nuo_protocol::PromptCacheCapabilities::unsupported(),
    };
    let provider = build_provider_for_channel(&channel, "openai", None);
    assert_eq!(provider.provider_id(), "openai");
    assert_eq!(provider.model(), "gpt-4o");
}

#[test]
fn openai_channel_without_override_defaults_effort_on_the_wire() {
    let channel = Channel {
        id: "default".to_string(),
        transport: Transport::OpenAiChatCompletions {
            base_url: "https://open.bigmodel.cn/api/coding/paas/v4/chat/completions".to_string(),
            dialect: Default::default(),
            user_agent: "agent".to_string(),
            headers: Vec::new(),
        },
        credentials: nuo_protocol::static_credential("k"),
        model: "glm-5.3".to_string(),
        remote: None,
        user_overrides: None,
        tunings: Default::default(),
        prompt_cache_preference: nuo_protocol::PromptCachePreference::default(),
        retry_profile: nuo_protocol::RetryProfile::Standard,
        prompt_cache: nuo_protocol::PromptCacheCapabilities::unsupported(),
    };
    let provider = build_provider_for_channel(&channel, "glm-cn", None);
    assert_eq!(provider.effort(), Some(nuo_protocol::Effort::High));

    // A user choice is a tuning on the channel, so overriding it must take
    // effect without touching the transport at all (ADR-0125).
    let mut pinned = channel;
    pinned.tunings.set_effort(Some(nuo_protocol::Effort::Low));
    let provider = build_provider_for_channel(&pinned, "glm-cn", None);
    assert_eq!(provider.effort(), Some(nuo_protocol::Effort::Low));
}

#[test]
fn ladderless_model_keeps_absent_effort_on_the_wire() {
    let channel = Channel {
        id: "default".to_string(),
        transport: Transport::OpenAiChatCompletions {
            base_url: "https://api.openai.com/v1/chat/completions".to_string(),
            dialect: Default::default(),
            user_agent: "agent".to_string(),
            headers: Vec::new(),
        },
        credentials: nuo_protocol::static_credential("k"),
        model: "gpt-4o".to_string(),
        remote: None,
        user_overrides: None,
        tunings: Default::default(),
        prompt_cache_preference: nuo_protocol::PromptCachePreference::default(),
        retry_profile: nuo_protocol::RetryProfile::Standard,
        prompt_cache: nuo_protocol::PromptCacheCapabilities::unsupported(),
    };
    let provider = build_provider_for_channel(&channel, "openai", None);
    assert_eq!(provider.effort(), None);
}

#[test]
fn build_provider_dispatches_anthropic_transport() {
    let channel = Channel {
        id: "qwen3.6-plus".to_string(),
        transport: Transport::AnthropicMessages {
            base_url: "https://opencode.ai/inference/anthropic/v1/messages".to_string(),
            dialect: Default::default(),
            user_agent: "agent".to_string(),
            headers: Vec::new(),
        },
        credentials: nuo_protocol::static_credential("go-key"),
        model: "qwen3.6-plus".to_string(),
        remote: None,
        user_overrides: None,
        tunings: Default::default(),
        prompt_cache_preference: nuo_protocol::PromptCachePreference::default(),
        retry_profile: nuo_protocol::RetryProfile::Standard,
        prompt_cache: nuo_protocol::PromptCacheCapabilities::unsupported(),
    };
    let provider = build_provider_for_channel(&channel, "opencode-go", None);
    assert_eq!(provider.provider_id(), "opencode-go");
    assert_eq!(provider.model(), "qwen3.6-plus");
}

#[test]
fn build_provider_dispatches_google_interactions_transport() {
    let channel = Channel {
        id: "gemini-3.8-flash".to_string(),
        transport: Transport::GoogleInteractions {
            base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            dialect: Default::default(),
            user_agent: nuo_provider::NUO_USER_AGENT.to_string(),
            headers: Vec::new(),
        },
        credentials: nuo_protocol::static_credential("goog-key"),
        model: "gemini-3.8-flash".to_string(),
        remote: None,
        user_overrides: None,
        tunings: Default::default(),
        prompt_cache_preference: nuo_protocol::PromptCachePreference::default(),
        retry_profile: nuo_protocol::RetryProfile::Standard,
        prompt_cache: nuo_protocol::PromptCacheCapabilities::unsupported(),
    };
    let provider = build_provider_for_channel(&channel, "google", None);
    assert_eq!(provider.provider_id(), "google");
    assert_eq!(provider.model(), "gemini-3.8-flash");
    assert_eq!(
        provider.wire_protocol(),
        Some(nuo_inference_wire::WireProtocol::GoogleInteractions)
    );
}

#[test]
fn builtin_provider_models_resolve_with_expected_wire_formats() {
    use nuo_inference_wire::WireProtocol;
    let cases: &[(&str, &[&str], WireProtocol)] = &[
        (
            "anthropic",
            nuo_protocol::model_providers::ANTHROPIC_BUILTIN_MODELS,
            WireProtocol::AnthropicMessages,
        ),
        (
            "google",
            nuo_protocol::model_providers::GOOGLE_BUILTIN_MODELS,
            WireProtocol::GoogleGenerateContent,
        ),
        (
            "deepseek",
            nuo_protocol::model_providers::DEEPSEEK_BUILTIN_MODELS,
            WireProtocol::OpenAiResponses,
        ),
        (
            "openai",
            nuo_protocol::model_providers::OPENAI_BUILTIN_MODELS,
            WireProtocol::OpenAiChatCompletions,
        ),
        (
            "openrouter",
            nuo_protocol::model_providers::OPENROUTER_BUILTIN_MODELS,
            WireProtocol::OpenAiChatCompletions,
        ),
        (
            "xai",
            nuo_protocol::model_providers::XAI_BUILTIN_MODELS,
            WireProtocol::OpenAiChatCompletions,
        ),
        (
            "openai-subscription",
            nuo_protocol::model_providers::CHATGPT_BUILTIN_MODELS,
            WireProtocol::OpenAiResponses,
        ),
        (
            "github-copilot",
            nuo_protocol::model_providers::COPILOT_SEED_MODELS,
            WireProtocol::OpenAiChatCompletions,
        ),
        (
            "kimi-code",
            nuo_protocol::model_providers::KIMI_CODE_MODELS,
            WireProtocol::OpenAiChatCompletions,
        ),
        (
            "glm-cn",
            nuo_protocol::model_providers::GLM_CN_MODELS,
            WireProtocol::OpenAiChatCompletions,
        ),
        (
            "opencode-go",
            nuo_protocol::model_providers::OPENCODE_GO_MODELS,
            WireProtocol::OpenAiResponses,
        ),
        (
            "google-antigravity",
            nuo_protocol::model_providers::ANTIGRAVITY_OAUTH_MODELS,
            WireProtocol::GoogleGenerateContent,
        ),
    ];
    for (provider_id, ids, expected) in cases {
        let spec = model_provider_spec(provider_id).expect("provider resolves");
        for id in ids.iter() {
            let model = nuo_protocol::model::resolve(id);
            assert_eq!(model.id, *id, "model {id} must be registered");
            assert_eq!(
                spec.model_protocol(id),
                *expected,
                "{provider_id}/{id} wire format"
            );
        }
    }

    // OpenCode Zen is multi-protocol: Claude routes over Anthropic, others over ChatCompletions
    let zen_spec = model_provider_spec("opencode-zen").expect("opencode-zen resolves");
    for id in nuo_protocol::model_providers::OPENCODE_ZEN_MODELS {
        let model = nuo_protocol::model::resolve(id);
        assert_eq!(model.id, *id, "model {id} must be registered");
        let expected = if *id == "claude-sonnet-4-6" {
            WireProtocol::AnthropicMessages
        } else {
            WireProtocol::OpenAiChatCompletions
        };
        assert_eq!(
            zen_spec.model_protocol(id),
            expected,
            "opencode-zen/{id} wire format"
        );
    }
}

// ── OAuth provider registration (`[INV-PROV-07]`, ADR-0027) ─────────────────

#[test]
fn init_registers_every_vendor_oauth_surface() {
    // The auth engine (`nuo_provider::auth`) links no vendor; the composition root must
    // register every surface exactly once so `oauth_provider(id)` resolves.
    init();
    for id in [
        "chatgpt",
        "chatgpt-plan",
        "openai-subscription",
        "google-antigravity",
        "antigravity",
        "antigravity-cli",
        "xai",
        "copilot",
        "github-copilot",
        "qoder",
        "qoder-cn",
        // `opencode`/`opencode-go` retired as OAuth surfaces
        // (060956d removed OpenCode OAuth): they key-auth via
        // the generic key lane, so the composition root no longer registers
        // them here.
    ] {
        assert!(
            nuo_provider::auth::oauth_provider(id).is_some(),
            "OAuth surface `{id}` must be registered by init()"
        );
    }
    assert_eq!(
        nuo_provider::auth::oauth_config("chatgpt-plan")
            .expect("chatgpt-plan alias resolves")
            .provider_id,
        "chatgpt"
    );
}

/// ADR-0081 [INV-CATALOGPIPE-02]: a rendered label never carries routing syntax.
///
/// A per-surface test cannot see a surface that simply declared the wrong
/// `DisplayPolicy`, because the defect is a *disagreement between two
/// declarations*. This invariant reads both: it sweeps every registered spec and
/// fails if any seed renders a label still carrying a `/` namespace or a `:`
/// service tier — the check that keeps an ids-only relay from shipping raw wire
/// ids to users.
#[test]
fn every_registered_surface_renders_its_seeds_without_routing_syntax() {
    for spec in MODEL_PROVIDER_SPECS {
        for id in spec.models {
            let Some(label) = spec.resolve_display_label(None, id) else {
                // `None` is the declared fallback: the surfaces show the wire
                // id verbatim, which is only acceptable when it is clean.
                assert!(
                    !id.contains('/') && !id.contains(':'),
                    "{} renders bare wire id {id} on every surface",
                    spec.id
                );
                continue;
            };
            assert!(
                !label.contains('/') && !label.contains(':'),
                "{} rendered {label:?} for {id}: routing syntax is not a name",
                spec.id
            );
        }
    }
}

/// Response statefulness survives the last hop: a surface that declares no
/// storage is built into a provider that replays in full and never anchors a
/// turn on `previous_response_id` (ADR-0114).
///
/// CommandCode's `/provider/v1` accepts `store: true` and answers with a
/// response id, so "the endpoint took `store`" is not evidence of storage. A
/// delta-only follow-up turn then arrived upstream as a lone `tool` message and
/// was rejected with `400 Messages with role 'tool' must be a response to a
/// preceding message with 'tool_calls'`.
#[test]
fn unstated_responses_storage_replays_the_full_context() {
    let channel = |state: nuo_protocol::ResponsesState,
                   dialect: nuo_protocol::OpenAiResponsesDialect| Channel {
        id: "default".into(),
        transport: Transport::OpenAiResponses {
            base_url: "https://relay.example.com/v1/responses".into(),
            dialect,
            state,
            user_agent: "ua".into(),
            headers: Vec::new(),
        },
        credentials: nuo_protocol::static_credential("k"),
        model: "deepseek/deepseek-v4.1-flash".into(),
        remote: None,
        user_overrides: None,
        tunings: Default::default(),
        prompt_cache: nuo_protocol::PromptCacheCapabilities::unsupported(),
        prompt_cache_preference: nuo_protocol::PromptCachePreference::default(),
        retry_profile: nuo_protocol::RetryProfile::Standard,
    };

    let stateless = build_provider_for_channel(
        &channel(
            nuo_protocol::ResponsesState::Stateless,
            nuo_protocol::OpenAiResponsesDialect::Standard,
        ),
        "commandcode-goat",
        None,
    );
    assert_eq!(
        stateless.continuation_mode(),
        nuo_protocol::ContinuationMode::OpaqueReplay,
        "an OpenAI-shaped surface that declares no storage must not take a remote cursor"
    );

    let stored = build_provider_for_channel(
        &channel(
            nuo_protocol::ResponsesState::Stored,
            nuo_protocol::OpenAiResponsesDialect::Standard,
        ),
        "openai",
        None,
    );
    assert_eq!(
        stored.continuation_mode(),
        nuo_protocol::ContinuationMode::RemoteStored,
        "a surface that declares storage may anchor turns on a response id"
    );

    let dialect_without_store = build_provider_for_channel(
        &channel(
            nuo_protocol::ResponsesState::Stored,
            nuo_protocol::OpenAiResponsesDialect::DeepSeek,
        ),
        "deepseek",
        None,
    );
    assert_eq!(
        dialect_without_store.continuation_mode(),
        nuo_protocol::ContinuationMode::OpaqueReplay,
        "a dialect whose schema has no `store` keeps replay even when the surface declares storage"
    );
}
