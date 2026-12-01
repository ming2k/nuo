//! Modal, sheet and panel scenes layered over a live thread.
//!
//! Each one paints the transcript it occludes first (so the backdrop, the
//! recessed stream and the footer slot are the real ones), then invokes the
//! production renderer for the layer. Nothing here re-implements a sheet's
//! internal line building.

use graticule::Frame;
use nuo::shell::overlays::ask_user::{AskUser, AskUserProps, AskUserState};
use nuo::shell::overlays::context_plan::draw_context_plan_modal;
use nuo::shell::overlays::mcp::draw_mcp_modal;
use nuo::shell::overlays::permission::{
    draw_input_injection, draw_permission_sheet, draw_question_modal,
};
use nuo::shell::overlays::permissions_manager::draw_permissions_manager;
use nuo::shell::overlays::port::draw_port_modal;
use nuo::shell::overlays::queue::{QueueModalProps, draw_queue_modal};
use nuo::shell::overlays::session::{SessionsModalProps, draw_sessions_modal};
use nuo::shell::overlays::skills::draw_skills_modal;
use nuo::shell::overlays::toast::{draw_armed_toast, draw_copy_toast, draw_notice_toast};
use nuo::shell::overlays::tools::draw_tools_modal;
use nuo::shell::overlays::workspace_trust::draw_workspace_trust;
use nuo::shell::render::{
    FocusPlane, StageRender, TranscriptProps, draw_transcript, recess_backdrop, tab_body,
};
use nuo::shell::ui::ComponentTree;
use nuo_protocol::NoticeSeverity;
use nuo_tool::{PermissionRequest, UserQuestion, UserQuestionOption, UserQuestionRequest};
use nuo_ui_primitives::primitives::Recess;
use nuo_view::chrome::QueueItemProps;
use nuo_view::model::layout::LayoutMap;
use nuo_view::model::selection::SelectionState;

use super::super::SceneCtx;
use super::super::fixtures::{
    StageFixture, StageParams, context_plan as context_plan_fixture, expanded_sessions,
    running_sessions, session_overviews, thread_context_snapshot,
};

/// The permission sheet in its expanded, details-open state, with a notice toast
/// above it: the decision surface the user actually reads.
pub fn permission_sheet(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let selection = SelectionState::default();
    let mut layout_map = LayoutMap::new();
    let render = paint_transcript(
        frame,
        &fixture,
        ctx,
        StageParams {
            activity: "running",
            awaiting_permission: true,
            context_warn: true,
            ..StageParams::default()
        },
    );
    let mut ui = ComponentTree::default();
    ui.begin(frame.area());
    if render.input_rect.height > 0 {
        draw_permission_sheet(
            frame,
            &mut ui,
            &permission_request(),
            0,
            false,
            true,
            0,
            1,
            render.input_rect,
            ctx.theme,
            &selection,
            &mut layout_map,
        );
    }
    draw_notice_toast(
        frame,
        "Running hue calibrated (WCAG AA+)",
        NoticeSeverity::Info,
        ctx.theme,
        None,
    );
}

/// The *question* modal (as opposed to `ask_user`): a structured, possibly
/// multi-question sheet with options, an `Other` field, and a highlighted row.
pub fn question_modal(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let render = paint_transcript(frame, &fixture, ctx, StageParams::default());
    recess_backdrop(frame, frame.area(), Recess::Dim, ctx.theme);

    let mut hit_map = ComponentTree::default();
    hit_map.begin(frame.area());
    let selected: Vec<Vec<usize>> = vec![vec![0], vec![1]];
    let other_text: Vec<String> = vec![String::new(), String::new()];
    let mut scroll = 0usize;
    let request = question_request();
    let _ = draw_question_modal(
        frame,
        &mut hit_map,
        &request,
        0,
        &selected,
        &other_text,
        0,
        &mut scroll,
        true,
        0,
        render.input_rect,
        true,
        ctx.theme,
    );
}

