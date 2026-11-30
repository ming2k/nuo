use super::*;

#[tokio::test]
async fn open_selected_session_preserves_current_running_session_messages_and_resets_scroll() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let sid = "session-running-123";
    app.session.current_session_id = sid.to_string();
    app.session.running_sessions.insert(sid.to_string());
    app.threads
        .messages
        .push(nuo_view::model::document::TranscriptMessage::new(
            nuo_tool::Role::User,
            "Hello",
        ));
    app.threads.scroll = 42;

    app.session.sessions_overview = vec![nuo_protocol::ThreadOverview {
        id: sid.to_string(),
        title: Some("Running Task".into()),
        overview: "Running Task".into(),
        created_at: 100,
        updated_at: 200,
        message_count: 1,
        active: true,
        parent_id: None,
        origin: nuo_protocol::ThreadOrigin::Trunk,
        digest: None,
    }];
    app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Sessions)
    );

    // Dispatch OpenSelectedSession via dispatch_action_for_test
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::OpenSelectedSession,
        sid,
    )
    .await;

    // Modal dismissed
    assert_eq!(app.active_dialog(), None);
    // Messages must NOT be wiped!
    assert_eq!(app.threads.messages.len(), 1);
    // Scroll reset to 0 (pinned to bottom)
    assert_eq!(app.threads.scroll, 0);
    // Same session does not trigger process quit / switch
    assert_eq!(app.surfaces.switch_to_target, None);
}

#[tokio::test]
async fn open_selected_session_switches_to_another_thread_via_client_tab_and_runner_attach() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let current_sid = "session-1";
    let target_sid = "session-2";
    app.session.current_session_id = current_sid.to_string();

    app.session.sessions_overview = vec![nuo_protocol::ThreadOverview {
        id: target_sid.to_string(),
        title: Some("Target Task".into()),
        overview: "Target Task".into(),
        created_at: 100,
        updated_at: 200,
        message_count: 3,
        active: false,
        parent_id: None,
        origin: nuo_protocol::ThreadOrigin::Trunk,
        digest: None,
    }];
    app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Sessions)
    );

    // Dispatch OpenSelectedSession on the target thread
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::OpenSelectedSession,
        current_sid,
    )
    .await;

    // Modal dismissed
    assert_eq!(app.active_dialog(), None);
    // ClientTab opened/focused
    assert!(
        app.surfaces
            .surfaces
            .tabs()
            .iter()
            .any(|t| t.thread_id() == Some(target_sid))
    );
    // ADR-0251: activated in-place over the multiplexed connection without tearing down App.
    assert_eq!(app.session.current_session_id, target_sid);
    assert!(
        !app.link
            .should_quit
            .load(std::sync::atomic::Ordering::SeqCst)
    );
    // The switch is a real subscribe round trip, so the chrome paints "resuming thread …"
    // until the phase hook clears it (ADR-0286 §3 moved this flag's writer from the retired
    // composer spelling to the one resume path both the picker and `/threads <id>` use).
    assert_eq!(
        app.session.switching_session.as_deref(),
        Some(crate::shell::session::short_session_id(target_sid).as_str()),
        "a resume must be visible while it is in flight"
    );
}

/// `/threads <id>` and the picker's Enter are the same action (`[INV-VERB-02]`).
///
/// ADR-0286 §3: the two used to differ — the picker switched, the spelling dropped its
/// argument and opened the picker instead — so the documented `/threads <id>` signature was
/// unreachable from the composer.
#[tokio::test]
async fn slash_threads_with_an_id_takes_the_picker_path() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let current_sid = "session-1";
    let target_sid = "0195abc";
    app.session.current_session_id = current_sid.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        current_sid,
        None::<String>,
    ));
    app.session.sessions_overview = vec![nuo_protocol::ThreadOverview {
        id: target_sid.to_string(),
        title: Some("Target Task".into()),
        overview: "Target Task".into(),
        created_at: 100,
        updated_at: 200,
        message_count: 3,
        active: false,
        parent_id: None,
        origin: nuo_protocol::ThreadOrigin::Trunk,
        digest: None,
    }];

    let action = crate::shell::action_routes::resolve("/threads 0195abc");
    assert!(
        matches!(action, crate::shell::input::InputAction::OpenThreadById(_)),
        "the argument must reach the route, got {action:?}"
    );
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        action,
        current_sid,
    )
    .await;

    assert_eq!(app.session.current_session_id, target_sid);
    assert!(
        app.surfaces
            .surfaces
            .tabs()
            .iter()
            .any(|t| t.thread_id() == Some(target_sid)),
        "the target thread gets the tab the picker would have opened"
    );
    assert_eq!(
        app.session.switching_session.as_deref(),
        Some(crate::shell::session::short_session_id(target_sid).as_str())
    );
}

