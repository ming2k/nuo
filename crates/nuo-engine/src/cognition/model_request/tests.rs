//! Request-assembly unit tests (ADR-0056, ADR-0217, ADR-0273).
//!
//! Kept beside the module rather than inline: `[INV-TEST-07]` treats a 300-line
//! inline test module as the drift it is.
use super::*;

fn assembler() -> ModelRequestAssembler {
    ModelRequestAssembler::new(crate::cognition::context::default_policy())
}

fn inputs(rules: &str) -> ContextInputs {
    let mut inputs = ContextInputs::empty();
    inputs.identity_preamble = "You are Nuo.".to_string();
    inputs.project_rules = rules.to_string();
    inputs
}

fn measured_baseline(inputs: &ContextInputs, prefix: &str) -> ThreadContextBaseline {
    let mut baseline = ThreadContextBaseline::birth(inputs.workspace_snapshot(), 1);
    baseline.inputs = inputs.workspace_snapshot().digests();
    baseline.prefix_fingerprint = prefix.to_string();
    baseline.route = "route".to_string();
    baseline
}

#[test]
fn a_fresh_thread_has_no_comparison_and_says_so() {
    let plan = assembler().plan(
        PlanRequest {
            thread: "t1",
            inputs: &inputs("rules"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(plan.drift, nuo_protocol::PrefixDrift::None);
    assert_eq!(plan.drift_basis, DriftBasis::None);
    assert!(
        plan.epoch.is_none(),
        "no baseline means no epoch; inventing zero would claim a capture that \
             never happened"
    );
}

#[test]
fn a_workspace_edit_is_a_suffix_move_against_the_previous_request() {
    let assembler = assembler();
    let _first = assembler.plan(
        PlanRequest {
            thread: "t1",
            inputs: &inputs("rules"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    let second = assembler.plan(
        PlanRequest {
            thread: "t1",
            inputs: &inputs("rules v2"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(second.drift_basis, DriftBasis::PreviousRequest);
    assert!(
        matches!(second.drift, nuo_protocol::PrefixDrift::Suffix { .. }),
        "{:?}",
        second.drift
    );
    assert!(!second.drift_is_defect());
}

#[test]
fn a_second_thread_never_sees_the_first_threads_witness() {
    // The defect this pins: the master agent outlives a thread switch, so a
    // process-wide witness compared the new thread's first prompt against the
    // old thread's.
    let assembler = assembler();
    let _a = assembler.plan(
        PlanRequest {
            thread: "thread-a",
            inputs: &inputs("rules a"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    let b = assembler.plan(
        PlanRequest {
            thread: "thread-b",
            inputs: &inputs("rules b"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(
        b.drift_basis,
        DriftBasis::None,
        "a different thread has no previous request here"
    );
    assert_eq!(b.drift, nuo_protocol::PrefixDrift::None);
}

#[test]
fn a_restart_with_no_witness_compares_against_the_baseline() {
    let frozen = inputs("frozen rules");
    // Measure once to learn the real prefix identity, then throw the
    // assembler away: that is a process restart.
    let prefix = {
        let boot = assembler();
        boot.plan(
            PlanRequest {
                thread: "t1",
                inputs: &frozen,
                route: "route",
                ceiling_tokens: 16_000,
                baseline: None,
                baseline_drift: BaselineDrift::None,
            },
            AssemblyPurpose::Dispatch,
        )
        .prefix_fingerprint
    };
    let baseline = measured_baseline(&frozen, &prefix);

    let restarted = assembler();
    let resumed = restarted.plan(
        PlanRequest {
            thread: "t1",
            inputs: &frozen,
            route: "route",
            ceiling_tokens: 16_000,
            baseline: Some(&baseline),
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(resumed.drift_basis, DriftBasis::ThreadBaseline { epoch: 0 });
    assert_eq!(resumed.drift, nuo_protocol::PrefixDrift::None);
    assert_eq!(resumed.epoch, Some(0));
}

#[test]
fn a_build_change_against_a_baseline_is_reported_but_is_not_a_defect() {
    let frozen = inputs("frozen rules");
    let prefix = {
        let boot = assembler();
        boot.plan(
            PlanRequest {
                thread: "t1",
                inputs: &frozen,
                route: "route",
                ceiling_tokens: 16_000,
                baseline: None,
                baseline_drift: BaselineDrift::None,
            },
            AssemblyPurpose::Dispatch,
        )
        .prefix_fingerprint
    };
    let baseline = measured_baseline(&frozen, &prefix);

    let restarted = assembler();
    let mut changed = frozen.clone();
    changed.identity_preamble = "You are Nuo, version two.".to_string();
    let resumed = restarted.plan(
        PlanRequest {
            thread: "t1",
            inputs: &changed,
            route: "route",
            ceiling_tokens: 16_000,
            baseline: Some(&baseline),
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert!(
        matches!(resumed.drift, nuo_protocol::PrefixDrift::Head { .. }),
        "{:?}",
        resumed.drift
    );
    assert!(
        !resumed.drift_is_defect(),
        "an upgraded build is the expected cause here, not an impure source"
    );
}

#[test]
fn a_route_switch_is_route_drift_and_never_a_head_defect() {
    let assembler = assembler();
    let _first = assembler.plan(
        PlanRequest {
            thread: "t1",
            inputs: &inputs("rules"),
            route: "model-a",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    let switched = assembler.plan(
        PlanRequest {
            thread: "t1",
            inputs: &inputs("rules"),
            route: "model-b",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(switched.drift, nuo_protocol::PrefixDrift::Route);
    assert!(!switched.drift_is_defect());
}

#[test]
fn an_unmeasured_baseline_is_not_compared() {
    let frozen = inputs("rules");
    let baseline = ThreadContextBaseline::birth(frozen.workspace_snapshot(), 1);
    let plan = assembler().plan(
        PlanRequest {
            thread: "t1",
            inputs: &frozen,
            route: "route",
            ceiling_tokens: 16_000,
            baseline: Some(&baseline),
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(
        plan.drift_basis,
        DriftBasis::None,
        "an epoch with no measured prefix proves nothing about the bytes"
    );
    assert_eq!(plan.epoch, Some(0), "but the thread is still on epoch 0");
}

#[test]
fn forgetting_a_thread_drops_its_witness() {
    let assembler = assembler();
    let _first = assembler.plan(
        PlanRequest {
            thread: "t1",
            inputs: &inputs("rules"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assembler.forget("t1");
    let next = assembler.plan(
        PlanRequest {
            thread: "t1",
            inputs: &inputs("rules"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(
        next.drift_basis,
        DriftBasis::None,
        "a forgotten thread is a thread this process has never seen"
    );
}

#[test]
fn binding_a_thread_drops_the_previous_threads_witness() {
    // A long-lived server must not accumulate a witness per thread it ever
    // saw. Rebinding is the natural collection point, and the reopened thread
    // falls back to its durable baseline instead of a stale in-process one.
    let assembler = assembler();
    let _a = assembler.plan(
        PlanRequest {
            thread: "thread-a",
            inputs: &inputs("rules a"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    let frozen = inputs("rules b");
    let baseline = measured_baseline(&frozen, "sha256:b");
    let rebinding = assembler.plan(
        PlanRequest {
            thread: "thread-b",
            inputs: &frozen,
            route: "route",
            ceiling_tokens: 16_000,
            baseline: Some(&baseline),
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(
        rebinding.drift_basis,
        DriftBasis::ThreadBaseline { epoch: 0 },
        "a thread with no witness in this process compares against its baseline"
    );
    assembler.forget("thread-a");
    let back = assembler.plan(
        PlanRequest {
            thread: "thread-a",
            inputs: &inputs("rules a"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: BaselineDrift::None,
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(
        back.drift_basis,
        DriftBasis::None,
        "a collected witness is a thread this process has never seen"
    );
}

#[test]
fn the_baseline_drift_rides_the_plan_unchanged() {
    let drift = BaselineDrift::Moved {
        inputs: vec!["project_rules".to_string()],
        instructions_moved: true,
    };
    let plan = assembler().plan(
        PlanRequest {
            thread: "t1",
            inputs: &inputs("rules"),
            route: "route",
            ceiling_tokens: 16_000,
            baseline: None,
            baseline_drift: drift.clone(),
        },
        AssemblyPurpose::Dispatch,
    );
    assert_eq!(plan.baseline_drift, drift);
}
