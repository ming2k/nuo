//! The thread context baseline (ADR-0273).
//!
//! Three facts are pinned here, and each is the reason a piece of the design
//! exists:
//!
//! 1. a thread's first request freezes the project context it was assembled
//!    from, and every later request assembles those bytes — not today's files;
//! 2. a second thread never inherits the first one's witness;
//! 3. a moved project context is disclosed exactly once per epoch.

use super::*;
use nuo_protocol::{BaselineDrift, DriftBasis, ThreadContextBaseline, WorkspaceContextSnapshot};

fn snapshot(rules: &str) -> WorkspaceContextSnapshot {
    WorkspaceContextSnapshot {
        project_rules: rules.to_string(),
        ..WorkspaceContextSnapshot::default()
    }
}

/// A trusted workspace: the state in which a baseline can exist at all.
///
/// Trust is live and outranks the freeze (`[INV-CTXEPOCH-07]`), so a fixture that
/// installs a baseline without granting Instructions is modelling a state the
/// product cannot reach.
fn trust_instructions(agent: &Agent) {
    let mut security = nuo_protocol::WorkspaceSecuritySnapshot::new("root");
    security.instructions = nuo_protocol::WorkspaceTrustState::Trusted;
    agent.set_workspace_security(security);
}

fn baseline_with(rules: &str) -> ThreadContextBaseline {
    let snapshot = snapshot(rules);
    let mut baseline = ThreadContextBaseline::birth(snapshot.clone(), 1);
    baseline.inputs = snapshot.digests();
    // A restored baseline has always been measured: the identity of the prompt it
    // describes is what the next process compares against.
    baseline.with_measured_prompt("sha256:seed", "route", 0, 0, &[])
}

/// A first request freezes the context it was assembled from, and hands the
/// record to the runtime rather than writing it itself
/// (`[INV-CTXEPOCH-04]`).
#[test]
fn the_first_request_captures_a_birth_baseline_and_hands_it_over() {
    let agent = agent();
    agent.set_thread_id("thread-context-1");
    trust_instructions(&agent);
    agent.set_project_rules("frozen rules");
    let _ = agent.model_request(&Vec::new());

    let baseline = agent
        .take_pending_baseline()
        .expect("the first request must hand a birth baseline to the runtime");
    assert_eq!(baseline.epoch, 0);
    assert_eq!(baseline.origin, nuo_protocol::BaselineOrigin::Birth);
    assert_eq!(baseline.snapshot.project_rules, "frozen rules");
    assert!(
        baseline.is_measured(),
        "a baseline is only useful once the prompt it describes has been measured"
    );
    assert_eq!(
        baseline.inputs.len(),
        nuo_protocol::FROZEN_INPUT_KEYS.len(),
        "every frozen input carries a digest"
    );
    assert!(
        !baseline.blocks.is_empty(),
        "the birth record carries the block accounting of the request it froze"
    );
    assert!(
        agent.take_pending_baseline().is_none(),
        "the handover is a take, not a peek: a second drain must find nothing"
    );
}

/// Once a baseline is installed, every later request assembles *its* bytes.
///
/// This is the whole guarantee: the files can change under the thread and the
/// prompt does not.
#[test]
fn an_installed_baseline_keeps_assembling_its_frozen_rules() {
    let agent = agent();
    agent.set_thread_id("thread-context-2");
    trust_instructions(&agent);
    let frozen = baseline_with("rules at birth");
    agent.set_context_baseline(Some(frozen));

    // The live loader now reports something else entirely.
    agent.set_project_rules("rules changed on disk");
    let request = agent.model_request(&Vec::new());
    assert!(
        request.instructions.text().contains("rules at birth"),
        "a thread must assemble the context it was frozen against:\n{}",
        request.instructions.text()
    );
    assert!(
        !request
            .instructions
            .text()
            .contains("rules changed on disk"),
        "from disk"
    );
    assert!(
        agent.take_pending_baseline().is_none(),
        "a thread that already has a baseline never re-captures one"
    );
}

/// A moved project context is disclosed once per epoch, and only for rules.
#[test]
fn a_moved_project_context_is_announced_once_per_epoch() {
    let agent = agent();
    agent.set_thread_id("thread-context-3");
    trust_instructions(&agent);
    let mut frozen = baseline_with("rules at birth");
    frozen = frozen.with_measured_prompt("sha256:seed", "route", 0, 0, &[]);
    agent.set_context_baseline(Some(frozen));

    agent.set_project_rules("rules changed on disk");
    let _ = agent.model_request(&Vec::new());
    let notice = agent
        .take_pending_baseline_notice()
        .expect("a moved rules document is disclosed");
    assert_eq!(notice.kind, nuo_tool::NoticeKind::ContextBaseline);
    assert!(notice.title.contains("epoch 0"), "{:?}", notice.title);
    assert!(
        notice
            .body
            .as_deref()
            .is_some_and(|body| body.contains("project_rules") && body.contains("/context rebase")),
        "{:?}",
        notice.body
    );

    // A second request in the same epoch says nothing new.
    let _ = agent.model_request(&Vec::new());
    assert!(
        agent.take_pending_baseline_notice().is_none(),
        "one fact, one disclosure: repeating it every turn is how a warning class dies"
    );
}