#[tokio::test]
async fn test_subagent_scene_history_navigation_and_stack_unwind() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        "conv-1",
        None::<String>,
    ));
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Thread
    );

    // Enter subagent
    app.enter_subagent("call_child_1".to_string());
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Subagent
    );
    assert!(app.in_subagent_view());

    // Back in scene history via TabHistoryBack (emitted by `Alt+[` or mouse click, ADR-0092)
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::TabHistoryBack,
        "conv-1",
    )
    .await;

    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Thread
    );
    assert!(!app.in_subagent_view());

    // Forward in scene history via TabHistoryForward (emitted by `Alt+]`, ADR-0092)
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::TabHistoryForward,
        "conv-1",
    )
    .await;

    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Subagent
    );
}

#[tokio::test]
async fn test_close_tab_accurately_closes_tab_on_thread_and_subagent() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        "conv-1",
        None::<String>,
    ));
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        "conv-2",
        None::<String>,
    ));
    assert_eq!(app.surfaces.surfaces.tabs().len(), 2);
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 1);

    // Enter subagent in Tab 1
    app.enter_subagent("call_sub_2".to_string());
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Subagent
    );

    // C-x w dispatches CloseTab: closes Tab 1 entirely, does not just pop subagent
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::CloseTab,
        "conv-2",
    )
    .await;

    assert_eq!(app.surfaces.surfaces.tabs().len(), 1);
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 0);
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Thread
    );
    // ADR-0251: switched to conv-1 in-place without reconnecting.
    assert_eq!(app.session.current_session_id, "conv-1");

    // Close remaining Tab 0
    let flow = crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::CloseTab,
        "conv-1",
    )
    .await;

    assert_eq!(flow, crate::shell::event_loop::actions::ActionFlow::Exit);
    assert!(app.surfaces.surfaces.tabs().is_empty());
}

#[tokio::test]
async fn test_close_tab_switches_to_mru_thread_and_arms_reconnect() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    app.session.current_session_id = "conv-1".to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        "conv-1",
        Some("Thread 1"),
    ));
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        "conv-2",
        Some("Thread 2"),
    ));
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        "conv-3",
        Some("Thread 3"),
    ));
    assert_eq!(app.surfaces.surfaces.tabs().len(), 3);
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 2);

    // Visit conv-1, then conv-2
    app.surfaces.surfaces.select_tab(0);
    app.surfaces.surfaces.select_tab(1);
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 1);

    // Close Tab 1 (conv-2). MRU history: conv-3 -> conv-1 -> conv-2.
    // Closing conv-2 must jump back to conv-1, NOT conv-3!
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::CloseTab,
        "conv-2",
    )
    .await;

    assert_eq!(app.surfaces.surfaces.tabs().len(), 2);
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 0);
    assert_eq!(app.surfaces.surfaces.tabs()[0].thread_id(), Some("conv-1"));
    // ADR-0251: switched to MRU tab conv-1 in-place without tearing down App.
    assert_eq!(app.session.current_session_id, "conv-1");
    assert!(
        !app.link
            .should_quit
            .load(std::sync::atomic::Ordering::SeqCst)
    );
}

#[tokio::test]
async fn test_close_tab_from_dashboard_and_settings_updates_scene_and_renders() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    app.session.current_session_id = "s1".to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        "s1",
        Some("Thread 1"),
    ));
    app.open_tab(crate::shell::surfaces::ClientTab::settings());
    app.open_tab(crate::shell::surfaces::ClientTab::dashboard());

    assert_eq!(app.surfaces.surfaces.tabs().len(), 3);
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 2);
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Dashboard
    );

    // Close active Tab 2 (Dashboard). MRU previous is Settings (Tab 1).
    let flow = crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::CloseTab,
        "s1",
    )
    .await;

    assert_eq!(flow, crate::shell::event_loop::actions::ActionFlow::Handled);
    assert_eq!(app.surfaces.surfaces.tabs().len(), 2);
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 1);
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Settings
    );
    assert_eq!(
        app.surfaces.config_focus,
        crate::shell::overlays::ConfigFocus::Categories
    );

    // Close active Tab 1 (Settings). MRU previous is Thread 1 (Tab 0).
    let flow = crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::CloseTab,
        "s1",
    )
    .await;

    assert_eq!(flow, crate::shell::event_loop::actions::ActionFlow::Handled);
    assert_eq!(app.surfaces.surfaces.tabs().len(), 1);
    assert_eq!(app.surfaces.surfaces.active_tab_index(), 0);
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Thread
    );
    assert!(app.threads.focus.is_composer());
}

