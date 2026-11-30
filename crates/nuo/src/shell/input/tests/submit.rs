//! Submit action tests: chat dispatch, slash commands, modal activation, focus.

// Integration test target: assertions fail by panicking, so the production
// no-panic lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

#[test]
fn enter_in_compose_sends_chat() {
    let mut input = "hello world".to_string();
    assert_eq!(
        enter(&mut input, false),
        InputAction::SendChat("hello world".to_string())
    );
    assert_eq!(input, "");
}

#[test]
fn enter_in_compose_while_busy_steers_immediate_by_default() {
    let mut input = "steer message".to_string();
    let mut cursor = input.chars().count();
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch::default(),
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys {
            is_responding: true,
            ..Default::default()
        },
        &mut drag,
    );
    assert_eq!(
        action,
        InputAction::SteerImmediate("steer message".to_string())
    );
    assert_eq!(input, "");
}

#[test]
fn enter_in_compose_while_busy_queues_follow_up_in_follow_up_mode() {
    let mut input = "follow up message".to_string();
    let mut cursor = input.chars().count();
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch::default(),
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys {
            is_responding: true,
            composer_send_mode: crate::shell::app::ComposerSendMode::FollowUp,
            ..Default::default()
        },
        &mut drag,
    );
    assert_eq!(
        action,
        InputAction::QueueFollowUp("follow up message".to_string())
    );
    assert_eq!(input, "");
}

#[test]
fn enter_with_slash_command_dispatches_recognized_commands() {
    for (cmd, expected) in [
        ("/threads", InputAction::OpenSessions),
        ("/models", InputAction::OpenModels),
        ("/permissions", InputAction::OpenPermissions),
        ("/tools", InputAction::OpenTools),
        ("/mcp", InputAction::OpenMcp),
        ("/skills", InputAction::OpenSkills),
        ("/stats", InputAction::OpenThreadStats),
        ("/trace", InputAction::OpenSessionTrace),
        ("/context", InputAction::OpenContextPlan),
    ] {
        let mut input = cmd.to_string();
        assert_eq!(enter(&mut input, false), expected, "failed for {cmd}");
        assert_eq!(input, "");
    }
}

#[test]
fn a_context_plan_variant_with_arguments_still_reaches_the_server() {
    // ADR-0220 §7: the bare form is the inspector, but `--json` is the one
    // machine form and only the server can render it. A client that swallowed
    // the argument would answer a different question than the one asked.
    let mut input = "/context --json".to_string();
    assert_eq!(
        enter(&mut input, false),
        InputAction::SendSlash("/context --json".to_string()),
        "an argument must travel, not open the dialog"
    );
}

#[test]
fn enter_with_client_chrome_commands_is_a_refusal() {
    // ADR-0287: the composer serves this thread, its session and its project. A
    // spelling that names the viewport, the client's own log or keymap, the host's
    // networking, or account telemetry is refused with the chord that owns it.
    for cmd in [
        "/dashboard",
        "/settings",
        "/config",
        "/close",
        "/notices",
        "/logs",
        "/port",
        "/ports",
        "/share",
        "/help",
        "/usage",
        "/quota",
        "/quotas",
        "/connections",
    ] {
        let mut input = cmd.to_string();
        let action = enter(&mut input, false);
        assert!(
            matches!(action, InputAction::RetiredSlash { .. }),
            "{cmd} must be refused, got {action:?}"
        );
        assert_eq!(input, "");
    }
}

/// `[INV-CMD-14]` (ADR-0286): the spellings that named a gesture are refused here, at the
/// router, before anything is dispatched — and the draft is consumed by the route (the
/// event loop hands it straight back, so the user sees it again).
#[test]
fn enter_with_a_retired_spelling_is_a_refusal_not_a_command() {
    for cmd in [
        "/new",
        "/thread",
        "/exit",
        "/resume",
        "/session",
        "/sessions",
    ] {
        let mut input = cmd.to_string();
        let action = enter(&mut input, false);
        assert!(
            matches!(action, InputAction::RetiredSlash { .. }),
            "{cmd} must be refused with guidance, got {action:?}"
        );
        assert_eq!(
            input, "",
            "the route consumes the draft; the event loop returns it"
        );
    }
}

