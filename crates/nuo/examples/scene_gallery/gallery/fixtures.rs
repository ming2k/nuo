//! Deterministic domain fixtures for every gallery scene.
//!
//! Each value here is a type the production renderers already consume —
//! `TranscriptMessage`, `TabBarProps`, `MonitoredThread`, `ContextPlanView`,
//! `TokenSourceReport`, a protocol `ThreadOverview` — never a presentation type
//! invented for preview. That is what makes a scene *production rendering over
//! realistic data* instead of a mock of it (`[INV-TUI-PREVIEW-02]`, ADR-0259).
//!
//! Every fixture is a pure function of constants: no `SystemTime::now()`, no
//! random ids, no filesystem reads. A frame rendered from these fixtures is
//! byte-identical across runs, which is what lets the companion snapshot test
//! (`crates/nuo/tests/scene_gallery_snapshot.rs`) assert on the painted grid.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use nuo::shell::keymap::Key;
use nuo::shell::overlays::dashboard::ConsoleLine;
use nuo::shell::overlays::diff_viewer::{DiffFileEntry, DiffViewerState, build_diff_lines};
use nuo::shell::overlays::telemetry::ContextUsageProps;
use nuo::shell::render::{FocusPlane, QueueBarProps, QueueItemProps, StageProps, TasksBarProps};
use nuo_protocol::context::{
    ContextPlanView, DriftBasis, PlannedBlockView, Position, PrefixDrift, Rank, Stability, Topic,
};
use nuo_protocol::{
    ContextTokenSnapshot, ContextTokenSource, McpServerInfo, ModelInfo, MonitoredThread,
    PermissionRuleInfo, RoundSummary, SkillInfo, ThreadActivity, ThreadContextSnapshot,
    ThreadHosting, ThreadOrigin, ThreadOverview, TokenSourceReport, TokenSourceRow,
    TokenSourceTotals, TokenTurn, ToolInfo,
};
use nuo_tool::{Role, ToolOutput};
use nuo_ui_primitives::theme::Theme;
use nuo_view::chrome::BackgroundTaskItem;
use nuo_view::model::document::{MessageKind, ToolStepStatus, TranscriptMessage};
use nuo_view::view_header::{
    SceneKind, TabBarItem, TabBarProps, TabStatus, ThreadContext, ViewHints,
};

/// The workspace every scene pretends to stand in. Tilde-shortened because
/// that is what the SceneBar paints (ADR-0268).
pub const WORKSPACE: &str = "~/projects/nuo";
/// The thread title the scene row carries in every transcript-shaped scene.
pub const SCENE_CONTEXT: &str = "Refactor color tokens";
/// A fixed wall-clock base for fixture timestamps (2025-11-20T09:58:40Z), so no
/// scene depends on when it was rendered.
pub const TS_BASE_MS: u64 = 1_763_650_320_000;
/// The model the fixtures converse with.
pub const MODEL: &str = "claude-sonnet-4-5";
/// The provider that serves [`MODEL`].
pub const PROVIDER: &str = "anthropic";

/// Client-global tab strip: one tab per lifecycle state, so the breathing
/// `Running` dot, the `Attention` marker, a succeeded tab and an idle tab are
/// all on screen at once.
pub fn tab_items() -> Vec<TabBarItem<'static>> {
    vec![
        TabBarItem::with_status(SCENE_CONTEXT, TabStatus::Running),
        TabBarItem::with_status("Review migration", TabStatus::Attention),
        TabBarItem::with_status("Benchmark parser", TabStatus::Succeeded),
        TabBarItem::with_status("dashboard", TabStatus::Idle),
    ]
}

