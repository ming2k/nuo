//! The workspace trust manager (ADR-0290): `[INV-CMD-14]`'s replacement for the retired
//! `/trust` and `/untrust` spellings.
//!
//! What these pin is the part a screenshot cannot: which typed request each key emits, and
//! that the rows it addresses are the *domain the operator selected* — not a neighbouring row
//! and not every row at once. The review's own semantics (granting a subset refuses the
//! unticked candidates) live in the server and are deliberately **not** what these verbs do.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use nuo_protocol::security::WorkspaceTrustState;
use nuo_protocol::{AgentRequest, TrustDecision, TrustDomain};

/// A thread whose project declares two domains: `mcp` trusted, `skills` refused.
fn app_with_trust_state() -> (
    App,
    String,
    tokio::sync::mpsc::UnboundedReceiver<crate::shell::client::ClientOutbound>,
) {
    let mut app = crate::shell::tests::new_app_for_relay_tests();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    app.link.tx = tx;
    let sid = "trust-session";
    app.session.current_session_id = sid.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        sid,
        None::<String>,
    ));
    app.surfaces.surfaces.select_tab(0);
    app.threads.workspace_security.root = "/tmp/trust-project".to_string();
    app.threads.workspace_security.mcp = WorkspaceTrustState::Trusted;
    app.threads.workspace_security.skills = WorkspaceTrustState::Denied;
    app.threads.workspace_security.hooks = WorkspaceTrustState::Quarantined;
    (app, sid.to_string(), rx)
}

/// Open the manager and park the cursor on `domain`, the way the operator gets there:
/// the panel is opened from the palette, then the roster is navigated. The verbs only fire
/// from inside it, so a test that skipped this step would be exercising the cursor of a
/// surface that is not on screen.
async fn open_on(
    app: &mut App,
    runtime: &crate::shell::event_loop::UiRuntime,
    sid: &str,
    domain: TrustDomain,
) {
    crate::shell::event_loop::actions::dispatch_action_for_test(
        app,
        runtime,
        crate::shell::input::InputAction::OpenWorkspaceTrust,
        sid,
    )
    .await;
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::WorkspaceTrust),
        "the manager must be on top for its verbs to mean anything (scene={:?} has_session={} available={})",
        app.current_scene(),
        app.has_session(),
        app.dialog_available(crate::shell::surfaces::DialogKind::WorkspaceTrust),
    );
    let rows = nuo_view::trust_gate::domain_standing(&app.current_workspace_security());
    let index = rows
        .iter()
        .position(|row| row.domain == domain)
        .expect("every domain has a row");
    app.set_active_index(index);
    assert_eq!(app.active_index(), index);
}

fn frames(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::shell::client::ClientOutbound>,
) -> Vec<AgentRequest> {
    let mut out = Vec::new();
    while let Ok(outbound) = rx.try_recv() {
        if let Some(request) = outbound.into_request() {
            out.push(request);
        }
    }
    out
}

#[tokio::test]
async fn grant_and_refuse_address_the_selected_domain_only() {
    for (action, expected) in [
        (
            crate::shell::input::InputAction::WorkspaceTrustGrant,
            TrustDecision::Grant,
        ),
        (
            crate::shell::input::InputAction::WorkspaceTrustDeny,
            TrustDecision::Deny,
        ),
    ] {
        let (mut app, sid, mut rx) = app_with_trust_state();
        let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
        open_on(&mut app, &runtime, &sid, TrustDomain::Skills).await;

        crate::shell::event_loop::actions::dispatch_action_for_test(
            &mut app, &runtime, action, &sid,
        )
        .await;

        let sent = frames(&mut rx);
        assert_eq!(
            sent.len(),
            1,
            "one decision must be one request, got {sent:?}"
        );
        match &sent[0] {
            AgentRequest::SetWorkspaceTrust { domain, decision } => {
                assert_eq!(
                    *domain,
                    TrustDomain::Skills,
                    "the request must address the selected row"
                );
                assert_eq!(*decision, expected);
            }
            other => panic!("expected SetWorkspaceTrust, got {other:?}"),
        }
    }
}

/// A domain with nothing declared has nothing to decide: `Absent` sends no request at all.
#[tokio::test]
async fn an_absent_domain_sends_nothing() {
    let (mut app, sid, mut rx) = app_with_trust_state();
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    open_on(&mut app, &runtime, &sid, TrustDomain::ExWorkspace).await;

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::WorkspaceTrustGrant,
        &sid,
    )
    .await;

    assert!(
        frames(&mut rx).is_empty(),
        "granting an absent domain would write a decision about a file that does not exist"
    );
}

/// Revoke is workspace-wide: it drops every grant, resets the cursor, and never carries a
/// domain (a partial revoke is a per-domain `Deny`).
#[tokio::test]
async fn revoke_is_workspace_wide() {
    let (mut app, sid, mut rx) = app_with_trust_state();
    let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
    open_on(&mut app, &runtime, &sid, TrustDomain::Hooks).await;

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::WorkspaceTrustRevokeAll,
        &sid,
    )
    .await;

    let sent = frames(&mut rx);
    assert!(
        matches!(sent.as_slice(), [AgentRequest::RevokeWorkspaceTrust]),
        "revoke must be the workspace-wide verb, got {sent:?}"
    );
    assert_eq!(
        app.surfaces
            .surfaces
            .dialogs
            .index(crate::shell::surfaces::DialogKind::WorkspaceTrust),
        0,
        "the roster changed underneath the cursor, so it goes back to the top"
    );
}

/// The manager is thread-scoped: with no thread there is no subject, so it must not mount.
#[test]
fn the_manager_is_thread_scoped() {
    use crate::shell::surfaces::{DialogKind, SceneKind};
    assert_eq!(
        DialogKind::WorkspaceTrust.scope(),
        crate::shell::surfaces::DialogScope::Thread
    );
    assert!(!DialogKind::WorkspaceTrust.is_available(SceneKind::Thread, false));
    assert!(DialogKind::WorkspaceTrust.is_available(SceneKind::Thread, true));
    assert!(
        DialogKind::ALL.contains(&DialogKind::WorkspaceTrust),
        "a dialog the palette can open must be in the canonical set"
    );
}

/// The palette reaches it by id and by name — the two ways a user gets there without chords.
#[test]
fn the_palette_reaches_the_manager() {
    use crate::shell::keymap::{CommandId, all_commands};
    assert!(
        all_commands()
            .iter()
            .any(|spec| spec.id == CommandId::WorkspaceTrust),
        "the manager is a registered command"
    );
    assert_eq!(
        crate::shell::slash_catalog::primary_for(CommandId::WorkspaceTrust),
        None,
        "`/trust` and `/untrust` are retired: the row must not advertise a spelling"
    );
    assert_eq!(
        crate::shell::keymap::command_id_from_name("trust"),
        Some(CommandId::WorkspaceTrust)
    );
}
