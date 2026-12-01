//! ADR-0288: a surface blocks only what it is about, and lives as long as its
//! subject.
//!
//! The router tests pin the structure (what parks, what ends, what stays).
//! These pin the App half: agent requests bound to the thread that raised
//! them, and the effects a thread dialog holds only while it is on screen.

use super::*;
use crate::shell::client::ClientOutbound;
use crate::shell::event_loop::UiRuntime;
use crate::shell::event_loop::actions::{
    activate_tab_at_index, dispatch_action_for_test, enter_panel,
};
use crate::shell::event_loop::render::project_tab_items;
use crate::shell::event_loop::sync::sync_request_surfaces;
use crate::shell::input::InputAction;
use crate::shell::sheet::SheetKind;
use crate::shell::surfaces::{ClientTab, DialogKind};
use nuo_view::view_header::TabStatus;

const A: &str = "t-a";
const B: &str = "t-b";

/// Two thread tabs, viewing `t-a`, with the outbound channel captured.
fn two_tabs() -> (App, mpsc::UnboundedReceiver<ClientOutbound>, UiRuntime) {
    let mut app = new_app_for_relay_tests();
    let (tx, rx) = mpsc::unbounded_channel();
    app.link.tx = tx;
    app.open_tab(ClientTab::thread(A, Some("A")));
    app.open_tab(ClientTab::thread(B, Some("B")));
    let runtime = UiRuntime::minimal_for_test();
    app.surfaces.surfaces.select_tab(0);
    app.activate_thread_workspace(A);
    app.hand_composer_to_current_thread();
    sync_request_surfaces(&mut app, &runtime);
    (app, rx, runtime)
}

fn go_to(app: &mut App, runtime: &UiRuntime, index: usize) {
    let viewed = app.session.current_session_id.clone();
    activate_tab_at_index(app, index, runtime, &viewed);
    sync_request_surfaces(app, runtime);
}

fn permission(id: &str) -> nuo_tool::PermissionRequest {
    nuo_tool::PermissionRequest {
        id: id.to_string(),
        tool: "bash".to_string(),
        ..Default::default()
    }
}

fn question(id: &str) -> nuo_tool::UserQuestionRequest {
    nuo_tool::UserQuestionRequest {
        id: id.to_string(),
        questions: vec![nuo_tool::UserQuestion {
            header: None,
            question: "Which?".to_string(),
            options: vec![
                nuo_tool::UserQuestionOption {
                    label: "one".to_string(),
                    description: None,
                },
                nuo_tool::UserQuestionOption {
                    label: "two".to_string(),
                    description: None,
                },
            ],
            multi_select: false,
        }],
        origin: None,
    }
}

fn stdin(id: &str) -> nuo_protocol::InputRequest {
    nuo_protocol::InputRequest {
        id: id.to_string(),
        command: "sudo make install".to_string(),
        prompt: "sudo password".to_string(),
        secret: true,
    }
}

/// Every thread-addressed request frame sent so far, as `(thread, request)`.
fn requests(
    rx: &mut mpsc::UnboundedReceiver<ClientOutbound>,
) -> Vec<(Option<String>, AgentRequest)> {
    let mut out = Vec::new();
    while let Ok(frame) = rx.try_recv() {
        if let ClientOutbound::Request { thread_id, request } = frame {
            out.push((thread_id, request));
        }
    }
    out
}

#[test]
fn a_background_threads_request_marks_its_tab_and_never_takes_the_foreground() {
    let (mut app, _rx, runtime) = two_tabs();
    app.human.pending_permissions.push(B, permission("b1"));
    sync_request_surfaces(&mut app, &runtime);

    assert_eq!(
        app.active_sheet(),
        None,
        "thread B's prompt must not take thread A's composer slot"
    );
    let items = project_tab_items(&app);
    assert_eq!(
        items[1].status,
        TabStatus::Attention,
        "B's tab says it waits"
    );
    assert_ne!(items[0].status, TabStatus::Attention);

    go_to(&mut app, &runtime, 1);
    assert_eq!(app.active_sheet(), Some(SheetKind::Permission));
    assert_eq!(
        app.human.pending_permission.as_ref().map(|r| r.id.as_str()),
        Some("b1")
    );

    go_to(&mut app, &runtime, 0);
    assert_eq!(app.active_sheet(), None, "the prompt stays with its thread");
    assert!(app.human.pending_permissions.owes(B));
}

