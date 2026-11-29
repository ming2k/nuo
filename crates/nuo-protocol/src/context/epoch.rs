//! The thread context baseline: the project context a thread was born with.
//!
//! A thread is a conversation that can be reopened months later. The context it
//! was assembled from is *not* a property of the build — it is a property of the
//! workspace at the moment the thread first spoke to a model. `AGENTS.md`,
//! `.nuo/instructions/**`, and the derived workspace topology all live on disk
//! and change under a suspended thread, so re-deriving them on every open makes
//! one conversation see two different rule sets (ADR-0273).
//!
//! # What is frozen, and why the set is derived
//!
//! Exactly the [`Stability::Workspace`](crate::Stability::Workspace) inputs. The
//! stability band already states which values change *without anyone deciding*:
//! a workspace file changes and nothing in the session moved. Those are the ones
//! a baseline pins. `Session` inputs (`/language`, a trust grant) and `Route`
//! inputs (`/model`, the tool surface) stay live, because changing them *is* the
//! user speaking now — freezing them would make a deliberate act invisible.
//!
//! The set is therefore not a list anyone maintains by hand: it is
//! `InputKey::stability() == Stability::Workspace`, so a new workspace-derived
//! input joins the snapshot the day it is declared.
//!
//! # Size
//!
//! One baseline per thread, plus one per explicit `/context rebase`. It carries
//! the three workspace inputs, each already bounded by its own source budget
//! (8k / 4k / 1.5k tokens): tens of kilobytes, written once. This is why it is a
//! record and not a per-request artifact — ADR-0217's rejection of a durable copy
//! of the prompt stands, because *that* would grow per request without bound.
use serde::{Deserialize, Serialize};

use crate::instructions::ScopedInstruction;

/// The `Workspace`-stable half of the request context, as one value.
///
/// This is both the restore payload and the record of what a thread's prompt was
/// built from. It deliberately does not carry the workspace *root*: a thread's
/// binding is a property of the thread, not of its files, and restoring a stale
/// root after `/workspace` would print one path while the tools used another.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WorkspaceContextSnapshot {
    /// The composed project rules document (`AGENTS.md`, `.cursorrules`,
    /// `.windsurfrules`), already delimited by the loader.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project_rules: String,
    /// Repository-authored scoped instructions (`.nuo/instructions/**`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_instructions: Vec<ScopedInstruction>,
    /// The deterministic workspace topology summary, when the workspace declares
    /// one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_topology: Option<String>,
}

impl WorkspaceContextSnapshot {
    /// SHA-256 identity of each frozen input, in [`FROZEN_INPUT_KEYS`] order.
    ///
    /// The canonical bytes are `serde_json`'s serialization of the value, so two
    /// builds that hold the same rules agree on the digest even when their
    /// in-memory representations differ — and so the value a baseline stores and
    /// the value drift compares are produced by one serializer
    /// (`[INV-CTXPLAN-03]`).
    pub fn digests(&self) -> Vec<InputDigestRecord> {
        FROZEN_INPUT_KEYS
            .iter()
            .map(|key| InputDigestRecord::of(*key, &self.canonical_bytes(key)))
            .collect()
    }

    /// The canonical bytes of one frozen input.
    ///
    /// An unknown key can only come from a newer build's baseline. It has no
    /// bytes here, so it digests as JSON `null` — which can never collide with a
    /// real value, so the input reports as moved rather than as unchanged.
    pub fn canonical_bytes(&self, key: &str) -> Vec<u8> {
        let value = match key {
            "project_rules" => serde_json::to_value(&self.project_rules),
            "project_instructions" => serde_json::to_value(&self.project_instructions),
            "workspace_topology" => serde_json::to_value(&self.workspace_topology),
            _ => Ok(serde_json::Value::Null),
        };
        value
            .ok()
            .and_then(|value| serde_json::to_vec(&value).ok())
            .unwrap_or_default()
    }

    /// How this (live) snapshot differs from a thread's frozen baseline.
    ///
    /// Digest comparison only: the answer is *which* inputs moved, never *what*
    /// changed. The *what* is on disk, and a reader that wants it can read the
    /// file.
    ///
    /// A baseline with no recorded digests yields [`BaselineDrift::None`], and the
    /// rule lives **here** rather than in each caller: "not recorded" and "not
    /// moved" are different answers, and a comparison API that reported every input
    /// as moved for an unrecorded baseline would turn the absence of evidence into
    /// a fabricated finding the first time a caller forgot to pre-check
    /// (`[INV-CTXEPOCH-05]`).
    pub fn drift_from(&self, baseline: &ThreadContextBaseline) -> BaselineDrift {
        if baseline.inputs.is_empty() {
            return BaselineDrift::None;
        }
        let live = self.digests();
        let mut moved = Vec::new();
        let mut instructions_moved = false;
        for record in &live {
            match baseline.digest_of(&record.key) {
                Some(recorded) if recorded.digest == record.digest => {}
                _ => {
                    instructions_moved |= RULE_BEARING_KEYS.contains(&record.key.as_str());
                    moved.push(record.key.clone());
                }
            }
        }
        for recorded in &baseline.inputs {
            if !live.iter().any(|record| record.key == recorded.key) {
                instructions_moved |= RULE_BEARING_KEYS.contains(&recorded.key.as_str());
                moved.push(recorded.key.clone());
            }
        }
        if moved.is_empty() {
            BaselineDrift::None
        } else {
            BaselineDrift::Moved {
                inputs: moved,
                instructions_moved,
            }
        }
    }
}

