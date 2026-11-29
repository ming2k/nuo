use super::*;
use nuo_protocol::WorkspaceTrustState;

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

#[test]
fn mounted_returns_none_when_nothing_needs_review() {
    let trusted = WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Trusted,
        skills: WorkspaceTrustState::Trusted,
        hooks: WorkspaceTrustState::Trusted,
        instructions: WorkspaceTrustState::Trusted,
        ex_workspace: WorkspaceTrustState::Trusted,
        user_assets: WorkspaceTrustState::Trusted,
    };
    assert!(TrustReviewState::mounted(&trusted).is_none());

    // A refusal is a decision: `Denied` is settled, so the gate must not
    // re-open and nag.
    let denied = WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Denied,
        skills: WorkspaceTrustState::Trusted,
        hooks: WorkspaceTrustState::Absent,
        instructions: WorkspaceTrustState::Denied,
        ex_workspace: WorkspaceTrustState::Trusted,
        user_assets: WorkspaceTrustState::Absent,
    };
    assert!(TrustReviewState::mounted(&denied).is_none());
}

#[test]
fn mounted_for_changed_content_offers_only_the_changed_domain() {
    // `Changed` used to escalate through an in-session banner instead of gating,
    // so the one state meaning "the content you approved is not the content on
    // disk" got a scroll-past toast that re-fired on every attach.
    let changed = WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Trusted,
        skills: WorkspaceTrustState::Trusted,
        hooks: WorkspaceTrustState::Trusted,
        instructions: WorkspaceTrustState::Changed,
        ex_workspace: WorkspaceTrustState::Trusted,
        user_assets: WorkspaceTrustState::Trusted,
    };
    let state = TrustReviewState::mounted(&changed).expect("changed instructions must mount");
    assert_eq!(state.rows().len(), 1);
    assert_eq!(state.rows()[0].label, "Project instructions");
    assert_eq!(state.rows()[0].status, trust_gate::TrustStatus::Changed);
    assert_eq!(state.verb(), TrustReviewVerb::Trust);
    assert!(!state.submitting());
}

#[test]
fn every_offered_asset_starts_ticked_and_only_a_grant_is_a_default() {
    let state = TrustReviewState::mounted(&quarantined_snapshot()).expect("quarantined must mount");
    assert_eq!(state.rows().len(), 3);
    assert!(
        state.ticked().iter().all(|ticked| *ticked),
        "Enter without reading must load the content the workspace was authored with"
    );
    assert_eq!(state.verb(), TrustReviewVerb::Trust);
}

#[test]
fn there_is_no_action_that_dismisses_without_deciding() {
    // The type is the guarantee: `TrustReviewAction` has navigation, toggling
    // and one commit. A `Cancel`/`Skip`/`Dismiss` variant cannot be constructed,
    // so no key can be routed to one.
    let actions = [
        TrustReviewAction::Up,
        TrustReviewAction::Down,
        TrustReviewAction::Toggle,
        TrustReviewAction::VerbPrev,
        TrustReviewAction::VerbNext,
    ];
    let mut state = TrustReviewState::mounted(&quarantined_snapshot()).expect("must mount");
    for action in actions {
        assert_eq!(
            state.apply(action),
            None,
            "{action:?} moves the decision, it does not end it"
        );
        assert!(!state.submitting(), "{action:?} must not commit anything");
    }
    assert!(
        !state.attestation_error().is_none() || state.rows().len() == 3,
        "the surface is still the open question"
    );
}

#[test]
fn submit_trusts_exactly_the_ticked_rows() {
    let mut state = TrustReviewState::mounted(&quarantined_snapshot()).expect("must mount");
    // Option 0: .nuo/mcp.json, 1: .nuo/skills/, 2: Project instructions
    state.apply(TrustReviewAction::Down);
    state.apply(TrustReviewAction::Toggle); // untick .nuo/skills/
    let outcome = state.apply(TrustReviewAction::Submit).expect("a decision");
    assert_eq!(outcome.decision, TrustDecision::Grant);
    assert_eq!(
        outcome.domains,
        vec![TrustDomain::Mcp, TrustDomain::Instructions]
    );
    assert!(state.submitting(), "the in-flight decision is inert");
}

