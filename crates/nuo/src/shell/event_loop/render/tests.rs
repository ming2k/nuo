use super::project_tab_items;
use super::projection::project_tab_status;
use crate::shell::app::workspaces::UnseenOutcome;
use crate::shell::event_loop::actions::tabs::activate_tab_at_index;
use crate::shell::event_loop::mutations::{AppMutation, ChromeEdit};
use crate::shell::event_loop::runtime::UiRuntime;
use crate::shell::render::{TabBarItem, TabStatus};
use crate::shell::surfaces::{ClientTab, SceneKind};
use crate::shell::tests::new_app_for_relay_tests;

fn monitored_row(id: &str, status: nuo_protocol::ThreadActivity) -> nuo_protocol::MonitoredThread {
    nuo_protocol::MonitoredThread {
        id: id.to_string(),
        title: None,
        overview: String::new(),
        created_at: 100,
        updated_at: 100,
        message_count: 1,
        hosting: nuo_protocol::ThreadHosting::Hosted,
        status,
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
    }
}

#[test]
fn non_thread_tabs_always_project_idle() {
    let mut app = new_app_for_relay_tests();
    app.session.running_sessions.insert("t-1".to_string());
    app.human
        .pending_permissions
        .push("t-1", nuo_tool::PermissionRequest::default());

    assert_eq!(
        project_tab_status(&app, &ClientTab::dashboard()),
        TabStatus::Idle
    );
    assert_eq!(
        project_tab_status(&app, &ClientTab::settings()),
        TabStatus::Idle
    );
}

#[test]
fn scene_projection_produces_titles_and_prioritizes_status_without_stale_host_running() {
    let mut app = new_app_for_relay_tests();
    app.open_tab(ClientTab::thread("t-fg", Some("FG")));
    app.open_tab(ClientTab::thread("t-bg-run", Some("BG Run")));
    app.open_tab(ClientTab::thread("t-bg-attn", Some("BG Attn")));
    app.open_tab(ClientTab::thread("t-bg-done", Some("BG Done")));
    app.open_tab(ClientTab::thread("t-bg-ok", Some("BG Ok")));
    app.open_tab(ClientTab::thread("t-bg-fail", Some("BG Fail")));
    app.open_tab(ClientTab::thread("sess-01a2b3c4", None::<String>));
    app.open_tab(ClientTab::thread("t-host-titled", None::<String>));
    app.open_tab(ClientTab::thread("t-cold-fail", Some("Cold Fail")));
    app.open_tab(ClientTab::dashboard());
    app.open_tab(ClientTab::settings());

    // Foreground thread is running AND awaiting permission → Attention wins.
    app.session.running_sessions.insert("t-fg".to_string());
    app.human
        .pending_permissions
        .push("t-fg", nuo_tool::PermissionRequest::default());

    // Background thread actively running.
    app.session.running_sessions.insert("t-bg-run".to_string());

    // Background thread awaiting user via its resident ThreadInstance phase.
    app.threads
        .register("t-bg-attn", 1, nuo_protocol::ThreadPhase::Ready)
        .set_phase(Some(nuo_view::phase::Phase::AwaitingUser));
    app.session
        .subscribed_threads
        .insert("t-bg-attn".to_string());

    // Subscribed thread that just finished locally (`is_responding() == false`),
    // while `host_sessions` still lags one tick behind with `Running`.
    app.threads
        .register("t-bg-done", 1, nuo_protocol::ThreadPhase::Ready);
    app.session
        .subscribed_threads
        .insert("t-bg-done".to_string());

    // Subscribed background threads with unseen Succeeded / Failed outcomes.
    app.threads
        .register("t-bg-ok", 1, nuo_protocol::ThreadPhase::Ready);
    app.session
        .unseen_outcomes
        .insert("t-bg-ok".to_string(), UnseenOutcome::Succeeded);
    app.threads
        .register("t-bg-fail", 1, nuo_protocol::ThreadPhase::Ready);
    app.session
        .unseen_outcomes
        .insert("t-bg-fail".to_string(), UnseenOutcome::Failed);

    let mut host_titled = monitored_row("t-host-titled", nuo_protocol::ThreadActivity::Idle);
    host_titled.title = Some("Monitor Derived Title".to_string());

    app.session.host_sessions = vec![
        monitored_row("t-bg-done", nuo_protocol::ThreadActivity::Running),
        monitored_row("sess-01a2b3c4", nuo_protocol::ThreadActivity::Running),
        host_titled,
        monitored_row("t-cold-fail", nuo_protocol::ThreadActivity::Failed),
    ];

    let items = project_tab_items(&app);
    assert_eq!(
        items,
        vec![
            TabBarItem::with_status("FG", TabStatus::Attention),
            TabBarItem::with_status("BG Run", TabStatus::Running),
            TabBarItem::with_status("BG Attn", TabStatus::Attention),
            TabBarItem::with_status("BG Done", TabStatus::Idle),
            TabBarItem::with_status("BG Ok", TabStatus::Succeeded),
            TabBarItem::with_status("BG Fail", TabStatus::Failed),
            TabBarItem::with_status("new thread", TabStatus::Running),
            TabBarItem::with_status("Monitor Derived Title", TabStatus::Idle),
            TabBarItem::with_status("Cold Fail", TabStatus::Failed),
            TabBarItem::with_status("dashboard", TabStatus::Idle),
            TabBarItem::with_status("settings", TabStatus::Idle),
        ]
    );
}