/// The inline stdin-injection panel that replaces the composer while an
/// interactive command waits for operator input. The secret variant is shown so
/// the masking (`•`) is part of the snapshot.
pub fn input_injection(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let render = paint_transcript(
        frame,
        &fixture,
        ctx,
        StageParams {
            activity: "running",
            ..StageParams::default()
        },
    );
    if render.input_rect.height > 0 {
        let _ = draw_input_injection(
            frame,
            &nuo_protocol::InputRequest {
                id: "stdin-1".to_string(),
                command: "sudo chown -R dev /data/projects/nuo".to_string(),
                prompt: "sudo password".to_string(),
                secret: true,
            },
            "hunter2-correct-horse",
            "hunter2-correct-horse".len(),
            render.input_rect,
            ctx.theme,
        );
    }
}

/// The `ask_user` overlay: a recessed transcript behind the centered question
/// dialog, whose state machine is the production `AskUserState`.
pub fn ask_user(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let selection = SelectionState::default();
    let mut layout_map = LayoutMap::new();
    let _ = draw_transcript(
        frame,
        &mut layout_map,
        TranscriptProps {
            stage: fixture.stage(
                ctx.theme,
                ctx.spinner_phase,
                ctx.round_started_at,
                StageParams::default(),
            ),
            messages: &fixture.messages,
            scroll: 0,
            selection: &selection,
            cell_selection: None,
            subagent_bar: None,
            hovered_step: None,
            focused_entry: None,
            layout: nuo_view::layout::Strategy::TurnBand,
            height_cache: None,
        },
    );
    recess_backdrop(frame, frame.area(), Recess::Dim, ctx.theme);
    let mut ui = ComponentTree::default();
    ui.begin(frame.area());
    let request = ask_user_request();
    let props = AskUserProps::new(request.clone(), 0);
    let state = AskUserState::from_request(request);
    AskUser::render_with_tree(&props, &state, frame, &mut ui, frame.area(), ctx.theme);
}

/// The thread picker with live `[⠋ RUNNING]` badges and an expanded lineage
/// fork.
pub fn threads_picker(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    frame.render_widget(
        &mut graticule::Block::default().style(graticule::Style::default().bg(ctx.theme.surface())),
        frame.area(),
    );
    let sessions = session_overviews();
    let expanded = expanded_sessions();
    let running = running_sessions();
    let mut scroll = 0usize;
    let mut info_scroll = 0usize;
    let selection = SelectionState::default();
    let mut layout_map = LayoutMap::new();
    draw_sessions_modal(
        frame,
        SessionsModalProps {
            sessions: &sessions,
            expanded_sessions: Some(&expanded),
            selected: 0,
            scroll: &mut scroll,
            follow: false,
            startup_picker: false,
            spinner_phase: ctx.spinner_phase,
            session_info_detail: false,
            session_detail: None,
            session_info_scroll: &mut info_scroll,
            sessions_loading: false,
            running_sessions: Some(&running),
        },
        ctx.theme,
        &selection,
        &mut layout_map,
    );
}

/// The follow-up queue while paused: three staged items, one of them a steer,
/// over a recessed transcript.
pub fn queue(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed_tab_body(frame, ctx);
    let items = queue_items();
    let mut scroll = 0usize;
    draw_queue_modal(
        frame,
        QueueModalProps {
            items: &items,
            blocked: true,
        },
        0,
        &mut scroll,
        true,
        ctx.theme,
    );
}

/// The context-plan inspector: four declared sources in emission order, one of
/// them inactive, plus the drift line that says which block moved.
pub fn context_plan(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed_tab_body(frame, ctx);
    let plan = context_plan_fixture();
    let selection = SelectionState::default();
    let mut layout_map = LayoutMap::new();
    let mut scroll = 0usize;
    let mut block_rows = Vec::new();
    let _ = draw_context_plan_modal(
        frame,
        Some(&plan),
        false,
        0,
        false,
        &mut scroll,
        &mut block_rows,
        ctx.theme,
        &selection,
        &mut layout_map,
    );
}

