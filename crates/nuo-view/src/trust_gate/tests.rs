use super::*;

fn snapshot(
    mcp: WorkspaceTrustState,
    skills: WorkspaceTrustState,
    hooks: WorkspaceTrustState,
    instructions: WorkspaceTrustState,
) -> WorkspaceSecuritySnapshot {
    WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp,
        skills,
        hooks,
        instructions,
        ex_workspace: WorkspaceTrustState::Absent,
        user_assets: WorkspaceTrustState::Absent,
    }
}

#[test]
fn absent_workspace_gates_nothing() {
    assert!(!needs_review(&snapshot(
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent
    )));
}

#[test]
fn trusted_and_denied_do_not_gate() {
    assert!(!needs_review(&snapshot(
        WorkspaceTrustState::Trusted,
        WorkspaceTrustState::Trusted,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Trusted
    )));
    // Explicitly denied domains do not gate again (zero-nagging).
    assert!(!needs_review(&snapshot(
        WorkspaceTrustState::Denied,
        WorkspaceTrustState::Trusted,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Denied
    )));
}

#[test]
fn every_reviewable_state_has_a_status_and_every_settled_state_has_none() {
    // Total over the state enum: a seventh state cannot compile until its
    // gate status — and therefore its position in the vocabulary — is chosen.
    for state in [
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Quarantined,
        WorkspaceTrustState::Trusted,
        WorkspaceTrustState::Denied,
        WorkspaceTrustState::Changed,
        WorkspaceTrustState::Expired,
    ] {
        let status = TrustStatus::of(state);
        assert_eq!(
            status.is_some(),
            state.needs_review(),
            "{} must{} have a gate status",
            state.as_str(),
            if state.needs_review() { "" } else { " not" }
        );
    }
}

#[test]
fn changed_domains_gate_exactly_like_never_trusted_domains() {
    // The regression this pins. `Changed` means "the content you approved
    // is not the content on disk" — the strongest reason to ask a human,
    // and previously the only one that did *not* gate. It escalated to a
    // transient banner instead, which re-fired on every attach and could be
    // scrolled past, so the highest-risk state had the weakest affordance.
    let changed = snapshot(
        WorkspaceTrustState::Changed,
        WorkspaceTrustState::Changed,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Changed,
    );
    let quarantined = snapshot(
        WorkspaceTrustState::Quarantined,
        WorkspaceTrustState::Quarantined,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Quarantined,
    );
    assert!(
        needs_review(&changed),
        "changed content must gate: the earlier approval was for other bytes"
    );
    assert!(
        needs_review(&quarantined),
        "never-trusted content must gate"
    );

    // Same gate, same assets — only the statuses differ. The option label is
    // the asset name in both cases, so a re-review is told apart by the status
    // column, never by syntax grafted onto the label.
    let labels =
        |s: &WorkspaceSecuritySnapshot| domain_rows(s).iter().map(|r| r.label).collect::<Vec<_>>();
    assert_eq!(labels(&changed), labels(&quarantined));
    assert!(
        domain_rows(&changed)
            .iter()
            .all(|r| !r.label.contains('[') && !r.label.contains('|')),
        "an asset label carries no status syntax: {:?}",
        labels(&changed)
    );
}

#[test]
fn the_label_is_the_plain_asset_name() {
    let rows = domain_rows(&snapshot(
        WorkspaceTrustState::Quarantined,
        WorkspaceTrustState::Quarantined,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Quarantined,
    ));
    assert_eq!(
        rows.iter().map(|r| r.label).collect::<Vec<_>>(),
        vec![".nuo/mcp.json", ".nuo/skills/", "Project instructions"],
        "the label names the asset and nothing else"
    );
    // The row's status is a value on the view, not a substring to parse.
    assert_eq!(
        rows.iter().map(|r| r.status.token()).collect::<Vec<_>>(),
        vec!["new", "new", "new"]
    );
}

#[test]
fn status_tokens_are_lowercase_unbracketed_words() {
    // The state-token rule from the visual language reference. A bracketed
    // token here is indistinguishable from the `[ROLE]` badge and from a
    // `[N queued]` count, which are the two other things brackets mean.
    for status in [TrustStatus::New, TrustStatus::Changed, TrustStatus::Expired] {
        let token = status.token();
        assert_eq!(token, token.to_lowercase(), "{token} must be lowercase");
        assert!(
            !token.contains(['[', ']', '(', ')', '\u{00B7}', '|']),
            "{token} must be one bare word"
        );
        assert!(!token.contains(' '), "{token} must be one word");
    }
}

#[test]
fn a_re_review_is_the_loudest_status_and_routine_ones_are_quiet() {
    // The severity ladder, in the palette's own tones. `changed` is the one
    // status that means the approval no longer describes the bytes, so it
    // takes the warning tone; a lapsed lease and a first look must not
    // compete with it.
    let theme = Theme::default();
    assert_eq!(TrustStatus::Changed.tone(&theme), theme.warn());
    assert_eq!(TrustStatus::New.tone(&theme), theme.muted());
    assert_eq!(TrustStatus::Expired.tone(&theme), theme.dim());
    assert_ne!(
        TrustStatus::Changed.tone(&theme),
        TrustStatus::New.tone(&theme),
        "a re-review must not look like a first contact"
    );
}