/// Every input a baseline freezes, in the spelling [`InputDigestRecord::key`]
/// uses.
///
/// This is the snapshot's field list, not a second declaration of stability: the
/// engine derives *which* inputs are frozen from `InputKey::stability()`, and
/// this constant names the same three values so the contract layer can digest a
/// snapshot it already holds.
pub const FROZEN_INPUT_KEYS: &[&str] = &[
    "project_instructions",
    "project_rules",
    "workspace_topology",
];

/// The frozen inputs that carry *rule text*, as opposed to reference data.
///
/// Adopting a moved rules document is a human decision; adopting a moved topology
/// summary is not. One list, so the distinction cannot drift between the writer
/// and the reader of [`BaselineDrift::Moved::instructions_moved`].
pub const RULE_BEARING_KEYS: &[&str] = &["project_instructions", "project_rules"];

/// The content digest of one declared context input.
///
/// Keyed by the input's label rather than by a wire enum: the input vocabulary
/// lives in `nuo-engine` (`InputKey`), which the contract layer cannot name.
/// The label is the same spelling the inspection table and the wire JSON use, so
/// there is one name per input (ADR-0215).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InputDigestRecord {
    /// Stable input label (`project_rules`, `workspace_topology`, …).
    pub key: String,
    /// SHA-256 of the input's canonical bytes.
    pub digest: String,
    /// Size of those bytes, so a report can say "three of these are large"
    /// without re-reading anything.
    pub bytes: usize,
}

impl InputDigestRecord {
    /// Digest one input's canonical serialization.
    ///
    /// SHA-256, never an in-process hash: this value is durable, and a
    /// `DefaultHasher` reading is not stable across builds (`[INV-CTXPLAN-03]`).
    pub fn of(key: impl Into<String>, canonical: &[u8]) -> Self {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(canonical);
        Self {
            key: key.into(),
            digest: format!("sha256:{:x}", hasher.finalize()),
            bytes: canonical.len(),
        }
    }
}

/// Why a baseline exists.
///
/// The distinction is not cosmetic: a thread that was born after ADR-0273 has an
/// epoch 0 that *is* its birth context, while a thread older than the feature has
/// an epoch 0 that is the first context anyone recorded for it. A reader that
/// conflated them would claim a fidelity the older thread never had.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaselineOrigin {
    /// Captured on the thread's first request under this contract.
    #[default]
    Birth,
    /// Captured for a thread that predates the contract: its true birth context
    /// was never recorded, so this is the earliest one that exists.
    Upgrade,
    /// Adopted by an explicit `/context rebase`.
    Rebase,
}

impl BaselineOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Birth => "birth",
            Self::Upgrade => "first-recorded",
            Self::Rebase => "rebase",
        }
    }
}

/// The frozen project context of one thread, plus the prompt identity it produced.
///
/// `epoch` is monotonic and starts at `0`: the birth baseline. `/context rebase`
/// appends the next epoch instead of overwriting, so "this thread's rules were
/// adopted at epoch 1" survives as a fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadContextBaseline {
    /// Monotonic epoch number. `0` is the thread's birth baseline.
    pub epoch: u64,
    /// Why this epoch exists.
    #[serde(default)]
    pub origin: BaselineOrigin,
    /// Wall-clock instant the epoch was captured (milliseconds since the epoch).
    pub recorded_at_ms: u64,
    /// The round the epoch was captured at: `0` before any turn was admitted.
    #[serde(default)]
    pub round: u64,
    /// The frozen project context. Also the restore payload.
    pub snapshot: WorkspaceContextSnapshot,
    /// SHA-256 of every frozen input, in declaration order. `BaselineDrift` is
    /// computed against these, so "did the project context move" is answered
    /// without rendering a prompt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<InputDigestRecord>,
    /// SHA-256 identity of the cacheable prefix this epoch first produced.
    ///
    /// Empty until a request has actually been assembled under the epoch: the
    /// baseline is captured before the first prompt is rendered, because the
    /// project context must be frozen *before* it is read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix_fingerprint: String,
    /// Route fingerprint the epoch was measured on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub route: String,
    /// The active model's declared context window at capture time.
    #[serde(default)]
    pub window_tokens: usize,
    /// The instruction-region ceiling derived from that window.
    #[serde(default)]
    pub instructions_ceiling_tokens: usize,
    /// The block accounting of the first request assembled under this epoch.
    ///
    /// Ids and costs only — never a rendered body. A durable copy of the prompt
    /// is what ADR-0217 rejected, and the frozen *inputs* above are the honest
    /// substitute: they are what a reader can actually restore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<crate::context::PlannedBlockRecord>,
}

