//! Every action that *opens a surface* must actually open it.
//!
//! `[INV-SURFACE-01]`'s dispatch has two layers: `classify_action` picks an `ActionFamily`, and
//! that family's handler runs the action. Both have catch-alls, so an action classified into
//! the wrong family — or into the right one with no arm — is silently a no-op. That happened
//! twice while building ADR-0286/0290: `OpenThreadById` landed in the navigation family and
//! `/threads <id>` did nothing, and `OpenWorkspaceTrust` landed in the dialog-verbs family and
//! the palette row did nothing. Both times every unit test around the code passed.
//!
//! This table is the gate: one row per opening action, asserted end to end through the real
//! dispatch. Adding an action without wiring it fails here instead of in a user's hands.
//!
//! Dialog *verbs* (grant/refuse/revoke, revoke-rule, clear-all) are covered where their
//! effects are observable — `shell::tests::workspace_trust` asserts the typed request each one
//! emits — because a verb's failure mode is a wrong or missing request, not a missing panel.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::shell::input::InputAction;
use crate::shell::surfaces::DialogKind;

fn app_on_a_thread() -> (App, String) {
    let mut app = crate::shell::tests::new_app_for_relay_tests();
    let sid = "surface-session";
    app.session.current_session_id = sid.to_string();
    app.open_tab(crate::shell::surfaces::ClientTab::thread(
        sid,
        None::<String>,
    ));
    app.surfaces.surfaces.select_tab(0);
    (app, sid.to_string())
}

#[tokio::test]
async fn every_surface_opening_action_opens_its_surface() {
    let table: &[(InputAction, DialogKind)] = &[
        (InputAction::OpenSessions, DialogKind::Threads),
        (InputAction::OpenModels, DialogKind::Models),
        (InputAction::OpenConnections, DialogKind::Connections),
        (InputAction::OpenPermissions, DialogKind::Permissions),
        (InputAction::OpenWorkspaceTrust, DialogKind::WorkspaceTrust),
        (InputAction::OpenTools, DialogKind::Tools),
        (InputAction::OpenMcp, DialogKind::Mcp),
        (InputAction::OpenSkills, DialogKind::Skills),
        (InputAction::OpenUsage, DialogKind::UsageStats),
        (InputAction::OpenQuotas, DialogKind::Quotas),
        (InputAction::OpenThreadStats, DialogKind::ThreadStats),
        (InputAction::OpenSessionTrace, DialogKind::SessionTrace),
        (InputAction::OpenContextPlan, DialogKind::ContextPlan),
        (InputAction::OpenNotices, DialogKind::Notices),
        (InputAction::OpenPortPalette, DialogKind::PortShare),
    ];

    for (action, expected) in table {
        let (mut app, sid) = app_on_a_thread();
        let runtime = crate::shell::event_loop::UiRuntime::minimal_for_test();
        crate::shell::event_loop::actions::dispatch_action_for_test(
            &mut app,
            &runtime,
            action.clone(),
            &sid,
        )
        .await;
        assert_eq!(
            app.active_dialog(),
            Some(*expected),
            "{action:?} was classified into a family that does not open {expected:?}"
        );
    }
}
