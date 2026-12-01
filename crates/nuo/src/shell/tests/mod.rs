//! The nuo embedded test suite, split by surface.
//!
//! Shared fixtures live here in `mod.rs`; the per-surface test groups are
//! sibling modules.

// Integration test target: assertions fail by panicking, so the production
// no-panic lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::shell::app::state::{
    ComposerState, HumanState, LinkState, ProviderEditorState, SessionState, SurfacesState,
    TelemetryState, Viewport,
};
use nuo_protocol::{AgentResponse, LoopStatus, RoundEvent};
use nuo_tool::{Message, Role, ToolCall};

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tokio::sync::mpsc;

use crate::shell::app::{App, CaretOwner, QueuedDispatch, QueuedDispatchState};
use crate::shell::completion::CompletionKind;
use crate::shell::completion::{
    completion_anchor, completion_anchor_x, mention_range_at, resolved_slash_command_len,
};
use crate::shell::event_loop::{display_status, focused_messages_mut};
use crate::shell::render::Theme;
use crate::shell::transcript::{
    finalize_streaming_reasoning, transcript_message_from_core, transcript_messages_from_core,
};
use nuo_protocol::{AgentRequest, ProviderPickerSnapshot};
use nuo_view::model::layout::InteractiveTarget;
use nuo_view::model::selection::{SelectionDrag, SelectionState};

use std::collections::HashMap;

/// The vocabulary fixture is the **server's** catalog — the same publication a
/// real client receives during attach. A test-local copy was what let the TUI's
/// popup advertise `/delegate` and lose `/quotas` without any test noticing.
fn test_command_catalog() -> nuo_tool::CommandCatalog {
    nuo_server::composition::startup::command_catalog(&[])
}

fn thread_with_subagents() -> Vec<TranscriptMessage> {
    let mut a = TranscriptMessage::tool_step(
        "task_a",
        "spawn_agent",
        r#"{"description":"explore a","prompt":"..."}"#,
    );
    a.subagent_children_mut()
        .unwrap()
        .push(TranscriptMessage::new(Role::Assistant, "child A1"));
    let mut b = TranscriptMessage::tool_step(
        "task_b",
        "spawn_agent",
        r#"{"description":"explore b","prompt":"..."}"#,
    );
    b.subagent_children_mut()
        .unwrap()
        .push(TranscriptMessage::new(Role::Assistant, "child B1"));
    vec![
        TranscriptMessage::new(Role::User, "hi"),
        a,
        TranscriptMessage::new(Role::Assistant, "ok"),
        b,
    ]
}

/// Build a minimal `App` scoped to a tempdir project so we can exercise
/// the completion pipeline end-to-end without touching the user's real
/// filesystem. Mirrors how a real session captures cwd at startup.
/// Test constructor for cross-module relay tests (the event loop's
/// input-selection tests): a default `App` in a temp dir, with no files.
/// The returned temp dir must be kept alive by the caller for the app's
/// lifetime.
#[cfg(test)]
pub(crate) fn new_app_for_relay_tests() -> App {
    let (app, _tmp) = app_in_tempdir(&[], &[]);
    // Leak the temp dir intentionally: these tests only touch in-memory
    // state, and returning `(App, TempDir)` would force every caller to
    // juggle the guard. The OS reclaims the empty dir at process exit.
    std::mem::forget(_tmp);
    app
}