#[test]
fn a_grant_with_nothing_ticked_is_not_a_decision() {
    // Granting zero domains would ask the server to do nothing and leave the
    // gate to re-open. The user has a verb for refusing; this is not it.
    let mut state = TrustReviewState::mounted(&quarantined_snapshot()).expect("must mount");
    for _ in 0..3 {
        state.apply(TrustReviewAction::Toggle);
        state.apply(TrustReviewAction::Down);
    }
    assert!(state.ticked().iter().all(|ticked| !ticked));
    assert_eq!(state.apply(TrustReviewAction::Submit), None);
    assert!(!state.submitting(), "an empty grant is not in flight");
}

#[test]
fn the_decline_verb_refuses_every_offered_asset() {
    // A refusal names every offered domain so it can be recorded durably — that
    // is what stops the same bytes being asked about again.
    let mut state = TrustReviewState::mounted(&quarantined_snapshot()).expect("must mount");
    state.apply(TrustReviewAction::VerbNext);
    assert_eq!(state.verb(), TrustReviewVerb::Decline);
    let outcome = state.apply(TrustReviewAction::Submit).expect("a decision");
    assert_eq!(outcome.decision, TrustDecision::Deny);
    assert_eq!(
        outcome.domains,
        vec![
            TrustDomain::Mcp,
            TrustDomain::Skills,
            TrustDomain::Instructions
        ]
    );
}

#[test]
fn the_verb_focus_wraps_in_both_directions() {
    let mut state = TrustReviewState::mounted(&quarantined_snapshot()).expect("must mount");
    assert_eq!(state.verb(), TrustReviewVerb::Trust);
    state.apply(TrustReviewAction::VerbNext);
    assert_eq!(state.verb(), TrustReviewVerb::Decline);
    state.apply(TrustReviewAction::VerbNext);
    assert_eq!(state.verb(), TrustReviewVerb::Trust, "wraps forward");
    state.apply(TrustReviewAction::VerbPrev);
    assert_eq!(state.verb(), TrustReviewVerb::Decline, "wraps backward");
}

#[test]
fn movement_wraps_over_the_offered_rows() {
    let mut state = TrustReviewState::mounted(&quarantined_snapshot()).expect("must mount");
    for expected in [1usize, 2, 0] {
        state.apply(TrustReviewAction::Down);
        assert_eq!(state.highlight(), expected);
    }
    for expected in [2usize, 1, 0] {
        state.apply(TrustReviewAction::Up);
        assert_eq!(state.highlight(), expected);
    }
}

#[test]
fn a_single_asset_gate_is_binary_and_cannot_be_toggled() {
    // The defect this pins: a one-row gate advertised no toggle but accepted
    // one, so a stray `Space` unticked the only asset and the next `Enter`
    // granted nothing — a decision the user could not see themselves making.
    let mut state = TrustReviewState::mounted(&WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Absent,
        skills: WorkspaceTrustState::Absent,
        hooks: WorkspaceTrustState::Absent,
        instructions: WorkspaceTrustState::Changed,
        ex_workspace: WorkspaceTrustState::Absent,
        user_assets: WorkspaceTrustState::Absent,
    })
    .expect("changed instructions must gate");
    assert!(!state.offers_asset_choice());
    state.apply(TrustReviewAction::Toggle);
    assert_eq!(state.ticked(), &[true], "the only asset stays ticked");
    state.apply(TrustReviewAction::Down);
    assert_eq!(state.highlight(), 0, "one row has nowhere to move");
    let outcome = state.apply(TrustReviewAction::Submit).expect("a decision");
    assert_eq!(outcome.domains, vec![TrustDomain::Instructions]);
}

#[test]
fn an_in_flight_decision_is_inert_until_the_server_answers() {
    // Cancelling in flight used to refuse the assets that were just granted, so
    // the outcome depended on which frame reached the store first.
    let mut state = TrustReviewState::mounted(&quarantined_snapshot()).expect("must mount");
    let _ = state.apply(TrustReviewAction::Submit);
    assert!(state.submitting());
    for action in [
        TrustReviewAction::Up,
        TrustReviewAction::Down,
        TrustReviewAction::Toggle,
        TrustReviewAction::VerbPrev,
        TrustReviewAction::VerbNext,
        TrustReviewAction::Submit,
    ] {
        assert_eq!(state.apply(action), None, "{action:?} is ignored in flight");
    }
}