#[tokio::test]
async fn rejecting_settles_only_the_viewed_threads_batch() {
    let (mut app, mut rx, runtime) = two_tabs();
    app.human.pending_permissions.push(A, permission("a1"));
    app.human.pending_permissions.push(B, permission("b1"));
    app.human.pending_permissions.push(A, permission("a2"));
    sync_request_surfaces(&mut app, &runtime);
    assert_eq!(app.active_sheet(), Some(SheetKind::Permission));
    requests(&mut rx);

    dispatch_action_for_test(&mut app, &runtime, InputAction::PermissionReject, A).await;

    let rejected: Vec<String> = requests(&mut rx)
        .into_iter()
        .filter_map(|(_, request)| match request {
            AgentRequest::PermissionReply { request_id, .. } => Some(request_id),
            _ => None,
        })
        .collect();
    assert_eq!(rejected, ["a1", "a2"], "each of A's requests answered once");
    assert!(
        app.human.pending_permissions.owes(B),
        "thread B's pending tool call is not collateral"
    );
}

#[test]
fn a_question_answer_in_progress_survives_leaving_its_tab() {
    let (mut app, _rx, runtime) = two_tabs();
    app.human.pending_questions.push(A, question("q1"));
    sync_request_surfaces(&mut app, &runtime);
    assert_eq!(app.active_sheet(), Some(SheetKind::Question));
    let model = app.human.question.as_mut().expect("question mounted");
    model.update_mut(crate::shell::question_model::QuestionAction::Down);
    assert_eq!(app.human.question.as_ref().map(|m| m.highlight()), Some(1));

    go_to(&mut app, &runtime, 1);
    assert_eq!(app.active_sheet(), None);
    go_to(&mut app, &runtime, 0);

    assert_eq!(app.active_sheet(), Some(SheetKind::Question));
    assert_eq!(
        app.human.question.as_ref().map(|m| m.highlight()),
        Some(1),
        "the user's pick is still there"
    );
}

#[test]
fn stdin_typed_into_a_prompt_is_never_parked_as_the_draft() {
    // `[INV-ASK-02]`: the stdin prompt borrows the composer buffer — possibly
    // for a password. The draft ledger is durable, so the buffer must never be
    // mistaken for the thread's draft, by a transition or by the autosave tick.
    let (mut app, _rx, runtime) = two_tabs();
    app.composer.input = "my draft".to_string();
    app.human.pending_inputs.push(A, stdin("in1"));
    sync_request_surfaces(&mut app, &runtime);
    assert_eq!(app.active_sheet(), Some(SheetKind::InputInjection));

    // `[INV-INPUT-01]`: stdin lives in its own buffer, never in `composer.input`.
    app.human.stdin_input = "hunter2".to_string();
    app.park_live_draft();
    app.park_current_thread_draft();

    let parked = app.surfaces.drafts.parked(A).map(|d| d.text.clone());
    assert_eq!(parked.as_deref(), Some("my draft"));
    assert_eq!(app.composer.input, "my draft");
}

