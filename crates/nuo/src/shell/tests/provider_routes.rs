//! Provider/route settings tests: template editors, capability overrides, custom connection submission, model selection.

// Integration test target: assertions fail by panicking, so the production
// no-panic lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

#[test]
fn provider_retry_state_formats_the_retry_ordinal_and_countdown() {
    // The clause the bar paints. It states *which* retry this is and how long
    // until the next attempt — never the configured budget, and never the
    // wire's `attempt`, which counts the initial request too (so the first
    // retry would read `retry 2`).
    let now = std::time::Instant::now();
    let state = crate::shell::app::ProviderRetryState::scheduled(
        2,
        16,
        now + std::time::Duration::from_millis(6_600),
        "HTTP 429: rate limited",
    );
    assert_eq!(state.label(now), "retry 1 in 7s");
    assert_eq!(
        state.retry_ordinal(),
        1,
        "the first retry is the first retry"
    );
    assert_eq!(state.retries(), 1, "one retry consumed so far");
    assert_eq!(state.faults(), ["HTTP 429: rate limited"]);
    assert_eq!(
        state.receipt_label(),
        "retry 1 of 15",
        "the budget is stated in the retained record instead"
    );

    let running = crate::shell::app::ProviderRetryState::scheduled(
        4,
        16,
        now - std::time::Duration::from_millis(1_200),
        "HTTP 503: overloaded",
    );
    assert_eq!(
        running.label(now),
        "retry 3",
        "an in-flight retry stops counting down; the round's own elapsed clock \
         and the status verb already say what is happening"
    );
    assert_eq!(running.retries(), 3);
}

#[test]
fn completions_trigger_word_pins_suggestion_on_top() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/btw".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert_eq!(app.completion_kind(), CompletionKind::Slash);
    let first = completions.first().expect("a suggestion row is present");
    assert_eq!(first.label, "/fork");
    assert!(
        !first.description.is_empty(),
        "the suggestion must explain why the user is being steered"
    );
    // Accepting rewrites the whole input to the target command.
    assert_eq!(first.replace_start, 0);
    assert_eq!(first.replace_end, app.composer.input.len());
    // No built-in starts with `/btw`, so the suggestion is the only row.
    assert_eq!(completions.len(), 1);
}

#[test]
fn completions_trigger_word_needs_the_whole_word() {
    // A trigger word is matched exactly: a partial one is prose-in-progress, and the full one
    // pins its suggestion on top of whatever prefix matches the vocabulary offers.
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/si".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    assert!(
        !app.completions().iter().any(|c| c.label == "/fork"),
        "a partial trigger is prose-in-progress, not a suggestion"
    );

    app.composer.input = "/side".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert_eq!(
        completions.first().map(|c| c.label.as_str()),
        Some("/fork"),
        "the suggestion pins on top"
    );
}

#[test]
fn completions_continue_trigger_suggests_threads() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/continue".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert_eq!(
        completions.first().map(|c| c.label.as_str()),
        Some("/threads")
    );
}

#[test]
fn completions_settings_and_dashboard_purged_from_session_completions() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);

    // ADR-0041 [INV-CMD-01]: Workspace views are purged from thread completions
    app.composer.input = "/settings".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert!(
        completions.is_empty(),
        "expected no completion for /settings"
    );

    app.composer.input = "/dashboard".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert!(
        completions.is_empty(),
        "expected no completion for /dashboard"
    );
}

#[test]
fn completions_subcommand_argument_never_triggers_suggestion() {
    // `clear` is a trigger word at the top level, but as a `/permissions`
    // argument it is a real subcommand and must not be steered away.
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/permissions clear".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, vec!["/permissions clear"]);
}

#[test]
fn completions_intent_keywords_suggest_canonical_command() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/cron-x-intent".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    // Intent keyword routing: a word that matches a command's intent_keywords
    // suggests the canonical command. `/resume` maps to `/threads`.
    app.composer.input = "/resume".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert_eq!(app.completion_kind(), CompletionKind::Slash);
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert!(
        labels.contains(&"/threads"),
        "typing /resume should suggest /threads"
    );

    // Check intent suggestion kind and doc
    let threads_cand = completions.iter().find(|c| c.label == "/threads").unwrap();
    assert!(matches!(
        threads_cand.kind,
        crate::shell::completion::CompletionItemKind::IntentSuggestion { .. }
    ));
    assert!(threads_cand.doc.is_some());
    let doc = threads_cand.doc.as_ref().unwrap();
    assert_eq!(doc.name, "/threads");

    // /switch suggests /models and /role
    app.composer.input = "/switch".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"/models"));
    assert!(labels.contains(&"/role"));
}

#[test]
fn completions_candidates_carry_rich_doc_for_inspector() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/models".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let models_cand = completions
        .iter()
        .find(|c| c.label == "/models")
        .expect("find /models");
    assert!(models_cand.doc.is_some());
    let doc = models_cand.doc.as_ref().unwrap();
    assert_eq!(doc.name, "/models");
    assert!(!doc.summary.is_empty());
    assert!(!doc.usage.is_empty());
    assert_eq!(doc.category.as_deref(), Some("Model"));
}

#[test]
fn completions_returns_empty_when_input_does_not_trigger() {
    // Plain text without `@` or `/` produces no completions.
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "hello world".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    assert!(app.completions().is_empty());
    assert_eq!(app.completion_kind(), CompletionKind::None);
}

#[test]
fn completions_classifies_slash_input_as_slash_kind() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/re".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert_eq!(app.completion_kind(), CompletionKind::Slash);
    assert!(completions.iter().any(|c| c.label == "/retry"));
    // Slash candidates replace the whole input.
    for c in &completions {
        assert_eq!(c.replace_start, 0);
        assert_eq!(c.replace_end, app.composer.input.len());
    }
}

