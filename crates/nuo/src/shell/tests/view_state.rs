//! Retained-view-state tests: browse views, surface router, per-view drafts, sub-layer pop, switcher filter.

// Integration test target: assertions fail by panicking, so the production
// no-panic lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

#[test]
fn resolve_focused_mut_indexes_root_when_unfocused() {
    let mut messages = thread_with_subagents();
    let focus: Vec<crate::shell::app::ZoomFrame> = Vec::new();
    let resolved = event_loop::resolve_focused_mut(&mut messages, &focus, 2);
    assert_eq!(resolved.map(|m| m.raw.clone()).as_deref(), Some("ok"));
}

#[test]
fn resolve_focused_mut_indexes_children_when_focused() {
    let mut messages = thread_with_subagents();
    let focus = vec![crate::shell::app::ZoomFrame {
        call_id: "task_b".to_string(),
        saved_scroll: crate::shell::app::ScrollSnapshot::default(),
    }];
    // Index 0 inside task_b's children => "child B1".
    let resolved = event_loop::resolve_focused_mut(&mut messages, &focus, 0);
    assert_eq!(resolved.map(|m| m.raw.clone()).as_deref(), Some("child B1"));
    // Indexing task_a's children via task_b focus returns none / out of range.
    assert!(event_loop::resolve_focused_mut(&mut messages, &focus, 5).is_none());
}

#[test]
fn composer_paste_still_chips_large_text_on_main_prompt() {
    // The main-prompt path is unchanged: a large paste collapses into a
    // `[Pasted text #N +M lines]` chip and stages the full text, so the
    // modal-aware branching did not regress the composer behaviour.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.composer.input = String::new();
    app.composer.cursor_position = 0;
    let big = format!("line\n{}", "x".repeat(2048));

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Text(big.clone()),
    );

    assert!(
        app.composer.input.contains("Pasted text #1"),
        "large paste on the main prompt should produce a chip"
    );
    assert_eq!(app.composer.pending_text_pastes.len(), 1);
    assert_eq!(app.composer.pending_text_pastes[0], big);
}

#[test]
fn composer_image_paste_rejected_when_model_lacks_vision() {
    // When the current model doesn't support vision, pasting an image on the
    // main prompt must show a failure toast and leave no attachment.
    //
    // The declaration comes from the **server's projected picker row**, not from
    // a client-side capability resolve: this client does not link the provider
    // registry in production, so a local resolve would report "undeclared" for
    // every route and the gate could never refuse. (It only appeared to work in
    // tests because the registry is a dev-dependency here — the same illusion
    // that let the old suite pass while the shipped binary disagreed with the
    // server.) ADR-0126: one authority per fact, and the server owns this one.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_provider = "mock".to_string();
    app.threads.current_model = "glm-5.2".to_string();
    app.surfaces.provider_picker = nuo_protocol::ProviderPickerSnapshot {
        default_id: "mock".to_string(),
        rows: vec![nuo_protocol::ProviderPickerRow {
            id: "mock".to_string(),
            name: "Mock".to_string(),
            model: "glm-5.2".to_string(),
            models: vec!["glm-5.2".to_string()],
            builtin: true,
            protocol: "openai-chat-completions".to_string(),
            base_url: "https://example.test/v1".to_string(),
            key_ready: true,
            provider: "mock".to_string(),
            headers: Default::default(),
            last_used_ms: None,
            auth: Default::default(),
            model_info: vec![nuo_protocol::ProviderModelInfo {
                model: "glm-5.2".to_string(),
                protocol: "openai-chat-completions".to_string(),
                // The server declared this route text-only.
                vision: Some(false),
                context_window: 200_000,
                ..Default::default()
            }],
        }],
    };
    app.composer.input = String::new();
    app.composer.cursor_position = 0;

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Image {
            data: vec![0x89, 0x50, 0x4e, 0x47],
            mime: "image/png".to_string(),
        },
    );

    assert!(
        app.composer.pending_images.is_empty(),
        "non-vision model must not stage image attachments"
    );
    assert!(
        app.surfaces.notice_toast_severity.is_fault(),
        "non-vision model should raise a retained fault notice on image paste"
    );
    assert!(
        app.surfaces
            .notice_toast_message
            .contains("does not support images"),
        "notice should say the model doesn't support images, got: {}",
        app.surfaces.notice_toast_message,
    );
    assert!(
        app.surfaces.notice_toast_message.contains("model editor"),
        "the rejection must name the escape hatch (layer-1 override), got: {}",
        app.surfaces.notice_toast_message,
    );
    assert!(app.surfaces.notice_toast_until.is_some());
    assert_eq!(app.notice_count(), 1);
    assert_eq!(
        app.notice_lines().back().and_then(|l| l.label.as_deref()),
        Some("images")
    );
    assert!(app.has_unread_notice_fault());
}