#[test]
fn background_round_outcomes_record_unseen_status_and_clear_when_viewed_or_restarted() {
    let mut app = new_app_for_relay_tests();
    let runtime = UiRuntime::minimal_for_test();

    app.open_tab(ClientTab::thread("t-a", Some("Alpha")));
    app.open_tab(ClientTab::thread("t-b", Some("Beta")));
    app.open_tab(ClientTab::thread("t-c", Some("Gamma")));
    // Make t-a the viewed foreground tab.
    app.surfaces.surfaces.select_tab(0);
    app.activate_thread_workspace("t-a");
    app.threads
        .register("t-b", 1, nuo_protocol::ThreadPhase::Ready);
    app.threads
        .register("t-c", 1, nuo_protocol::ThreadPhase::Ready);

    // 1. Background thread t-b completes cleanly → Succeeded (and requests repaint).
    let dirty_b = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::ChromeEdit {
            thread_id: Some("t-b".to_string()),
            edit: ChromeEdit::RoundCompleted(nuo_protocol::RoundSummary::default()),
        },
    );
    assert!(
        dirty_b,
        "background RoundCompleted must trigger TabBar repaint"
    );
    assert_eq!(project_tab_items(&app)[1].status, TabStatus::Succeeded);

    // 2. Background thread t-c fails → Failed (and requests repaint).
    let dirty_c = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::ChromeEdit {
            thread_id: Some("t-c".to_string()),
            edit: ChromeEdit::RoundFailed,
        },
    );
    assert!(
        dirty_c,
        "background RoundFailed must trigger TabBar repaint"
    );
    assert_eq!(project_tab_items(&app)[2].status, TabStatus::Failed);

    // 3. Foreground viewed thread t-a completes → stays Idle (user is already viewing it).
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::ChromeEdit {
            thread_id: Some("t-a".to_string()),
            edit: ChromeEdit::RoundCompleted(nuo_protocol::RoundSummary::default()),
        },
    );
    assert_eq!(project_tab_items(&app)[0].status, TabStatus::Idle);

    // 4. Switching to t-b acknowledges and clears its Succeeded status immediately.
    app.surfaces.surfaces.select_tab(1);
    app.activate_thread_workspace("t-b");
    assert_eq!(project_tab_items(&app)[1].status, TabStatus::Idle);

    // 5. Starting a new round on t-c clears its unseen Failed status and shows Running.
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::ChromeEdit {
            thread_id: Some("t-c".to_string()),
            edit: ChromeEdit::RoundLifecycle {
                round_count: 2,
                running: true,
                can_retry: false,
            },
        },
    );
    assert_eq!(project_tab_items(&app)[2].status, TabStatus::Running);
    assert!(!app.session.unseen_outcomes.contains_key("t-c"));
}