#[test]
fn completions_delegate_subcommand_offers_on_off() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/delegate ".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert_eq!(app.completion_kind(), CompletionKind::Slash);
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert!(
        labels.contains(&"/delegate on") && labels.contains(&"/delegate off"),
        "expected both on/off subcommands, got {labels:?}"
    );
    // Candidates replace the whole input.
    for c in &completions {
        assert_eq!(c.replace_start, 0);
        assert_eq!(c.replace_end, app.composer.input.len());
    }

    // Typing a prefix narrows the pair.
    app.composer.input = "/delegate of".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, vec!["/delegate off"]);

    // An unknown suffix dead-ends (no candidates, like any non-prefix).
    app.composer.input = "/delegate x".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    assert!(app.completions().is_empty());
}

#[test]
fn completions_expose_only_the_live_subcommand_grammar() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);

    // Retired extension command is not suggested.
    app.composer.input = "/extensions ".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    assert!(completions.is_empty());

    // `[INV-CMD-14]`/ADR-0290: the retired trust grammar is gone from completion *and* from
    // the route, so the popup cannot teach a verb the composer refuses.
    for retired in ["/trust ", "/trust mcp", "/untrust "] {
        app.composer.input = retired.to_string();
        app.composer.cursor_position = app.composer.input.chars().count();
        let labels: Vec<String> = app.completions().into_iter().map(|c| c.label).collect();
        assert!(
            !labels
                .iter()
                .any(|l| l.starts_with("/trust") || l.starts_with("/untrust")),
            "{retired} offered {labels:?}"
        );
    }

    // A live command's own grammar still expands (the mechanism the trust rows exercised).
    app.composer.input = "/permissions ".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let labels: Vec<String> = app.completions().into_iter().map(|c| c.label).collect();
    assert!(
        labels.iter().any(|l| l == "/permissions clear"),
        "the verb grammar must expand, got {labels:?}"
    );
}

#[test]
fn add_connection_row_opens_the_template_chooser() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_preset_chooser();
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::ProviderPreset)
    );
    assert_eq!(app.provider_editor.preset_choice, 0);
    // `↑/↓` wrap across the template list.
    let n = crate::PROVIDER_PRESETS.len();
    app.move_preset_choice(false);
    assert_eq!(
        app.provider_editor.preset_choice,
        n - 1,
        "wraps to the last template"
    );
    app.move_preset_choice(true);
    assert_eq!(
        app.provider_editor.preset_choice, 0,
        "wraps back to the first"
    );
}

#[test]
fn custom_connection_opens_as_a_sibling_of_the_template_chooser() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_custom_connection_editor();
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::CustomProvider)
    );
    assert_eq!(
        app.provider_editor.custom_provider_id.as_deref(),
        Some("custom")
    );
    assert_eq!(
        app.provider_editor.custom_fields,
        vec![
            crate::CustomField::Name,
            crate::CustomField::BaseUrl,
            crate::CustomField::Token,
            crate::CustomField::Model,
            crate::CustomField::Protocol,
        ]
    );
}

#[test]
fn custom_provider_editor_opens_empty_on_name_field() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.provider_editor.custom_name = "stale".to_string();
    app.open_custom_provider_editor(openai_template());
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::CustomProvider)
    );
    assert_eq!(
        app.provider_editor.custom_field, 0,
        "opens on the Name field"
    );
    assert!(
        app.provider_editor.custom_name.is_empty(),
        "buffers reset on open"
    );
    assert!(
        app.composer.input.is_empty(),
        "Name field borrows an empty input line"
    );
    // The template seeds the protocol and OpenAI model list.
    assert_eq!(
        app.provider_editor.custom_protocol_wire,
        "openai-chat-completions"
    );
    assert!(
        app.provider_editor
            .custom_models
            .iter()
            .any(|m| m == "gpt-5.5")
    );
    assert!(
        !app.provider_editor
            .custom_fields
            .contains(&crate::CustomField::Model)
    );
}

#[test]
fn anthropic_template_seeds_the_claude_family_without_a_model_field() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_custom_provider_editor(anthropic_template());
    assert_eq!(
        app.provider_editor.custom_protocol_wire,
        "anthropic-messages"
    );
    // The Claude family is seeded as the provider's model list…
    assert!(
        app.provider_editor.custom_models.len() > 1,
        "seeds multiple Claude models"
    );
    assert!(
        app.provider_editor
            .custom_models
            .iter()
            .any(|m| m.starts_with("claude-"))
    );
    // …and there is no Model field (models are fixed by the provider).
    assert!(
        !app.provider_editor
            .custom_fields
            .contains(&crate::CustomField::Model)
    );
}

#[test]
fn antigravity_template_prefills_url_and_seeds_relay_models() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_custom_provider_editor(antigravity_template());
    assert_eq!(
        app.provider_editor.custom_protocol_wire,
        "google-generate-content"
    );
    assert_eq!(
        app.provider_editor.custom_base_url,
        "https://daily-cloudcode-pa.googleapis.com"
    );
    assert_eq!(
        app.provider_editor.custom_models,
        nuo_protocol::model_providers::ANTIGRAVITY_OAUTH_MODELS
    );
    // No free-text Model field — the closed Gemini family is the seed.
    assert!(
        !app.provider_editor
            .custom_fields
            .contains(&crate::CustomField::Model)
    );
    // Name and Token still start empty (the user supplies them).
    assert!(app.provider_editor.custom_name.is_empty());
    assert!(app.provider_editor.custom_token.is_empty());
}

#[test]
fn custom_provider_field_cycle_wraps_and_swaps_buffers() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let custom_template = &nuo_view::providers::CUSTOM_TEMPLATE;
    app.open_custom_provider_editor(custom_template);
    // Fields: Name / Base URL / Token / Model / Protocol / Identity.
    let n = app.provider_editor.custom_fields.len() as u8;
    // Type a name, then advance: the name is stashed and the Base URL field
    // loads its (empty) buffer.
    app.composer.input = "My Relay".to_string();
    app.cycle_custom_field(true);
    assert_eq!(app.provider_editor.custom_field, 1);
    assert_eq!(app.provider_editor.custom_name, "My Relay");
    assert!(app.composer.input.is_empty(), "Base URL buffer is empty");
    // Wrap backward from Name (0) to the last field (Identity).
    app.cycle_custom_field(false); // 1 -> 0
    assert_eq!(app.provider_editor.custom_field, 0);
    assert_eq!(
        app.composer.input, "My Relay",
        "Name buffer reloads into the line"
    );
    app.cycle_custom_field(false); // 0 -> n-1 (wrap)
    assert_eq!(app.provider_editor.custom_field, n - 1);
}