#[tokio::test]
async fn open_selected_session_overwrites_empty_tab_and_discards_empty_thread() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let empty_sid = "empty-session-1";
    let target_sid = "target-session-2";
    app.session.current_session_id = empty_sid.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        empty_sid,
        None::<String>,
    ));
    assert_eq!(app.surfaces.surfaces.tabs().len(), 1);
    assert_eq!(app.surfaces.surfaces.tabs()[0].thread_id(), Some(empty_sid));
    assert!(app.is_current_thread_empty());

    app.session.sessions_overview = vec![nuo_protocol::ThreadOverview {
        id: target_sid.to_string(),
        title: Some("Target Thread".into()),
        overview: "Target Thread".into(),
        created_at: 100,
        updated_at: 200,
        message_count: 5,
        active: false,
        parent_id: None,
        origin: nuo_protocol::ThreadOrigin::Trunk,
        digest: None,
    }];
    app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::OpenSelectedSession,
        empty_sid,
    )
    .await;

    // Must NOT create a second tab! Tab count must remain 1, overwritten in-place!
    assert_eq!(app.surfaces.surfaces.tabs().len(), 1);
    assert_eq!(
        app.surfaces.surfaces.tabs()[0].thread_id(),
        Some(target_sid)
    );
    // ADR-0251: switched in-place over the multiplexed connection without tearing down App.
    assert_eq!(app.session.current_session_id, target_sid);
    assert!(
        !app.link
            .should_quit
            .load(std::sync::atomic::Ordering::SeqCst)
    );

    // Must have sent DeleteThread intent for the abandoned empty thread, followed by Subscribe for target
    let req = rx
        .try_recv()
        .expect("DeleteSession sent for empty thread")
        .into_request()
        .expect("domain request");
    match req {
        nuo_protocol::AgentRequest::DeleteThread { id } => {
            assert_eq!(id, empty_sid);
        }
        other => panic!("expected DeleteSession, got {other:?}"),
    }
}