fn app_in_tempdir(files: &[&str], dirs: &[&str]) -> (App, tempfile::TempDir) {
    let tmp = tempfile::tempdir().expect("tempdir");
    for d in dirs {
        std::fs::create_dir_all(tmp.path().join(d)).expect("mkdir");
    }
    for f in files {
        // Create parent dirs as needed so `src/foo.rs` lays down cleanly.
        let path = tmp.path().join(f);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("mkdir for file");
        }
        std::fs::write(path, "x").expect("write file");
    }
    let cwd = tmp.path().to_path_buf();
    let mut initial_thread = crate::shell::app::workspaces::ThreadInstance::new(
        "test-session",
        1,
        nuo_protocol::ThreadPhase::Ready,
    );
    initial_thread.current_provider = "mock".to_string();
    initial_thread.current_model = "mock".to_string();
    let app = App {
        session: SessionState {
            queue_exit_session: None,
            subscribed_threads: std::collections::HashSet::from(["test-session".to_string()]),
            session_detail: None,
            cwd: cwd.clone(),
            current_session_id: "test-session".to_string(),
            persistence_health: None,
            server_phase: nuo_protocol::ServerPhase::Ready,
            server_phase_since: std::time::Instant::now(),
            thread_phase_since: std::time::Instant::now(),
            pending_initial_subscribe: None,
            initial_subscribe_in_flight: false,
            initial_init_options: nuo_protocol::ThreadInitOptions::default(),
            project_scope: None,
            live_session_id: "session-test".to_string(),
            tui_config: nuo_view::tui_config::TuiConfig::default(),
            sessions_overview: Vec::new(),
            switching_session: None,
            replace_empty_thread: None,
            host_sessions: Vec::new(),
            queue_blocked_sessions: std::collections::HashSet::new(),
            running_sessions: std::collections::HashSet::new(),
            unseen_outcomes: std::collections::HashMap::new(),
        },
        threads: crate::shell::app::workspaces::Threads::new(initial_thread),
        viewport: Viewport {
            ui: crate::shell::ui::ComponentTree::new(),
            drag: SelectionDrag::default(),
            hovered_step: None,
            view_height: 0,
            modal_body_height: 0,
            spinner_epoch: std::time::Instant::now(),
            carousel_epoch: std::time::Instant::now(),
            transcript_layout: crate::shell::render::layout::Strategy::default(),
            expand_auto_scroll: false,
            reasoning_default_expanded: false,
            logs: Default::default(),
            host_console_log: Vec::new(),
        },
        composer: ComposerState {
            input: String::new(),
            caret_motion: Default::default(),
            suggestion_index: None,
            completion_dismissed: false,
            command_catalog: test_command_catalog(),
            backend_completions: Vec::new(),
            completion_response_input: None,
            completion_response_cursor: 0,
            completion_requested: None,
            completion_request_id: 0,
            cursor_position: 0,
            input_scroll: 0,
            input_scroll_follow_cursor: true,
            input_drag_scroll: None,
            pending_prompts: Vec::new(),
            draft_autosave_at: std::time::Instant::now(),
            draft_thread: None,
            backend_completion_signal: None,
            input_history: Vec::new(),
            history_index: None,
            stashed_draft: nuo_view::composer_draft::ComposerDraft::default(),
            history_attachments: std::collections::HashMap::new(),
            history_attachments_order: std::collections::VecDeque::new(),
            session_history_backfill: Vec::new(),
            session_history_backfill_cursor: 0,
            input_history_dedup: true,
            input_history_record_commands: false,
            input_history_persist: false,
            pending_images: Vec::new(),
            pending_text_pastes: Vec::new(),
            pending_dispatch: std::collections::VecDeque::new(),
            composer_send_mode: crate::shell::app::ComposerSendMode::default(),
            suppress_steer_restore: std::collections::HashSet::new(),
            last_submit_ms: None,
        },
        human: HumanState {
            pending_permissions: Default::default(),
            pending_questions: Default::default(),
            pending_inputs: Default::default(),
            parked_questions: HashMap::new(),
            subagent_permission_parent: HashMap::new(),
            subagent_question_parent: HashMap::new(),
            pending_permission: None,
            active_sheet: None,
            pending_permission_depth: 0,
            pending_question_depth: 0,
            pending_input: None,
            stdin_input: String::new(),
            stdin_cursor: 0,
            question: None,
            question_scroll: 0,
            question_modal_follow: true,
            permission_confirm_always: false,
            permission_show_details: false,
            permission_scroll: 0,
            permission_max_scroll: 0,
        },
        surfaces: SurfacesState {
            last_visible_thread_dialogs: (None, Vec::new()),
            surface_store: crate::shell::surfaces::SurfaceStore::new(),
            surfaces: crate::shell::surfaces::SurfaceRouter::new(),
            drafts: crate::shell::draft_store::DraftLedger::in_memory(),
            bench: crate::shell::bench_session::BenchSession::detached(),
            modal_index: 0,
            connection_detail: None,
            config_scroll: 0,
            config_focus: crate::shell::overlays::ConfigFocus::Categories,
            config_category: 0,
            config_detail_index: 0,
            config_hover_index: None,
            config_detail_scroll: 0,
            theme_files: Vec::new(),
            tab_hover: None,
            tab_hover_since: None,
            tab_reveal_active: false,
            tab_shimmer_active: false,
            websearch_config: None,
            config_dropdown: None,
            config_selected_rect: None,
            dashboard_filter: String::new(),
            dashboard_filtering: false,
            dashboard_view_usage: false,
            host_scroll: 0,
            host_modal_follow: true,
            host_focus: crate::shell::overlays::DashboardFocus::Detail,
            host_detail_scroll: 0,
            host_preview: None,
            host_preview_scroll: 0,
            host_prompting: false,
            host_prompt_new: false,
            host_kill_confirm: None,
            host_kill_confirm_id: None,
            switch_to_target: None,
            palette_recents: Default::default(),
            pending_fold_copy: None,
            command_log_scroll: 0,
            switch_to_prompt: None,
            startup_overlay: crate::shell::StartupOverlay::None,
            color_scheme: "zen".to_string(),
            custom_color_scheme: nuo_ui_primitives::ColorSchemeConfig::default(),
            click_outside_dismiss: false,
            help_reference: Default::default(),
            key_overrides: crate::shell::keymap::GlobalOverrides::default(),
            surface_overrides: crate::shell::keymap::SurfaceOverrides::default(),
            copy_toast_until: None,
            copy_toast_message: String::new(),
            copy_toast_failed: false,
            notice_toast_until: None,
            notice_toast_message: String::new(),
            notice_toast_topic: String::new(),
            notice_toast_severity: NoticeSeverity::Info,
            dev_toast_pinned: false,
            ctrl_c_armed_until: None,
            esc_armed_until: None,
            pending_provider_delete: None,
            provider_delete_focus: crate::shell::ProviderDeleteChoice::default(),
            key_status: HashMap::new(),
            provider_picker: ProviderPickerSnapshot::default(),
            provider_picker_synced: false,
            theme: Theme::default(),
            profile: graticule::TerminalProfile::direct_color(),
            logo: None,
        },
        provider_editor: ProviderEditorState {
            editor_target: None,
            editor_field: 0,
            editor_key: String::new(),
            editor_model: String::new(),
            editor_model_settings_only: false,
            editor_effort: "high".to_string(),
            editor_effort_levels: Vec::new(),
            editor_thinking_available: false,
            editor_thinking: true,
            editor_vision_override: None,
            editor_tool_override: None,
            custom_field: 0,
            custom_fields: Vec::new(),
            custom_protocol_wire: String::new(),
            custom_budget: Default::default(),
            custom_models: Vec::new(),
            custom_url_hint: String::new(),
            custom_user_agent: None,
            custom_auth: Default::default(),
            custom_provider_id: None,
            awaiting_oauth_add: false,
            oauth_pending_message: String::new(),
            oauth_pending_url: String::new(),
            oauth_pending_user_code: String::new(),
            oauth_pending_error: None,
            oauth_selected_item: 0,
            oauth_scroll: 0,
            custom_scroll: 0,
            custom_edit_id: None,
            custom_name: String::new(),
            custom_base_url: String::new(),
            custom_token: String::new(),
            custom_model: String::new(),
            preset_choice: 0,
            preset_scroll: 0,
        },
        telemetry: TelemetryState {
            token_ledger: None,
            context_tokens: None,
            usage_stats: None,
            usage_loading: false,
            usage_scroll: 0,
            provider_quotas: None,
            connection_usages: std::collections::HashMap::new(),
            context_tokens_by_session: HashMap::new(),
        },
        link: LinkState {
            tx: new_test_channel(),
            should_quit: Arc::new(AtomicBool::new(false)),
            last_key_press: std::time::Instant::now(),
            link_down: false,
            relink_requested: false,
            restart_requested: false,
            update_task: None,
            phase: crate::shell::app::state::ClientLinkPhase::Connected {
                server_id: "srv-test".to_string(),
            },
            phase_since: std::time::Instant::now(),
            known_server_id: Some("srv-test".to_string()),
            supervised: false,
            supervisor_cancel: None,
            supervisor_reconnect_notify: None,
            open_sessions_signal: false,
            open_tree_signal: false,
        },
    };
    (app, tmp)
}