#[test]
fn expired_domains_gate_for_routine_re_attestation() {
    let rows = domain_rows(&snapshot(
        WorkspaceTrustState::Expired,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
    ));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, TrustStatus::Expired);
}

#[test]
fn the_headline_names_the_reason_and_not_the_assets() {
    // A first contact and a re-review are different questions with the same
    // assets; the headline states which one is being asked. The assets are
    // the rows' job — naming them here was a second copy of the same list,
    // and the copy that had to break words to fit.
    let changed = snapshot(
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Changed,
    );
    let rows = domain_rows(&changed);
    let headline = headline(&rows);
    assert!(
        headline.contains("changed on disk"),
        "a re-review must say the bytes moved: {headline}"
    );
    assert!(
        !headline.contains("has not been reviewed"),
        "a re-review is not a first contact: {headline}"
    );
    assert!(
        !headline.contains("Project instructions"),
        "the asset is named on its row, not in the headline: {headline}"
    );

    let fresh = snapshot(
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Quarantined,
    );
    let headline = crate::trust_gate::headline(&domain_rows(&fresh));
    assert!(
        headline.contains("has not been reviewed"),
        "a first contact must say so: {headline}"
    );
    assert!(
        !headline.contains("changed on disk"),
        "a first contact is not a re-review: {headline}"
    );
}

#[test]
fn a_mixed_gate_states_every_reason_that_applies() {
    // `Changed` and `New` are different questions; a snapshot carrying both
    // must not be described as only one of them.
    let mixed = snapshot(
        WorkspaceTrustState::Trusted,
        WorkspaceTrustState::Quarantined,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Changed,
    );
    let headline = headline(&domain_rows(&mixed));
    assert!(headline.contains("changed on disk"), "{headline}");
    assert!(headline.contains("has not been reviewed"), "{headline}");
}

#[test]
fn the_consequence_is_kept_out_of_the_headline() {
    // The surface paints it in its own (secondary) tone beneath the rows.
    // Folding it into the headline forced it to share the body's full-strength
    // tone, which made the least important sentence the loudest thing on a
    // security prompt.
    let rows = domain_rows(&snapshot(
        WorkspaceTrustState::Quarantined,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Absent,
    ));
    assert!(
        !headline(&rows).contains(GATE_CONSEQUENCE),
        "the consequence is painted by the surface, not appended to the headline"
    );
    assert!(GATE_CONSEQUENCE.contains("until it changes"));
}

#[test]
fn every_offered_asset_is_a_real_domain() {
    // The rows are the decision: every one of them must name a `TrustDomain`
    // the server can persist a grant or refusal against, and the labels must be
    // injective so two rows can never be confused for one another.
    let mut all = WorkspaceSecuritySnapshot::new("/tmp/proj");
    all.mcp = WorkspaceTrustState::Quarantined;
    all.skills = WorkspaceTrustState::Quarantined;
    all.hooks = WorkspaceTrustState::Quarantined;
    all.instructions = WorkspaceTrustState::Quarantined;
    all.ex_workspace = WorkspaceTrustState::Quarantined;
    all.user_assets = WorkspaceTrustState::Quarantined;
    let rows = domain_rows(&all);
    assert_eq!(rows.len(), TrustDomain::ALL.len());
    assert_eq!(
        rows.iter().map(|r| r.domain).collect::<Vec<_>>(),
        TrustDomain::ALL.to_vec(),
        "rows follow the one enumeration order the server also uses"
    );
    let mut labels: Vec<&str> = rows.iter().map(|r| r.label).collect();
    let total = labels.len();
    labels.sort_unstable();
    labels.dedup();
    assert_eq!(labels.len(), total, "labels must be injective");
}

#[test]
fn a_snapshot_with_nothing_pending_offers_no_rows() {
    let trusted = snapshot(
        WorkspaceTrustState::Trusted,
        WorkspaceTrustState::Denied,
        WorkspaceTrustState::Absent,
        WorkspaceTrustState::Trusted,
    );
    assert!(domain_rows(&trusted).is_empty());
    assert!(headline(&domain_rows(&trusted)).is_empty());
}

#[test]
fn the_two_verbs_cover_the_two_decisions_and_nothing_else() {
    // A trust decision is a grant or a refusal. The verb type states that, and
    // each verb names the wire decision it commits — a refusal that travelled
    // as a bare domain list would be read as a grant.
    assert_eq!(TrustReviewVerb::ALL.len(), 2);
    assert_eq!(
        TrustReviewVerb::Trust.decision(),
        nuo_protocol::TrustDecision::Grant
    );
    assert_eq!(
        TrustReviewVerb::Decline.decision(),
        nuo_protocol::TrustDecision::Deny
    );
    assert_ne!(
        TrustReviewVerb::Trust.key_label(),
        TrustReviewVerb::Decline.key_label(),
        "the confirm key must name the verb it will commit"
    );
}

#[test]
fn user_assets_quarantine_needs_review_in_workspace_free() {
    let mut snap = WorkspaceSecuritySnapshot::new("workspace-free");
    snap.user_assets = WorkspaceTrustState::Quarantined;
    assert!(
        needs_review(&snap),
        "untrusted user assets must trigger the gate"
    );
    let rows = domain_rows(&snap);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "~/.config/nuo/config.toml");
}
