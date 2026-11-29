//! The measured context plan: what one request actually costs, block by block.
//!
//! [`ContextPlan`] is the single value an inspector renders and the renderer
//! consumes, so the table an operator reads and the text the model receives
//! cannot diverge ([`INV-CTXPLAN-01]`, ADR-0217).
use serde::{Deserialize, Serialize};

use crate::instructions::Block;
use crate::{Position, Rank, Stability, Topic};

/// How the model reaches bytes a source had to drop.
///
/// Every lossy projection names one of these; an elision without a recovery
/// route is a silent loss and is rejected at policy compile time.
///
/// `Tool.tool` is an owned name, not a `&'static str`: this type is part of the
/// inspection wire (ADR-0220), and a wire value cannot carry a lifetime. The one
/// place that names a tool is a budget constructor, so the allocation is paid
/// once per compiled source, not per request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resume {
    /// A workspace file the model can read from a line offset.
    File { path: String, from_line: usize },
    /// A tool call that returns the remainder.
    Tool { tool: String },
    /// An `@`-addressable asset.
    Mention { address: String },
    /// No in-workspace route exists: the notice names the source and asks the
    /// operator to shorten it. Legal only for configuration-only inputs.
    Operator,
}

impl Resume {
    /// The recovery instruction rendered into the notice.
    pub fn instruction(&self) -> String {
        match self {
            Self::File { path, from_line } => {
                format!("read `{path}` from line {from_line} for the rest")
            }
            Self::Tool { tool } => format!("call `{tool}` for the remainder"),
            Self::Mention { address } => format!("reference `{address}` for the remainder"),
            Self::Operator => "ask the operator to shorten the source".to_string(),
        }
    }
}

/// What a source does when its body exceeds its [`Budget`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Overflow {
    /// Truncate at a structural boundary and append a notice naming the loss and
    /// its recovery route.
    Elide { resume: Resume },
    /// Replace the body with a one-line index entry the model can dereference.
    Index { resume: Resume },
    /// Omit the element entirely. Legal only where the prompt models the absence
    /// (for example an empty catalog).
    Drop,
}

/// A declared size bound. Token-denominated: bytes answer a transport question,
/// never a context question (`nuo_protocol::pressure::estimate_bytes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    pub tokens: usize,
    pub overflow: Overflow,
}

impl Budget {
    /// A budget that elides at a file offset.
    pub fn elide_to_file(tokens: usize, path: impl Into<String>) -> Self {
        Self {
            tokens,
            overflow: Overflow::Elide {
                resume: Resume::File {
                    path: path.into(),
                    from_line: 0,
                },
            },
        }
    }

    /// A budget that elides with an operator-visible notice only.
    pub fn elide_to_operator(tokens: usize) -> Self {
        Self {
            tokens,
            overflow: Overflow::Elide {
                resume: Resume::Operator,
            },
        }
    }

    /// A budget that replaces the body with a tool-derived index.
    pub fn index_to_tool(tokens: usize, tool: impl Into<String>) -> Self {
        Self {
            tokens,
            overflow: Overflow::Index {
                resume: Resume::Tool { tool: tool.into() },
            },
        }
    }
}

/// What a source lost and how to get it back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elision {
    /// Tokens the full body would have cost.
    pub full_tokens: usize,
    /// Tokens the emitted body costs.
    pub kept_tokens: usize,
    pub resume: Resume,
}

impl Elision {
    /// Tokens removed by this elision.
    pub fn dropped_tokens(&self) -> usize {
        self.full_tokens.saturating_sub(self.kept_tokens)
    }
}

/// A machine-readable account of one lossy or partial decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextNotice {
    /// The source that produced the notice.
    pub source_id: String,
    pub kind: NoticeKind,
    /// Rendered model-visible text, already appended to the block body.
    pub message: String,
}

/// Why a notice exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    /// The body was truncated to its budget.
    Elided,
    /// The body was replaced by an index entry.
    Indexed,
    /// The source was dropped by its own overflow policy.
    Dropped,
    /// The source was dropped to satisfy the instruction-region ceiling.
    CeilingEvicted,
    /// A bounded enumeration showed fewer entries than exist.
    Truncated,
}