#[test]
fn composer_image_paste_accepted_when_model_vision_is_undeclared() {
    // An id no layer knows (no baseline entry, no picker row) is
    // *undeclared*, not text-only. The paste must go through — the client has
    // no grounds to refuse it, and the provider answers if it cannot take it.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_provider = "mock".to_string();
    app.threads.current_model = "mystery-relay-model".to_string();
    app.composer.input = String::new();
    app.composer.cursor_position = 0;

    assert_eq!(
        clipboard_ops::active_route_vision_declaration(&app),
        None,
        "an unknown id must stay undeclared rather than resolve to text-only"
    );

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Image {
            data: vec![0x89, 0x50, 0x4e, 0x47],
            mime: "image/png".to_string(),
        },
    );

    assert_eq!(
        app.composer.pending_images.len(),
        1,
        "an undeclared route must not have its image paste rejected"
    );
    assert!(!app.surfaces.copy_toast_failed);
    assert!(
        app.surfaces.copy_toast_message.contains("unverified"),
        "accepting a paste on an undeclared route must not read as a promise \
         that the model will see the image, got: {}",
        app.surfaces.copy_toast_message,
    );
}

#[test]
fn composer_image_paste_accepted_when_model_has_vision() {
    // When the current model supports vision, pasting an image on the main
    // prompt should stage the attachment and insert an `[Image #N]` chip.
    // No picker-snapshot row exists for the route, so the gate falls back to
    // the in-process static registry (gpt-4o baseline: vision: true).
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_provider = "mock".to_string();
    app.threads.current_model = "gpt-4o".to_string(); // vision: true
    app.composer.input = String::new();
    app.composer.cursor_position = 0;

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Image {
            data: vec![0x89, 0x50, 0x4e, 0x47],
            mime: "image/png".to_string(),
        },
    );

    assert_eq!(
        app.composer.pending_images.len(),
        1,
        "vision-capable model should stage the image attachment"
    );
    assert!(
        app.composer.input.contains("Image #1"),
        "image chip should be inserted into the input, got: {}",
        app.composer.input,
    );
    assert!(
        !app.surfaces.copy_toast_failed,
        "vision-capable model should show a success toast"
    );
    assert!(app.surfaces.copy_toast_until.is_some());
}

#[test]
fn composer_image_paste_accepted_for_commandcode_deepseek_flash() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_provider = "commandcode".to_string();
    app.threads.current_model = "deepseek/deepseek-v4.1-flash".to_string();
    app.composer.input = String::new();
    app.composer.cursor_position = 0;

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Image {
            data: vec![0x89, 0x50, 0x4e, 0x47],
            mime: "image/png".to_string(),
        },
    );

    assert_eq!(
        app.composer.pending_images.len(),
        1,
        "commandcode deepseek flash must accept image paste"
    );
    assert!(app.composer.input.contains("Image #1"));
    assert!(!app.surfaces.copy_toast_failed);
}