#[tokio::test]
async fn open_selected_session_appends_new_tab_when_current_tab_has_messages() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let active_sid = "active-session-1";
    let target_sid = "target-session-2";
    app.session.current_session_id = active_sid.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        active_sid,
        Some("Active Thread"),
    ));
    // Add a message to make it non-empty
    app.threads
        .messages
        .push(nuo_view::model::document::TranscriptMessage::new(
            nuo_tool::Role::User,
            "Hello",
        ));
    assert!(!app.is_current_thread_empty());

    app.session.sessions_overview = vec![nuo_protocol::ThreadOverview {
        id: target_sid.to_string(),
        title: Some("Target Thread".into()),
        overview: "Target Thread".into(),
        created_at: 100,
        updated_at: 200,
        message_count: 5,
        active: false,
        parent_id: None,
        origin: nuo_protocol::ThreadOrigin::Trunk,
        digest: None,
    }];
    app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::OpenSelectedSession,
        active_sid,
    )
    .await;

    // Must append a new tab (total 2 tabs) and activate in-place (ADR-0251)!
    assert_eq!(app.surfaces.surfaces.tabs().len(), 2);
    assert_eq!(
        app.surfaces.surfaces.tabs()[0].thread_id(),
        Some(active_sid)
    );
    assert_eq!(
        app.surfaces.surfaces.tabs()[1].thread_id(),
        Some(target_sid)
    );
    assert_eq!(app.session.current_session_id, target_sid);
    assert!(
        !app.link
            .should_quit
            .load(std::sync::atomic::Ordering::SeqCst)
    );

    // Must NOT have sent DeleteThread — only a multiplexed Subscribe for target!
    let outbound = rx.try_recv().expect("Subscribe sent for target thread");
    assert!(
        matches!(
            outbound,
            crate::shell::client::ClientOutbound::Subscribe {
                target: nuo_protocol::ThreadTarget::Attach { id: Some(ref tid) },
                ..
            } if tid == target_sid
        ),
        "expected Subscribe for target, got {outbound:?}"
    );
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn create_new_session_recycles_an_empty_thread_and_mounts_a_new_one_when_non_empty() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let empty_sid = "empty-session-1";
    app.session.current_session_id = empty_sid.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        empty_sid,
        None::<String>,
    ));
    assert!(app.is_current_thread_empty());

    // 1. In an empty tab the thread is *recycled* (ADR-0253 §5), and the recycle is the
    //    client's now (ADR-0286 §4): one resident subscription, and the empty thread's id
    //    parked for replacement. It used to send `SlashCommand("/new")` to a server that
    //    reset the session in place — a second mechanism for one action, with different
    //    persistence consequences.
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::CreateNewSession,
        empty_sid,
    )
    .await;

    assert!(
        !app.link
            .should_quit
            .load(std::sync::atomic::Ordering::SeqCst)
    );
    assert_eq!(
        app.session.replace_empty_thread.as_deref(),
        Some(empty_sid),
        "the empty thread is parked for replacement, not deleted yet: a refused subscribe \
         must not leave the operator with no thread"
    );
    assert!(
        matches!(
            rx.try_recv(),
            Ok(crate::shell::client::ClientOutbound::Subscribe {
                target: nuo_protocol::ThreadTarget::New { .. },
                ..
            })
        ),
        "an empty thread recycles over the same resident subscription the non-empty path uses"
    );

    // 2. In non-empty tab: pressing 'N' should subscribe a new thread in-place (ADR-0251)
    app.threads
        .messages
        .push(nuo_view::model::document::TranscriptMessage::new(
            nuo_tool::Role::User,
            "Existing message",
        ));
    assert!(!app.is_current_thread_empty());

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::CreateNewSession,
        empty_sid,
    )
    .await;

    assert!(
        !app.link
            .should_quit
            .load(std::sync::atomic::Ordering::SeqCst)
    );
    let outbound = rx.try_recv().expect("Subscribe(New) sent for new tab");
    assert!(
        matches!(
            outbound,
            crate::shell::client::ClientOutbound::Subscribe {
                target: nuo_protocol::ThreadTarget::New { .. },
                ..
            }
        ),
        "expected Subscribe(New), got {outbound:?}"
    );
}

/// `[INV-CMD-14]` (ADR-0286): `/new` is retired, and the refusal is **non-destructive**.
///
/// Three things have to hold at once, or the refusal is worse than the command it replaced:
/// the draft comes back (a typo costs one edit, not a retype), the notice names the chord,
/// and nothing reaches the wire — a refused spelling must not become a model turn.
#[tokio::test]
async fn retired_new_is_refused_without_reaching_the_wire() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let sid = "session-retired-new";
    app.session.current_session_id = sid.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        sid,
        None::<String>,
    ));

    // The route decides the action; the composer only carries it.
    let action = crate::shell::action_routes::resolve("/new");
    assert!(
        matches!(
            action,
            crate::shell::input::InputAction::RetiredSlash { .. }
        ),
        "`/new` must be refused by the routing table, not forwarded: got {action:?}"
    );

    crate::shell::event_loop::actions::dispatch_action_for_test(&mut app, &runtime, action, sid)
        .await;

    assert!(
        rx.try_recv().is_err(),
        "a retired spelling must not reach the server: it is not a prompt and it is not a command"
    );
    assert!(
        !app.link
            .should_quit
            .load(std::sync::atomic::Ordering::SeqCst),
        "the refusal must not tear the client down"
    );
    assert_eq!(
        app.composer.input, "/new",
        "[INV-CMD-03]: nothing ran, so the draft is still the user's"
    );
    assert!(
        app.notice_lines()
            .iter()
            .any(|line| line.text.contains("Alt-t")),
        "the notice must name the gesture that replaced the spelling"
    );
}

/// The argument form is refused **whole**: `/new <prompt>` used to carry the prompt into a
/// fresh thread, and losing that text would turn an honest refusal into data loss.
#[tokio::test]
async fn retired_new_hands_back_the_whole_draft() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let sid = "session-retired-new-prompt";
    app.session.current_session_id = sid.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        sid,
        None::<String>,
    ));

    let draft = "/new optimize memory allocations";
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::action_routes::resolve(draft),
        sid,
    )
    .await;

    assert_eq!(
        app.composer.input, draft,
        "the whole draft comes back, arguments included"
    );
    assert!(app.composer.pending_prompts.is_empty());
    assert_eq!(
        app.composer.cursor_position,
        draft.len(),
        "caret at the end, ready for the edit"
    );
}