#[test]
fn foreground_thread_finishing_or_failing_while_on_dashboard_records_unseen_and_clears_on_return() {
    let mut app = new_app_for_relay_tests();
    let runtime = UiRuntime::minimal_for_test();

    app.open_tab(ClientTab::thread("t-fg", Some("Main")));
    app.activate_thread_workspace("t-fg");
    // User switches to Dashboard; `t-fg` remains the resident foreground thread
    // in `app.threads`, but is NO LONGER the viewed tab.
    app.open_tab(ClientTab::dashboard());
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 1);

    // 1. Round completes while user is on Dashboard → Succeeded.
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::ChromeEdit {
            thread_id: Some("t-fg".to_string()),
            edit: ChromeEdit::RoundCompleted(nuo_protocol::RoundSummary::default()),
        },
    );
    assert_eq!(project_tab_items(&app)[0].status, TabStatus::Succeeded);

    // 2. Clicking back to tab 0 (`id == viewed_session_id`) clears the unseen outcome.
    activate_tab_at_index(&mut app, 0, &runtime, "t-fg");
    assert_eq!(project_tab_items(&app)[0].status, TabStatus::Idle);

    // 3. Switch to Dashboard again and fail via ThreadPhase::Failed → Failed.
    activate_tab_at_index(&mut app, 1, &runtime, "t-fg");
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::SessionPhase {
            thread_id: Some("t-fg".to_string()),
            phase: nuo_protocol::ThreadPhase::Failed {
                code: None,
                message: "boom".to_string(),
            },
        },
    );
    assert_eq!(project_tab_items(&app)[0].status, TabStatus::Failed);

    // 4. Returning to tab 0 clears Failed.
    activate_tab_at_index(&mut app, 0, &runtime, "t-fg");
    assert_eq!(project_tab_items(&app)[0].status, TabStatus::Idle);
}

#[test]
fn cold_unsubscribed_background_tab_records_succeeded_and_failed_from_host_sessions() {
    let mut app = new_app_for_relay_tests();
    let runtime = UiRuntime::minimal_for_test();

    app.open_tab(ClientTab::thread("t-fg", Some("FG")));
    app.open_tab(ClientTab::thread("t-cold-ok", Some("Cold Ok")));
    app.open_tab(ClientTab::thread("t-cold-err", Some("Cold Err")));
    app.surfaces.surfaces.select_tab(0);
    app.activate_thread_workspace("t-fg");

    // Snapshot 1: both cold tabs are Running on the server.
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::HostSessions(vec![
            monitored_row("t-cold-ok", nuo_protocol::ThreadActivity::Running),
            monitored_row("t-cold-err", nuo_protocol::ThreadActivity::Running),
        ]),
    );
    let items1 = project_tab_items(&app);
    assert_eq!(items1[1].status, TabStatus::Running);
    assert_eq!(items1[2].status, TabStatus::Running);

    // Snapshot 2: one completes (`Idle`), one fails (`Failed`).
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::HostSessions(vec![
            monitored_row("t-cold-ok", nuo_protocol::ThreadActivity::Idle),
            monitored_row("t-cold-err", nuo_protocol::ThreadActivity::Failed),
        ]),
    );
    let items2 = project_tab_items(&app);
    assert_eq!(items2[1].status, TabStatus::Succeeded);
    assert_eq!(items2[2].status, TabStatus::Failed);
}