/// The shared transcript: one exchange, then every terminal tool-step state
/// (`Ok`, `Denied`, `Failed`, `Cancelled`) plus the two live ones (`Running`
/// with a spinner, `Ingesting` with input bytes but no arguments yet).
pub fn running_transcript() -> Vec<TranscriptMessage> {
    let ts = TS_BASE_MS;

    let user = TranscriptMessage::new(
        Role::User,
        "Audit the running-state hues across all built-in themes and verify contrast.",
    )
    .with_round(1)
    .with_sent_at_ms(ts);

    let assistant = TranscriptMessage::new(
        Role::Assistant,
        "Updated every built-in theme to a palette-native, WCAG-AA legible running hue.",
    )
    .with_attribution(PROVIDER, MODEL)
    .with_effort(Some("high"))
    .with_round(1)
    .with_turn(1)
    .with_sent_at_ms(ts + 4_000);

    let mut edit_ok = TranscriptMessage::tool_step(
        "call-edit-2",
        "edit_text",
        r#"{"path":"crates/nuo-ui-primitives/src/theme/mod.rs"}"#,
    )
    .with_round(1)
    .with_turn(1)
    .with_sent_at_ms(ts + 4_000);
    edit_ok.finish_tool_step(
        "call-edit-2",
        "Updated running_fg tokens across 5 palettes",
        ToolOutput::text("Updated running_fg tokens across 5 palettes"),
        94,
    );

    let mut denied = TranscriptMessage::tool_step(
        "call-deny-3",
        "execute_command",
        r#"{"command":"git push --force"}"#,
    )
    .with_round(1)
    .with_turn(1)
    .with_sent_at_ms(ts + 4_000);
    if let MessageKind::ToolStep {
        status,
        duration_ms,
        ..
    } = &mut denied.kind
    {
        *status = ToolStepStatus::Denied;
        *duration_ms = Some(0);
    }

    let mut failed = TranscriptMessage::tool_step(
        "call-fail-4",
        "execute_command",
        r#"{"command":"cargo test --offline"}"#,
    )
    .with_round(1)
    .with_turn(1)
    .with_sent_at_ms(ts + 4_000);
    if let MessageKind::ToolStep {
        status,
        duration_ms,
        ..
    } = &mut failed.kind
    {
        *status = ToolStepStatus::Failed;
        *duration_ms = Some(420);
    }

    let mut cancelled =
        TranscriptMessage::tool_step("call-cancel-5", "search_text", r#"{"query":"RUNNING_HUE"}"#)
            .with_round(1)
            .with_turn(1)
            .with_sent_at_ms(ts + 4_000);
    cancelled.cancel_tool_step("call-cancel-5");

    let executing = TranscriptMessage::tool_step(
        "call-run-6",
        "execute_command",
        r#"{"command":"cargo nextest run -p nuo-ui-primitives"}"#,
    )
    .with_round(1)
    .with_turn(2)
    .with_sent_at_ms(ts + 8_000);

    let mut ingesting = TranscriptMessage::tool_step_announced("call-ingest-7", "edit_text")
        .with_round(1)
        .with_turn(2)
        .with_sent_at_ms(ts + 8_000);
    ingesting.set_tool_input_bytes(248);

    vec![
        user, assistant, edit_ok, denied, failed, cancelled, executing, ingesting,
    ]
}

/// Everything a stage-shaped scene needs, owned so a scene can borrow it into a
/// [`StageProps`] without a second allocation per frame.
pub struct StageFixture {
    /// The stream the scene paints.
    pub messages: Vec<TranscriptMessage>,
    /// Client-global tab strip.
    pub tab_items: Vec<TabBarItem<'static>>,
    /// Staged follow-ups (empty except where a scene exhibits the queue bar).
    pub queue: Vec<QueueItemProps>,
    /// Background tasks (empty except where a scene exhibits the tasks bar).
    pub tasks: Vec<BackgroundTaskItem>,
}

impl StageFixture {
    /// The running exchange with an empty queue and no background tasks: the
    /// baseline every overlay scene reuses so the sheet/toast/dialog is judged
    /// against a realistic, already-busy frame.
    pub fn running() -> Self {
        Self {
            messages: running_transcript(),
            tab_items: tab_items(),
            queue: Vec::new(),
            tasks: Vec::new(),
        }
    }

    /// The same exchange with a staged steer and a live background task, for the
    /// scene that exhibits the queue/tasks rows.
    pub fn browsing() -> Self {
        Self {
            messages: running_transcript(),
            tab_items: tab_items(),
            queue: vec![QueueItemProps {
                queued_at_ms: None,
                text: "Run architecture convergence tests next".to_string(),
                is_steer: true,
            }],
            tasks: vec![BackgroundTaskItem {
                id: "bg-1".to_string(),
                label: "cargo nextest".to_string(),
                running: true,
                started_at_ms: 0,
                duration_secs: Some(9),
                success: None,
                exit_code: None,
                dismissed: false,
            }],
        }
    }

    /// The client-global tab strip, with the breathing animation stepped by
    /// `spinner_phase`.
    pub fn tab_bar(&self, spinner_phase: usize) -> TabBarProps<'_> {
        TabBarProps {
            items: &self.tab_items,
            active_tab: 0,
            animation_ms: (spinner_phase as u64) * 100,
            unread_faults: 1,
            // The gallery previews *production* surfaces, so the dev badge is
            // always off here: a sandbox marker is process provenance, not a
            // renderer output (ADR-0295).
            dev_badge: false,
            help_key: Some(Key::F1),
            hover: None,
            hover_elapsed_ms: 0,
        }
    }

    /// Project this fixture into the shared stage chrome.
    ///
    /// The composer/model bar are deliberately *not* part of the returned props:
    /// they are painted from [`nuo::shell::render::StageRender::paint`] in the
    /// footer slot of the same frame, which is the production contract (ADR-0145,
    /// amended). A scene that painted them from the base palette would exhibit a
    /// bug instead of the product.
    pub fn stage<'a>(
        &'a self,
        theme: &'a Theme,
        spinner_phase: usize,
        round_started_at: Option<Instant>,
        params: StageParams<'a>,
    ) -> StageProps<'a> {
        let StageParams {
            activity,
            input,
            awaiting_permission,
            focus_plane,
            context_warn,
            can_back,
            unattended,
        } = params;
        StageProps {
            activity,
            backoff: None,
            awaiting_permission,
            spinner_phase,
            input,
            chrome_hidden: false,
            queue_bar: QueueBarProps {
                items: &self.queue,
                blocked: false,
                expand_key: Some(Key::ctrl('q')),
            },
            tasks_bar: TasksBarProps { tasks: &self.tasks },
            interrupt_key: Some(Key::ESC),
            page_hints: Some(ViewHints {
                kind: SceneKind::Thread,
                role: None,
                context: Some(SCENE_CONTEXT),
                context_warn,
                breadcrumbs: None,
                can_back,
                can_forward: false,
            }),
            tab_bar: Some(self.tab_bar(spinner_phase)),
            thread_context: Some(ThreadContext {
                role: Some("developer"),
                workspace: WORKSPACE,
                unattended,
                confined: !unattended,
            }),
            round_started_at,
            focus_plane,
            theme,
        }
    }
}