#[test]
fn composer_image_paste_follows_picker_snapshot_vision() {
    // The snapshot's per-route `vision` flag is the authority: it is the
    // server-side resolution the TUI's own process cannot reproduce
    // (a fitted relay model like `omen-alpha` exists only in the server's
    // overlay — the client's static registry would say `vision: false` and
    // wrongly reject the paste).
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_provider = "gogo".to_string();
    app.threads.current_model = "omen-alpha".to_string();
    app.surfaces
        .provider_picker
        .rows
        .push(nuo_protocol::ProviderPickerRow {
            id: "gogo".to_string(),
            name: "OpenCode Go".to_string(),
            model: "omen-alpha".to_string(),
            models: vec!["omen-alpha".to_string()],
            model_info: vec![nuo_protocol::ProviderModelInfo {
                model: "omen-alpha".to_string(),
                name: None,
                protocol: "openai".to_string(),
                effort: None,
                thinking: None,
                effort_levels: Vec::new(),
                favorite: false,
                last_used_ms: None,
                vision: Some(true),
                context_window: 128_000,
                max_output_tokens: None,
                availability: None,

                availability_overridden: false,

                advertised: None,
                availability_stale: false,
            }],
            builtin: true,
            protocol: String::new(),
            base_url: String::new(),
            key_ready: true,
            provider: "opencode-go".to_string(),
            headers: Default::default(),
            last_used_ms: None,
            auth: nuo_protocol::ConnectionAuth::Static,
        });
    app.composer.input = String::new();
    app.composer.cursor_position = 0;

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Image {
            data: vec![0x89, 0x50, 0x4e, 0x47],
            mime: "image/png".to_string(),
        },
    );

    assert_eq!(
        app.composer.pending_images.len(),
        1,
        "snapshot vision=true must unlock the paste even though the \
         in-process registry does not know the model"
    );
    assert!(!app.surfaces.copy_toast_failed);
}

#[test]
fn active_model_context_window_follows_picker_snapshot_for_relay_models() {
    // The snapshot's per-route `context_window` is the authority.
    // A relay model like `glm-5.3` discovered on `opencode-go` has no static
    // baseline in the TUI client process. The client must not fall back to 0.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_provider = "opencode-go".to_string();
    app.threads.current_model = "glm-5.3".to_string();
    app.surfaces
        .provider_picker
        .rows
        .push(nuo_protocol::ProviderPickerRow {
            id: "opencode-go".to_string(),
            name: "OpenCode Go".to_string(),
            model: "glm-5.3".to_string(),
            models: vec!["glm-5.3".to_string()],
            model_info: vec![nuo_protocol::ProviderModelInfo {
                model: "glm-5.3".to_string(),
                name: None,
                protocol: "openai".to_string(),
                effort: None,
                thinking: None,
                effort_levels: Vec::new(),
                favorite: false,
                last_used_ms: None,
                vision: Some(false),
                context_window: 1_000_000,
                max_output_tokens: Some(131_072),
                availability: None,

                availability_overridden: false,

                advertised: None,
                availability_stale: false,
            }],
            builtin: true,
            protocol: String::new(),
            base_url: String::new(),
            key_ready: true,
            provider: "opencode-go".to_string(),
            headers: Default::default(),
            last_used_ms: None,
            auth: nuo_protocol::ConnectionAuth::Static,
        });

    assert_eq!(
        app.active_model_context_window(),
        1_000_000,
        "active_model_context_window must resolve 1M tokens from snapshot for discovered model"
    );
}