/// The review is a **body**: the frame keeps its head band while it is mounted,
/// and the composer slot is not painted behind it.
///
/// This is the pixel half of `[INV-TRUST-19]`. A frame-level guard would pass a
/// state-only test while hiding the tab strip the user needs to leave a review
/// parked, so the assertion has to run on the grid.
#[test]
fn the_trust_review_paints_beneath_the_head_band_and_over_no_composer() {
    let mut app = new_app_for_relay_tests();
    app.open_tab(ClientTab::thread("t-review", Some("Review")));
    app.activate_thread_workspace("t-review");
    app.threads.fg_mut().trust_review = Some(
        crate::shell::trust_review::TrustReviewState::mounted(
            &nuo_protocol::WorkspaceSecuritySnapshot {
                root: "/tmp/proj".to_string(),
                instructions: nuo_protocol::WorkspaceTrustState::Changed,
                ..Default::default()
            },
        )
        .expect("changed instructions must gate"),
    );

    let mut terminal = graticule::TestTerminal::new(90, 24);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "t-review");
    });
    let width = 90usize;
    let row = |y: usize| -> String {
        terminal.buffer().cells()[y * width..(y + 1) * width]
            .iter()
            .map(|c| c.symbol.as_str())
            .collect()
    };

    // The head band survives: Tier 1 carries the tab, Tier 2 the thread's scene.
    let header: String = (0..2).map(&row).collect::<Vec<_>>().join("\n");
    assert!(
        header.contains("Review"),
        "the tab strip must stay painted above the review:\n{header}"
    );
    // The card is on the body.
    let body: String = (2..24).map(row).collect::<Vec<_>>().join("\n");
    assert!(
        body.contains("Workspace trust") && body.contains("Enter trust"),
        "the review card must be the body:\n{body}"
    );
    // No composer behind it: the draft prompt and the hint row are absent.
    assert!(
        !body.contains("›") && !body.contains("Enter send"),
        "a decision with a live draft field behind it is a decision that can be typed past:\n{body}"
    );
}

#[test]
fn subagent_scene_projects_focused_subagent_description_as_tab_title() {
    let mut app = new_app_for_relay_tests();
    app.open_tab(ClientTab::thread("t-fg", Some("Parent Thread")));
    app.activate_thread_workspace("t-fg");

    let subagent_msg = nuo_view::model::document::TranscriptMessage::tool_step(
        "call-sub-1",
        "spawn_agent",
        r#"{"description":"Audit SQL indexes","role":"reviewer"}"#,
    );
    app.threads.fg_mut().messages.push(subagent_msg);
    app.threads
        .fg_mut()
        .focus_stack
        .push(crate::shell::app::ZoomFrame {
            call_id: "call-sub-1".to_string(),
            saved_scroll: crate::shell::app::ScrollSnapshot {
                offset: 0,
                follow_bottom: true,
            },
        });
    app.surfaces.surfaces.switch_scene(SceneKind::Subagent);

    let items = project_tab_items(&app);
    assert_eq!(items[0].title, "Audit SQL indexes");
}

/// The chrome-hiding decision is the scene's own capability, not a literal set.
///
/// The regression this pins is structural: the set `Dashboard | Settings |
/// CommandLog | Diff` used to be written out at seven call sites, so adding a
/// scene left the composer measured behind a body that never draws one. The
/// enum now declares the answer once (`SceneKind::is_chat_pane`); this test
/// exists so the shell cannot quietly re-inline it.
#[test]
fn the_shell_routes_chrome_from_the_scene_capability() {
    let sources = [
        include_str!("../render.rs"),
        include_str!("../../modal_keys.rs"),
        include_str!("../../input/router.rs"),
    ];
    for source in sources {
        for forbidden in [
            "SceneKind::Dashboard | SceneKind::Settings | SceneKind::CommandLog",
            "SceneKind::Dashboard\n                | SceneKind::Settings",
        ] {
            assert!(
                !source.contains(forbidden),
                "a literal full-screen scene set reappeared; use `SceneKind::is_chat_pane`: {forbidden}"
            );
        }
    }
}