#[test]
fn a_failed_attestation_resumes_the_decision() {
    let mut state = TrustReviewState::mounted(&quarantined_snapshot()).expect("must mount");
    let _ = state.apply(TrustReviewAction::Submit);
    assert!(state.submitting());

    state.note_attestation_error("cannot open sqlite db".to_string());
    assert!(!state.submitting());
    assert_eq!(state.attestation_error(), Some("cannot open sqlite db"));

    let retry = state.apply(TrustReviewAction::Submit).expect("a retry");
    assert_eq!(retry.decision, TrustDecision::Grant);
    assert!(state.submitting());
    assert_eq!(
        state.attestation_error(),
        Some("cannot open sqlite db"),
        "the cause stays visible until the next attempt succeeds"
    );
}

#[test]
fn the_workspace_path_appears_only_when_the_decision_crosses_the_project_boundary() {
    let project_only =
        TrustReviewState::mounted(&quarantined_snapshot()).expect("quarantined must mount");
    assert!(
        !project_only.shows_workspace(),
        "a project-only decision does not need to name the project"
    );

    let mut mixed = quarantined_snapshot();
    mixed.user_assets = WorkspaceTrustState::Quarantined;
    let with_global = TrustReviewState::mounted(&mixed).expect("user assets must mount");
    assert!(
        with_global.shows_workspace(),
        "a global asset must be distinguishable from the project's own"
    );
}

#[test]
fn the_acceptance_fixture_lists_every_domain() {
    let state = TrustReviewState::acceptance_fixture();
    assert!(state.acceptance());
    let labels: Vec<&str> = state.rows().iter().map(|row| row.label).collect();
    assert!(labels.contains(&".nuo/mcp.json"));
    assert!(labels.contains(&".nuo/skills/"));
    assert!(labels.contains(&".nuo/hooks/"));
    assert!(labels.contains(&"Project instructions"));
    assert!(labels.contains(&".nuo/config.toml"));
    assert!(
        labels.contains(&"~/.config/nuo/home.toml")
            || labels.contains(&"~/.config/nuo/config.toml")
    );
}

#[test]
fn trust_domain_all_is_still_enumerable() {
    assert!(!TrustDomain::ALL.is_empty());
}

#[test]
fn the_panel_claims_its_measure_and_yields_only_the_frame_margin() {
    // A percentage of the viewport is the wrong model: it narrowed the panel
    // on a narrow terminal (where the prompt most needs its columns) and
    // widened it on a wide one (where the row's two fields drift apart).
    let wide = Rect::new(0, 0, 200, 30);
    assert_eq!(
        panel_width(wide),
        PANEL_MAX_WIDTH,
        "a wide terminal keeps the measure and spends the rest on margin"
    );
    let standard = Rect::new(0, 0, 80, 30);
    assert_eq!(
        panel_width(standard),
        PANEL_MAX_WIDTH,
        "an 80-column terminal keeps the compact card measure instead of spanning full width"
    );
    let exact = Rect::new(0, 0, PANEL_MAX_WIDTH + PANEL_H_MARGIN, 30);
    assert_eq!(panel_width(exact), PANEL_MAX_WIDTH);
    let narrow = Rect::new(0, 0, 50, 30);
    assert_eq!(
        panel_width(narrow),
        50 - PANEL_H_MARGIN,
        "a narrow terminal gets everything but the margin"
    );
}

#[test]
fn the_panel_is_exactly_as_tall_as_what_it_paints_and_centered() {
    // The defect this pins: a fixed `clamp(12, 28)` slab pinned a short
    // prompt to the top of the screen. The panel sizes to its content and is
    // centered, so a short decision sits in the middle of the body.
    let area = Rect::new(0, 4, 80, 26);
    let panel = centered_panel(area, 56, 9);
    assert_eq!(panel.height, 9);
    assert_eq!(panel.y, area.y + (26 - 9) / 2);
}

#[test]
fn the_panel_never_exceeds_the_area_it_is_handed() {
    let area = Rect::new(0, 2, 80, 24);
    let panel = centered_panel(area, u16::MAX, u16::MAX);
    assert!(panel.width <= area.width);
    assert!(panel.height <= area.height);
    assert_eq!(panel.x, area.x);
    assert_eq!(panel.y, area.y);
}