/// `[INV-TAB-13]` — a session rebase must be addressed by the session being
/// **left**, never by "the active tab".
///
/// This is the root-cause lock for the ghost-tab class. The reproduction is the
/// real race: an empty thread is discarded (fire-and-forget `DeleteSession`)
/// while the tab has *already* been replaced by the session the user picked. The
/// server's reply names the discarded session; the replacement tab must be left
/// alone.
///
/// Under the previous positional design this test fails: the replacement tab's
/// id is overwritten with the reaper-bound replacement id, which leaves a tab
/// whose session does not exist — the click that produced a fatal attach.
#[test]
fn conversation_cleared_does_not_rebase_a_replacement_tab() {
    let mut app = crate::shell::tests::new_app_for_relay_tests();
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();

    let discarded = "discarded-empty-session";
    let picked = "picked-session";
    let minted = "minted-replacement";

    // Step 1: the empty thread the user was on.
    app.surfaces
        .surfaces
        .open_tab(crate::shell::surfaces::ClientTab::thread(
            discarded,
            None::<String>,
        ));
    // Step 2: the picker swapped it synchronously (before the delete reply).
    app.surfaces.surfaces.replace_tab(
        0,
        crate::shell::surfaces::ClientTab::thread(picked, Some("Picked")),
    );
    app.surfaces
        .surfaces
        .open_tab(crate::shell::surfaces::ClientTab::thread(
            "other",
            Some("Other"),
        ));
    app.surfaces.surfaces.select_tab(1); // "other" is active: positional rebase would hit this

    // Step 3: the delete reply lands, naming the session being left.
    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::LiveSession {
            previous_id: discarded.to_string(),
            next_id: minted.to_string(),
        },
    );

    // No tab represented `discarded` any more, so nothing may be rebased.
    assert_eq!(
        app.surfaces.surfaces.tabs()[0].thread_id(),
        Some(picked),
        "the replacement tab must keep its identity"
    );
    assert_eq!(
        app.surfaces.surfaces.tabs()[1].thread_id(),
        Some("other"),
        "an unrelated active tab must not be rebased by position"
    );
    assert!(
        !app.surfaces
            .surfaces
            .tabs()
            .iter()
            .any(|t| t.thread_id() == Some(minted)),
        "no tab may be manufactured for a session that was never attached"
    );
    // The lookup fact still follows the server: the live session *did* move.
    assert_eq!(app.session.live_session_id, minted);
}

/// `[INV-TAB-13]` — when the tab *does* represent the session being left, the
/// rebase lands on exactly that tab and clears only its title.
#[test]
fn conversation_cleared_rebases_the_named_tab_only() {
    let mut app = crate::shell::tests::new_app_for_relay_tests();
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();

    app.surfaces
        .surfaces
        .open_tab(crate::shell::surfaces::ClientTab::thread(
            "left-behind",
            Some("Old Title"),
        ));
    app.surfaces
        .surfaces
        .open_tab(crate::shell::surfaces::ClientTab::thread(
            "bystander",
            Some("Keep Me"),
        ));

    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::LiveSession {
            previous_id: "left-behind".to_string(),
            next_id: "fresh".to_string(),
        },
    );

    assert_eq!(app.surfaces.surfaces.tabs()[0].thread_id(), Some("fresh"));
    assert_eq!(
        app.surfaces.surfaces.tabs()[0].title,
        None,
        "the rebased tab has no authentic title yet"
    );
    assert_eq!(
        app.surfaces.surfaces.tabs()[1].thread_id(),
        Some("bystander")
    );
    assert_eq!(
        app.surfaces.surfaces.tabs()[1].title.as_deref(),
        Some("Keep Me"),
        "an untouched tab's title must never be collateral damage"
    );
}

/// `[INV-TAB-14]` — a tab is retired only on server-attested `session_gone`.
///
/// Suspension and idle teardown publish `SessionRemoved` while leaving the
/// transcript durable, so liveness must never be inferred from a broadcast.
/// This test pins the *absence* of that inference at the only place that may
/// retire: the attach loop's retirement helper, which is keyed on the refusal
/// code.
#[test]
fn stale_tab_retirement_is_keyed_on_the_gone_id_only() {
    let mut tabs = Some(vec![
        crate::shell::surfaces::ClientTab::thread("keep-a", Some("A")),
        crate::shell::surfaces::ClientTab::thread("gone", Some("Gone")),
        crate::shell::surfaces::ClientTab::thread("keep-b", Some("B")),
    ]);

    let retired = super::runner::retire_preserved_tab(&mut tabs, "gone");
    assert!(retired);
    let remaining: Vec<_> = tabs
        .unwrap()
        .iter()
        .filter_map(|t| t.thread_id().map(str::to_string))
        .collect();
    assert_eq!(remaining, vec!["keep-a".to_string(), "keep-b".to_string()]);

    // Idempotent: a second refusal for the same id is not an error.
    let mut again = Some(vec![crate::shell::surfaces::ClientTab::thread(
        "keep-a",
        None::<String>,
    )]);
    assert!(!super::runner::retire_preserved_tab(&mut again, "gone"));
    assert_eq!(again.unwrap().len(), 1);
}