#[test]
fn composer_image_paste_snapshot_override_forces_off() {
    // The inverse layer-1 direction: the user forced `vision: false` on a
    // baseline-vision-capable model, so the snapshot must veto the paste even
    // though the in-process registry says the model takes images.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_provider = "mock".to_string();
    app.threads.current_model = "gpt-4o".to_string();
    app.surfaces
        .provider_picker
        .rows
        .push(nuo_protocol::ProviderPickerRow {
            id: "mock".to_string(),
            name: "Mock".to_string(),
            model: "gpt-4o".to_string(),
            models: vec!["gpt-4o".to_string()],
            model_info: vec![nuo_protocol::ProviderModelInfo {
                model: "gpt-4o".to_string(),
                name: None,
                protocol: "openai".to_string(),
                effort: None,
                thinking: None,
                effort_levels: Vec::new(),
                favorite: false,
                last_used_ms: None,
                vision: Some(false),
                context_window: 128_000,
                max_output_tokens: None,
                availability: None,

                availability_overridden: false,

                advertised: None,
                availability_stale: false,
            }],
            builtin: true,
            protocol: String::new(),
            base_url: String::new(),
            key_ready: true,
            provider: String::new(),
            headers: Default::default(),
            last_used_ms: None,
            auth: nuo_protocol::ConnectionAuth::Static,
        });
    app.composer.input = String::new();
    app.composer.cursor_position = 0;

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Image {
            data: vec![0x89, 0x50, 0x4e, 0x47],
            mime: "image/png".to_string(),
        },
    );

    assert!(
        app.composer.pending_images.is_empty(),
        "snapshot vision=false (user override) must veto the paste even \
         though the static baseline says vision=true"
    );
    assert!(app.surfaces.notice_toast_severity.is_fault());
    assert!(app.surfaces.notice_toast_until.is_some());
    assert!(app.has_unread_notice_fault());
}

#[test]
fn composer_text_paste_of_image_file_path_stages_attachment() {
    // Ctrl+Shift+V (terminal bracketed paste) can only deliver text, so a
    // copied image file arrives as its path. The composer upgrades an
    // all-file-references payload containing an image to the same
    // attachment pipeline Ctrl+V uses — in both the bare-path and
    // `file://` URI forms a terminal's text flavor produces.
    let (mut app, tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_model = "gpt-4o".to_string(); // vision: true
    app.composer.input = String::new();
    app.composer.cursor_position = 0;
    let png = tmp.path().join("shot.png");
    std::fs::write(&png, [0x89, 0x50, 0x4e, 0x47]).expect("write png");

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Text(png.to_str().unwrap().to_string()),
    );

    assert_eq!(
        app.composer.pending_images.len(),
        1,
        "bare image path paste should stage an attachment"
    );
    assert!(
        app.composer.input.contains("Image #1"),
        "image chip should be inserted, got: {}",
        app.composer.input
    );

    // `file://` URI form, with the trailing newline uri-lists carry.
    app.composer.input.clear();
    app.composer.cursor_position = 0;
    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Text(format!("file://{}\n", png.display())),
    );
    assert_eq!(
        app.composer.pending_images.len(),
        2,
        "file:// URI paste should stage another attachment"
    );
    assert!(
        app.composer.input.contains("Image #2"),
        "got: {}",
        app.composer.input
    );
}

#[test]
fn composer_text_paste_of_non_image_or_prose_stays_verbatim() {
    // A path to an existing non-image file is a legitimate text reference,
    // and prose around a path is just text: neither may be hijacked into
    // the attachment pipeline.
    let (mut app, tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.composer.input = String::new();
    app.composer.cursor_position = 0;
    let source = tmp.path().join("main.rs");
    std::fs::write(&source, b"fn main() {}").expect("write file");

    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Text(source.to_str().unwrap().to_string()),
    );

    assert!(
        app.composer.pending_images.is_empty(),
        "no image, no attachment"
    );
    assert_eq!(app.composer.input, source.to_str().unwrap());

    let prose = format!("look at {} please", source.display());
    clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Text(prose.clone()),
    );
    assert!(app.composer.pending_images.is_empty(), "prose stays prose");
    assert!(
        app.composer.input.contains(&prose),
        "got: {}",
        app.composer.input
    );
}