impl ThreadContextBaseline {
    /// The birth baseline of a thread, captured before its first request.
    pub fn birth(snapshot: WorkspaceContextSnapshot, recorded_at_ms: u64) -> Self {
        Self {
            epoch: 0,
            origin: BaselineOrigin::Birth,
            recorded_at_ms,
            round: 0,
            inputs: Vec::new(),
            snapshot,
            prefix_fingerprint: String::new(),
            route: String::new(),
            window_tokens: 0,
            instructions_ceiling_tokens: 0,
            blocks: Vec::new(),
        }
    }

    /// The baseline of a thread that predates the contract.
    ///
    /// Its true birth context was never recorded, so this names what it is — the
    /// earliest context that exists — instead of claiming the thread was born with
    /// it (`[INV-CTXEPOCH-05]`).
    pub fn first_recorded(snapshot: WorkspaceContextSnapshot, recorded_at_ms: u64) -> Self {
        Self {
            origin: BaselineOrigin::Upgrade,
            ..Self::birth(snapshot, recorded_at_ms)
        }
    }

    /// The next epoch, adopting a new snapshot.
    ///
    /// Keeps nothing from the previous epoch except the counter: an epoch is a
    /// complete statement of what the thread's prompt is built from, not a delta
    /// against the one before it. A delta would need a reader to fold history to
    /// answer "what rules does this thread have", which is the question a
    /// baseline exists to answer in one read.
    pub fn rebase(
        &self,
        snapshot: WorkspaceContextSnapshot,
        recorded_at_ms: u64,
        round: u64,
    ) -> Self {
        Self {
            epoch: self.epoch.saturating_add(1),
            origin: BaselineOrigin::Rebase,
            recorded_at_ms,
            round,
            snapshot,
            inputs: Vec::new(),
            prefix_fingerprint: String::new(),
            route: String::new(),
            window_tokens: 0,
            instructions_ceiling_tokens: 0,
            blocks: Vec::new(),
        }
    }

    /// The digest recorded for one input label.
    pub fn digest_of(&self, key: &str) -> Option<&InputDigestRecord> {
        self.inputs.iter().find(|record| record.key == key)
    }

    /// Replace the prompt identity with the one the first assembled request
    /// produced.
    pub fn with_measured_prompt(
        mut self,
        prefix_fingerprint: impl Into<String>,
        route: impl Into<String>,
        window_tokens: usize,
        instructions_ceiling_tokens: usize,
        blocks: &[crate::context::PlannedBlock],
    ) -> Self {
        self.prefix_fingerprint = prefix_fingerprint.into();
        self.route = route.into();
        self.window_tokens = window_tokens;
        self.instructions_ceiling_tokens = instructions_ceiling_tokens;
        self.blocks = blocks
            .iter()
            .map(crate::context::PlannedBlockRecord::from)
            .collect();
        self
    }

    /// Whether the prompt identity of this epoch has been measured yet.
    pub fn is_measured(&self) -> bool {
        !self.prefix_fingerprint.is_empty()
    }
}

/// How the live workspace context differs from the thread's baseline.
///
/// This is the consistency signal a reopened thread needs, and it is a different
/// question from [`PrefixDrift`](crate::PrefixDrift): that one answers "did the
/// cacheable prefix move since the previous request **in this process**", while
/// this one answers "does the project context on disk still match the one this
/// thread's prompt was frozen from". A restart erases the first; nothing erases
/// the second.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BaselineDrift {
    /// The live workspace inputs are byte-identical to the baseline.
    #[default]
    None,
    /// Inputs moved on disk since the epoch was captured.
    Moved {
        /// Labels of inputs whose bytes changed, appeared, or disappeared.
        inputs: Vec<String>,
        /// True when at least one *rule-bearing* input moved: project rules or
        /// scoped instructions. A topology change is an architecture summary
        /// moving; a rules change is the thread's instructions moving, which is
        /// the one a human must decide whether to adopt.
        instructions_moved: bool,
    },
}

impl BaselineDrift {
    /// Whether frozen rule text moved, as opposed to reference data.
    pub fn moved_instructions(&self) -> bool {
        matches!(
            self,
            Self::Moved {
                instructions_moved: true,
                ..
            }
        )
    }

