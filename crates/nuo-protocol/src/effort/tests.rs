use super::*;

const TEST_FULL: &[Effort] = &[
    Effort::Low,
    Effort::Medium,
    Effort::High,
    Effort::Xhigh,
    Effort::Max,
];
const TEST_GAPPED: &[Effort] = &[Effort::Low, Effort::High, Effort::Max];
const TEST_LEVEL: &[Effort] = &[Effort::Minimal, Effort::Low, Effort::Medium, Effort::High];
const TEST_GLM: &[Effort] = &[Effort::Low, Effort::High, Effort::Xhigh, Effort::Max];

#[test]
fn parse_round_trips() {
    for e in Effort::ORDER {
        assert_eq!(Effort::parse(e.as_str()), Some(e));
    }
    assert_eq!(Effort::parse("nonsense"), None);
    assert_eq!(Effort::parse("  HIGH "), Some(Effort::High));
}

#[test]
fn every_tier_has_a_nonempty_description() {
    for e in Effort::ORDER {
        assert!(
            !e.description().is_empty(),
            "{:?} is missing a picker caption",
            e
        );
    }
    // None must read as the explicit off state, distinct from the tiers.
    assert!(Effort::None.description().contains("off"));
}

#[test]
fn clamp_downgrades_unsupported_tier() {
    // xhigh on a model that tops out at high → high.
    assert_eq!(Effort::Xhigh.clamp_to(COMMON_LADDER), Effort::High);
    // max on a full-tier model stays max.
    assert_eq!(Effort::Max.clamp_to(TEST_FULL), Effort::Max);
    // low is honored everywhere.
    assert_eq!(Effort::Low.clamp_to(COMMON_LADDER), Effort::Low);
}

#[test]
fn clamp_snaps_up_to_shallowest_supported_tier() {
    // A ladder that skips `medium`: a `medium` override snaps up to `low`.
    assert_eq!(Effort::Medium.clamp_to(TEST_GAPPED), Effort::Low);
    // high is on the ladder and stays; max is honored too.
    assert_eq!(Effort::High.clamp_to(TEST_GAPPED), Effort::High);
    assert_eq!(Effort::Max.clamp_to(TEST_GAPPED), Effort::Max);
    // An empty ladder has no answer at all; every production caller guards
    // emptiness before clamping ([INV-EFFORT-01] in ADR-0279), so this is a
    // documented unreachable case rather than a policy choice.
    assert_eq!(Effort::Low.clamp_to(&[]), Effort::DEFAULT_WHEN_UNSPECIFIED);
}

#[test]
fn level_ladder_clamps_deep_rungs_down() {
    // Level ladder tops out at `high`; xhigh/max clamp down, never escape.
    assert_eq!(Effort::Max.clamp_to(TEST_LEVEL), Effort::High);
    assert_eq!(Effort::Xhigh.clamp_to(TEST_LEVEL), Effort::High);
    // minimal is the floor and is honored.
    assert_eq!(Effort::Minimal.clamp_to(TEST_LEVEL), Effort::Minimal);
}

#[test]
fn gapped_ladders_clamp() {
    assert_eq!(Effort::Medium.clamp_to(TEST_GAPPED), Effort::Low);
    assert_eq!(Effort::Xhigh.clamp_to(TEST_GAPPED), Effort::High);
    assert_eq!(Effort::Xhigh.clamp_to(TEST_GLM), Effort::Xhigh);
    assert_eq!(Effort::Medium.clamp_to(TEST_GLM), Effort::Low);
}