/// Reference data moving is not a rule change and is not announced.
///
/// Asserted on the kernel's own comparison: a topology-only move reaches the plan
/// (so `/context` can show it) but never raises the notice, because a notice class
/// taught to fire on reference data is a notice class the operator dismisses.
#[test]
fn a_moved_topology_is_reported_but_not_announced() {
    let agent = agent();
    agent.set_thread_id("thread-context-4");
    let live = WorkspaceContextSnapshot {
        workspace_topology: Some("- crates/a".to_string()),
        ..WorkspaceContextSnapshot::default()
    };
    let mut frozen = ThreadContextBaseline::birth(live.clone(), 1);
    frozen.inputs = live.digests();
    frozen = frozen.with_measured_prompt("sha256:seed", "route", 0, 0, &[]);
    agent.set_context_baseline(Some(frozen));

    // A topology-only difference, installed by hand: the agent's own loader also
    // reports `project_rules`, so this test isolates the policy under test.
    agent.set_context_baseline_drift_for_test(BaselineDrift::Moved {
        inputs: vec!["workspace_topology".to_string()],
        instructions_moved: false,
    });
    let _ = agent.model_request(&Vec::new());
    let plan = agent.context_plan().expect("a plan exists");
    assert!(
        matches!(plan.drift_basis, DriftBasis::ThreadBaseline { .. }),
        "a restored baseline is the comparison point, not the previous request"
    );
    assert_eq!(
        plan.baseline_drift,
        BaselineDrift::Moved {
            inputs: vec!["workspace_topology".to_string()],
            instructions_moved: false,
        },
        "the plan carries the comparison so `/context` can show it"
    );
    assert!(
        agent.take_pending_baseline_notice().is_none(),
        "reference data moving is shown, never announced"
    );
}

/// The request path is the only place a *pending* baseline is produced, and a
/// pending record never overwrites an installed one.
#[test]
fn an_installed_baseline_is_never_replaced_by_a_capture() {
    let agent = agent();
    agent.set_thread_id("thread-context-5");
    trust_instructions(&agent);
    agent.set_context_baseline(Some(baseline_with("already frozen")));
    let _ = agent.model_request(&Vec::new());
    assert!(
        agent.take_pending_baseline().is_none(),
        "a capture would silently discard the epoch the thread is running on"
    );
    assert_eq!(
        agent
            .context_baseline()
            .expect("baseline")
            .snapshot
            .project_rules,
        "already frozen"
    );
}

/// Opening a thread is itself a disclosure point.
///
/// A thread reopened after months may never make a request, and the consistency
/// guarantee is invisible without the notice: a frozen `AGENTS.md` looks like a
/// rules file that stopped being tracked.
#[test]
fn opening_a_thread_announces_a_moved_project_context() {
    let agent = agent();
    agent.set_thread_id("thread-context-6");
    trust_instructions(&agent);
    agent.set_context_baseline(Some(baseline_with("rules at birth")));
    agent.set_project_rules("rules changed on disk");

    let notice = agent
        .announce_baseline_drift_at_restore()
        .expect("a reopened thread discloses the movement before it is asked anything");
    assert_eq!(notice.kind, nuo_tool::NoticeKind::ContextBaseline);
    assert!(notice.title.contains("epoch 0"), "{:?}", notice.title);
    assert!(
        agent.announce_baseline_drift_at_restore().is_none(),
        "one epoch, one disclosure — the restore path shares the request path's latch"
    );

    // Adopting a new epoch re-arms the disclosure, because the next comparison is
    // a different fact.
    let mut adopted = baseline_with("rules now");
    adopted.epoch = 1;
    agent.set_context_baseline(Some(adopted));
    agent.set_project_rules("rules changed again");
    assert!(
        agent.announce_baseline_drift_at_restore().is_some(),
        "a rebase must earn its own disclosure"
    );
}

/// A thread that matches its baseline says nothing on open: the notice is for a
/// movement, not for the existence of a frozen context.
#[test]
fn opening_a_matching_thread_is_silent() {
    let agent = agent();
    agent.set_thread_id("thread-context-7");
    trust_instructions(&agent);
    let frozen = baseline_with("rules at birth");
    agent.set_project_rules("rules at birth");
    agent.set_context_baseline(Some(frozen));
    assert!(agent.announce_baseline_drift_at_restore().is_none());
}

/// A thread with no baseline has nothing to disclose, and must not invent one.
#[test]
fn a_thread_without_a_baseline_has_nothing_to_announce() {
    let agent = agent();
    agent.set_thread_id("thread-context-8");
    agent.set_project_rules("anything");
    assert!(agent.announce_baseline_drift_at_restore().is_none());
}

