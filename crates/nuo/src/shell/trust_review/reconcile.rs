//! Reconciling one thread's review surface with its authoritative snapshot.
//!
//! The rule this module exists to state is one sentence: **the snapshot is the
//! state**. There is no latch, no dismissed flag, and no optimistic unmount, so
//! every question the surface can be in has exactly one entry point here:
//!
//! | snapshot | mounted | action |
//! | :--- | :--- | :--- |
//! | owes a decision | nothing | mount |
//! | owes nothing | mounted | retire |
//! | owes a decision | mounted, offered set moved | re-offer from the snapshot |
//! | owes the same decision | mounted, decision in flight | leave alone |
//!
//! # One authority for "does this snapshot owe a decision?"
//!
//! The `match` below keys on [`TrustReviewState::mounted`] alone rather than on a
//! separate `needs_review()` check beside it. Two predicates — "should the gate
//! mount?" and "what rows does it show?" — are exactly the shape [ADR-0127] found
//! when `Changed` gated in one place and escalated in another: two total
//! definitions of one obligation, free to disagree. Here there is one chain and
//! no branch can be reached through a second opinion:
//!
//! `WorkspaceTrustState::needs_review` → `domains_needing_review` →
//! `trust_gate::domain_rows` → `TrustReviewState::mounted`
//!
//! The third row is what makes a partial decision land: the server settles what
//! it can and republishes, and the surface must re-offer the smaller question
//! instead of waiting in `Submitting` for a republish that changes nothing it
//! looks at. The fourth is what makes the outcome deterministic: re-offering while
//! a decision is in flight once let a grant race the refusal of the same assets,
//! so the store's verdict depended on which frame won.
//!
//! It lives here rather than in `event_loop::apply` because it is the surface's
//! own lifecycle rule, and the applier is a dispatch table: a subsystem with four
//! documented cases does not belong inside one arm of it.
//!
//! [ADR-0127]: ../../../docs/adr/0127-workspace-trust-review-obligation-request-lifecycle-and-consistent-refusal.md
use crate::shell::app::workspaces::ThreadInstance;
use crate::shell::trust_review::TrustReviewState;

/// Reconcile one thread's review with its security snapshot. Returns whether the
/// surface changed (mounted, re-offered, or retired).
pub(crate) fn reconcile(inst: &mut ThreadInstance) -> bool {
    let fresh = TrustReviewState::mounted(&inst.workspace_security);
    match (&inst.trust_review, fresh) {
        // Owes a decision, nothing on screen.
        (None, Some(fresh)) => {
            inst.trust_review = Some(fresh);
            true
        }
        // Settled: the server's snapshot after a grant (`Trusted`) or a refusal
        // (`Denied`). This is the primary exit.
        (Some(_), None) => {
            tracing::info!("nuo: workspace review resolved; retiring the trust surface");
            inst.trust_review = None;
            true
        }
        // Still owes one, but not the one on screen: a partial decision settled
        // part of the set. Re-offer, because the rows must describe the question
        // that is actually open — and because a set that moved is an answer that
        // landed, which is the only way this surface could otherwise spin.
        (Some(current), Some(fresh))
            if current.rows() != fresh.rows() || current.acceptance() != fresh.acceptance() =>
        {
            tracing::info!("nuo: workspace review re-offered from a moved snapshot");
            inst.trust_review = Some(fresh);
            true
        }
        // Same question, decision in flight: the server's verdict is the
        // authority, and replacing the surface here is what made the outcome
        // depend on which frame reached the store first.
        _ => false,
    }
}

/// Record a failed persistence round-trip on the thread that owes the decision.
///
/// Returns `false` when no review is mounted there, which is the applier's signal
/// that this notice is ordinary session flow (`/trust`, the attach banner) and
/// must keep its normal disclosure path rather than be swallowed by a surface that
/// is not on screen.
pub(crate) fn note_attestation_error(inst: &mut ThreadInstance, message: String) -> bool {
    let Some(review) = inst.trust_review.as_mut() else {
        return false;
    };
    tracing::warn!(
        %message,
        "nuo: workspace trust decision failed; resuming the review"
    );
    review.note_attestation_error(message);
    true
}

#[cfg(test)]
mod tests;
