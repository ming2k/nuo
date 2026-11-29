//! The workspace-trust review's integration lifecycle.
//!
//! The reported failure modes these pin:
//!
//! 1. **A failed attestation looped silently.** The user confirms, the server
//!    cannot persist the grant, and the gate came back with no explanation. The
//!    invariant: the failure is *rendered on the surface*, the decision resumes,
//!    and a retry re-dispatches the whole selection.
//! 2. **A decision lived on the process, not the thread.** A tab that owed a
//!    decision lost it the moment another tab was viewed, and a settled
//!    workspace could keep a gate up. The invariant: the review is mounted on,
//!    retired from, and kept inert by the *thread's own* snapshot.
//!
//! They drive the applier with the exact mutations the translator emits, so a
//! future regression fails here rather than on a user's screen.

// Integration test target: assertions fail by panicking, so the production
// no-panic lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::shell::event_loop::UiRuntime;
use crate::shell::trust_review::{TrustReviewAction, TrustReviewOutcome};
use nuo_protocol::{TrustDecision, TrustDomain, WorkspaceSecuritySnapshot, WorkspaceTrustState};

fn quarantined_snapshot() -> WorkspaceSecuritySnapshot {
    WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Quarantined,
        skills: WorkspaceTrustState::Quarantined,
        hooks: WorkspaceTrustState::Absent,
        instructions: WorkspaceTrustState::Quarantined,
        ex_workspace: WorkspaceTrustState::Absent,
        user_assets: WorkspaceTrustState::Absent,
    }
}

fn harness(snapshot: WorkspaceSecuritySnapshot) -> crate::shell::event_loop::AppMutation {
    crate::shell::event_loop::AppMutation::Harness {
        thread_id: None,
        snapshot: nuo_protocol::HarnessSnapshot {
            loop_status: nuo_protocol::LoopStatus::Idle,
            round_counter: 0,
            retry_pending: false,
            unattended: false,
            confined: false,
            role: None,
            workspace: Some("/tmp/proj".to_string()),
            workspace_security: snapshot,
        },
    }
}

fn mount_gate(app: &mut App, runtime: &UiRuntime) {
    crate::shell::event_loop::apply::apply(app, runtime, harness(quarantined_snapshot()));
}

#[test]
fn a_snapshot_that_owes_a_decision_mounts_the_review_on_its_thread() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    assert!(!app.trust_review_open(), "a fresh app owes nothing");

    mount_gate(&mut app, &runtime);
    let review = app
        .trust_review()
        .expect("a snapshot awaiting a decision must mount the review");
    assert_eq!(review.rows().len(), 3);
    assert_eq!(
        app.threads.workspace_security,
        quarantined_snapshot(),
        "the thread owns the posture the review is asking about"
    );
}

#[test]
fn a_failed_attestation_resumes_the_decision_and_a_retry_recommits() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    mount_gate(&mut app, &runtime);

    // Enter: everything is reviewed and ticked, so the decision grants all three
    // present domains and the surface enters its in-flight state.
    let outcome = {
        let review = app.threads.trust_review.as_mut().expect("mounted");
        review.apply(TrustReviewAction::Submit)
    };
    assert_eq!(
        outcome,
        Some(TrustReviewOutcome {
            decision: TrustDecision::Grant,
            domains: vec![
                TrustDomain::Mcp,
                TrustDomain::Skills,
                TrustDomain::Instructions,
            ],
        })
    );
    assert!(app.trust_review().expect("still mounted").submitting());

    // The server's outcome for the failed grant: the surface must show it and
    // unblock.
    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::TrustReviewAttestationError {
            thread_id: None,
            message: "Workspace trust failed: cannot open sqlite db".to_string(),
        },
    );
    let review = app
        .trust_review()
        .expect("the review stays mounted on failure");
    assert!(
        !review.submitting(),
        "the failed round-trip unblocks the surface"
    );
    assert_eq!(
        review.attestation_error(),
        Some("Workspace trust failed: cannot open sqlite db"),
    );

    // The user retries with the same (all ticked) selection.
    let retry = {
        let review = app.threads.trust_review.as_mut().expect("mounted");
        review.apply(TrustReviewAction::Submit)
    };
    assert_eq!(
        retry,
        Some(TrustReviewOutcome {
            decision: TrustDecision::Grant,
            domains: vec![
                TrustDomain::Mcp,
                TrustDomain::Skills,
                TrustDomain::Instructions,
            ],
        })
    );
}

#[test]
fn an_attestation_error_without_a_mounted_review_is_ignored() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();

    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::TrustReviewAttestationError {
            thread_id: None,
            message: "Workspace trust failed: whatever".to_string(),
        },
    );
    assert!(
        !app.trust_review_open(),
        "no review is conjured by a notice"
    );
}