/// A tab that owes a workspace-trust decision is `Attention` even in the
/// background: the tab strip is how a parked review stays discoverable, and
/// `Idle` is the one status that promises there is nothing to do.
#[test]
fn a_tab_awaiting_a_trust_decision_projects_attention_even_in_the_background() {
    let mut app = new_app_for_relay_tests();
    app.open_tab(ClientTab::thread("t-review", Some("Review")));
    app.open_tab(ClientTab::thread("t-other", Some("Other")));
    app.activate_thread_workspace("t-review");
    app.threads.fg_mut().trust_review = Some(
        crate::shell::trust_review::TrustReviewState::mounted(
            &nuo_protocol::WorkspaceSecuritySnapshot {
                root: "/tmp/proj".to_string(),
                instructions: nuo_protocol::WorkspaceTrustState::Changed,
                ..Default::default()
            },
        )
        .expect("changed instructions must gate"),
    );

    // Viewed: the review is on screen.
    assert_eq!(
        project_tab_status(&app, &ClientTab::thread("t-review", Some("Review"))),
        TabStatus::Attention
    );
    // Backgrounded: the pending decision is still owed, so the pill still says so.
    app.activate_thread_workspace("t-other");
    assert_eq!(
        project_tab_status(&app, &ClientTab::thread("t-review", Some("Review"))),
        TabStatus::Attention,
        "a parked review must not paint as idle"
    );
}

#[test]
fn untitled_thread_tabs_use_human_labels_without_uuid_fragments() {
    // ADR-0268 `[INV-HEAD-12]`: untitled thread tabs project `new thread` (and
    // `new thread 2`, `new thread 3`, … only when multiple untitled tabs are
    // open simultaneously), never random UUID hex tails.
    let mut app = new_app_for_relay_tests();
    app.open_tab(ClientTab::thread(
        "0196a1b2-0000-7000-8000-deadbeef7db7",
        None::<String>,
    ));
    app.open_tab(ClientTab::thread(
        "0196a1b2-0000-7000-8000-cafebabe1234",
        Some("Fix auth"),
    ));
    app.open_tab(ClientTab::thread(
        "0196a1b2-0000-7000-8000-feedface5678",
        None::<String>,
    ));
    app.open_tab(ClientTab::dashboard());
    app.open_tab(ClientTab::thread(
        "0196a1b2-0000-7000-8000-1122334499aa",
        None::<String>,
    ));

    let items = project_tab_items(&app);
    let titles: Vec<&str> = items.iter().map(|i| i.title.as_ref()).collect();
    assert_eq!(
        titles,
        vec![
            "new thread",
            "Fix auth",
            "new thread 2",
            "dashboard",
            "new thread 3",
        ]
    );
    for t in &titles {
        assert!(
            !t.contains("thread#") && !t.contains("7db7") && !t.contains("5678"),
            "tab titles must not leak UUID hex tails: {titles:?}"
        );
    }

    // Once the first untitled thread receives an authentic title, remaining
    // untitled tabs renumber cleanly so the first untitled one is `new thread`.
    app.update_tab_title(
        "0196a1b2-0000-7000-8000-deadbeef7db7",
        "Investigate startup race",
    );
    let updated: Vec<String> = project_tab_items(&app)
        .into_iter()
        .map(|i| i.title.into_owned())
        .collect();
    assert_eq!(
        updated,
        vec![
            "Investigate startup race",
            "Fix auth",
            "new thread",
            "dashboard",
            "new thread 2",
        ]
    );

    // Command Palette / `[▾]` Tab Overview shares the exact same UUID-free projection.
    let palette_ctx = crate::shell::palette::PaletteContext::capture(&app);
    let palette_labels: Vec<&str> = palette_ctx.tabs.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(
        palette_labels,
        vec![
            "Investigate startup race",
            "Fix auth",
            "new thread",
            "Dashboard",
            "new thread 2",
        ]
    );
}