/// SHA-256 identity of a byte string, in the `sha256:<hex>` spelling every
/// durable identity in this crate uses.
///
/// Durable records carry this and never an in-process hash: the Rust std hasher
/// is not stable across builds, so a stored one would make "did this block move"
/// answerable only by the build that wrote it (`[INV-CTXPLAN-03]`).
pub fn content_digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("sha256:{:x}", hasher.finalize())
}

/// One block as the assembler measured it.
///
/// Inactive sources are retained with a reason: "why is this block not in my
/// prompt" is the most common debugging question, and an absent row cannot
/// answer it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedBlock {
    /// Stable source id.
    pub id: String,
    pub topic: Topic,
    pub rank: Rank,
    pub position: Position,
    pub stability: Stability,
    /// Measured cost of the emitted body. Zero when inactive.
    pub tokens: usize,
    /// Set when the body was reduced.
    pub elision: Option<Elision>,
    /// Whether the source contributed text to this request.
    pub active: bool,
    /// Why an inactive source contributed nothing.
    pub inactive_reason: Option<&'static str>,
    /// [`content_digest`] of the block's rendered bytes; empty when inactive.
    ///
    /// Not bytes: a digest is what lets drift name *which* block moved without
    /// carrying the prompt (`[INV-CTXPLAN-06]`), and it is what makes the same
    /// classification available after a restart, against a durable baseline
    /// (`[INV-CTXEPOCH-03]`).
    pub digest: String,
}

impl PlannedBlock {
    /// An inactive row, so the inspection table can explain an absence.
    pub fn inactive(
        id: impl Into<String>,
        topic: Topic,
        stability: Stability,
        reason: &'static str,
    ) -> Self {
        Self {
            id: id.into(),
            topic,
            rank: topic.rank(),
            position: topic.position(),
            stability,
            tokens: 0,
            elision: None,
            active: false,
            inactive_reason: Some(reason),
            digest: String::new(),
        }
    }
}

/// The persistable projection of one planned block.
///
/// Deliberately narrower than [`PlannedBlock`]: durable records carry what
/// answers an operational question, not the rendered text.
///
/// `digest` is the one exception, and it is not text: it is the SHA-256 identity
/// of the block's rendered bytes. Without it, a durable record can answer "the
/// prefix moved" but not *which block* moved, so a reopened thread could only
/// report a whole-prefix change. With it, drift classification works across a
/// process restart exactly as it does live (`[INV-CTXPLAN-03]`: durable identity
/// is SHA-256, never an in-process hash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedBlockRecord {
    pub id: String,
    pub topic: Topic,
    pub rank: Rank,
    pub stability: Stability,
    pub tokens: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_tokens: Option<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inactive: bool,
    /// SHA-256 of the block's rendered bytes. `None` on records written before
    /// the digest existed, which a reader must treat as "not recorded" rather
    /// than "unchanged".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

impl From<&PlannedBlock> for PlannedBlockRecord {
    fn from(planned: &PlannedBlock) -> Self {
        Self {
            id: planned.id.clone(),
            topic: planned.topic,
            rank: planned.rank,
            stability: planned.stability,
            tokens: planned.tokens,
            dropped_tokens: planned.elision.as_ref().map(Elision::dropped_tokens),
            inactive: !planned.active,
            digest: (!planned.digest.is_empty()).then(|| planned.digest.clone()),
        }
    }
}

/// What a [`PrefixDrift`] was measured against.
///
/// The vocabulary is separate from the drift itself because the two answer
/// different questions: *what moved* and *what it moved away from*. A reopened
/// thread has no previous request in this process, so comparing to one would
/// report `None` on the single most interesting request the thread ever makes —
/// the first one after a restart (`[INV-CTXEPOCH-03]`, ADR-0273).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DriftBasis {
    /// No comparison happened: this is the first request this process assembled
    /// for this thread and no baseline exists.
    #[default]
    None,
    /// Compared with the previous request assembled for the same thread in this
    /// process.
    PreviousRequest,
    /// Compared with the thread's frozen context baseline, because this is the
    /// first request assembled for it in this process. `epoch` names which
    /// baseline, so "moved since birth" and "moved since `/context rebase`" are
    /// distinguishable.
    ThreadBaseline { epoch: u64 },
}

