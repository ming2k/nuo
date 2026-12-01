//! Workspace-trust decision vocabulary.
//!
//! When a thread's workspace carries project-authored contributions awaiting a
//! human decision — any [`WorkspaceTrustState::needs_review`] value from the
//! durable `WorkspaceSecurityStore`: never trusted (`Quarantined`), trusted
//! content that then changed on disk (`Changed`), or a lapsed lease
//! (`Expired`) — the server's `HarnessSnapshot` already carries the security
//! snapshot. This module turns that snapshot into the *rows* the review
//! surface paints, and into the closed status/title/consequence vocabulary it
//! paints them with.
//!
//! # Scope
//!
//! This module owns **presentation language and domain projection**. It owns
//! no interaction state and no decision type:
//!
//! - the decision surface's state machine (`TrustReviewState`) and its two
//!   verbs live in the shell (`crate::shell::trust_review`), because the gate
//!   is a *thread-scene body*, not a modal-policy component of the view crate;
//! - the persisted grant/refusal lives in `nuo-persistence`, driven by the
//!   server's `TrustWorkspace` handler.
//!
//! The earlier shape had this module synthesize a `UserQuestionRequest` so the
//! `ask_user` sheet's state machine could carry the selection, which forced a
//! reply path to *parse labels back out* of an answer (`answer_to_domains`, now
//! deleted) and needed a reserved request id to stop that synthesized request
//! from reaching a server that never parked a round for it. A closed, two-verb decision does not fit an ask-a-question model,
//! and the mapping cost more than it saved.
use graticule_canvas::Color;
use nuo_protocol::{TrustDomain, WorkspaceSecuritySnapshot, WorkspaceTrustState};
use nuo_ui_primitives::Theme;

/// The gate's title line.
///
/// Not `[workspace trust]`: brackets are the badge slot (`[ROLE]`) and the count
/// slot (`[2 queued]`), so a bracketed title reads as either. A title is prose
/// and says what the surface is.
pub const GATE_TITLE: &str = "Workspace trust";

/// The consequence line, painted beneath the rows in a secondary tone.
///
/// It states the one fact that makes a *partial* selection safe to consider —
/// refused content stays off and is not re-asked until the bytes move — and
/// nothing else. `Trust`/`Decline` need no sentence: those are what the verbs
/// and the confirm key already are.
///
/// Kept out of the headline so the surface can paint it in its own tone rather
/// than the headline's: it answers a different question ("what happens to what
/// I leave unchecked?") than the headline does.
pub const GATE_CONSEQUENCE: &str =
    "Unselected content stays off and is not asked about again until it changes.";

/// The two verbs a review gate offers. There is no third: a trust decision is
/// a grant or a refusal, and the review exists so neither is implied.
///
/// Stated as a type rather than as two booleans (`grant`, `deny_all`) because
/// the pair is closed and mutually exclusive, and because the confirm key has
/// to name which one it will commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrustReviewVerb {
    /// Grant the ticked assets; record a refusal for the unticked ones.
    Trust,
    /// Refuse every offered asset.
    Decline,
}

impl TrustReviewVerb {
    /// Both verbs, in decision-band order (`Trust` first: it is the primary).
    pub const ALL: [Self; 2] = [Self::Trust, Self::Decline];

    /// The label painted on the verb band.
    pub fn label(self) -> &'static str {
        match self {
            Self::Trust => "Trust selected",
            Self::Decline => "Decline all",
        }
    }

    /// The one-word key label the footer advertises for `Enter` while this verb
    /// holds the decision focus.
    pub fn key_label(self) -> &'static str {
        match self {
            Self::Trust => "trust",
            Self::Decline => "decline",
        }
    }

    /// Which verb a confirm would commit.
    pub fn decision(self) -> nuo_protocol::TrustDecision {
        match self {
            Self::Trust => nuo_protocol::TrustDecision::Grant,
            Self::Decline => nuo_protocol::TrustDecision::Deny,
        }
    }
}