/// The view reset that follows a focus change (subagent zoom enter/exit) must
/// drop a pending settle: the staged frame it was computed for belongs to a
/// transcript slice that is no longer displayed.
#[test]
fn view_reset_clears_pending_scroll_settle() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.threads.scroll_settle_pending = true;
    app.reset_view_state();
    assert!(
        !app.threads.scroll_settle_pending,
        "reset_view_state must clear a pending settle"
    );
}

// Retained, buffer-like view state.

#[test]
fn browse_view_reopen_restores_scroll_and_selection() {
    // ADR-0035: the entity owns its cursor/scroll, so hiding (Esc) and
    // reopening a browse dialog returns to exactly where the user left.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    assert!(app.open_dialog(crate::shell::surfaces::DialogKind::UsageStats));
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::UsageStats)
    );
    assert_eq!(app.active_index(), 0);

    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::UsageStatsDialog>()
        .scroll = 42;
    app.set_active_index(3);
    assert!(app.dismiss_surface());
    assert!(app.surfaces.surfaces.active_overlay().is_none());

    // Reopen: the entity's state is retained across the hide.
    assert!(!app.open_dialog(crate::shell::surfaces::DialogKind::UsageStats));
    assert_eq!(app.active_index(), 3, "selection retained across hide");
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::UsageStatsDialog>()
            .scroll,
        42,
        "scroll retained across hide"
    );
}

#[test]
fn browse_view_state_is_per_view() {
    // Two entities keep independent state — no shared App scratchpad.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::Permissions);
    app.set_active_index(2);
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::PermissionsDialog>()
        .scroll = 7;
    assert!(app.dismiss_surface());

    app.open_dialog(crate::shell::surfaces::DialogKind::UsageStats);
    app.set_active_index(1);
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::UsageStatsDialog>()
        .scroll = 9;
    assert!(app.dismiss_surface());

    app.open_dialog(crate::shell::surfaces::DialogKind::Permissions);
    assert_eq!(
        (
            app.active_index(),
            app.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::PermissionsDialog>()
                .scroll
        ),
        (2, 7)
    );
    app.open_dialog(crate::shell::surfaces::DialogKind::UsageStats);
    assert_eq!(
        (
            app.active_index(),
            app.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::UsageStatsDialog>()
                .scroll
        ),
        (1, 9)
    );
}

#[test]
fn view_follow_mode_is_per_view_entity() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::Tools);
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::ToolsDialog>()
        .follow = false;

    app.open_dialog(crate::shell::surfaces::DialogKind::Mcp);
    assert!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::McpDialog>()
            .follow,
        "Mcp's own follow starts true"
    );

    app.open_dialog(crate::shell::surfaces::DialogKind::Tools);
    assert!(
        !app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ToolsDialog>()
            .follow,
        "Tools' follow is its own entity state, not a shared field"
    );
}

#[test]
fn session_change_isolates_session_scoped_dialogs() {
    // `[INV-SURFACE-05]`: a session transition resets session-scoped dialogs
    // and leaves global dialog state intact.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::UsageStats);
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::UsageStatsDialog>()
        .scroll = 5;
    app.set_active_index(1);
    app.surfaces
        .surfaces
        .present_dialog(crate::shell::surfaces::DialogKind::ThreadStats);
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::ThreadStatsDialog>()
        .scroll = 8;

    app.on_viewed_session_changed();

    assert_eq!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::UsageStatsDialog>()
            .scroll,
        5,
        "global usage stats survives the session change"
    );
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ThreadStatsDialog>()
            .scroll,
        0,
        "thread stats is reset"
    );
    assert!(
        !app.surfaces
            .surfaces
            .contains_dialog(crate::shell::surfaces::DialogKind::ThreadStats),
        "session dialog unwound"
    );
    assert!(
        app.surfaces
            .surfaces
            .contains_dialog(crate::shell::surfaces::DialogKind::UsageStats),
        "global dialog preserved"
    );
}