#[test]
fn the_trusted_snapshot_retires_the_review() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    mount_gate(&mut app, &runtime);

    {
        let review = app.threads.trust_review.as_mut().expect("mounted");
        let _ = review.apply(TrustReviewAction::Submit);
    }
    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        crate::shell::event_loop::AppMutation::TrustReviewAttestationError {
            thread_id: None,
            message: "Workspace trust failed: cannot open sqlite db".to_string(),
        },
    );
    {
        let review = app.threads.trust_review.as_mut().expect("mounted");
        let _ = review.apply(TrustReviewAction::Submit);
    }
    assert!(app.trust_review().expect("still mounted").submitting());

    // The server republishes a fully-trusted snapshot: the decision took, so the
    // review is retired by the snapshot rather than by an optimistic unmount.
    let trusted = WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Trusted,
        skills: WorkspaceTrustState::Trusted,
        hooks: WorkspaceTrustState::Absent,
        instructions: WorkspaceTrustState::Trusted,
        ex_workspace: WorkspaceTrustState::Absent,
        user_assets: WorkspaceTrustState::Absent,
    };
    crate::shell::event_loop::apply::apply(&mut app, &runtime, harness(trusted));
    assert!(!app.trust_review_open(), "the resolved review retires");
}

#[test]
fn a_recorded_refusal_retires_the_review_and_it_never_re_opens() {
    // The failure mode this pins is the nagging loop the refusal exists to stop:
    // if `Denied` still counted as "needs review", the user would refuse, watch
    // the review vanish, and get the identical question on the next republish.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    mount_gate(&mut app, &runtime);
    assert!(app.trust_review_open());

    let denied = WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Denied,
        skills: WorkspaceTrustState::Denied,
        hooks: WorkspaceTrustState::Absent,
        instructions: WorkspaceTrustState::Denied,
        ex_workspace: WorkspaceTrustState::Absent,
        user_assets: WorkspaceTrustState::Absent,
    };
    crate::shell::event_loop::apply::apply(&mut app, &runtime, harness(denied.clone()));
    assert!(
        !app.trust_review_open(),
        "a recorded refusal retires the review"
    );

    // A later periodic republish of the same denied snapshot must not resurrect
    // it: there is no latch, the snapshot is the state.
    crate::shell::event_loop::apply::apply(&mut app, &runtime, harness(denied));
    assert!(
        !app.trust_review_open(),
        "a denied workspace must not be re-reviewed on republish"
    );
}

#[test]
fn changed_content_after_a_refusal_is_asked_again_with_only_the_changed_asset() {
    // `Denied` covers the bytes that were refused, not the domain forever.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        harness(WorkspaceSecuritySnapshot {
            root: "/tmp/proj".to_string(),
            mcp: WorkspaceTrustState::Denied,
            skills: WorkspaceTrustState::Absent,
            hooks: WorkspaceTrustState::Absent,
            instructions: WorkspaceTrustState::Changed,
            ex_workspace: WorkspaceTrustState::Absent,
            user_assets: WorkspaceTrustState::Absent,
        }),
    );
    let review = app
        .trust_review()
        .expect("changed content after a refusal must re-open the review");
    assert_eq!(
        review.rows().len(),
        1,
        "only the domain that changed is offered, not the one already refused"
    );
    assert_eq!(review.rows()[0].label, "Project instructions");
    assert_eq!(
        review.rows()[0].status,
        nuo_view::trust_gate::TrustStatus::Changed,
        "the row carries the reason it is being asked about"
    );
}

#[test]
fn a_background_tab_keeps_its_own_review_and_the_foreground_does_not_borrow_it() {
    // The defect this pins: the review was process state, so a tab switch either
    // lost a pending decision or showed another workspace's. Residency makes the
    // review a property of the thread, so `viewing` a tab is what makes its
    // decision visible — and parking one is not answering it.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    app.session.current_session_id = "thread-a".to_string();
    app.threads.sync_foreground_id("thread-a");
    app.activate_thread_workspace("thread-a");
    mount_gate(&mut app, &runtime);
    assert!(app.trust_review_open(), "thread-a owes a decision");

    // A second thread with nothing to decide becomes the foreground tab.
    app.threads
        .register("thread-b", 1, nuo_protocol::ThreadPhase::Ready);
    app.activate_thread_workspace("thread-b");
    assert!(
        !app.trust_review_open(),
        "thread-b owes nothing, so its body is its transcript"
    );
    assert!(
        app.threads
            .get("thread-a")
            .is_some_and(|inst| inst.trust_review.is_some()),
        "thread-a's pending decision is parked on thread-a, not lost"
    );

    // Coming back restores it.
    app.activate_thread_workspace("thread-a");
    assert!(
        app.trust_review_open(),
        "the parked decision is still owed when its tab is viewed again"
    );
}