/// Paint the transcript under an overlay and hand back its footer geometry.
fn paint_transcript(
    frame: &mut Frame<'_>,
    fixture: &StageFixture,
    ctx: &SceneCtx<'_>,
    params: StageParams<'_>,
) -> StageRender {
    let selection = SelectionState::default();
    let mut layout_map = LayoutMap::new();
    draw_transcript(
        frame,
        &mut layout_map,
        TranscriptProps {
            stage: fixture.stage(
                ctx.theme,
                ctx.spinner_phase,
                ctx.round_started_at,
                StageParams {
                    focus_plane: FocusPlane::Composer,
                    ..params
                },
            ),
            messages: &fixture.messages,
            scroll: 0,
            selection: &selection,
            cell_selection: None,
            subagent_bar: None,
            hovered_step: None,
            focused_entry: None,
            layout: nuo_view::layout::Strategy::TurnBand,
            height_cache: None,
        },
    )
}

/// Three staged follow-ups, one of them an in-round steer.
fn queue_items() -> Vec<QueueItemProps> {
    vec![
        QueueItemProps {
            queued_at_ms: None,
            text: "Run architecture convergence tests next".to_string(),
            is_steer: true,
        },
        QueueItemProps {
            queued_at_ms: Some(super::super::fixtures::TS_BASE_MS + 12_000),
            text: "Then re-check the Paper palette specimens".to_string(),
            is_steer: false,
        },
        QueueItemProps {
            queued_at_ms: Some(super::super::fixtures::TS_BASE_MS + 18_000),
            text: "Finally, regenerate the changelog entry".to_string(),
            is_steer: false,
        },
    ]
}

/// A permission request with a real scope, a suggested scope and arguments —
/// the three things the sheet's body and footer read.
fn permission_request() -> PermissionRequest {
    PermissionRequest {
        id: "perm-1".to_string(),
        tool: "execute_command".to_string(),
        label: "Run workspace tests".to_string(),
        description: "Execute cargo nextest across ui-primitives and nuo".to_string(),
        arguments: r#"{"command":"cargo nextest run -p nuo-ui-primitives -p nuo"}"#.to_string(),
        scope: "cargo nextest *".to_string(),
        suggested_scope: Some("cargo nextest *".to_string()),
        elevation: false,
        one_off: false,
        origin: None,
        hazard: None,
        submission: None,
        preview: None,
    }
}

/// The `ask_user` request: one single-select question with two described
/// options.
fn ask_user_request() -> UserQuestionRequest {
    UserQuestionRequest {
        id: "q-1".to_string(),
        questions: vec![UserQuestion {
            header: Some("Palette".to_string()),
            question: "Apply palette-native running hues to all themes?".to_string(),
            options: vec![
                UserQuestionOption {
                    label: "Apply to all presets".to_string(),
                    description: Some("Zen, Midnight, Nord, Catppuccin, and Paper".to_string()),
                },
                UserQuestionOption {
                    label: "Zen only".to_string(),
                    description: Some("Keep other presets unchanged".to_string()),
                },
            ],
            multi_select: false,
        }],
        origin: None,
    }
}

/// Two questions, so the sheet paints its `1/2` pager and a second, already
/// answered row.
fn question_request() -> UserQuestionRequest {
    UserQuestionRequest {
        id: "q-2".to_string(),
        questions: vec![
            UserQuestion {
                header: Some("Scope".to_string()),
                question: "Which presets should the running-hue change cover?".to_string(),
                options: vec![
                    UserQuestionOption {
                        label: "All built-in presets".to_string(),
                        description: Some("Seven palettes, one pass".to_string()),
                    },
                    UserQuestionOption {
                        label: "Dark presets only".to_string(),
                        description: Some(
                            "Skip Paper, which needs its own contrast pass".to_string(),
                        ),
                    },
                    UserQuestionOption {
                        label: "Zen only".to_string(),
                        description: Some("Smallest change, easiest to review".to_string()),
                    },
                ],
                multi_select: false,
            },
            UserQuestion {
                header: Some("Verification".to_string()),
                question: "Which checks should run before the change lands?".to_string(),
                options: vec![
                    UserQuestionOption {
                        label: "Color purity firewall".to_string(),
                        description: Some("Semantic tokens only".to_string()),
                    },
                    UserQuestionOption {
                        label: "Text overflow firewall".to_string(),
                        description: Some("Column budget across widths".to_string()),
                    },
                ],
                multi_select: true,
            },
        ],
        origin: None,
    }
}