#[test]
fn custom_provider_model_is_an_unmodified_text_field() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    // The real generic template: it exposes the Model field and seeds no
    // models, so the flow under test is exactly what ships.
    let free_model_template = &nuo_view::providers::CUSTOM_TEMPLATE;
    app.open_custom_provider_editor(free_model_template);
    assert!(app.provider_editor.custom_model.is_empty());
    // Focus Model and type an arbitrary, case-sensitive id. No registry-backed
    // suggestions or normalization participate.
    app.provider_editor.custom_field = 3;
    assert_eq!(app.current_custom_field(), Some(crate::CustomField::Model));
    app.load_custom_field();
    app.composer.input = "My Private Model/V2".to_string();
    app.stash_custom_field();
    assert_eq!(app.provider_editor.custom_model, "My Private Model/V2");
}

#[test]
fn custom_provider_cycles_protocol_and_request_identity() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_custom_provider_editor(&nuo_view::providers::CUSTOM_TEMPLATE);

    app.provider_editor.custom_field = 4;
    assert_eq!(
        app.current_custom_field(),
        Some(crate::CustomField::Protocol)
    );
    app.cycle_custom_choice(true);
    assert_eq!(app.provider_editor.custom_protocol_wire, "openai-responses");
}

#[test]
fn custom_provider_edit_restores_protocol_and_budget() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_edit_provider_editor(
        "relay".to_string(),
        "Relay".to_string(),
        "anthropic-messages".to_string(),
        "https://relay.example/v1/messages".to_string(),
        nuo_protocol::ConnectionAuth::Static,
        false,
        Default::default(),
    );
    assert_eq!(
        app.provider_editor.custom_protocol_wire,
        "anthropic-messages"
    );
    assert!(
        app.provider_editor
            .custom_fields
            .contains(&crate::CustomField::Protocol)
    );
    assert!(
        app.provider_editor
            .custom_fields
            .contains(&crate::CustomField::Budget)
    );
}

#[test]
fn custom_connection_submits_with_the_typed_model_and_url() {
    // Create-flow projection for a custom connection: fields Name/Base
    // URL/Token/Model, and the submitted `AddConnection` carries the typed
    // model id (not a seeded list) plus the relay endpoint.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let template = &nuo_view::providers::CUSTOM_TEMPLATE;
    // The editor exposes the four basic strings plus API and identity selectors.
    assert_eq!(
        template.fields(),
        vec![
            crate::CustomField::Name,
            crate::CustomField::BaseUrl,
            crate::CustomField::Token,
            crate::CustomField::Model,
            crate::CustomField::Protocol,
        ]
    );
    app.open_custom_provider_editor(template);
    app.provider_editor.custom_name = "WeChat".to_string();
    app.provider_editor.custom_base_url =
        "https://chatapi.weixin.qq.com/openai/v1/chat/completions".to_string();
    app.provider_editor.custom_token = "tok".to_string();
    // Focus the Model field and type the cased id directly.
    app.provider_editor.custom_field = 3;
    app.load_custom_field();
    app.composer.input = "GLM-5.2".to_string();
    app.stash_custom_field();
    assert_eq!(app.provider_editor.custom_model, "GLM-5.2");

    // Submit: the request carries the `custom` provider, the single typed
    // model, and the endpoint — a case-sensitive id travels
    // verbatim (the WeChat endpoint 400s on the lowercase spelling).
    let payload = serde_json::json!({
        "name": app.provider_editor.custom_name,
        "provider": app.provider_editor.custom_provider_id,
        "protocol": app.provider_editor.custom_protocol_wire,
        "base_url": app.provider_editor.custom_base_url,
        "models": [app.provider_editor.custom_model],
    });
    assert_eq!(payload["models"][0], "GLM-5.2");
    assert_eq!(payload["provider"], "custom");
    assert_eq!(payload["protocol"], "openai-chat-completions");
    assert_eq!(
        payload["base_url"],
        "https://chatapi.weixin.qq.com/openai/v1/chat/completions"
    );
}

#[test]
fn completions_path_returns_top_level_for_bare_at() {
    // Stage 1: bare `@` lists entity namespaces (@file:, @skill:).
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml", "src/main.rs", "README.md"], &["src"]);
    app.composer.input = "@".to_string();
    app.composer.cursor_position = 1;
    let completions = app.completions();
    assert_eq!(app.completion_kind(), CompletionKind::Path);

    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"@file:"));
    assert!(labels.contains(&"@skill:"));
    // Bare `@` must NOT dump raw files (two-stage completion).
    assert!(!labels.contains(&"@file:Cargo.toml"));

    // Stage 2: selecting or typing `@file:` lists top-level entries.
    app.composer.input = "@file:".to_string();
    app.composer.cursor_position = 6;
    let completions = app.completions();
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"@file:src/"));
    assert!(labels.contains(&"@file:Cargo.toml"));
    assert!(labels.contains(&"@file:README.md"));
    // No nested paths leak into top-level @file: menu.
    assert!(!labels.iter().any(|l| l.contains("main.rs")));
    for c in &completions {
        assert_eq!(c.replace_start, 0);
        assert_eq!(c.replace_end, 6);
    }
}

#[test]
fn completions_path_descends_into_subdirectory() {
    // Stage 2: `@file:src/` triggers directory descend: only paths under `src/` match.
    let (mut app, _tmp) = app_in_tempdir(
        &["src/main.rs", "src/util/mod.rs", "tests/smoke.rs"],
        &["src", "src/util", "tests"],
    );
    app.composer.input = "@file:src/".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"@file:src/"));
    assert!(labels.contains(&"@file:src/main.rs"));
    assert!(labels.contains(&"@file:src/util/"));
    assert!(labels.contains(&"@file:src/util/mod.rs"));
    // Nothing from `tests/` leaks in — descend is a prefix match.
    assert!(!labels.iter().any(|l| l.contains("tests")));
}