/// The per-scene knobs the stage fixture leaves to the scene itself.
pub struct StageParams<'a> {
    /// Activity-strip status word (`running`, `awaiting`, …).
    pub activity: &'a str,
    /// Current composer text.
    pub input: &'a str,
    /// Whether the permission sheet owns the footer slot.
    pub awaiting_permission: bool,
    /// Which peer plane owns the keyboard (ADR-0145).
    pub focus_plane: FocusPlane,
    /// Whether the scene row paints its warning context.
    pub context_warn: bool,
    /// Whether the scene row advertises a back affordance.
    pub can_back: bool,
    /// Whether the thread runs unattended (SceneBar flag).
    pub unattended: bool,
}

impl Default for StageParams<'_> {
    fn default() -> Self {
        Self {
            activity: "running",
            input: "",
            awaiting_permission: false,
            focus_plane: FocusPlane::Composer,
            context_warn: false,
            can_back: false,
            unattended: false,
        }
    }
}

/// A multi-file diff whose first file carries real added/removed lines, so the
/// change bars, syntax tint and review state all have something to show.
pub fn diff_state() -> DiffViewerState {
    let old = "\
pub const COLOR_SCHEMES: [ColorSchemePreset; 7] = [
    ColorSchemePreset::static_preset(\"zen\", \"Zen\", \"Quiet charcoal with sage accents\", false),
];
pub(crate) const RUNNING_HUE: Color = Color::Rgb(56, 222, 235);
";
    let new = "\
pub const COLOR_SCHEMES: [ColorSchemePreset; 7] = [
    ColorSchemePreset::static_preset(\"zen\", \"Zen\", \"Low-chroma charcoal with muted sage\", false),
];
// Palette-native running_fg: Zen #9A9FD1 (WCAG 7.88:1, 37% sat)
";
    let (lines, additions, deletions) = build_diff_lines(old, new);
    DiffViewerState {
        files: vec![
            DiffFileEntry {
                path: "crates/nuo-ui-primitives/src/theme/presets.rs".to_string(),
                op_label: "Modified",
                additions,
                deletions,
                reviewed: false,
                lines,
            },
            DiffFileEntry {
                path: "crates/nuo-ui-primitives/src/theme/mod.rs".to_string(),
                op_label: "Modified",
                additions: 42,
                deletions: 12,
                reviewed: true,
                lines: Vec::new(),
            },
        ],
        selected_file: 0,
        scroll: 0,
    }
}