#[test]
fn clamp_up_snaps_to_the_nearest_supported_rung_at_or_above() {
    // A gapped ladder never resolves the midpoint DOWNWARD: this is the
    // whole point of the upward clamp, and the bug it fixes.
    assert_eq!(Effort::Medium.clamp_up_to(TEST_GAPPED), Effort::High);
    assert_eq!(Effort::Medium.clamp_up_to(TEST_GLM), Effort::High);
    // A ladder that carries the requested rung keeps it verbatim.
    assert_eq!(Effort::Medium.clamp_up_to(TEST_FULL), Effort::Medium);
    assert_eq!(Effort::Low.clamp_up_to(TEST_LEVEL), Effort::Low);
    assert_eq!(Effort::Minimal.clamp_up_to(TEST_LEVEL), Effort::Minimal);
    // Above the ceiling resolves to the deepest rung, never beyond it.
    assert_eq!(Effort::Max.clamp_up_to(TEST_FULL), Effort::Max);
    assert_eq!(Effort::Max.clamp_up_to(TEST_GAPPED), Effort::Max);
    assert_eq!(Effort::Ultra.clamp_up_to(TEST_FULL), Effort::Max);
    // Below the floor snaps up to the shallowest rung.
    assert_eq!(Effort::None.clamp_up_to(TEST_GAPPED), Effort::Low);
    // No ladder -> the neutral default, never a panic.
    assert_eq!(
        Effort::High.clamp_up_to(&[]),
        Effort::DEFAULT_WHEN_UNSPECIFIED
    );
}

#[test]
fn clamp_to_and_clamp_up_to_disagree_only_in_the_gap() {
    // The two clamps exist for two different questions and must not be
    // interchangeable. For every ladder/rung pair they agree exactly when
    // the rung is present; in a gap they pull in opposite directions.
    for ladder in [TEST_FULL, TEST_GAPPED, TEST_GLM, TEST_LEVEL] {
        for rung in Effort::ORDER {
            if ladder.contains(&rung) {
                assert_eq!(
                    rung.clamp_to(ladder),
                    rung,
                    "{rung:?} is on {ladder:?} and must pass through both clamps"
                );
                assert_eq!(rung.clamp_up_to(ladder), rung);
            }
        }
    }
    // A user's explicit choice may be capped down…
    assert_eq!(Effort::Medium.clamp_to(TEST_GAPPED), Effort::Low);
    assert_eq!(Effort::Medium.clamp_to(TEST_GLM), Effort::Low);
    // …while a default may not.
    assert_eq!(Effort::Medium.clamp_up_to(TEST_GAPPED), Effort::High);
    assert_eq!(Effort::Medium.clamp_up_to(TEST_GLM), Effort::High);
}

#[test]
fn channel_default_is_the_neutral_midpoint_snapped_up() {
    // The declared preference wins when the ladder carries it.
    assert_eq!(
        Effort::channel_default(Some(Effort::Max), TEST_FULL),
        Some(Effort::Max)
    );
    assert_eq!(
        Effort::channel_default(Some(Effort::Low), TEST_FULL),
        Some(Effort::Low),
        "an explicit shallow preference is still honored"
    );
    // Absent declaration -> the neutral midpoint, snapped UP onto the
    // ladder. This is the rule: `LOW_HIGH_MAX` (`TEST_GAPPED`) must serve
    // `high`, not `low`.
    assert_eq!(
        Effort::channel_default(None, TEST_GAPPED),
        Some(Effort::High)
    );
    assert_eq!(Effort::channel_default(None, TEST_GLM), Some(Effort::High));
    assert_eq!(
        Effort::channel_default(None, TEST_FULL),
        Some(Effort::Medium)
    );
    assert_eq!(
        Effort::channel_default(None, TEST_LEVEL),
        Some(Effort::Medium)
    );
    // A declared preference missing from the ladder snaps up too, rather
    // than silently degrading below what the provider asked for.
    assert_eq!(
        Effort::channel_default(Some(Effort::Medium), TEST_GAPPED),
        Some(Effort::High)
    );
    // Deeper than the ceiling -> the ceiling.
    assert_eq!(
        Effort::channel_default(Some(Effort::Max), TEST_LEVEL),
        Some(Effort::High)
    );
    // No ladder means no default: the request omits the field entirely.
    assert_eq!(Effort::channel_default(Some(Effort::High), &[]), None);
    assert_eq!(Effort::channel_default(None, &[]), None);
}

#[test]
fn effort_level_parse_never_drops() {
    // Known rungs parse to Known.
    assert_eq!(EffortLevel::parse("high"), EffortLevel::Known(Effort::High));
    assert_eq!(
        EffortLevel::parse("  MAX "),
        EffortLevel::Known(Effort::Max)
    );
    // An unknown provider tier is preserved verbatim as Other — the whole
    // point: a live-advertised tier outside the vocabulary is not lost.
    assert_eq!(
        EffortLevel::parse("turbo"),
        EffortLevel::Other("turbo".to_string())
    );
    assert_eq!(
        EffortLevel::parse("draft"),
        EffortLevel::Other("draft".to_string())
    );
}