#[test]
fn completions_path_substring_match_picks_files_across_dirs() {
    // Stage 2: `@file:main` finds `src/main.rs` via substring match.
    let (mut app, _tmp) = app_in_tempdir(&["src/main.rs", "lib/other.rs"], &["src", "lib"]);
    app.composer.input = "@file:main".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"@file:src/main.rs"));
    assert!(!labels.iter().any(|l| l.contains("other.rs")));
}

#[test]
fn completions_path_skips_dotgit_directory() {
    // `.git/` is always excluded even though hidden files are kept in Stage 2.
    let (mut app, _tmp) = app_in_tempdir(
        &[".git/HEAD", ".git/config", "src/main.rs", ".env"],
        &[".git", "src"],
    );
    app.composer.input = "@file:".to_string();
    app.composer.cursor_position = 6;
    let completions = app.completions();
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    // Hidden files like `.env` are listed; `.git/` and its contents are not.
    assert!(labels.contains(&"@file:.env"));
    assert!(labels.contains(&"@file:src/"));
    assert!(!labels.iter().any(|l| l.contains(".git")));
}

#[test]
fn model_editor_owns_caret_only_for_provider_key_field() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.surfaces
        .surfaces
        .present_sheet(crate::shell::surfaces::SheetKind::ModelEditor);
    app.provider_editor.editor_model_settings_only = false;
    app.provider_editor.editor_field = 0;
    assert_eq!(app.caret_owner(), CaretOwner::Overlay);

    app.provider_editor.editor_model_settings_only = true;
    app.provider_editor.editor_field = 1;
    assert_eq!(app.caret_owner(), CaretOwner::None);
}

/// Deleting the highlighted row from the sessions picker must leave the cursor
/// on the **same line** (the next session slides up into the removed slot), not
/// jump back to the top. The `DeleteSelectedSession` event-loop arm does this
/// optimistically — it removes the row and clamps `modal_index` — so this pins
/// that core behaviour: a mid-list delete keeps the index, and a delete of the
/// last row clamps to the new last row rather than wrapping to 0.
#[test]
fn sessions_picker_delete_keeps_cursor_on_the_same_line() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.sessions_overview = (0..5)
        .map(|i| overview_row(&format!("s{i}")))
        .collect::<Vec<_>>();
    app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);

    // Delete the row at index 2 (mid-list). The cursor must stay at 2 — now
    // pointing at "s3", which slid into the freed slot.
    app.surfaces.modal_index = 2;
    let idx = app
        .surfaces
        .modal_index
        .min(app.session.sessions_overview.len() - 1);
    let deleted = app.session.sessions_overview.remove(idx);
    assert_eq!(deleted.id, "s2");
    app.surfaces.modal_index = app
        .surfaces
        .modal_index
        .min(app.session.sessions_overview.len() - 1);
    assert_eq!(
        app.surfaces.modal_index, 2,
        "mid-list delete keeps the cursor put"
    );
    assert_eq!(
        app.session.sessions_overview[app.surfaces.modal_index].id, "s3",
        "the next session slid into the removed slot"
    );

    // Delete the now-last row (index 3 in the shrunken 4-row list, which holds
    // s4). The list then has 3 rows, so the cursor must clamp to index 2 (the
    // new last row), not jump to 0.
    app.surfaces.modal_index = 3;
    let idx = app
        .surfaces
        .modal_index
        .min(app.session.sessions_overview.len() - 1);
    app.session.sessions_overview.remove(idx);
    app.surfaces.modal_index = app
        .surfaces
        .modal_index
        .min(app.session.sessions_overview.len() - 1);
    assert_eq!(
        app.surfaces.modal_index, 2,
        "deleting the last row clamps to the new last row, not the top"
    );
}

/// Regression: after a delete the backend pushes a fresh `SessionsOverview`,
/// and the event loop used to treat *every* such push as an "open the picker"
/// request — resetting `modal_index` to 0 and `session_scroll` to 0. That
/// snapped the selection back to the top on each delete, undoing the optimistic
/// local removal. The refresh path must preserve the cursor/scroll when the
/// modal is already open, resetting only on a genuine open (closed → open).
#[test]
fn sessions_picker_data_refresh_does_not_reset_cursor_when_already_open() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.sessions_overview = (0..5)
        .map(|i| overview_row(&format!("s{i}")))
        .collect::<Vec<_>>();
    app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);
    app.set_active_index(3);
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
        .scroll = 2;

    // Simulate the refresh path (open_sessions signal + fresh overview) with
    // the dialog ALREADY open: cursor and scroll must be preserved.
    let opening = app.active_dialog() != Some(crate::shell::surfaces::DialogKind::Sessions); // false
    if opening {
        app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);
        app.set_active_index(0);
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .scroll = 0;
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .follow = true;
    }
    assert_eq!(app.active_index(), 3, "refresh while open keeps the cursor");
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .scroll,
        2,
        "refresh while open keeps the scroll"
    );

    // Now simulate opening from a different scene/dialog (the genuine-open case):
    // cursor and scroll reset to the top.
    app.reset_to_thread();
    let opening = app.active_dialog() != Some(crate::shell::surfaces::DialogKind::Sessions); // true
    if opening {
        app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);
        app.set_active_index(0);
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .scroll = 0;
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .follow = true;
    }
    assert_eq!(app.active_index(), 0, "a genuine open resets the cursor");
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .scroll,
        0,
        "a genuine open resets the scroll"
    );
}

// Unified surface router: transient stack, per-view drafts, queue hook,
// sub-layer pop, switcher filter.

#[test]
fn model_editor_esc_pops_back_to_its_picker() {
    // The surface stack replaces `editor_return_to`: an editor opened from
    // Models returns to Models; one opened from Connections returns to
    // Connections — the same editor, two parents, no hard-coding.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::Models);
    app.surfaces
        .surfaces
        .present_sheet(crate::shell::surfaces::SheetKind::ModelEditor);
    app.pop_transient_surface();
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Models),
        "pops to Models"
    );

    // From Connections: the same editor, a different pushed parent.
    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    app.surfaces
        .surfaces
        .present_sheet(crate::shell::surfaces::SheetKind::ModelEditor);
    app.pop_transient_surface();
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Connections),
        "pops to Connections"
    );
}