#[test]
fn subagent_scene_renders_role_token_in_brand_bold_end_to_end() {
    let mut app = new_app_for_relay_tests();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;
    app.open_tab(ClientTab::thread("t-fg", Some("Parent Thread")));
    app.activate_thread_workspace("t-fg");

    let mut subagent_msg = nuo_view::model::document::TranscriptMessage::tool_step(
        "call-sub-1",
        "spawn_agent",
        r#"{"description":"Audit SQL indexes","role":"reviewer"}"#,
    );
    subagent_msg.push_subagent_event(
        &nuo_tool::SubagentEvent::Started {
            profile: "reviewer".to_string(),
        },
        &app.session.tui_config,
    );
    app.threads.fg_mut().messages.push(subagent_msg);
    app.threads
        .fg_mut()
        .focus_stack
        .push(crate::shell::app::ZoomFrame {
            call_id: "call-sub-1".to_string(),
            saved_scroll: crate::shell::app::ScrollSnapshot {
                offset: 0,
                follow_bottom: true,
            },
        });
    app.surfaces.surfaces.switch_scene(SceneKind::Subagent);

    let mut terminal = graticule::TestTerminal::new(80, 24);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "t-fg");
    });
    let row1_cells = &terminal.buffer().cells()[80..160];
    let row1: String = row1_cells.iter().map(|c| c.symbol.as_str()).collect();
    assert!(
        row1.contains("REVIEWER  Audit SQL indexes") && !row1.contains("[REVIEWER]"),
        "chromatic Subagent SceneBar renders bare role token: {row1:?}"
    );
    let role_col = row1.find("REVIEWER").unwrap();
    assert_eq!(
        row1_cells[role_col].style.fg,
        app.surfaces.theme.brand(),
        "Subagent role token must paint in brand tone"
    );
    assert!(
        row1_cells[role_col]
            .style
            .add
            .contains(graticule::Modifier::BOLD),
        "Subagent role token must be bold"
    );
}

#[test]
fn needs_provider_triggers_for_synced_zero_connection_installs() {
    use super::{has_keyed_provider, project_landing_guidance};
    use crate::shell::render::LandingGuidance;

    let mut app = new_app_for_relay_tests();
    app.link.phase = crate::shell::app::state::ClientLinkPhase::Connected {
        server_id: "srv-1".to_string(),
    };
    app.session.server_phase = nuo_protocol::ServerPhase::Ready;
    app.threads.session_phase = nuo_protocol::ThreadPhase::Ready;

    // Before the first ProviderPicker snapshot lands: suppress false blocker.
    assert!(!app.surfaces.provider_picker_synced);
    assert!(has_keyed_provider(
        app.surfaces.provider_picker_synced,
        &app.surfaces.provider_picker,
        &app.surfaces.key_status,
    ));
    assert_eq!(project_landing_guidance(&app), LandingGuidance::Tour);

    // After server delivers an empty ProviderPicker snapshot (0 connections):
    // NeedsProvider MUST surface rather than staying hidden behind rows.is_empty().
    let runtime = UiRuntime::minimal_for_test();
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::ProviderPicker(nuo_protocol::ProviderPickerSnapshot::default()),
    );
    assert!(app.surfaces.provider_picker_synced);
    assert!(!has_keyed_provider(
        app.surfaces.provider_picker_synced,
        &app.surfaces.provider_picker,
        &app.surfaces.key_status,
    ));
    assert_eq!(
        project_landing_guidance(&app),
        LandingGuidance::NeedsProvider
    );

    // A configured connection without a ready key still blocks; once key_ready
    // becomes true the tour resumes.
    let mut row = nuo_protocol::ProviderPickerRow {
        id: "openai".to_string(),
        name: "OpenAI".to_string(),
        provider: "openai".to_string(),
        protocol: "openai-responses".to_string(),
        base_url: String::new(),
        headers: std::collections::BTreeMap::new(),
        key_ready: false,
        model: "gpt-5".to_string(),
        models: vec!["gpt-5".to_string()],
        model_info: Vec::new(),
        last_used_ms: None,
        builtin: false,
        auth: nuo_protocol::ConnectionAuth::Static,
    };
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::ProviderPicker(nuo_protocol::ProviderPickerSnapshot {
            default_id: "openai".to_string(),
            rows: vec![row.clone()],
        }),
    );
    assert_eq!(
        project_landing_guidance(&app),
        LandingGuidance::NeedsProvider
    );

    row.key_ready = true;
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        AppMutation::ProviderPicker(nuo_protocol::ProviderPickerSnapshot {
            default_id: "openai".to_string(),
            rows: vec![row],
        }),
    );
    assert_eq!(project_landing_guidance(&app), LandingGuidance::Tour);
}