#[test]
fn effort_level_round_trips_through_serde() {
    // Known serializes as its wire string (back-compat with persisted TOML).
    let high = EffortLevel::Known(Effort::High);
    assert_eq!(serde_json::to_string(&high).unwrap(), "\"high\"");
    assert_eq!(
        serde_json::from_str::<EffortLevel>("\"high\"").unwrap(),
        EffortLevel::Known(Effort::High)
    );
    // Other serializes as the raw string and round-trips.
    let turbo = EffortLevel::Other("turbo".to_string());
    assert_eq!(serde_json::to_string(&turbo).unwrap(), "\"turbo\"");
    assert_eq!(
        serde_json::from_str::<EffortLevel>("\"turbo\"").unwrap(),
        EffortLevel::Other("turbo".to_string())
    );
}

#[test]
fn clamp_to_levels_ranks_known_and_passes_through_other() {
    // Known request against a ladder with an Other rung: Other is invisible
    // to ranking; the request clamps among known rungs.
    let ladder = vec![
        EffortLevel::Known(Effort::Low),
        EffortLevel::Other("turbo".to_string()),
        EffortLevel::Known(Effort::High),
    ];
    // xhigh (above the known max of high) clamps down to high; turbo is not
    // a ranking target.
    assert_eq!(
        Effort::Xhigh.clamp_to_levels(&ladder),
        EffortLevel::Known(Effort::High)
    );
    // A request shallower than the floor snaps up to the shallowest known.
    assert_eq!(
        Effort::Minimal.clamp_to_levels(&ladder),
        EffortLevel::Known(Effort::Low)
    );
}

#[test]
fn clamp_to_levels_exact_name_match_passes_through() {
    // If an Other rung reuses a known request's wire string, it passes
    // through verbatim (provider named it, provider honors it).
    let ladder = vec![EffortLevel::Other("high".to_string())];
    assert_eq!(
        Effort::High.clamp_to_levels(&ladder),
        EffortLevel::Other("high".to_string())
    );
}

#[test]
fn clamp_to_levels_other_is_never_a_default() {
    // When no ranked rung fits, the fallback is the shallowest KNOWN rung —
    // never an Other tier, whose depth is unknowable.
    let ladder = vec![
        EffortLevel::Other("turbo".to_string()),
        EffortLevel::Known(Effort::High),
    ];
    assert_eq!(
        Effort::Minimal.clamp_to_levels(&ladder),
        EffortLevel::Known(Effort::High)
    );
}

#[test]
fn reasoning_effort_control_resolve_caps_without_escalating() {
    // Uncontrolled preserves the route verbatim.
    assert_eq!(ReasoningEffortControl::resolve(None, None), None);
    assert_eq!(
        ReasoningEffortControl::resolve(None, Some(Effort::Medium)),
        Some(Effort::Medium)
    );

    let cap_low = Some(ReasoningEffortControl::Cap(Effort::Low));
    // Off and shallower tiers stay untouched.
    assert_eq!(
        ReasoningEffortControl::resolve(cap_low, Some(Effort::None)),
        Some(Effort::None)
    );
    assert_eq!(
        ReasoningEffortControl::resolve(cap_low, Some(Effort::Minimal)),
        Some(Effort::Minimal)
    );
    assert_eq!(
        ReasoningEffortControl::resolve(cap_low, Some(Effort::Low)),
        Some(Effort::Low)
    );
    // Deeper tiers and unconfigured server defaults clamp to Low.
    assert_eq!(
        ReasoningEffortControl::resolve(cap_low, Some(Effort::High)),
        Some(Effort::Low)
    );
    assert_eq!(
        ReasoningEffortControl::resolve(cap_low, None),
        Some(Effort::Low)
    );

    // Override forces regardless of route setting.
    assert_eq!(
        ReasoningEffortControl::resolve(
            Some(ReasoningEffortControl::Override(Effort::None)),
            Some(Effort::High),
        ),
        Some(Effort::None)
    );
}