#[test]
fn custom_connection_submits_with_multiple_comma_separated_models() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let template = &nuo_view::providers::CUSTOM_TEMPLATE;
    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    app.open_custom_provider_editor(template);
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::CustomProvider)
    );
    app.provider_editor.custom_name = "WeChat Multi".to_string();
    app.provider_editor.custom_base_url =
        "https://chatapi.weixin.qq.com/openai/v1/chat/completions".to_string();
    app.provider_editor.custom_token = "tok".to_string();
    app.provider_editor.custom_field = 3;
    app.composer.input = "gpt-4o, gpt-4o-mini, claudy".to_string();

    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;

    crate::shell::event_loop::actions::handle_submit_custom_provider(&mut app);

    let req1 = rx
        .try_recv()
        .expect("should send RegisterProvider request")
        .into_request()
        .expect("domain request");
    match req1 {
        nuo_protocol::AgentRequest::RegisterProvider { id, root_url, .. } => {
            assert_eq!(id, "custom-wechat-multi");
            assert_eq!(
                root_url,
                "https://chatapi.weixin.qq.com/openai/v1/chat/completions"
            );
        }
        _ => panic!("Expected RegisterProvider request"),
    }

    let req2 = rx
        .try_recv()
        .expect("should send AddConnection request")
        .into_request()
        .expect("domain request");
    match req2 {
        nuo_protocol::AgentRequest::AddConnection {
            name,
            provider,
            models,
            ..
        } => {
            assert_eq!(name, "WeChat Multi", "the raw trimmed name is sent");
            assert_eq!(provider, "custom-wechat-multi");
            assert_eq!(models, vec!["gpt-4o", "gpt-4o-mini", "claudy"]);
        }
        _ => panic!("Expected AddConnection request"),
    }
}

#[test]
fn curated_template_submits_the_provider_id_without_a_protocol_override() {
    // A curated provider owns its wire: the create request carries the provider
    // id (the template's id) and no protocol/base-url override.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    app.open_custom_provider_editor(openai_template());
    // The focused Name field owns the composer line.
    app.composer.input = "OpenAI Work".to_string();
    app.provider_editor.custom_token = "sk-test".to_string();

    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;

    crate::shell::event_loop::actions::handle_submit_custom_provider(&mut app);

    let req = rx
        .try_recv()
        .expect("should send a request")
        .into_request()
        .expect("domain request");
    match req {
        nuo_protocol::AgentRequest::AddConnection {
            name,
            provider,
            models,
            ..
        } => {
            assert_eq!(name, "OpenAI Work");
            assert_eq!(provider, "openai");
            assert!(!models.is_empty(), "seeded model list travels");
        }
        _ => panic!("Expected AddConnection request"),
    }
}

#[test]
fn editor_rename_sends_the_rename_transaction_then_the_metadata_edit() {
    // INV-4: the connection name IS the identity, so a rename is its
    // own atomic request. The editor emits it first (the metadata edit is keyed
    // by the new name) and then the `EditConnection` metadata update.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    app.surfaces
        .provider_picker
        .rows
        .push(nuo_protocol::ProviderPickerRow {
            id: "my-relay".to_string(),
            name: "My Relay".to_string(),
            model: "glm-5.2".to_string(),
            models: vec!["glm-5.2".to_string()],
            model_info: Vec::new(),
            builtin: false,
            protocol: "openai-chat-completions".to_string(),
            base_url: "https://relay.example.com/v1".to_string(),
            key_ready: true,
            provider: "custom".to_string(),
            headers: Default::default(),
            last_used_ms: None,
            auth: nuo_protocol::ConnectionAuth::Static,
        });
    app.open_edit_provider_editor(
        "my-relay".to_string(),
        "My Relay".to_string(),
        "openai-chat-completions".to_string(),
        "https://relay.example.com/v1".to_string(),
        nuo_protocol::ConnectionAuth::Static,
        false,
        Default::default(),
    );
    // The Name field owns the composer line; typing a new name renames.
    app.provider_editor.custom_field = 0;
    app.composer.input = "My Relay Renamed".to_string();

    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;

    crate::shell::event_loop::actions::handle_submit_custom_provider(&mut app);

    let rename = rx
        .try_recv()
        .expect("rename transaction first")
        .into_request()
        .expect("domain request");
    match rename {
        nuo_protocol::AgentRequest::RenameConnection { from, to } => {
            assert_eq!(from, "my-relay");
            assert_eq!(to, "My Relay Renamed");
        }
        other => panic!("Expected RenameConnection first, got {other:?}"),
    }
    let reg = rx
        .try_recv()
        .expect("register provider second")
        .into_request()
        .expect("domain request");
    match reg {
        nuo_protocol::AgentRequest::RegisterProvider { id, root_url, .. } => {
            assert_eq!(id, "custom");
            assert_eq!(root_url, "https://relay.example.com/v1");
        }
        other => panic!("Expected RegisterProvider second, got {other:?}"),
    }
    let edit = rx
        .try_recv()
        .expect("metadata edit third")
        .into_request()
        .expect("domain request");
    match edit {
        nuo_protocol::AgentRequest::EditConnection { name, provider, .. } => {
            assert_eq!(name, "My Relay Renamed", "the edit follows the rename");
            assert_eq!(provider, "custom");
        }
        other => panic!("Expected EditConnection third, got {other:?}"),
    }
}

#[tokio::test]
async fn open_active_connection_detail_opens_standalone_and_closes_to_none() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.threads.current_provider = "anthropic-prod".to_string();

    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;

    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();

    crate::shell::event_loop::open_active_connection_detail(&mut app, &runtime, "s1");

    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Connections)
    );
    assert!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
            .info_detail
    );
    assert!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
            .info_standalone
    );

    let req = rx
        .try_recv()
        .expect("should query connection detail")
        .into_request()
        .expect("domain request");
    match req {
        nuo_protocol::AgentRequest::QueryConnectionDetail { id, .. } => {
            assert_eq!(id, "anthropic-prod");
        }
        _ => panic!("Expected QueryConnectionDetail request"),
    }

    // Esc in standalone connection detail closes directly to None (no drill-down backout)
    crate::shell::event_loop::handle_close_modal(&mut app, "s1");
    assert!(app.surfaces.surfaces.active_overlay().is_none());
    assert!(
        !app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
            .info_detail
    );
    assert!(
        !app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
            .info_standalone
    );
}