#[test]
fn leaving_a_tab_with_a_stdin_prompt_keeps_the_arriving_threads_draft() {
    let (mut app, _rx, runtime) = two_tabs();
    go_to(&mut app, &runtime, 1);
    app.composer.input = "b's draft".to_string();
    go_to(&mut app, &runtime, 0);
    app.human.pending_inputs.push(A, stdin("in1"));
    sync_request_surfaces(&mut app, &runtime);
    assert_eq!(app.active_sheet(), Some(SheetKind::InputInjection));

    go_to(&mut app, &runtime, 1);
    assert_eq!(app.active_sheet(), None);
    assert_eq!(
        app.composer.input, "b's draft",
        "unmounting A's prompt must not restore A's stash over B's draft"
    );

    go_to(&mut app, &runtime, 0);
    assert_eq!(
        app.active_sheet(),
        Some(SheetKind::InputInjection),
        "the prompt is still owed in its own thread"
    );
}

#[test]
fn a_parked_queue_editor_releases_its_hold_and_retakes_it_on_return() {
    let (mut app, mut rx, runtime) = two_tabs();
    enter_panel(&mut app, DialogKind::Queue, &runtime, A);
    assert!(app.is_queue_blocked(A), "the editor pauses its queue");
    requests(&mut rx);

    go_to(&mut app, &runtime, 1);
    assert!(
        !app.is_queue_blocked(A),
        "a hidden editor may not hold back thread A's queue"
    );
    assert!(requests(&mut rx).iter().any(|(_, r)| matches!(
        r,
        AgentRequest::QueuePaused { thread_id, paused: false } if thread_id == A
    )));

    go_to(&mut app, &runtime, 0);
    assert_eq!(app.active_dialog(), Some(DialogKind::Queue));
    assert!(
        app.is_queue_blocked(A),
        "the editor is back, so is its hold"
    );
    assert!(requests(&mut rx).iter().any(|(_, r)| matches!(
        r,
        AgentRequest::QueuePaused { thread_id, paused: true } if thread_id == A
    )));
}

#[test]
fn a_restored_thread_dialog_refetches_its_projection_for_its_own_thread() {
    let (mut app, mut rx, runtime) = two_tabs();
    enter_panel(&mut app, DialogKind::ContextPlan, &runtime, A);
    go_to(&mut app, &runtime, 1);
    requests(&mut rx);

    go_to(&mut app, &runtime, 0);
    assert_eq!(app.active_dialog(), Some(DialogKind::ContextPlan));
    assert!(
        requests(&mut rx).iter().any(|(thread, r)| {
            thread.as_deref() == Some(A) && matches!(r, AgentRequest::QueryContextPlan)
        }),
        "the per-thread cache followed the foreground, so the plan is re-fetched for A"
    );
}

#[test]
fn a_tab_switch_during_history_search_keeps_both_drafts() {
    // Ctrl-R borrows the composer line: the buffer holds the query, the draft
    // waits in the stash. Leaving the tab must end the search through its own
    // close path before the draft is parked — otherwise the query is parked as
    // thread A's draft and the real one is lost.
    let (mut app, _rx, runtime) = two_tabs();
    go_to(&mut app, &runtime, 1);
    app.composer.input = "b's draft".to_string();
    go_to(&mut app, &runtime, 0);
    app.composer.input = "a's draft".to_string();
    app.set_cursor(app.composer.input.len());
    assert!(enter_panel(
        &mut app,
        DialogKind::HistorySearch,
        &runtime,
        A
    ));
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::HistorySearchDialog>()
        .query
        .text = "needle".to_string();

    go_to(&mut app, &runtime, 1);
    assert!(
        !app.surfaces
            .surfaces
            .contains_dialog(DialogKind::HistorySearch),
        "the search ends with the tab it was opened in"
    );
    assert_eq!(app.composer.input, "b's draft");

    go_to(&mut app, &runtime, 0);
    assert_eq!(
        app.composer.input, "a's draft",
        "thread A's draft is its draft, not the search query"
    );
}

#[test]
fn an_app_dialog_stays_open_across_a_tab_switch() {
    let (mut app, _rx, runtime) = two_tabs();
    enter_panel(&mut app, DialogKind::Models, &runtime, A);
    go_to(&mut app, &runtime, 1);
    assert_eq!(app.active_dialog(), Some(DialogKind::Models));
}

