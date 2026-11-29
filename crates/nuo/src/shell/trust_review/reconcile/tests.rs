//! The four-case reconciliation rule, stated as a table of its own.
//!
//! These drive the function directly rather than through the applier: the rule is
//! the surface's lifecycle, and a test that has to build a whole `App` to ask
//! "does a moved snapshot re-offer?" is a test that stops being written.

use super::*;
use nuo_protocol::{WorkspaceSecuritySnapshot, WorkspaceTrustState};

fn thread(snapshot: WorkspaceSecuritySnapshot) -> ThreadInstance {
    let mut inst = ThreadInstance::new("t-review", 1, nuo_protocol::ThreadPhase::Ready);
    inst.workspace_security = snapshot;
    inst
}

fn snapshot(
    instructions: WorkspaceTrustState,
    mcp: WorkspaceTrustState,
) -> WorkspaceSecuritySnapshot {
    let mut snap = WorkspaceSecuritySnapshot::new("/tmp/proj");
    snap.instructions = instructions;
    snap.mcp = mcp;
    snap
}

#[test]
fn owes_a_decision_and_nothing_is_mounted() {
    let mut inst = thread(snapshot(
        WorkspaceTrustState::Changed,
        WorkspaceTrustState::Absent,
    ));
    assert!(reconcile(&mut inst));
    assert_eq!(inst.trust_review.as_ref().map(|r| r.rows().len()), Some(1));
}

#[test]
fn owes_nothing_and_something_is_mounted() {
    let mut inst = thread(snapshot(
        WorkspaceTrustState::Trusted,
        WorkspaceTrustState::Trusted,
    ));
    inst.trust_review = Some(TrustReviewState::acceptance_fixture());
    assert!(reconcile(&mut inst));
    assert!(
        inst.trust_review.is_none(),
        "a settled workspace retires the review"
    );
}

#[test]
fn owes_a_different_decision_than_the_mounted_one() {
    // A partial grant settles one domain and leaves another owing: the open
    // question is a different one, so the surface must re-offer it rather than
    // wait in `Submitting` for a republish that changes nothing it looks at.
    let mut inst = thread(snapshot(
        WorkspaceTrustState::Changed,
        WorkspaceTrustState::Trusted,
    ));
    assert!(reconcile(&mut inst));
    let _ = inst
        .trust_review
        .as_mut()
        .expect("mounted")
        .apply(crate::shell::trust_review::TrustReviewAction::Submit);
    assert!(inst.trust_review.as_ref().expect("mounted").submitting());

    inst.workspace_security = {
        let mut moved = snapshot(WorkspaceTrustState::Changed, WorkspaceTrustState::Trusted);
        moved.skills = WorkspaceTrustState::Quarantined;
        moved
    };
    assert!(reconcile(&mut inst), "a moved offered set re-offers");
    let review = inst.trust_review.as_ref().expect("re-mounted");
    assert!(!review.submitting(), "the surface is answerable again");
    assert_eq!(review.rows().len(), 2, "the new set is what is offered");
}

#[test]
fn owes_the_same_decision_and_one_is_in_flight() {
    let mut inst = thread(snapshot(
        WorkspaceTrustState::Changed,
        WorkspaceTrustState::Absent,
    ));
    assert!(reconcile(&mut inst));
    let _ = inst
        .trust_review
        .as_mut()
        .expect("mounted")
        .apply(crate::shell::trust_review::TrustReviewAction::Submit);
    assert!(inst.trust_review.as_ref().expect("mounted").submitting());
    // The same snapshot republished: nothing moved, so the in-flight decision is
    // left alone (re-mounting here made the grant race the refusal of the same
    // assets).
    assert!(
        !reconcile(&mut inst),
        "an unchanged snapshot changes nothing"
    );
    assert!(
        inst.trust_review.as_ref().expect("mounted").submitting(),
        "the decision is still in flight"
    );
}

#[test]
fn an_attestation_error_needs_a_mounted_review() {
    let mut inst = thread(snapshot(
        WorkspaceTrustState::Changed,
        WorkspaceTrustState::Absent,
    ));
    assert!(
        !note_attestation_error(&mut inst, "no review here".to_string()),
        "an unmounted thread must not swallow the notice"
    );
    reconcile(&mut inst);
    assert!(note_attestation_error(
        &mut inst,
        "cannot persist".to_string()
    ));
    assert_eq!(
        inst.trust_review
            .as_ref()
            .expect("mounted")
            .attestation_error(),
        Some("cannot persist")
    );
}
