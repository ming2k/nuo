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