/// A revoked Instructions grant outranks the frozen baseline
/// (`[INV-CTXEPOCH-07]`).
///
/// The baseline records what the project *said*; trust decides whether the
/// project may be read at all. A freeze that outranked `/untrust` would turn a
/// security act into a request the harness silently ignores.
#[test]
fn revoking_trust_blanks_the_frozen_rules() {
    let agent = agent();
    agent.set_thread_id("thread-context-9");
    trust_instructions(&agent);
    agent.set_project_rules("rules at birth");
    agent.set_context_baseline(Some(baseline_with("rules at birth")));

    let mut security = nuo_protocol::WorkspaceSecuritySnapshot::new("root");
    security.instructions = nuo_protocol::WorkspaceTrustState::Trusted;
    agent.set_workspace_security(security);
    let trusted = agent.model_request(&Vec::new());
    assert!(
        trusted.instructions.text().contains("rules at birth"),
        "a trusted thread assembles its frozen copy"
    );

    let mut revoked = nuo_protocol::WorkspaceSecuritySnapshot::new("root");
    revoked.instructions = nuo_protocol::WorkspaceTrustState::Denied;
    agent.set_workspace_security(revoked);
    let blanked = agent.model_request(&Vec::new());
    assert!(
        !blanked.instructions.text().contains("rules at birth"),
        "revocation must reach the frozen half, or the grant is not a gate:\n{}",
        blanked.instructions.text()
    );
    assert_eq!(
        agent.context_baseline_drift(),
        BaselineDrift::None,
        "a revocation is a decision, not a file that moved; it must not be filed \
         as a drift with `/context rebase` as its remedy"
    );
}

/// `[INV-CTXEPOCH-09]`: an observation builds the bytes without committing state.
///
/// The estimate path runs on the blocking pool and, on a fresh thread, races the
/// real dispatch; `/debug preview` runs before any message exists. Both used to
/// record a measurement, advance the witness, and freeze a baseline from a request
/// no model ever saw.
#[test]
fn an_observation_does_not_capture_or_advance() {
    let agent = agent();
    agent.set_thread_id("thread-context-10");
    trust_instructions(&agent);
    agent.set_project_rules("rules");

    let _ = agent.observe_model_request(&Vec::new());
    assert!(
        agent.take_pending_baseline().is_none(),
        "an observation must not freeze the thread's context"
    );
    assert!(
        agent.context_measurement().is_none(),
        "an observation must not become the plan `/context` reports"
    );

    // And it must not move the witness: the dispatch that follows is the first
    // request, so it has nothing to be compared against.
    let first = agent.model_request(&Vec::new());
    let plan = agent.context_plan().expect("the dispatch measured a plan");
    assert_eq!(
        plan.drift_basis,
        DriftBasis::None,
        "a preview must not become the previous request the real one is judged against"
    );
    assert_eq!(plan.drift, nuo_protocol::PrefixDrift::None);
    assert!(
        agent.take_pending_baseline().is_some(),
        "the dispatch is what freezes the thread"
    );
    let _ = first;
}

/// `[INV-CTXEPOCH-08]`: a subagent shares the thread's epoch and never rewrites the
/// parent's witness.
#[test]
fn a_subagent_inherits_the_threads_epoch_and_never_captures_one() {
    let parent = agent();
    parent.set_thread_id("thread-context-11");
    trust_instructions(&parent);
    parent.set_project_rules("rules at birth");
    let frozen = baseline_with("rules at birth");
    parent.set_context_baseline(Some(frozen.clone()));
    let _ = parent.take_pending_baseline();

    let mut child = Agent::new(
        std::sync::Arc::new(TestProvider),
        Vec::new(),
        crate::AgentIdentity::default(),
    );
    child.set_kind(nuo_protocol::AgentKind::Subagent);
    child.bind_context_baseline_handle(parent.context_baseline_handle());
    trust_instructions(&child);
    child.set_project_rules("rules on disk now");

    // The child assembles the parent's frozen copy, not today's files.
    let child_plan_request = child.model_request(&Vec::new());
    assert!(
        child_plan_request
            .instructions
            .text()
            .contains("rules at birth"),
        "a child must assemble the thread's frozen project context:\n{}",
        child_plan_request.instructions.text()
    );
    assert!(
        child.take_pending_baseline().is_none(),
        "a delegation is not a thread's birth; a child never captures"
    );

    // The parent's witness is untouched: the child wrote to its own key.
    parent.set_project_rules("rules at birth");
    let _ = parent.model_request(&Vec::new());
    let plan = parent.context_plan().expect("plan");
    assert!(
        !plan.drift.is_defect_against(&plan.drift_basis),
        "a child's assembly must not make the parent report a Head defect: {:?}",
        plan.drift
    );
    let _ = frozen;
}