/// Four fleet rows covering every thread lifecycle plus a lineage fork
/// (`thr-1e7d55` is a child of `thr-8f2a10`) and one dormant transcript.
pub fn dashboard_rows() -> Vec<MonitoredThread> {
    let now = TS_BASE_MS + 80_000;

    let mut r1 = MonitoredThread::empty("thr-8f2a10".to_string());
    r1.title = Some("Palette-native in-flight colors".to_string());
    r1.overview = "Replace neon cyan RUNNING_HUE across themes".to_string();
    r1.created_at = now - 620;
    r1.updated_at = now;
    r1.hosting = ThreadHosting::Hosted;
    r1.status = ThreadActivity::Running;
    r1.round = 3;
    r1.turn = Some(2);
    r1.output_tokens = 18_420;
    r1.elapsed_ms = 14_200;
    r1.current_tool = Some("execute_command".to_string());
    r1.activity = Some("Running cargo nextest".to_string());
    r1.project_root = "/data/projects/nuo".to_string();

    let mut r2 = MonitoredThread::empty("thr-4c9b22".to_string());
    r2.title = Some("Schema migration 0009".to_string());
    r2.overview = "Add durable index for role filters".to_string();
    r2.created_at = now - 1800;
    r2.updated_at = now - 45;
    r2.hosting = ThreadHosting::Hosted;
    r2.status = ThreadActivity::NeedsApproval;
    r2.round = 2;
    r2.turn = Some(1);
    r2.output_tokens = 9_110;
    r2.note = Some("Awaiting approval: execute_command".to_string());
    r2.project_root = "/data/projects/nuo".to_string();

    let mut r3 = MonitoredThread::empty("thr-1e7d55".to_string());
    r3.title = Some("VT parser fuzz harness".to_string());
    r3.overview = "Stress test SGR mouse sequences".to_string();
    r3.created_at = now - 3200;
    r3.updated_at = now - 190;
    r3.hosting = ThreadHosting::Hosted;
    r3.status = ThreadActivity::Failed;
    r3.round = 4;
    r3.output_tokens = 24_800;
    r3.note = Some("Provider stream closed unexpectedly".to_string());
    r3.parent_id = Some("thr-8f2a10".to_string());
    r3.origin = ThreadOrigin::Trunk;
    r3.project_root = "/data/projects/nuo".to_string();

    let mut r4 = MonitoredThread::empty("thr-9b0c11".to_string());
    r4.title = Some("Release notes v0.0.101".to_string());
    r4.overview = "Draft changelog summary".to_string();
    r4.created_at = now - 7200;
    r4.updated_at = now - 420;
    r4.hosting = ThreadHosting::Dormant;
    r4.status = ThreadActivity::Idle;
    r4.round = 1;
    r4.output_tokens = 3_400;
    r4.project_root = "/data/projects/nuo".to_string();

    vec![r1, r2, r3, r4]
}