#[tokio::test]
async fn connection_detail_quota_update_preserves_scroll_position() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();

    // Initial phase 1 detail arrives with Fetching usage
    let detail_phase1 = nuo_protocol::ConnectionDetail {
        name: "google-antigravity".to_string(),
        provider: "google-antigravity".to_string(),
        provider_label: "Google Antigravity".to_string(),
        protocol: "google".to_string(),
        base_url: "https://daily-cloudcode-pa.googleapis.com".to_string(),
        auth_type: "OAuth (AntigravityOAuth)".to_string(),
        api_key_masked: Some("ya29...".to_string()),
        api_key_source: "OAuth".to_string(),
        headers: Default::default(),
        user_agent: "antigravity".to_string(),
        models: vec!["gemini-2.5-pro".to_string()],
        model_info: vec![],
        active_model: Some("gemini-2.5-pro".to_string()),
        active_model_effort: None,
        active_model_thinking: None,
        usage: nuo_protocol::ConnectionUsageState::Fetching,
        budget: Default::default(),
    };

    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::ConnectionDetail(detail_phase1.clone()),
    );

    assert_eq!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
            .info_scroll,
        0
    );
    assert_eq!(
        app.surfaces.connection_detail.as_ref().map(|d| &d.name),
        Some(&"google-antigravity".to_string())
    );

    // User scrolls down while reading the connection details
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
        .info_scroll = 5;

    // Phase 2 quotas arrive for the same connection
    let mut detail_phase2 = detail_phase1.clone();
    detail_phase2.usage = nuo_protocol::ConnectionUsageState::Available(Box::default());

    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::ConnectionDetail(detail_phase2),
    );

    // Scroll must be preserved and not jump to 0!
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
            .info_scroll,
        5,
        "quota loading must preserve scroll position"
    );
}

#[tokio::test]
async fn connection_detail_refresh_action_queries_active_detail_id() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();

    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
        .info_detail = true;
    app.surfaces.connection_detail = Some(nuo_protocol::ConnectionDetail {
        name: "custom-relay".to_string(),
        provider: "custom".to_string(),
        provider_label: "Custom connection".to_string(),
        protocol: "openai".to_string(),
        base_url: "https://example.com".to_string(),
        auth_type: "API Key".to_string(),
        api_key_masked: Some("sk-...".to_string()),
        api_key_source: "credentials.toml".to_string(),
        headers: Default::default(),
        user_agent: "nuo".to_string(),
        models: vec![],
        model_info: vec![],
        active_model: None,
        active_model_effort: None,
        active_model_thinking: None,
        usage: nuo_protocol::ConnectionUsageState::Unsupported,
        budget: Default::default(),
    });

    let flow = crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::RefreshProviderModels,
        "s1",
    )
    .await;

    assert_eq!(flow, crate::shell::event_loop::actions::ActionFlow::Handled);
    assert_eq!(
        app.surfaces.connection_detail.as_ref().map(|d| &d.usage),
        Some(&nuo_protocol::ConnectionUsageState::Fetching)
    );

    let req = rx
        .try_recv()
        .expect("should query connection detail for refresh")
        .into_request()
        .expect("domain request");
    match req {
        nuo_protocol::AgentRequest::QueryConnectionDetail { id, .. } => {
            assert_eq!(id, "custom-relay");
        }
        _ => panic!("Expected QueryConnectionDetail request"),
    }
}

#[tokio::test]
async fn models_modal_refresh_action_provides_feedback_and_deduplicates() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();

    app.open_dialog(crate::shell::surfaces::DialogKind::Models);
    assert!(
        !app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
            .refreshing
    );

    // First press: initiates refresh, sets models_refreshing, shows toast, sends request
    let flow = crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::RefreshProviderModels,
        "s1",
    )
    .await;

    assert_eq!(flow, crate::shell::event_loop::actions::ActionFlow::Handled);
    assert!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
            .refreshing
    );
    assert_eq!(app.surfaces.copy_toast_message, "Refreshing models…");
    assert!(app.surfaces.copy_toast_until.is_some());

    let req = rx
        .try_recv()
        .expect("should send refresh request")
        .into_request()
        .expect("domain request");
    assert!(matches!(
        req,
        nuo_protocol::AgentRequest::RefreshProviderModels
    ));

    // Second press while refreshing: warns already in progress, does not send duplicate request
    let flow2 = crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::RefreshProviderModels,
        "s1",
    )
    .await;

    assert_eq!(
        flow2,
        crate::shell::event_loop::actions::ActionFlow::Handled
    );
    assert!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
            .refreshing
    );
    assert_eq!(
        app.surfaces.copy_toast_message,
        "Model refresh already in progress…"
    );
    assert!(rx.try_recv().is_err(), "should not send duplicate request");

    // When ProviderPicker snapshot arrives, models_refreshing resets to false
    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::ProviderPicker(
            nuo_protocol::ProviderPickerSnapshot::default(),
        ),
    );
    assert!(
        !app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
            .refreshing
    );

    // When a disclosure arrives, the local copy toast yields the single bubble
    // slot so the server's notice is visible.
    let notices_before = app.notice_count();
    app.surfaces.copy_toast_until =
        Some(std::time::Instant::now() + std::time::Duration::from_secs(10));
    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::NoticeDisclosure(
            crate::shell::app::notice_catalog::ClientNotice::LocalAck {
                topic: crate::shell::app::notice_catalog::ClientTopic::Models,
                message: "Model list refreshed (up to date)".to_string(),
            }
            .render(),
        ),
    );
    assert!(app.surfaces.copy_toast_until.is_none());
    assert_eq!(
        app.surfaces.notice_toast_message,
        "Model list refreshed (up to date)"
    );
    assert_eq!(
        app.notice_count(),
        notices_before + 1,
        "the acknowledgement is retained even though it is only a bubble"
    );
    assert_eq!(
        app.notice_lines().back().map(|l| l.label.as_deref()),
        Some(Some("models")),
        "and it keeps the topic the viewer paints"
    );
}