/// Why one asset is awaiting a decision.
///
/// A closed, lowercase, unbracketed vocabulary — the project's state-token rule
/// (`docs/reference/tui/visual-language.md` §3). Written as a word rather than a
/// `[Badge]` because a bracketed token in this position is indistinguishable
/// from the `[ROLE]` badge and the `[N queued]` count, and because the surface
/// needs to tone the word by severity — which a sentence stuffed into a label
/// string cannot do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrustStatus {
    /// Content exists that was never decided.
    New,
    /// A decision was made for *different* bytes.
    Changed,
    /// The lease lapsed; routine re-attestation.
    Expired,
}

impl TrustStatus {
    /// The status a reviewable state maps to, or `None` for a settled state.
    ///
    /// Total over [`WorkspaceTrustState`] on purpose: a new state cannot compile
    /// until its gate status is chosen deliberately.
    pub fn of(state: WorkspaceTrustState) -> Option<Self> {
        match state {
            WorkspaceTrustState::Quarantined => Some(Self::New),
            WorkspaceTrustState::Changed => Some(Self::Changed),
            WorkspaceTrustState::Expired => Some(Self::Expired),
            WorkspaceTrustState::Absent
            | WorkspaceTrustState::Trusted
            | WorkspaceTrustState::Denied => None,
        }
    }

    /// The token the surface paints, right-aligned against the row's trailing
    /// edge.
    pub fn token(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Changed => "changed",
            Self::Expired => "expired",
        }
    }

    /// The tone this status is painted in.
    ///
    /// Severity rides the palette's own outcome tones, so a scheme retune moves
    /// it and nothing has to be re-thought here. The ladder is the point:
    /// `changed` means "the bytes you approved are not the bytes on disk" — the
    /// one status that should catch the eye — while `expired` is routine
    /// re-attestation and `new` is a plain first look, so neither should shout.
    /// Painting all three in one tone (or, worse, in the row's foreground) makes
    /// the strongest reason to ask look like the weakest.
    pub fn tone(self, theme: &Theme) -> Color {
        match self {
            Self::Changed => theme.warn(),
            Self::New => theme.muted(),
            Self::Expired => theme.dim(),
        }
    }
}

/// One asset awaiting a decision, as the surface paints it.
///
/// The row is the unit of *display*: a domain, the path a user recognizes it by,
/// and why it is being asked about. Answers travel as [`TrustDomain`]s only —
/// nothing downstream parses [`Self::label`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrustDomainView {
    /// What a decision on this row grants or refuses.
    pub domain: TrustDomain,
    /// The path (or, for instructions, the collective name) the user recognizes
    /// it by. Delegates to [`TrustDomain::label`] so the gate, the attach banner
    /// — which the server composes without linking this crate — and
    /// `/trust status` cannot name the same asset three ways.
    pub label: &'static str,
    /// Why it is being asked about now.
    pub status: TrustStatus,
}

/// Every offered asset, in `TrustDomain::ALL` order — the same enumeration the
/// server's banner and `/trust deny` consume, so the gate cannot list a set the
/// rest of the system disagrees with.
pub fn domain_rows(snapshot: &WorkspaceSecuritySnapshot) -> Vec<TrustDomainView> {
    snapshot
        .domains_needing_review()
        .into_iter()
        .filter_map(|domain| {
            let status = TrustStatus::of(snapshot.state(domain))?;
            Some(TrustDomainView {
                domain,
                label: domain.label(),
                status,
            })
        })
        .collect()
}

/// One domain's **full** standing, for the trust *manager*.
///
/// The review asks "what is pending?" and [`domain_rows`] answers it. The manager asks
/// "where do all six stand, and what may I change?" — so it needs the settled states too
/// (`Trusted`, `Denied`, `Absent`), which the review deliberately filters out. Both walk
/// [`TrustDomain::ALL`] through this one module, so a domain cannot appear in the manager and
/// be missing from the gate's vocabulary (ADR-0290).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrustDomainStanding {
    /// What a decision on this row grants or refuses.
    pub domain: TrustDomain,
    /// The path (or, for instructions, the collective name) the user recognizes it by.
    pub label: &'static str,
    /// Where this domain stands: a settled state, or why it is awaiting a decision.
    pub standing: TrustStanding,
}