impl DriftBasis {
    /// Whether the comparison used a durable thread baseline.
    pub fn is_baseline(&self) -> bool {
        matches!(self, Self::ThreadBaseline { .. })
    }
}

/// How the cacheable prefix moved since the previous request on this thread.
///
/// [`Self::Head`] is a defect signal: a frame or `Frozen` block changed while the
/// route did not, which means a source is impure, the ordering is unstable, or a
/// workspace value was classified too stably. The *same* movement against a
/// thread baseline is not a defect — it means the running build composes a
/// different frozen contract than the build the thread was born under — so the
/// reader must consult [`ContextPlan::drift_basis`] before calling it one
/// (`[INV-CTXEPOCH-03]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrefixDrift {
    /// Byte-identical prefix.
    #[default]
    None,
    /// Only `Session`/`Workspace`/`Turn` blocks moved.
    Suffix { blocks: Vec<String> },
    /// A frame or `Frozen` block changed with no route change. A defect against
    /// the previous request; a build change against a thread baseline.
    Head { blocks: Vec<String> },
    /// The identity/route changed, so a new prefix is expected.
    Route,
}

impl PrefixDrift {
    /// Whether this drift is an unexplained defect.
    ///
    /// Only a `Head` movement *within one process* is a defect. Against a
    /// baseline it is the expected consequence of upgrading the binary, and
    /// calling that a defect would train operators to ignore the one warning
    /// that catches an impure source.
    pub fn is_defect(&self) -> bool {
        matches!(self, Self::Head { .. })
    }

    /// Whether this drift is a defect given what it was measured against.
    pub fn is_defect_against(&self, basis: &DriftBasis) -> bool {
        self.is_defect() && !basis.is_baseline()
    }

    /// The block ids that moved.
    pub fn moved(&self) -> &[String] {
        match self {
            Self::None | Self::Route => &[],
            Self::Suffix { blocks } | Self::Head { blocks } => blocks,
        }
    }
}

/// One request's measured context.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextPlan {
    /// Every declared source, active or not, in emission order.
    pub blocks: Vec<PlannedBlock>,
    /// The rendered instruction region.
    pub fixed: Vec<Block>,
    pub fixed_tokens: usize,
    pub notices: Vec<ContextNotice>,
    pub drift: PrefixDrift,
    /// What [`Self::drift`] was measured against.
    pub drift_basis: DriftBasis,
    /// How the frozen project context on disk differs from this thread's
    /// baseline (`[INV-CTXEPOCH-02]`, ADR-0273).
    ///
    /// Distinct from `drift` on purpose: `drift` says the *prompt* moved,
    /// `baseline_drift` says the *workspace* moved. A thread that restored its
    /// baseline reports `drift: none` while still disclosing that the files it
    /// restored from are no longer what is on disk.
    pub baseline_drift: crate::context::BaselineDrift,
    /// The baseline epoch this request was assembled under, when the caller
    /// knows it.
    pub epoch: Option<u64>,
    /// SHA-256 identity of the cacheable prefix this plan renders.
    ///
    /// Computed here, once, from the same bytes `fixed` holds — so the value a
    /// baseline stores, the value drift compares, and the value a forensic
    /// record carries are one computation rather than three spellings of it.
    pub prefix_fingerprint: String,
    /// Route fingerprint the plan was measured on.
    pub route: String,
}

impl ContextPlan {
    /// Whether any declared source contributed nothing this request.
    pub fn has_inactive(&self) -> bool {
        self.blocks.iter().any(|block| !block.active)
    }

    /// The planned row for one source id.
    pub fn block(&self, id: &str) -> Option<&PlannedBlock> {
        self.blocks.iter().find(|block| block.id == id)
    }

    /// Whether this plan's drift is a defect rather than an explained movement
    /// (`INV-CTXEPOCH-03`).
    pub fn drift_is_defect(&self) -> bool {
        self.drift.is_defect_against(&self.drift_basis)
    }
}