#[test]
fn view_switcher_restore_roundtrip() {
    // The `C-x p` switcher's verbs: open over a browse view, Esc cancels
    // back to it (state intact).
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::UsageStats);
    app.set_active_index(4);

    app.open_dialog(crate::shell::surfaces::DialogKind::Palette);
    app.set_active_index(0);

    assert!(app.dismiss_surface());
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::UsageStats)
    );
    assert_eq!(
        app.active_index(),
        4,
        "Usage stats' selection restored, not the switcher's row cursor"
    );
}

#[test]
fn pickers_never_borrow_the_composer_line() {
    // `[INV-SURFACE-01]`: Models/Connections/HistorySearch embed their own
    // query field; the composer draft is never parked or stolen.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "models draft".to_string();
    app.open_dialog(crate::shell::surfaces::DialogKind::Models);
    assert_eq!(app.composer.input, "models draft", "composer untouched");

    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
        .search = true;
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
        .query
        .text = "gpt".to_string();
    assert_eq!(
        app.picker_query(),
        "gpt",
        "the picker filters by its own embedded field"
    );
    assert!(app.dismiss_surface());
    assert_eq!(
        app.composer.input, "models draft",
        "draft intact after dismiss"
    );
    assert!(
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
            .query
            .is_empty(),
        "the entity's query is self-contained"
    );
}

#[test]
fn surface_router_with_view_boots_directly_into_target_view() {
    let router = crate::shell::surfaces::SurfaceRouter::with_scene(
        crate::shell::surfaces::SceneKind::Settings,
    );
    assert_eq!(
        router.active_scene(),
        crate::shell::surfaces::SceneKind::Settings
    );
    assert_eq!(router.active_dialog(), None);
}

#[test]
fn startup_overlay_env_resolution_accepts_settings_and_nav() {
    // Helper to run with temporary environment overrides
    let test_env =
        |view: Option<&str>, nav: Option<&str>| -> Option<crate::shell::StartupOverlay> {
            // We test the parsing logic directly by setting/unsetting env vars
            unsafe {
                if let Some(v) = view {
                    std::env::set_var("NUO_STARTUP_VIEW", v);
                } else {
                    std::env::remove_var("NUO_STARTUP_VIEW");
                }
                if let Some(n) = nav {
                    std::env::set_var("NUO_SETTINGS_NAV", n);
                } else {
                    std::env::remove_var("NUO_SETTINGS_NAV");
                    std::env::remove_var("NUO_SETTINGS_CATEGORY");
                }
            }
            let res = crate::shell::StartupOverlay::resolve_from_env();
            unsafe {
                std::env::remove_var("NUO_STARTUP_VIEW");
                std::env::remove_var("NUO_SETTINGS_NAV");
                std::env::remove_var("NUO_SETTINGS_CATEGORY");
            }
            res
        };

    assert_eq!(
        test_env(Some("settings"), None),
        Some(crate::shell::StartupOverlay::Settings { category: None })
    );
    assert_eq!(
        test_env(Some("settings:web"), None),
        Some(crate::shell::StartupOverlay::Settings { category: Some(3) })
    );
    assert_eq!(
        test_env(Some("settings:components"), None),
        Some(crate::shell::StartupOverlay::Settings { category: Some(1) })
    );
    assert_eq!(
        test_env(Some("settings:2"), None),
        Some(crate::shell::StartupOverlay::Settings { category: Some(2) })
    );
    assert_eq!(
        test_env(Some("settings"), Some("system")),
        Some(crate::shell::StartupOverlay::Settings { category: Some(4) })
    );
    assert_eq!(
        test_env(None, Some("interactive")),
        Some(crate::shell::StartupOverlay::Settings { category: Some(1) })
    );
    assert_eq!(
        test_env(Some("dashboard"), None),
        Some(crate::shell::StartupOverlay::Dashboard)
    );
    assert_eq!(
        test_env(Some("sessions"), None),
        Some(crate::shell::StartupOverlay::SessionsPicker)
    );
    assert_eq!(test_env(None, None), None);
}