/// One receipt line for the dashboard's console pane.
pub fn dashboard_console() -> Vec<ConsoleLine> {
    vec![ConsoleLine::Receipt {
        ok: true,
        target: Some(1),
        text: "palette-native running hue verified across 5 themes".to_string(),
    }]
}

/// Session-picker rows with one running trunk and two siblings, one of them a
/// child of the running session (the lineage tree renders the fork).
pub fn session_overviews() -> Vec<ThreadOverview> {
    let now = TS_BASE_MS + 80_000;
    vec![
        ThreadOverview {
            id: "thr-8f2a10".to_string(),
            title: Some("Palette-native in-flight colors".to_string()),
            overview: "Replace neon cyan RUNNING_HUE across themes".to_string(),
            created_at: now - 620,
            updated_at: now,
            message_count: 14,
            active: true,
            parent_id: None,
            origin: ThreadOrigin::Trunk,
            digest: None,
        },
        ThreadOverview {
            id: "thr-1e7d55".to_string(),
            title: Some("Nord elevated contrast check".to_string()),
            overview: "Verify WCAG AA on panel and raised surfaces".to_string(),
            created_at: now - 300,
            updated_at: now - 30,
            message_count: 6,
            active: false,
            parent_id: Some("thr-8f2a10".to_string()),
            origin: ThreadOrigin::Trunk,
            digest: None,
        },
        ThreadOverview {
            id: "thr-4c9b22".to_string(),
            title: Some("Schema migration 0009".to_string()),
            overview: "Add durable index for role filters".to_string(),
            created_at: now - 1800,
            updated_at: now - 120,
            message_count: 22,
            active: false,
            parent_id: None,
            origin: ThreadOrigin::Trunk,
            digest: None,
        },
    ]
}

/// The two sessions the picker paints with a live `[⠋ RUNNING]` badge.
pub fn running_sessions() -> HashSet<String> {
    let mut running = HashSet::new();
    running.insert("thr-8f2a10".to_string());
    running.insert("thr-1e7d55".to_string());
    running
}

/// One expanded lineage root for the picker.
pub fn expanded_sessions() -> HashSet<String> {
    let mut expanded = HashSet::new();
    expanded.insert("thr-8f2a10".to_string());
    expanded
}

/// A populated web-tool contract so the Search and Reader settings categories
/// render their configured values instead of the "not configured" fallback.
pub fn web_config() -> nuo_protocol::WebSearchConfigView {
    nuo_protocol::WebSearchConfigView {
        revision: 7,
        provider: nuo_protocol::WebSearchProvider::Exa,
        reader: nuo_protocol::WebReaderProvider::Jina,
        timeout_secs: 20,
        searxng_url: None,
        search_credential: nuo_protocol::WebCredentialStatus::Environment,
        reader_credential: nuo_protocol::WebCredentialStatus::Stored,
        capabilities: Vec::new(),
    }
}