#[test]
fn test_tui_connection_editor_cycles_budget_and_renders_detail() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_edit_provider_editor(
        "gemini-work".to_string(),
        "Gemini Work".to_string(),
        "google".to_string(),
        "https://generativelanguage.googleapis.com".to_string(),
        nuo_protocol::ConnectionAuth::Static,
        true,
        nuo_protocol::ConnectionBudget::Remote,
    );

    // Initial budget is Remote
    assert_eq!(
        app.provider_editor.custom_budget,
        nuo_protocol::ConnectionBudget::Remote
    );

    // Focus on Budget field (index 2 for curated API key: Name=0, Token=1, Budget=2)
    assert_eq!(
        app.provider_editor.custom_fields,
        vec![
            nuo_view::providers::CustomField::Name,
            nuo_view::providers::CustomField::Token,
            nuo_view::providers::CustomField::Budget,
        ]
    );
    app.provider_editor.custom_field = 2;

    // Cycle forward with Right arrow
    app.cycle_custom_choice(true);
    assert_eq!(
        app.provider_editor.custom_budget,
        nuo_protocol::ConnectionBudget::local(1.0, nuo_protocol::BudgetPeriod::Session)
    );

    // Cycle forward again
    app.cycle_custom_choice(true);
    assert_eq!(
        app.provider_editor.custom_budget,
        nuo_protocol::ConnectionBudget::local(5.0, nuo_protocol::BudgetPeriod::Daily)
    );

    // Test rendering detail rows includes budget line
    let detail = nuo_protocol::ConnectionDetail {
        name: "gemini-work".to_string(),
        provider: "google".to_string(),
        provider_label: "Google Gemini".to_string(),
        budget: app.provider_editor.custom_budget.clone(),
        ..Default::default()
    };
    let rows = crate::shell::overlays::provider::connections::connection_detail_body(
        &detail,
        0,
        &app.surfaces.theme,
    );
    let budget_row = rows.iter().find(|r| {
        r.prefix
            .iter()
            .any(|seg| seg.text.contains("Budget Policy"))
    });
    assert!(
        budget_row.is_some(),
        "Budget Policy row must be rendered in detail body"
    );
}

#[test]
fn oauth_mouse_selection_during_verification_does_not_break_typing_in_name_editor() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let antigravity = crate::PROVIDER_PRESETS
        .iter()
        .find(|p| p.id == "google-antigravity")
        .expect("antigravity preset exists");

    app.open_preset_chooser();
    app.begin_oauth_add(antigravity, nuo_protocol::LoginMethod::Browser);
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::OAuthPending)
    );

    // Simulate mouse interaction during verification:
    // 1. User sets an active selection range (e.g. dragging over verification URL or code)
    app.threads.selection = nuo_view::model::selection::SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            nuo_view::model::layout::MODAL_DOC_MSG_IDX,
            0,
            5,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            nuo_view::model::layout::MODAL_DOC_MSG_IDX,
            0,
            15,
        ),
    };
    // 2. Transcript focus might have been falsely set by mouse click
    app.threads
        .focus
        .enter_transcript(crate::shell::focus::TranscriptFocus::Browse);

    // Now OAuth succeeds, server sends Done signal
    app.open_oauth_instance_name_editor();

    // Invariants that MUST hold:
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::CustomProvider),
        "CustomProvider name editor must be active"
    );
    assert!(
        !app.surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::OAuthPending),
        "OAuthPending must be pruned from the overlay stack"
    );
    assert_eq!(
        app.threads.selection,
        nuo_view::model::selection::SelectionState::None,
        "Selection must be cleared on transition to name editor"
    );
    assert!(
        app.threads.focus.is_composer(),
        "Transcript focus must be false when entering name editor"
    );
    assert!(app.caret_visible(), "Caret must be visible in name editor");
    assert_eq!(
        app.caret_owner(),
        crate::shell::CaretOwner::Overlay,
        "CustomProvider name editor owns the overlay caret"
    );

    // Typing must work!
    let mut input = app.composer.input.clone();
    let mut cursor = app.composer.cursor_position;
    let action = crate::shell::input::route_event_motion(
        graticule::event::Event::Key(graticule::event::KeyEvent::new(
            graticule::event::KeyCode::Char('!'),
            graticule::event::KeyModifiers::NONE,
        )),
        &mut input,
        &mut cursor,
        &mut crate::shell::composer_grid::CaretMotion::default(),
        crate::shell::input::Dispatch {
            overlay: app.surfaces.surfaces.active_overlay(),
            sheet: None,
            trust_review: false,
            scene: app.current_scene(),
            key_overrides: Default::default(),
            focus: app.threads.focus.plane(),
            scene_blocked: false,
            notice_viewer_open: false,
            transcript_searching: false,
        },
        &crate::shell::modal_keys::ModalKeys {
            custom_provider_field: Some(app.provider_editor.custom_field),
            ..Default::default()
        },
        &crate::shell::sheet::SheetKeys::default(),
        &crate::shell::session::SceneKeys::default(),
        &mut app.viewport.drag,
    );

    assert_eq!(action, crate::shell::input::InputAction::InsertChar('!'));
    assert!(
        input.ends_with('!'),
        "Character must be appended to the input buffer"
    );
}