#[test]
fn reasoning_effort_control_switchable_preserves_disabled_state() {
    let cap_low = Some(ReasoningEffortControl::Cap(Effort::Low));
    // Off stays off without leaking an explicit effort.
    assert_eq!(
        ReasoningEffortControl::resolve_switchable(cap_low, false, None),
        (false, None)
    );
    // An unconfigured route is capped against the pessimistic base assumption,
    // not the framework's default depth: a cap must assume the vendor could
    // serve deeper and therefore send the cap explicitly.
    assert_eq!(
        ReasoningEffortControl::resolve_switchable(cap_low, true, None),
        (true, Some(Effort::Low))
    );
    // Active shallower effort stays shallower.
    assert_eq!(
        ReasoningEffortControl::resolve_switchable(cap_low, true, Some(Effort::Minimal)),
        (true, Some(Effort::Minimal))
    );
    // A cap deeper than the base assumption preserves None instead of forcing
    // an explicit field (the wire omits effort and the vendor default stands).
    assert_eq!(
        ReasoningEffortControl::resolve_switchable(
            Some(ReasoningEffortControl::Cap(Effort::Max)),
            true,
            None,
        ),
        (true, None)
    );
    // A cap that lands exactly ON the base assumption still preserves None —
    // nothing is exceeded, so nothing is stamped.
    assert_eq!(
        ReasoningEffortControl::resolve_switchable(
            Some(ReasoningEffortControl::Cap(
                ReasoningEffortControl::CAP_BASE_ASSUMPTION
            )),
            true,
            None,
        ),
        (true, None)
    );
    // One rung below the base assumption must fire, because the unknown
    // vendor default could be as deep as the assumption.
    assert_eq!(
        ReasoningEffortControl::resolve_switchable(
            Some(ReasoningEffortControl::Cap(Effort::Medium)),
            true,
            None,
        ),
        (true, Some(Effort::Medium))
    );
    // Explicit Override(None) disables active thinking.
    assert_eq!(
        ReasoningEffortControl::resolve_switchable(
            Some(ReasoningEffortControl::Override(Effort::None)),
            true,
            Some(Effort::High),
        ),
        (false, None)
    );
}

/// `COMMON_LADDER` is the **only** spelling of the generic conservative subset.
///
/// It used to exist twice: here and as `nuo_provider::effort_ladders::COMMON`,
/// byte-identical, both documented as "the fallback". A duplicate constant is not
/// a style problem — the day one gained a rung the other did not, two providers
/// would answer "what does an unknown model accept?" differently with no
/// compiler complaint. The provider copy is now deleted, and provider specs
/// import this one (ADR-0279).
///
/// This test pins the *content*, which is what a careless edit would move: the
/// subset is conservative on purpose — no `xhigh`/`max` (a model whose deeper
/// tiers are unknown must not be offered them) and no `none`/`minimal` (the
/// midpoint default must be representable here, since a default clamped onto a
/// two-rung ladder would be misread as the vendor's deep tier).
#[test]
fn common_ladder_is_the_single_conservative_subset() {
    assert_eq!(
        COMMON_LADDER,
        &[Effort::Low, Effort::Medium, Effort::High],
        "the generic fallback is exactly low/medium/high"
    );
    // The properties the content is supposed to have, stated as properties so a
    // future edit that keeps length but changes meaning still fails.
    assert!(
        COMMON_LADDER.contains(&Effort::DEFAULT_WHEN_UNSPECIFIED),
        "the neutral default must be representable on the conservative subset"
    );
    assert!(
        !COMMON_LADDER.contains(&Effort::Max) && !COMMON_LADDER.contains(&Effort::Xhigh),
        "an unknown model must not be offered its unverified deep tiers"
    );
    // Every provider-side family ladder must be a *different* set, otherwise it
    // is the generic subset wearing a vendor name and should not exist.
    assert!(
        !COMMON_LADDER.is_empty() && COMMON_LADDER.len() == 3,
        "three rungs is the whole point; a shrinking subset would make the \
         default clamp land on a vendor tier"
    );
}