/// A four-block instruction plan: two frame blocks (frozen identity and route
/// ordering) and two body blocks, one of which is deliberately inactive so the
/// "declared but contributed nothing" column has a row.
pub fn context_plan() -> ContextPlanView {
    let block = |id: &str,
                 topic: Topic,
                 rank: Rank,
                 position: Position,
                 stability: Stability,
                 tokens: usize,
                 active: bool,
                 body: &str| PlannedBlockView {
        id: id.to_string(),
        topic,
        rank,
        position,
        stability,
        tokens,
        elision: None,
        active,
        inactive_reason: (!active).then(|| "no skill catalog in this workspace".to_string()),
        body: active.then(|| body.to_string()),
        digest: if active {
            format!(
                "[{:016x}]",
                (tokens as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            )
        } else {
            String::new()
        },
    };

    ContextPlanView {
        blocks: vec![
            block(
                "agent.identity",
                Topic::Identity,
                Rank::Directive,
                Position::Frame,
                Stability::Frozen,
                412,
                true,
                "You are Nuo, a terminal-native coding agent.",
            ),
            block(
                "policy.precedence",
                Topic::Precedence,
                Rank::Directive,
                Position::Frame,
                Stability::Frozen,
                268,
                true,
                "A direct user instruction outranks a repository rule; a repository rule outranks a default.",
            ),
            block(
                "project.authority",
                Topic::ProjectAuthority,
                Rank::Directive,
                Position::Body,
                Stability::Workspace,
                1_842,
                true,
                "# AGENTS.md\nBuild with cargo nextest; never bypass the color firewall.",
            ),
            block(
                "skill.catalog",
                Topic::SkillCapability,
                Rank::Reference,
                Position::Body,
                Stability::Workspace,
                0,
                false,
                "",
            ),
        ],
        fixed_tokens: 680,
        notices: Vec::new(),
        drift: PrefixDrift::Suffix {
            blocks: vec!["project.authority".to_string()],
        },
        drift_basis: DriftBasis::PreviousRequest,
        baseline_drift: Default::default(),
        epoch: Some(3),
        window_tokens: 200_000,
        instructions_ceiling_tokens: 8_000,
        estimate: None,
    }
}

/// The token ledger behind the Thread Stats and Session Trace scenes: one
/// provider/model row with two measured turns, plus the durable round summary
/// the trace's L1 list reads.
pub fn token_report() -> TokenSourceReport {
    let totals = TokenSourceTotals {
        reported_tokens: 62_400,
        estimated_tokens: 0,
        prompt_tokens: 48_200,
        completion_tokens: 14_200,
        cache_write_tokens: 9_800,
        cache_read_tokens: 31_400,
        cache_miss_tokens: 2_100,
        reasoning_tokens: 0,
    };
    TokenSourceReport {
        rows: vec![TokenSourceRow {
            provider: PROVIDER.to_string(),
            model: MODEL.to_string(),
            totals,
            turns: vec![
                TokenTurn {
                    round: 1,
                    turn: 1,
                    reported: true,
                    prompt_tokens: 22_400,
                    completion_tokens: 6_100,
                    total_tokens: 28_500,
                    cache_write_tokens: 9_800,
                    cache_read_tokens: 12_600,
                    cache_miss_tokens: 0,
                    reasoning_tokens: 0,
                },
                TokenTurn {
                    round: 1,
                    turn: 2,
                    reported: true,
                    prompt_tokens: 25_800,
                    completion_tokens: 8_100,
                    total_tokens: 33_900,
                    cache_write_tokens: 0,
                    cache_read_tokens: 18_800,
                    cache_miss_tokens: 2_100,
                    reasoning_tokens: 0,
                },
            ],
            requests: Vec::new(),
        }],
        grand_total: totals,
        round_summaries: vec![RoundSummary {
            round: 1,
            output_tokens: 14_200,
            duration_ms: 41_200,
            paused_ms: 8_400,
            generation_ms: 24_900,
            session_revision: 12,
        }],
    }
}

/// The durable round summaries keyed the way the trace renders them.
pub fn round_summaries() -> HashMap<u64, RoundSummary> {
    token_report()
        .round_summaries
        .into_iter()
        .map(|summary| (summary.round, summary))
        .collect()
}

/// The context-space readout shared by both telemetry scenes.
pub fn context_usage() -> ContextUsageProps {
    ContextUsageProps {
        snapshot: Some(ContextTokenSnapshot::new(48_200, ContextTokenSource::Api)),
        window_tokens: Some(200_000),
        draft_content_tokens: 120,
        draft_tokens: 140,
    }
}

/// One session's tool, permission, skill and MCP picture, shaped exactly as the
/// harness sends it for the thread-context dialog. Every pane of that dialog
/// reads this one snapshot, so the gallery synthesizes one and renders four
/// panes from it.
pub fn thread_context_snapshot() -> ThreadContextSnapshot {
    ThreadContextSnapshot {
        model: ModelInfo {
            provider: PROVIDER.to_string(),
            model: MODEL.to_string(),
            display_name: "Claude Sonnet 4.5".to_string(),
            context_window: 200_000,
            api_key_ready: true,
            description: "Balanced reasoning and speed for long refactors.".to_string(),
            capabilities: vec!["tool calling".to_string(), "reasoning".to_string()],
        },
        tools: vec![
            ToolInfo {
                name: "execute_command".to_string(),
                description: "Run a shell command in the workspace.".to_string(),
                enabled: true,
                source: "builtin".to_string(),
                parameters: Some(r#"{"command":"string","timeout_secs":"number?"}"#.to_string()),
                risk: Some("high".to_string()),
                requires_user: true,
                requires_vision: false,
            },
            ToolInfo {
                name: "edit_text".to_string(),
                description: "Replace an exact text block in a file.".to_string(),
                enabled: true,
                source: "builtin".to_string(),
                parameters: Some(r#"{"path":"string","old":"string","new":"string"}"#.to_string()),
                risk: Some("medium".to_string()),
                requires_user: true,
                requires_vision: false,
            },
            ToolInfo {
                name: "fetch_screenshot".to_string(),
                description: "Capture a browser screenshot for visual review.".to_string(),
                enabled: false,
                source: "mcp:playwright".to_string(),
                parameters: None,
                risk: None,
                requires_user: false,
                requires_vision: true,
            },
            ToolInfo {
                name: "search_text".to_string(),
                description: "Search file contents by literal or regex.".to_string(),
                enabled: true,
                source: "builtin".to_string(),
                parameters: Some(r#"{"query":"string","path":"string?"}"#.to_string()),
                risk: Some("low".to_string()),
                requires_user: false,
                requires_vision: false,
            },
        ],
        permissions: vec![
            PermissionRuleInfo {
                tool: "execute_command".to_string(),
                scope: "cargo nextest *".to_string(),
            },
            PermissionRuleInfo {
                tool: "search_text".to_string(),
                scope: "*".to_string(),
            },
        ],
        skills: vec![
            SkillInfo {
                name: "release-notes".to_string(),
                description: "Draft and validate a changelog entry against the ADR set."
                    .to_string(),
                version: Some("1.4.0".to_string()),
                enabled: true,
                source: "repo".to_string(),
                quarantined: false,
                tags: vec!["release".to_string(), "docs".to_string()],
            },
            SkillInfo {
                name: "palette-audit".to_string(),
                description: "Check every palette against the semantic token roles.".to_string(),
                version: Some("0.9.2".to_string()),
                enabled: true,
                source: "user".to_string(),
                quarantined: false,
                tags: vec!["theme".to_string(), "contrast".to_string()],
            },
        ],
        mcp: vec![
            McpServerInfo {
                name: "playwright".to_string(),
                connected: true,
                disabled: false,
                failure: None,
                tool_names: vec!["fetch_screenshot".to_string(), "click_element".to_string()],
            },
            McpServerInfo {
                name: "linear".to_string(),
                connected: false,
                disabled: false,
                failure: Some("handshake timed out after 10s".to_string()),
                tool_names: Vec::new(),
            },
        ],
    }
}