#[test]
fn per_thread_effort_is_isolated_across_tabs_on_the_same_model() {
    use crate::shell::event_loop::actions::effective_reasoning_effort;
    use crate::shell::event_loop::apply::apply;
    use crate::shell::event_loop::mutations::AppMutation;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    // Global picker advertises route default "high" for `(openai, gpt-5)`.
    app.surfaces.provider_picker = nuo_protocol::ProviderPickerSnapshot {
        default_id: "openai".to_string(),
        rows: vec![nuo_protocol::ProviderPickerRow {
            id: "openai".to_string(),
            name: "OpenAI".to_string(),
            provider: "openai".to_string(),
            model: "gpt-5".to_string(),
            models: vec!["gpt-5".to_string()],
            model_info: vec![nuo_protocol::ProviderModelInfo {
                model: "gpt-5".to_string(),
                name: None,
                protocol: "openai-responses".to_string(),
                effort: Some("high".to_string()),
                thinking: None,
                effort_levels: vec!["low".to_string(), "high".to_string(), "max".to_string()],
                favorite: false,
                last_used_ms: None,
                vision: Some(false),
                context_window: 128_000,
                max_output_tokens: None,
                availability: None,
                availability_overridden: false,
                advertised: None,
                availability_stale: false,
            }],
            protocol: "openai-responses".to_string(),
            base_url: String::new(),
            headers: Default::default(),
            auth: nuo_protocol::ConnectionAuth::Static,
            key_ready: true,
            builtin: true,
            last_used_ms: None,
        }],
    };

    // Open two tabs (Thread A and Thread B) running the exact same model.
    let tid_a = app.threads.foreground_id().to_string();
    let tid_b = "thread-b".to_string();
    app.threads
        .register(tid_b.clone(), 1, nuo_protocol::ThreadPhase::Ready);

    apply(
        &mut app,
        &runtime,
        AppMutation::ProviderSwitched {
            thread_id: Some(tid_a.clone()),
            provider: "openai".to_string(),
            model: "gpt-5".to_string(),
            effort: Some("low".to_string()),
            thinking: None,
        },
    );
    apply(
        &mut app,
        &runtime,
        AppMutation::ProviderSwitched {
            thread_id: Some(tid_b.clone()),
            provider: "openai".to_string(),
            model: "gpt-5".to_string(),
            effort: Some("max".to_string()),
            thinking: None,
        },
    );

    // Viewing Thread A sees "low" everywhere (model bar + models picker overlay).
    app.threads.activate(&tid_a);
    assert_eq!(effective_reasoning_effort(&app), Some("low"));
    let rows_a = app.models_flat_filtered();
    assert_eq!(rows_a[0].effort.as_deref(), Some("low"));

    // Viewing Thread B sees "max" everywhere, completely independent of Thread A
    // and of the global picker default ("high").
    app.threads.activate(&tid_b);
    assert_eq!(effective_reasoning_effort(&app), Some("max"));
    let rows_b = app.models_flat_filtered();
    assert_eq!(rows_b[0].effort.as_deref(), Some("max"));

    // Switching thinking off on a route that declares a thinking switch
    // suppresses the model-bar effort badge without disturbing other tabs.
    apply(
        &mut app,
        &runtime,
        AppMutation::ProviderSwitched {
            thread_id: Some(tid_b.clone()),
            provider: "openai".to_string(),
            model: "gpt-5".to_string(),
            effort: Some("max".to_string()),
            thinking: Some(false),
        },
    );
    assert_eq!(effective_reasoning_effort(&app), None);
    app.threads.activate(&tid_a);
    assert_eq!(effective_reasoning_effort(&app), Some("low"));
}