/// `[INV-CMD-02]` — admission belongs to the dispatcher, not the router.
#[test]
fn enter_with_unrecognised_slash_command_stays_a_slash_command() {
    // The router is **not** the command authority. It cannot be: the built-in
    // vocabulary is compiled into `nuo-server`, and an embedding adds more
    // through `SlashCommandRegistry`. So a `/`-prefixed draft is emitted as
    // `SendSlash` even when this frontend has never heard of the name, and the
    // server's dispatcher answers with a typed `CommandResult::UnknownCommand`.
    // The old client-side downgrade to `SendChat` swallowed typos into the
    // transcript as if they were prompts (and could never have recognized a
    // registered extension command).
    let mut input = "/custom-command arg1".to_string();
    assert_eq!(
        enter(&mut input, false),
        InputAction::SendSlash("/custom-command arg1".to_string())
    );
    assert_eq!(input, "");

    let mut typo = "/modles".to_string();
    assert_eq!(
        enter(&mut typo, false),
        InputAction::SendSlash("/modles".to_string()),
        "a mistyped command must reach the server, which can name the intent"
    );
}

/// The escaped-prose hatch must consume its marker.
///
/// The unknown-command error advertises "prefix the input with a space", so that
/// path is a *contract*: the leading space selects prose and must not ride along
/// into the prompt. Shipping it left an invisible character at the head of every
/// message the hatch was used for.
#[test]
fn leading_space_escape_sends_prose_without_the_marker() {
    let mut input = " /etc/hosts is odd".to_string();
    assert_eq!(
        enter(&mut input, false),
        InputAction::SendChat("/etc/hosts is odd".to_string()),
        "the space is the escape marker, not the prompt's first character"
    );
    assert_eq!(input, "");

    // A bare marker has nothing to send.
    let mut blank = " ".to_string();
    assert_eq!(enter(&mut blank, false), InputAction::None);
}

#[test]
fn two_leading_spaces_are_ordinary_indentation() {
    // Only a *single* leading space is the escape marker; `  foo` is an indented
    // code block and must reach the model verbatim.
    let mut input = "   let x = 1;".to_string();
    assert_eq!(
        enter(&mut input, false),
        InputAction::SendChat("   let x = 1;".to_string())
    );
}

#[test]
fn enter_with_active_suggestion_commits_suggestion() {
    let mut input = "/m".to_string();
    assert_eq!(
        enter_with_completion(
            &mut input,
            crate::shell::CompletionKind::Slash,
            2,
            Some(1),
            false
        ),
        InputAction::CommitSuggestion("1".to_string())
    );
}

#[test]
fn enter_with_unique_slash_suggestion_auto_commits() {
    let mut input = "/mod".to_string();
    assert_eq!(
        enter_with_completion(
            &mut input,
            crate::shell::CompletionKind::Slash,
            1,
            None,
            false
        ),
        InputAction::CommitSuggestion("0".to_string())
    );
}

#[test]
fn enter_activates_focused_target() {
    assert_eq!(
        key_with_focus(KeyCode::Enter),
        InputAction::ActivateFocusedTarget
    );
}

#[test]
fn space_in_transcript_is_inert() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            focus: crate::shell::focus::FocusPlane::Transcript,
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::None);
    assert_eq!(input, "");
    assert_eq!(cursor, 0);
}

#[test]
fn enter_in_history_modal_emits_history_insert() {
    let mut input = "go".to_string();
    let mut cursor = 2;
    let action = run_history_key(&mut input, &mut cursor, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(action, InputAction::HistoryInsert);
}