#[test]
fn a_thread_dialog_is_refused_without_a_thread_in_view() {
    let (mut app, _rx, runtime) = two_tabs();
    app.switch_scene(crate::shell::surfaces::SceneKind::Dashboard);
    assert!(!enter_panel(&mut app, DialogKind::Tools, &runtime, A));
    assert_eq!(app.active_dialog(), None);
}

#[test]
fn app_modal_blocks_workspace_and_scene_chords_while_thread_modal_blocks_only_scene_chords() {
    use crate::shell::input::{Dispatch, registered_global_action};
    use crate::shell::keymap::Key;
    use crate::shell::surfaces::OverlaySurface;

    let app_dispatch = Dispatch {
        overlay: Some(OverlaySurface::Dialog(DialogKind::Models)),
        ..Default::default()
    };
    // `[INV-MODAL-01]`: App-modal (`Frame` barrier) blocks workspace & scene chords.
    assert_eq!(registered_global_action(Key::alt('1'), &app_dispatch), None);
    assert_eq!(registered_global_action(Key::alt('w'), &app_dispatch), None);
    assert_eq!(registered_global_action(Key::alt('t'), &app_dispatch), None);
    assert_eq!(registered_global_action(Key::alt('0'), &app_dispatch), None);
    assert_eq!(registered_global_action(Key::alt(','), &app_dispatch), None);
    assert_eq!(registered_global_action(Key::alt('['), &app_dispatch), None);
    assert_eq!(registered_global_action(Key::alt(']'), &app_dispatch), None);
    // System escape hatches bypass every barrier (`Ctrl+C`, `Alt+o`, `Alt+p`).
    assert_eq!(
        registered_global_action(Key::ctrl('c'), &app_dispatch),
        Some(InputAction::CtrlC)
    );
    assert_eq!(
        registered_global_action(Key::ALT_O, &app_dispatch),
        Some(InputAction::OpenNotices)
    );
    assert_eq!(
        registered_global_action(Key::CTRL_SHIFT_P, &app_dispatch),
        Some(InputAction::PaletteToggle)
    );

    // `[INV-MODAL-01]`: Thread-modal (`TabBody` barrier) blocks scene chords
    // (`Alt+[`/`]`) while keeping workspace-shell tab chords live.
    let thread_dispatch = Dispatch {
        overlay: Some(OverlaySurface::Dialog(DialogKind::ContextPlan)),
        ..Default::default()
    };
    assert_eq!(
        registered_global_action(Key::alt('1'), &thread_dispatch),
        Some(InputAction::SelectTab(0))
    );
    assert_eq!(
        registered_global_action(Key::alt('w'), &thread_dispatch),
        Some(InputAction::CloseTab)
    );
    assert_eq!(
        registered_global_action(Key::alt('['), &thread_dispatch),
        None
    );
    assert_eq!(
        registered_global_action(Key::alt(']'), &thread_dispatch),
        None
    );
}

#[tokio::test]
async fn stdin_submit_reads_dedicated_buffer_and_preserves_composer_draft() {
    let (mut app, mut rx, runtime) = two_tabs();
    app.composer.input = "untouched draft".to_string();
    app.human.pending_inputs.push(A, stdin("in1"));
    sync_request_surfaces(&mut app, &runtime);
    assert_eq!(app.active_sheet(), Some(SheetKind::InputInjection));
    assert_eq!(app.composer.input, "untouched draft");

    app.human.stdin_input = "hunter2".to_string();
    app.human.stdin_cursor = 7;
    dispatch_action_for_test(&mut app, &runtime, InputAction::InputSubmit, A).await;

    assert_eq!(app.active_sheet(), None);
    assert!(app.human.stdin_input.is_empty());
    assert_eq!(app.composer.input, "untouched draft");
    assert!(requests(&mut rx).iter().any(|(_, r)| matches!(
        r,
        AgentRequest::StdinReply { request_id, text, .. }
            if request_id == "in1" && text == "hunter2"
    )));
}