#[test]
fn project_carousel_active_gates_on_scene_overlay_and_guidance() {
    use super::project_carousel_active;

    let mut app = new_app_for_relay_tests();
    app.link.phase = crate::shell::app::state::ClientLinkPhase::Connected {
        server_id: "srv-1".to_string(),
    };
    app.session.server_phase = nuo_protocol::ServerPhase::Ready;
    app.threads.session_phase = nuo_protocol::ThreadPhase::Ready;

    // Empty Thread scene + Tour guidance → carousel rotates.
    assert!(project_carousel_active(&app));

    // Fullscreen Dashboard/Settings scene → carousel MUST NOT wake/rotate.
    app.surfaces.surfaces.switch_scene(SceneKind::Dashboard);
    assert!(!project_carousel_active(&app));
    app.surfaces.surfaces.switch_scene(SceneKind::Settings);
    assert!(!project_carousel_active(&app));
    app.surfaces.surfaces.switch_scene(SceneKind::Thread);
    assert!(project_carousel_active(&app));

    // Open overlay → suppressed.
    app.open_dialog(crate::shell::surfaces::DialogKind::Help);
    assert!(!project_carousel_active(&app));
    app.dismiss_active_dialog();
    assert!(project_carousel_active(&app));

    // NeedsProvider blocker (non-rotating) → suppressed.
    app.surfaces.provider_picker_synced = true;
    assert!(!project_carousel_active(&app));
    app.surfaces.provider_picker_synced = false;
    assert!(project_carousel_active(&app));

    // Non-empty thread → suppressed.
    app.threads
        .messages
        .push(nuo_view::model::document::TranscriptMessage::new(
            nuo_tool::Role::User,
            "hello",
        ));
    assert!(!project_carousel_active(&app));
}

#[test]
fn carousel_keys_reflect_live_keymap_overrides() {
    use super::project_carousel_keys;
    use std::collections::HashMap;

    let defaults = project_carousel_keys(
        &crate::shell::keymap::GlobalOverrides::default(),
        &crate::shell::keymap::SurfaceOverrides::default(),
    );
    assert_eq!(defaults.help, vec!["F1", "Alt-h"]);
    assert_eq!(defaults.history_search.as_deref(), Some("Ctrl-r"));
    assert_eq!(
        defaults.command_palette.as_deref(),
        Some(crate::shell::keymap::Key::CTRL_SHIFT_P.display())
    );

    // Remap command palette, steal Alt-h for NewThread, and remap OpenHistory.
    let global = crate::shell::keymap::GlobalOverrides::from_config(&HashMap::from([
        ("palette".to_string(), "ctrl-k".to_string()),
        ("new_thread".to_string(), "alt-h".to_string()),
    ]));
    let surface = crate::shell::keymap::SurfaceOverrides::from_config(&HashMap::from([(
        "open_history".to_string(),
        "ctrl-g".to_string(),
    )]));
    let custom = project_carousel_keys(&global, &surface);
    assert_eq!(custom.help, vec!["F1"]);
    assert_eq!(custom.history_search.as_deref(), Some("Ctrl-g"));
    assert_eq!(custom.command_palette.as_deref(), Some("Ctrl-k"));
}