/// A domain's standing, total over [`WorkspaceTrustState`].
///
/// Freshness (the review's [`TrustStatus`]) is one case of this rather than a parallel
/// vocabulary: a domain that owes a decision is `Pending(..)`, and everything else is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrustStanding {
    /// A decision is owed; carries why.
    Pending(TrustStatus),
    /// Approved for the content on disk.
    Trusted,
    /// Refused for the content on disk; not asked again until it changes.
    Denied,
    /// Nothing declared.
    Absent,
}

impl TrustStanding {
    /// Total over the wire's state set: a new state cannot compile until its standing is
    /// chosen deliberately.
    pub fn of(state: WorkspaceTrustState) -> Self {
        match TrustStatus::of(state) {
            Some(status) => Self::Pending(status),
            None => match state {
                WorkspaceTrustState::Trusted => Self::Trusted,
                WorkspaceTrustState::Denied => Self::Denied,
                WorkspaceTrustState::Absent => Self::Absent,
                // `TrustStatus::of` is total over the pending states; this arm is unreachable
                // and stays out of the match above so a future pending state fails loudly
                // there rather than silently landing here.
                WorkspaceTrustState::Quarantined
                | WorkspaceTrustState::Changed
                | WorkspaceTrustState::Expired => Self::Absent,
            },
        }
    }

    /// The token the manager paints at the row's trailing edge.
    pub fn token(self) -> &'static str {
        match self {
            Self::Pending(status) => status.token(),
            Self::Trusted => "trusted",
            Self::Denied => "denied",
            Self::Absent => "absent",
        }
    }

    /// The tone the token is painted in.
    pub fn tone(self, theme: &Theme) -> Color {
        match self {
            Self::Pending(status) => status.tone(theme),
            Self::Trusted => theme.ok(),
            Self::Denied => theme.err(),
            Self::Absent => theme.muted(),
        }
    }

    /// Whether `g`/`d` may change this row.
    ///
    /// `Absent` is not actionable: there is nothing declared, so there is nothing to decide,
    /// and a grant would write a decision about a file that does not exist.
    pub fn is_actionable(self) -> bool {
        !matches!(self, Self::Absent)
    }
}

/// How many rows the manager shows.
///
/// Delegates to [`domain_standing`] so the cursor bound and the painted list cannot disagree
/// (the same one-chain rule the review's [`domain_rows`] follows).
pub fn domain_row_count(snapshot: &WorkspaceSecuritySnapshot) -> usize {
    domain_standing(snapshot).len()
}

/// Every domain's standing, in [`TrustDomain::ALL`] order.
pub fn domain_standing(snapshot: &WorkspaceSecuritySnapshot) -> Vec<TrustDomainStanding> {
    TrustDomain::ALL
        .into_iter()
        .map(|domain| TrustDomainStanding {
            domain,
            label: domain.label(),
            standing: TrustStanding::of(snapshot.state(domain)),
        })
        .collect()
}

/// Whether this snapshot owes a human a decision.
///
/// The head of the **one** chain, not a second opinion: it delegates to
/// `WorkspaceSecuritySnapshot::needs_review` (the wire type's own total
/// definition) and is what [`domain_rows`] filters through, so "does the gate
/// mount?" and "what rows does it show?" cannot disagree. Two independent lists
/// is how `Changed` came to gate in one place while escalating as a warning in
/// another.
///
/// The review's mount decision is `TrustReviewState::mounted` in the shell: this
/// predicate with the rows attached. Deliberately one chain rather than a call to
/// this function followed by a second "what should I show?" call — that pairing
/// is the drift this doc warns about.
pub fn needs_review(snapshot: &WorkspaceSecuritySnapshot) -> bool {
    snapshot.needs_review()
}