/// The Tools pane of the thread-context dialog: every installed tool with its
/// source, risk and enabled state.
pub fn tools_modal(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed_tab_body(frame, ctx);
    let snapshot = thread_context_snapshot();
    let mut scroll = 0usize;
    let mut info_scroll = 0usize;
    let _ = draw_tools_modal(
        frame,
        Some(&snapshot),
        0,
        &mut scroll,
        true,
        false,
        &mut info_scroll,
        ctx.theme,
    );
}

/// The MCP pane: one connected server with its tools, one that failed to
/// handshake (whose failure line is the point of the pane).
pub fn mcp_modal(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed_tab_body(frame, ctx);
    let snapshot = thread_context_snapshot();
    let mut scroll = 0usize;
    let _ = draw_mcp_modal(frame, Some(&snapshot), 0, &mut scroll, true, ctx.theme);
}

/// The Skills pane with one row expanded into its detail body.
pub fn skills_modal(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed_tab_body(frame, ctx);
    let snapshot = thread_context_snapshot();
    let mut scroll = 0usize;
    let _ = draw_skills_modal(frame, Some(&snapshot), 0, Some(0), &mut scroll, ctx.theme);
}

/// The Permissions pane: the cached "always allow" rules, each revocable.
pub fn permissions_manager(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed_tab_body(frame, ctx);
    let snapshot = thread_context_snapshot();
    let mut scroll = 0usize;
    let _ = draw_permissions_manager(frame, Some(&snapshot), 0, &mut scroll, ctx.theme);
}

/// The workspace trust manager: every domain's standing, one pending and one refused, so the
/// row vocabulary (`trusted` / `denied` / `new`) is visible in one frame (ADR-0290).
pub fn workspace_trust_modal(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed(frame, ctx);
    let snapshot = nuo_protocol::WorkspaceSecuritySnapshot {
        root: "/home/dev/projects/example".to_string(),
        mcp: nuo_protocol::security::WorkspaceTrustState::Trusted,
        skills: nuo_protocol::security::WorkspaceTrustState::Denied,
        hooks: nuo_protocol::security::WorkspaceTrustState::Changed,
        ..nuo_protocol::WorkspaceSecuritySnapshot::default()
    };
    let mut scroll = 0usize;
    let _ = draw_workspace_trust(
        frame,
        Some(&snapshot),
        2,
        &mut scroll,
        ctx.theme,
        Some(snapshot.root.as_str()),
    );
}

/// The port-forward share modal: an active tunnel with its token and local path.
pub fn port_modal(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed(frame, ctx);
    let _ = draw_port_modal(
        frame,
        43110,
        true,
        Some("9f2c7a41"),
        "/data/projects/nuo",
        Some("Tunnel is reachable from the tailnet."),
        false,
        ctx.theme,
    );
}

/// The armed-confirmation toast (a pending destructive action).
pub fn toast_armed(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let _ = paint_transcript(frame, &fixture, ctx, StageParams::default());
    draw_armed_toast(
        frame,
        "Press Enter again to drop the draft thread",
        ctx.theme,
    );
}

/// The copy-result toast in its failure state.
pub fn toast_copy(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let _ = paint_transcript(frame, &fixture, ctx, StageParams::default());
    draw_copy_toast(
        frame,
        "Clipboard unavailable in this terminal",
        true,
        ctx.theme,
    );
}

/// Paint the transcript under an **app** dialog and recess all of it: an app
/// surface blocks the whole frame, tab strip included (ADR-0288).
fn recessed(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let _ = paint_transcript(frame, &fixture, ctx, StageParams::default());
    recess_backdrop(frame, frame.area(), Recess::Dim, ctx.theme);
}

/// Paint the transcript under a **thread** dialog and recess only the tab body:
/// the tab strip above stays live, so it stays at full contrast (ADR-0288).
fn recessed_tab_body(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let render = paint_transcript(frame, &fixture, ctx, StageParams::default());
    let body = tab_body(frame.area(), render.tab_bar_rect);
    recess_backdrop(frame, body, Recess::Dim, ctx.theme);
}