#[tokio::test]
async fn shift_tab_stays_on_composer_during_project_landing() {
    let mut app = new_app_for_relay_tests();
    let runtime = UiRuntime::minimal_for_test();
    assert!(app.focused_messages().is_empty());
    assert!(app.threads.focus.is_composer());

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::ToggleFocusPlane,
        "",
    )
    .await;
    assert!(
        app.threads.focus.is_composer(),
        "ToggleFocusPlane must not cross into a non-existent transcript on project landing"
    );

    // Once messages exist, Shift-Tab crosses cleanly to the transcript plane.
    app.threads
        .messages
        .push(nuo_view::model::document::TranscriptMessage::new(
            nuo_tool::Role::User,
            "hi",
        ));
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::ToggleFocusPlane,
        "",
    )
    .await;
    assert!(app.threads.focus.is_transcript());
}

#[test]
fn fullscreen_dashboard_bypasses_landing_pass_and_surfaces_server_lifecycle() {
    let mut app = new_app_for_relay_tests();
    app.open_tab(ClientTab::thread("t-empty", None::<String>));
    app.open_tab(ClientTab::dashboard());
    app.surfaces.surfaces.switch_scene(SceneKind::Dashboard);
    app.threads.content_lines = 42;
    app.session.server_phase = nuo_protocol::ServerPhase::Draining {
        reason: Some("upgrade".to_string()),
    };

    let mut terminal = graticule::TestTerminal::new(100, 24);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "t-empty");
    });

    // Thread layout state must remain untouched by fullscreen Dashboard draws.
    assert_eq!(app.threads.content_lines, 42);

    // Tier 2 SceneBar surfaces the server draining lifecycle status directly.
    let row1: String = terminal.buffer().cells()[100..200]
        .iter()
        .map(|c| c.symbol.as_str())
        .collect();
    assert!(
        row1.contains("server shutting down"),
        "Dashboard SceneBar must surface server degradation: {row1:?}"
    );
}

/// ADR-0288 `[INV-SURFACE-11]`, through the production render path: under a
/// thread dialog the tab strip keeps its exact pixels while the tab body
/// recedes; under an app dialog the strip recedes too. The dimmed region is
/// the blocked region.
#[test]
fn a_thread_dialog_recedes_only_the_tab_body_and_an_app_dialog_recedes_the_strip_too() {
    let mut app = new_app_for_relay_tests();
    app.open_tab(ClientTab::thread("t-fg", Some("Foreground")));
    app.open_tab(ClientTab::thread("t-bg", Some("Background")));
    app.surfaces.surfaces.select_tab(0);
    app.activate_thread_workspace("t-fg");

    let width = 90usize;
    let frame_styles = |app: &mut crate::shell::App| -> Vec<graticule::Style> {
        let mut terminal = graticule::TestTerminal::new(width as u16, 24);
        terminal.draw(|f| crate::shell::event_loop::render_frame(app, f, "t-fg"));
        terminal.buffer().cells().iter().map(|c| c.style).collect()
    };
    let strip = |styles: &[graticule::Style]| styles[..width].to_vec();
    // Column 0 of a body row: the left margin, which no centered panel covers.
    let body_cell = |styles: &[graticule::Style]| styles[20 * width];

    let plain = frame_styles(&mut app);

    app.surfaces
        .surfaces
        .present_dialog(crate::shell::surfaces::DialogKind::ContextPlan);
    let under_thread_dialog = frame_styles(&mut app);
    assert_eq!(
        strip(&under_thread_dialog),
        strip(&plain),
        "the tab strip stays at full contrast above a thread dialog"
    );
    assert_ne!(
        body_cell(&under_thread_dialog),
        body_cell(&plain),
        "the tab body recedes behind it"
    );

    app.surfaces.surfaces.pop_overlay();
    app.surfaces
        .surfaces
        .present_dialog(crate::shell::surfaces::DialogKind::Models);
    let under_app_dialog = frame_styles(&mut app);
    assert_ne!(
        strip(&under_app_dialog),
        strip(&plain),
        "an app dialog blocks the strip, so the strip recedes with the frame"
    );
}