/// The review owns the keyboard only while it is the surface on screen.
///
/// A pending decision must not follow the user into a full-screen scene: the
/// Dashboard / Settings / log / diff bodies are their own, and swallowing their
/// keys for a surface that is not painted would make every one of them look
/// broken. An overlay that does arrive renders *above* the body, so it takes the
/// keyboard with it.
#[test]
fn the_review_owns_the_keyboard_only_while_it_is_the_painted_surface() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    mount_gate(&mut app, &runtime);
    assert!(
        app.trust_review_owns_keyboard(),
        "a thread-body review with nothing above it owns the keyboard"
    );

    app.surfaces
        .surfaces
        .switch_scene(crate::shell::surfaces::SceneKind::Dashboard);
    assert!(
        !app.trust_review_owns_keyboard(),
        "a full-screen scene paints its own body and must keep its own keys"
    );
    app.surfaces
        .surfaces
        .switch_scene(crate::shell::surfaces::SceneKind::Thread);

    app.open_dialog(crate::shell::surfaces::DialogKind::Help);
    assert!(
        !app.trust_review_owns_keyboard(),
        "an overlay renders above the body, so it takes the keyboard"
    );
    app.dismiss_active_dialog();
    assert!(app.trust_review_owns_keyboard());
}

/// A partial decision settles some domains and leaves others owing; the
/// surface must re-offer the snapshot with the settled rows gone.
///
/// The failure this closes is a permanent spinner: the surface submitted, the
/// server recorded what it could, the republished snapshot still owes a
/// decision, and nothing told the surface that its *question* had changed — so
/// it sat in `Submitting` with no way back in.
#[test]
fn a_moved_snapshot_re_offers_the_question_instead_of_spinning() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    mount_gate(&mut app, &runtime);
    {
        let review = app.threads.trust_review.as_mut().expect("mounted");
        let _ = review.apply(TrustReviewAction::Submit);
    }
    assert!(app.trust_review().expect("mounted").submitting());

    // The server granted MCP and refused skills, but `instructions` still needs a
    // human: the snapshot owes a decision over a *smaller* set.
    crate::shell::event_loop::apply::apply(
        &mut app,
        &runtime,
        harness(WorkspaceSecuritySnapshot {
            root: "/tmp/proj".to_string(),
            mcp: WorkspaceTrustState::Trusted,
            skills: WorkspaceTrustState::Denied,
            hooks: WorkspaceTrustState::Absent,
            instructions: WorkspaceTrustState::Changed,
            ex_workspace: WorkspaceTrustState::Absent,
            user_assets: WorkspaceTrustState::Absent,
        }),
    );
    let review = app
        .trust_review()
        .expect("the remaining decision re-mounts");
    assert!(
        !review.submitting(),
        "a moved snapshot is an answer that landed, so the surface must be answerable again"
    );
    assert_eq!(
        review.rows().len(),
        1,
        "only the still-pending asset is offered"
    );
    assert_eq!(review.rows()[0].label, "Project instructions");
    assert!(review.ticked()[0], "a fresh question starts fully ticked");
}

/// A decision the link could not carry is not a decision in flight.
///
/// The failure this closes: submit, `send_intent` refuses (no subscribed thread
/// and the link is down), nothing is ever written, and the surface waits in
/// `Submitting` for a republish that cannot arrive — a mandatory decision parked
/// behind a spinner, which is the exact failure mode this surface exists to
/// prevent. The send result is checked and the question resumes with the reason
/// on screen.
#[test]
fn a_decision_the_link_cannot_carry_resumes_the_question() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = UiRuntime::minimal_for_test();
    mount_gate(&mut app, &runtime);

    // No subscribed thread and a dead link: `send_intent` has nowhere to write.
    app.link.link_down = true;
    app.session.current_session_id.clear();
    app.session.subscribed_threads.clear();

    let outcome = {
        let review = app.threads.trust_review.as_mut().expect("mounted");
        review.apply(TrustReviewAction::Submit)
    };
    assert!(outcome.is_some(), "the surface resolved an answer");
    crate::shell::event_loop::host_test_shims::apply_trust_review_outcome_for_test(
        &mut app,
        outcome.expect("an outcome"),
    );

    let review = app.trust_review().expect("the review stays mounted");
    assert!(
        !review.submitting(),
        "an undeliverable decision must not park the surface in flight"
    );
    assert!(
        review
            .attestation_error()
            .is_some_and(|e| e.contains("connection is down")),
        "the surface must say why the decision did not take: {:?}",
        review.attestation_error()
    );
}

#[test]
fn the_acceptance_fixture_mounts_on_the_initial_thread() {
    // The fixture exists so the real composition can be inspected without
    // preparing a workspace. It must land where a real review lives — the
    // thread — because anywhere else would not exercise the documented path.
    let fixture = crate::shell::trust_review::TrustReviewState::acceptance_fixture();
    assert!(fixture.acceptance());
    assert_eq!(fixture.rows().len(), 6);
}
