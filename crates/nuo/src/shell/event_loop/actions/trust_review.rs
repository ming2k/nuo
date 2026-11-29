//! The thread-scene workspace-trust review's action handler.
//!
//! One place where a key becomes a decision, and the only place a decision
//! reaches the wire. The surface's state machine
//! ([`crate::shell::trust_review::TrustReviewState`]) is pure: it takes an
//! action and returns an outcome. This module translates the input action into
//! that action and carries the outcome to the control plane — it never edits
//! the review's state itself, so there is no second path by which a decision
//! could be produced.
use crate::shell::App;
use crate::shell::input::InputAction;
use crate::shell::trust_review::TrustReviewAction;

use super::modals::apply_trust_review_outcome;

pub(super) fn handle(app: &mut App, action: InputAction) {
    let translation = match action {
        InputAction::TrustReviewUp => TrustReviewAction::Up,
        InputAction::TrustReviewDown => TrustReviewAction::Down,
        InputAction::TrustReviewToggle => TrustReviewAction::Toggle,
        InputAction::TrustReviewVerbPrev => TrustReviewAction::VerbPrev,
        InputAction::TrustReviewVerbNext => TrustReviewAction::VerbNext,
        InputAction::TrustReviewSubmit => TrustReviewAction::Submit,
        // Unreachable by construction (`classify_action` sends exactly the six
        // above), and deliberately inert rather than a fallback answer: a stray
        // action must never be read as one.
        _ => return,
    };
    let outcome = app
        .threads
        .trust_review
        .as_mut()
        .and_then(|review| review.apply(translation));
    if let Some(outcome) = outcome {
        apply_trust_review_outcome(app, outcome);
    }
}