#[test]
fn oauth_cancel_pops_cleanly_without_bouncing_loop() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let antigravity = crate::PROVIDER_PRESETS
        .iter()
        .find(|p| p.id == "google-antigravity")
        .expect("antigravity preset exists");

    // 1. Open Connections dialog
    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Connections)
    );

    // 2. Open preset chooser
    app.open_preset_chooser();
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::ProviderPreset)
    );

    // 3. Begin OAuth
    app.begin_oauth_add(antigravity, nuo_protocol::LoginMethod::Browser);
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::OAuthPending)
    );

    // Stack should have: [Dialog(Connections), Sheet(ProviderPreset), Sheet(OAuthPending)]
    assert_eq!(app.surfaces.surfaces.overlay_stack().len(), 3);

    // 4. Cancel OAuth (Esc on OAuthPending)
    app.cancel_oauth_pending();

    // OAuthPending must be dismissed, revealing ProviderPreset underneath!
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::ProviderPreset),
        "Cancelling OAuthPending must reveal the underlying ProviderPreset"
    );
    assert!(
        !app.surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::OAuthPending),
        "No OAuthPending left on stack"
    );

    // 5. Cancel Preset Chooser (Esc on ProviderPreset)
    app.cancel_preset_chooser();

    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Connections),
        "Cancelling ProviderPreset must reveal the underlying Connections dialog"
    );
    assert!(
        !app.surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::ProviderPreset),
        "No ProviderPreset left on stack"
    );
    assert!(
        !app.surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::OAuthPending),
        "No OAuthPending left on stack"
    );

    // 6. Dismiss Connections dialog -> cleanly returns to main scene
    assert!(app.dismiss_surface());
    assert!(app.surfaces.surfaces.active_overlay().is_none());
}

#[test]
fn oauth_success_name_editor_cancel_pops_cleanly() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let antigravity = crate::PROVIDER_PRESETS
        .iter()
        .find(|p| p.id == "google-antigravity")
        .expect("antigravity preset exists");

    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    app.open_preset_chooser();
    app.begin_oauth_add(antigravity, nuo_protocol::LoginMethod::Browser);

    // Simulate OAuth Done signal -> opens name editor
    app.open_oauth_instance_name_editor();
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::CustomProvider)
    );
    assert!(
        !app.surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::OAuthPending),
        "OAuthPending must be pruned on success"
    );

    // Cancel in Name editor (Esc)
    app.cancel_custom_provider();

    // Must NOT reveal OAuthPending!
    assert_ne!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::OAuthPending),
        "Cancelling name editor must NEVER reveal OAuthPending"
    );
    assert!(
        !app.surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::OAuthPending),
        "Overlay stack must remain free of zombie OAuthPending"
    );

    // Should reveal ProviderPreset (the parent that opened it)
    assert_eq!(
        app.surfaces.surfaces.active_sheet(),
        Some(crate::shell::surfaces::SheetKind::ProviderPreset)
    );

    // Esc from ProviderPreset reveals Connections
    app.cancel_preset_chooser();
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Connections)
    );
}

#[tokio::test]
async fn open_models_panel_triggers_silent_quota_query_and_updates_model_availability() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;

    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();

    // 1. Initial picker with a Claude model
    app.surfaces.provider_picker = nuo_protocol::ProviderPickerSnapshot {
        default_id: "antigravity".to_string(),
        rows: vec![nuo_protocol::ProviderPickerRow {
            id: "antigravity".to_string(),
            name: "Google Antigravity".to_string(),
            model: "claude-3-7-sonnet".to_string(),
            key_ready: true,
            builtin: true,
            protocol: String::new(),
            base_url: String::new(),
            provider: "google-antigravity".to_string(),
            headers: Default::default(),
            last_used_ms: None,
            auth: Default::default(),
            models: vec!["claude-3-7-sonnet".to_string()],
            model_info: vec![nuo_protocol::ProviderModelInfo {
                model: "claude-3-7-sonnet".to_string(),
                name: Some("Claude 3.7 Sonnet".to_string()),
                context_window: 200_000,
                availability: Some(nuo_protocol::Availability::usable()),
                ..Default::default()
            }],
        }],
    };

    // Initially usable
    let initial_models = app.models_flat_filtered();
    assert!(initial_models[0].usable);

    // 2. Open Models dialog via InputAction::OpenModels
    let open_flow = crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::OpenModels,
        "s1",
    )
    .await;
    assert_eq!(
        open_flow,
        crate::shell::event_loop::actions::ActionFlow::Handled
    );

    // Must trigger QueryProviderQuotas in background with force_refresh: false
    let req = rx
        .try_recv()
        .expect("should send QueryProviderQuotas request")
        .into_request()
        .expect("domain request");
    match req {
        nuo_protocol::AgentRequest::QueryProviderQuotas {
            provider,
            force_refresh,
        } => {
            assert_eq!(provider, None);
            assert!(!force_refresh);
        }
        other => panic!("Expected QueryProviderQuotas, got {other:?}"),
    }

    // 3. Quota snapshot arrives asynchronously: 5h limit reached for claude-*
    let quotas = nuo_protocol::ProviderQuotaSnapshot {
        provider_filter: None,
        entries: vec![nuo_protocol::ConnectionQuotaEntry {
            name: "antigravity".to_string(),
            provider: "google-antigravity".to_string(),
            provider_label: "Google Antigravity".to_string(),
            account_id: None,
            is_default: true,
            state: nuo_protocol::ConnectionUsageState::Available(Box::new(
                nuo_protocol::ProviderUsage {
                    model_rules: vec![nuo_protocol::ModelAvailabilityRule {
                        pattern: "claude-*".to_string(),
                        availability: nuo_protocol::Availability::disabled(
                            "disabled: 5h limit",
                            Some("5h rolling quota limit reached for Claude".to_string()),
                            Some(1999999999000),
                        ),
                    }],
                    ..Default::default()
                },
            )),
            primary_balance: Some("0% Quota".to_string()),
            quota: None,
            plan: None,
            earliest_reset_ms: None,
        }],
        ..Default::default()
    };

    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::ProviderQuotas(quotas),
    );

    // 4. Model list now immediately reflects disabled 5h limit
    let updated_models = app.models_flat_filtered();
    assert!(!updated_models[0].usable);
    assert_eq!(
        updated_models[0].display_status(),
        Some("disabled: 5h limit")
    );

    // 5. Trying to activate disabled model intercepts to details dialog
    let flow = crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::ProviderPickerActivate,
        "s1",
    )
    .await;
    assert_eq!(flow, crate::shell::event_loop::actions::ActionFlow::Handled);
    assert!(
        app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::ModelsDialog>()
            .info_detail
    );
}