/// The gate's headline: *why is this being asked right now?*
///
/// One sentence per reason class present, and no more. The reasons are genuinely
/// different questions — "the bytes you approved are not the bytes on disk" is
/// not "you have never looked at this" — so they cannot be collapsed into one
/// generic sentence without hiding the fact that makes the decision informed.
/// In the common case exactly one class is present and the headline is one line.
///
/// The *assets* are not named here. They are named on the rows, with their own
/// status column, one line each; repeating them in prose was a second, weaker
/// copy of the same list (and the copy that had to break words to fit).
pub fn headline(rows: &[TrustDomainView]) -> String {
    let present = |status: TrustStatus| rows.iter().any(|row| row.status == status);
    let mut lines: Vec<&str> = Vec::new();
    if present(TrustStatus::Changed) {
        lines.push("Content changed on disk since you approved it.");
    }
    if present(TrustStatus::Expired) {
        lines.push("Content needs re-approval after its lease expired.");
    }
    if present(TrustStatus::New) {
        lines.push("Content in this workspace has not been reviewed.");
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod manager_tests {
    use super::*;
    use nuo_protocol::security::WorkspaceTrustState;

    /// The manager's roster and the review's candidate list walk the same enumeration.
    ///
    /// A domain that can be decided in the dialog but never offered by the gate (or the
    /// reverse) is the two-lists drift this module exists to prevent, one level up.
    #[test]
    fn the_manager_shows_every_domain_the_gate_can_ask_about() {
        let snapshot = WorkspaceSecuritySnapshot::default();
        let standing = domain_standing(&snapshot);
        assert_eq!(standing.len(), TrustDomain::ALL.len());
        assert_eq!(
            standing.iter().map(|row| row.domain).collect::<Vec<_>>(),
            TrustDomain::ALL.to_vec()
        );
        for row in &standing {
            assert_eq!(row.label, row.domain.label(), "one label source");
        }
        assert_eq!(domain_row_count(&snapshot), standing.len());
    }

    /// Standing is total, and the pending states keep their review freshness.
    #[test]
    fn every_wire_state_has_one_standing_and_one_token() {
        for (state, expected) in [
            (WorkspaceTrustState::Trusted, TrustStanding::Trusted),
            (WorkspaceTrustState::Denied, TrustStanding::Denied),
            (WorkspaceTrustState::Absent, TrustStanding::Absent),
            (
                WorkspaceTrustState::Quarantined,
                TrustStanding::Pending(TrustStatus::New),
            ),
            (
                WorkspaceTrustState::Changed,
                TrustStanding::Pending(TrustStatus::Changed),
            ),
            (
                WorkspaceTrustState::Expired,
                TrustStanding::Pending(TrustStatus::Expired),
            ),
        ] {
            assert_eq!(TrustStanding::of(state), expected, "state {state:?}");
        }
        let tokens: Vec<&str> = [
            TrustStanding::Trusted,
            TrustStanding::Denied,
            TrustStanding::Absent,
            TrustStanding::Pending(TrustStatus::New),
            TrustStanding::Pending(TrustStatus::Changed),
            TrustStanding::Pending(TrustStatus::Expired),
        ]
        .into_iter()
        .map(TrustStanding::token)
        .collect();
        let unique: std::collections::BTreeSet<&&str> = tokens.iter().collect();
        assert_eq!(
            unique.len(),
            tokens.len(),
            "every standing needs its own token, got {tokens:?}"
        );
    }

    /// `Absent` is displayed but not actionable: there is nothing declared to decide about.
    #[test]
    fn an_absent_domain_is_not_actionable() {
        assert!(!TrustStanding::Absent.is_actionable());
        for standing in [
            TrustStanding::Trusted,
            TrustStanding::Denied,
            TrustStanding::Pending(TrustStatus::Changed),
        ] {
            assert!(standing.is_actionable(), "{standing:?}");
        }
    }

    /// A roster row reports the state the snapshot holds for that domain — not a neighbouring
    /// domain's, which is what an index-based implementation drifts into.
    #[test]
    fn a_row_reads_its_own_domain() {
        let snapshot = WorkspaceSecuritySnapshot {
            mcp: WorkspaceTrustState::Trusted,
            skills: WorkspaceTrustState::Denied,
            ..WorkspaceSecuritySnapshot::default()
        };
        let standing = domain_standing(&snapshot);
        let by_domain = |d: TrustDomain| {
            standing
                .iter()
                .find(|row| row.domain == d)
                .map(|row| row.standing)
                .expect("row")
        };
        assert_eq!(by_domain(TrustDomain::Mcp), TrustStanding::Trusted);
        assert_eq!(by_domain(TrustDomain::Skills), TrustStanding::Denied);
        assert_eq!(by_domain(TrustDomain::Hooks), TrustStanding::Absent);
    }
}