fn new_test_channel() -> mpsc::UnboundedSender<crate::shell::client::ClientOutbound> {
    let (tx, _rx) = mpsc::unbounded_channel();
    tx
}

fn openai_template() -> &'static nuo_view::providers::ConnectionTemplate {
    crate::PROVIDER_PRESETS
        .iter()
        .find(|t| t.id == "openai")
        .expect("openai template")
}

fn anthropic_template() -> &'static nuo_view::providers::ConnectionTemplate {
    crate::PROVIDER_PRESETS
        .iter()
        .find(|t| t.id == "anthropic")
        .expect("anthropic template")
}

fn antigravity_template() -> &'static nuo_view::providers::ConnectionTemplate {
    crate::PROVIDER_PRESETS
        .iter()
        .find(|t| t.id == "google-antigravity")
        .expect("antigravity template")
}

fn queued_dispatch(id: &str, session_id: &str, text: &str) -> QueuedDispatch {
    QueuedDispatch {
        id: id.to_string(),
        session_id: session_id.to_string(),
        state: QueuedDispatchState::Waiting,
        text: text.to_string(),
        queued_at_ms: Some(0),
        images: Vec::new(),
        text_pastes: Vec::new(),
    }
}

fn prompt_tail(messages: &[TranscriptMessage]) -> Vec<(String, bool, u64)> {
    messages
        .iter()
        .filter(|m| m.role == Role::User)
        .map(|m| {
            (
                m.raw.clone(),
                m.origin == UserMessageOrigin::Chat,
                m.sent_at_ms.unwrap_or(0),
            )
        })
        .collect()
}