    /// The input labels that moved.
    pub fn moved_inputs(&self) -> &[String] {
        match self {
            Self::None => &[],
            Self::Moved { inputs, .. } => inputs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(key: &str, text: &str) -> InputDigestRecord {
        InputDigestRecord::of(key, text.as_bytes())
    }

    #[test]
    fn an_input_digest_is_stable_and_content_addressed() {
        let first = record("project_rules", "Run nextest.");
        let second = record("project_rules", "Run nextest.");
        let other = record("project_rules", "Run cargo test.");
        assert_eq!(first, second, "identical bytes must digest identically");
        assert_ne!(first, other);
        assert!(first.digest.starts_with("sha256:"), "{}", first.digest);
        assert_eq!(first.bytes, "Run nextest.".len());
    }

    #[test]
    fn the_birth_epoch_is_zero_and_carries_the_snapshot_it_was_given() {
        let snapshot = WorkspaceContextSnapshot {
            project_rules: "rules".to_string(),
            ..WorkspaceContextSnapshot::default()
        };
        let baseline = ThreadContextBaseline::birth(snapshot.clone(), 1_000);
        assert_eq!(baseline.epoch, 0);
        assert_eq!(baseline.snapshot, snapshot);
        assert!(
            !baseline.is_measured(),
            "a birth baseline is captured before any prompt exists"
        );
        assert!(baseline.digest_of("project_rules").is_none());
    }

    #[test]
    fn a_rebase_is_a_complete_statement_not_a_delta() {
        let mut baseline = ThreadContextBaseline::birth(
            WorkspaceContextSnapshot {
                project_rules: "old".to_string(),
                ..WorkspaceContextSnapshot::default()
            },
            1_000,
        );
        baseline.inputs = vec![record("project_rules", "old")];
        baseline.prefix_fingerprint = "sha256:old".to_string();
        baseline.blocks = vec![crate::context::PlannedBlockRecord {
            id: "project.rules".to_string(),
            topic: crate::Topic::ProjectAuthority,
            rank: crate::Rank::Directive,
            stability: crate::Stability::Workspace,
            tokens: 3,
            dropped_tokens: None,
            inactive: false,
            digest: None,
        }];

        let rebased = baseline.rebase(
            WorkspaceContextSnapshot {
                project_rules: "new".to_string(),
                ..WorkspaceContextSnapshot::default()
            },
            2_000,
            7,
        );
        assert_eq!(rebased.epoch, 1);
        assert_eq!(rebased.round, 7);
        assert_eq!(rebased.snapshot.project_rules, "new");
        assert!(
            rebased.inputs.is_empty() && rebased.blocks.is_empty(),
            "an epoch states the whole new context; carrying the old digests \
             forward would make a reader fold history to answer one question"
        );
        assert!(!rebased.is_measured(), "adoption has not been measured yet");
        assert_eq!(baseline.epoch, 0, "rebase does not mutate the old epoch");
    }

    #[test]
    fn drift_names_what_moved_and_whether_it_was_rules() {
        assert!(BaselineDrift::None.moved_inputs().is_empty());

        let topology_only = BaselineDrift::Moved {
            inputs: vec!["workspace_topology".to_string()],
            instructions_moved: false,
        };
        assert!(!topology_only.moved_instructions());
        assert_eq!(
            topology_only.moved_inputs(),
            ["workspace_topology".to_string()]
        );

        let rules = BaselineDrift::Moved {
            inputs: vec!["project_rules".to_string()],
            instructions_moved: true,
        };
        assert!(rules.moved_instructions());
        assert_eq!(rules.moved_inputs(), ["project_rules".to_string()]);
    }

    #[test]
    fn a_measured_epoch_carries_the_block_accounting_without_the_prompt() {
        let baseline = ThreadContextBaseline::birth(WorkspaceContextSnapshot::default(), 10)
            .with_measured_prompt(
                "sha256:abc",
                "provider:model",
                200_000,
                16_000,
                &[crate::context::PlannedBlock {
                    id: "project.rules".to_string(),
                    topic: crate::Topic::ProjectAuthority,
                    rank: crate::Rank::Directive,
                    position: crate::Position::Body,
                    stability: crate::Stability::Workspace,
                    tokens: 12,
                    elision: None,
                    active: true,
                    inactive_reason: None,
                    digest: crate::context::content_digest(b"rendered"),
                }],
            );
        assert!(baseline.is_measured());
        assert_eq!(baseline.blocks.len(), 1);
        assert_eq!(baseline.blocks[0].tokens, 12);
        let json = serde_json::to_string(&baseline).expect("baseline serializes");
        assert!(
            !json.contains("Run nextest"),
            "a durable epoch carries no prompt bytes"
        );
    }
}