/// `[INV-VERB-02]` / ADR-0286 §4: the empty thread a "start fresh" trigger parked is
/// *actually* recycled when the server confirms the new subscription.
///
/// The half that matters is the pairing: the old tab becomes the new thread's tab (one tab
/// change, not two) and the empty thread is discarded only now — after the replacement
/// exists — so a refused subscribe can never leave the operator with no thread at all.
#[test]
fn a_parked_empty_thread_is_recycled_when_the_subscription_lands() {
    let mut app = crate::shell::tests::new_app_for_relay_tests();
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;

    let old = "empty-thread";
    app.session.current_session_id = old.to_string();
    app.session.live_session_id = old.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        old,
        None::<String>,
    ));
    assert!(app.is_current_thread_empty());
    app.session.replace_empty_thread = Some(old.to_string());

    let new = "minted-thread";
    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::mutations::AppMutation::ThreadSubscribed {
            thread_id: new.to_string(),
            phase: nuo_protocol::ThreadPhase::Ready,
        },
    );

    assert!(
        matches!(
            rx.try_recv().ok().and_then(|o| o.into_request()),
            Some(nuo_protocol::AgentRequest::DeleteThread { id }) if id == old
        ),
        "the empty thread is discarded, and only after the replacement exists"
    );
    assert!(
        app.surfaces
            .surfaces
            .tabs()
            .iter()
            .any(|t| t.thread_id() == Some(new)),
        "the new thread owns a tab"
    );
    assert!(
        !app.surfaces
            .surfaces
            .tabs()
            .iter()
            .any(|t| t.thread_id() == Some(old)),
        "the empty thread's tab is reused, not left behind"
    );
    assert_eq!(
        app.surfaces.surfaces.tabs().len(),
        1,
        "one tab change, not two"
    );
    assert_eq!(app.session.current_session_id, new);
    assert!(app.session.replace_empty_thread.is_none());
}

/// `[INV-INSTANCE-05]` / ADR-0247: the parked empty thread is **re-checked** before it is
/// discarded.
///
/// The window is small but real: `Alt-t` subscribes, and before the server's
/// `ThreadSubscribed` lands a keystroke can make the "empty" thread non-empty. Deleting it
/// then would destroy dialogue that the user just wrote, so the recycle declines and the
/// fresh thread simply gets its own tab.
#[test]
fn a_parked_thread_that_gained_dialogue_is_not_discarded() {
    let mut app = crate::shell::tests::new_app_for_relay_tests();
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;

    let old = "racy-thread";
    app.session.current_session_id = old.to_string();
    app.session.live_session_id = old.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        old,
        None::<String>,
    ));
    app.session.replace_empty_thread = Some(old.to_string());
    // The race: prose arrives in the old thread while the subscribe is in flight.
    app.threads
        .messages
        .push(nuo_view::model::document::TranscriptMessage::new(
            nuo_tool::Role::User,
            "do not lose me",
        ));

    let _ = crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::mutations::AppMutation::ThreadSubscribed {
            thread_id: "fresh-thread".to_string(),
            phase: nuo_protocol::ThreadPhase::Ready,
        },
    );

    assert!(
        !matches!(
            rx.try_recv().ok().and_then(|o| o.into_request()),
            Some(nuo_protocol::AgentRequest::DeleteThread { .. })
        ),
        "a thread that acquired dialogue must never be deleted by the recycle"
    );
    assert!(
        app.surfaces
            .surfaces
            .tabs()
            .iter()
            .any(|t| t.thread_id() == Some(old)),
        "the survivor keeps its tab"
    );
    assert!(
        app.surfaces
            .surfaces
            .tabs()
            .iter()
            .any(|t| t.thread_id() == Some("fresh-thread")),
        "and the fresh thread gets its own"
    );
}