pub(crate) fn overview_row(id: &str) -> nuo_protocol::ThreadOverview {
    nuo_protocol::ThreadOverview {
        parent_id: None,
        origin: nuo_protocol::ThreadOrigin::Trunk,
        id: id.to_string(),
        title: None,
        overview: format!("overview-{id}"),
        created_at: 0,
        updated_at: 0,
        message_count: 0,
        active: false,
        digest: None,
    }
}

fn app_with_input_selection(input: &str) -> App {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = input.to_string();
    // The drag-selection shape the composer actually records: middle-click /
    // whole-block select of the live input.
    app.threads.selection = SelectionState::Block {
        message_idx: crate::shell::render::INPUT_MSG_IDX,
        block_idx: 0,
    };
    // The hidden caret parked where the mouse released (the drag's head).
    app.set_cursor(input.chars().count());
    app
}

fn relay_probe(
    app: &mut App,
    code: graticule::event::KeyCode,
) -> Option<crate::shell::input::InputAction> {
    crate::shell::event_loop::component_input::route(
        app,
        &graticule::event::Event::Key(graticule::event::KeyEvent::new(
            code,
            graticule::event::KeyModifiers::NONE,
        )),
        &[crate::shell::ui::UiKey::Composer],
    )
}

fn console_host_rows(app: &mut App) {
    let row = |id: &str, created: u64| nuo_protocol::MonitoredThread {
        id: id.to_string(),
        title: None,
        overview: String::new(),
        created_at: created,
        updated_at: created,
        message_count: 1,
        hosting: nuo_protocol::ThreadHosting::Hosted,
        status: nuo_protocol::ThreadActivity::Idle,
        round: 1,
        turn: None,
        output_tokens: 0,
        elapsed_ms: 0,
        current_tool: None,
        activity: None,
        context_tokens: None,
        note: None,
        project_root: "/tmp/proj".to_string(),
        role: "developer".to_string(),
        parent_id: None,
        origin: nuo_protocol::ThreadOrigin::Trunk,
        digest: None,
    };
    app.session.host_sessions = vec![row("aaa", 100), row("bbb", 200)];
    app.switch_scene(crate::shell::surfaces::SceneKind::Dashboard);
    // Selection on the first creation-order entry = `#1`.
    app.surfaces.modal_index = 0;
}

async fn console_dispatch(app: &mut App, line: &str, create_when_bare: bool) {
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    crate::shell::event_loop::host_test_shims::dispatch(app, &runtime, line, create_when_bare)
        .await;
}

mod attach_readiness;
mod command_log_scene;
mod completion;
mod draft_persistence;
mod elevation_pipeline;
mod gesture_input;
mod history_recall;
mod input;
mod link_resilience;
mod modal;
mod notices;
mod provider_routes;
mod runtime_views;
mod steering_admission;
mod stream_discard;
mod surface_actions;
mod tab_bound_surfaces;
mod transcript;
mod transport_setback;
mod trust_review;
mod turn_header_time;
mod verb_and_instance_baseline;
mod view_state;
mod workspace_trust;

#[test]
fn keybinding_warnings_are_visible_as_a_startup_notice() {
    let mut app = new_app_for_relay_tests();
    crate::shell::record_keybinding_warnings(
        &mut app,
        &["keybinding `new_tab` ignored: use `new_thread`".to_string()],
    );
    assert!(
        app.surfaces.notice_toast_message.contains("new_thread"),
        "ignored keybindings must surface a notice, got {:?}",
        app.surfaces.notice_toast_message
    );
}
