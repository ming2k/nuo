//! Durable request-projection archive.
//!
//! A [`RequestProjection`] is a forensic snapshot of one assembled model
//! request: the cacheable-prefix identity and the measured context plan.
//!
//! It is **projection state, not transcript**: it lives in its own key-addressed
//! table, never enters the model history view, and is never read back into a
//! later request. Persisting it serves reconstruction and audit only
//! (three data surfaces, boundary).
use serde::{Deserialize, Serialize};

use crate::context::{ContextPlan, DriftBasis, PlannedBlockRecord, PrefixDrift};

/// One durable request-projection record, keyed by `(session, round, turn)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestProjection {
    /// Harness round that produced the request.
    pub round: u64,
    /// ReAct turn within the round.
    pub turn: u64,
    pub created_at_ms: u64,
    /// Deterministic identity of the cacheable prefix `S | H | I`.
    pub prefix_fingerprint: String,
    /// Number of `S | H | I` messages carried by the request.
    pub conversation_messages: usize,
    /// The measured context plan this request was built from: every declared
    /// block, its band, and its cost (ADR-0217).
    ///
    /// Absent in records written before the plan existed, so a reader must treat
    /// an empty vector as "not recorded" rather than "no blocks".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<PlannedBlockRecord>,
    /// How the cacheable prefix moved, and what it was measured against.
    #[serde(default)]
    pub drift: PrefixDrift,
    /// What [`Self::drift`] was compared with (ADR-0273 `[INV-CTXEPOCH-03]`).
    ///
    /// Mandatory in the record and never derived from context: a forensic reader
    /// re-reading this thread months later must be able to tell "the prompt moved
    /// between two turns" from "the first request after an upgrade differed from
    /// the thread's birth baseline". Without it, the archive reports the movement
    /// and withholds the only fact that classifies it.
    #[serde(default)]
    pub drift_basis: DriftBasis,
    /// The thread's context baseline epoch this request was assembled under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_epoch: Option<u64>,
}

impl RequestProjection {
    /// Build a record from the request's derived cache plan plus the caller's
    /// round/turn coordinates and the measured context plan.
    pub fn from_request(
        request: &crate::ModelRequest,
        plan: Option<&ContextPlan>,
        round: u64,
        turn: u64,
        created_at_ms: u64,
    ) -> Self {
        let cache_plan = request.cache_plan();
        Self {
            round,
            turn,
            created_at_ms,
            prefix_fingerprint: cache_plan.prefix_fingerprint,
            conversation_messages: cache_plan.conversation_messages,
            blocks: plan
                .map(|plan| plan.blocks.iter().map(PlannedBlockRecord::from).collect())
                .unwrap_or_default(),
            drift: plan.map(|plan| plan.drift.clone()).unwrap_or_default(),
            drift_basis: plan
                .map(|plan| plan.drift_basis.clone())
                .unwrap_or_default(),
            context_epoch: plan.and_then(|plan| plan.epoch),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The archive must carry the classification, not only the movement
    /// (`[INV-CTXEPOCH-03]`, ADR-0273). A forensic reader re-opening this record
    /// months later has no process to ask what the comparison was.
    #[test]
    fn a_projection_records_the_drift_basis_and_the_epoch() {
        let plan = ContextPlan {
            drift: PrefixDrift::Head {
                blocks: vec!["agent.precedence".to_string()],
            },
            drift_basis: DriftBasis::ThreadBaseline { epoch: 4 },
            epoch: Some(4),
            ..Default::default()
        };
        let record = RequestProjection {
            round: 1,
            turn: 0,
            created_at_ms: 10,
            prefix_fingerprint: "sha256:abc".to_string(),
            conversation_messages: 2,
            blocks: Vec::new(),
            drift: plan.drift.clone(),
            drift_basis: plan.drift_basis.clone(),
            context_epoch: plan.epoch,
        };
        let json = serde_json::to_string(&record).expect("serialize");
        let decoded: RequestProjection = serde_json::from_str(&json).expect("decode");
        assert_eq!(decoded.drift_basis, DriftBasis::ThreadBaseline { epoch: 4 });
        assert_eq!(decoded.context_epoch, Some(4));
        assert!(
            !decoded.drift.is_defect_against(&decoded.drift_basis),
            "the archive must classify the movement the same way the live path does"
        );
    }

    /// A record written before the field existed decodes as `None`, not as a
    /// fabricated comparison.
    #[test]
    fn a_legacy_projection_decodes_without_a_basis() {
        let json = r#"{
            "round": 1,
            "turn": 0,
            "created_at_ms": 10,
            "prefix_fingerprint": "sha256:abc",
            "conversation_messages": 2
        }"#;
        let decoded: RequestProjection = serde_json::from_str(json).expect("decode");
        assert_eq!(decoded.drift_basis, DriftBasis::None);
        assert_eq!(decoded.context_epoch, None);
    }
}
