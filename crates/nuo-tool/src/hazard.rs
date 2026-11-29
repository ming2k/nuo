use crate::risk::RiskProfile;
use serde::{Deserialize, Serialize};

/// Consequence / threat level of a tool invocation.
///
/// Distinguishes harmless read-only inspection from destructive mutations,
/// command executions, and external/network operations.
///
/// A `ProcessLifecycle` variant lived here and is gone: nothing ever produced
/// it (cancellation travels through `ToolContext`'s token, not a hazard level),
/// and a closed classifier with a member that has no producer is the defect
/// ADR-0232 names — moved from an enum into a review comment that then lies
/// about what the system can classify. RFC-0007 §13.2 keeps it gone by asking
/// every variant for a producer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HazardLevel {
    /// Safe / Read-Only (e.g. view_file, grep, find).
    /// Does not mutate files, run arbitrary binaries, or alter system state.
    Safe,
    /// File Mutation / Overwrite risk (e.g. write_file, edit_text).
    /// Can alter source code or overwrite data in workspace.
    FileModification,
    /// Arbitrary Command Execution / System Process risk (e.g. bash, native shell).
    /// Can execute arbitrary OS processes, open sockets, or mutate environment.
    CommandExecution,
    /// Network / External service / MCP connection risk.
    NetworkOrExternal,
}

impl HazardLevel {
    /// User-facing summary label for this threat classification.
    pub fn label(self) -> &'static str {
        match self {
            Self::Safe => "Safe (Read-Only)",
            Self::FileModification => "File Modification Risk",
            Self::CommandExecution => "Command Execution Risk",
            Self::NetworkOrExternal => "Network / External Risk",
        }
    }
}

impl From<RiskProfile> for HazardLevel {
    fn from(risk: RiskProfile) -> Self {
        match risk {
            RiskProfile::ReadOnly => Self::Safe,
            RiskProfile::IdempotentMutation => Self::FileModification,
            RiskProfile::Destructive => Self::FileModification,
            RiskProfile::NetworkAccess => Self::NetworkOrExternal,
            RiskProfile::ArbitraryExecution => Self::CommandExecution,
        }
    }
}

/// Detailed, tool-specific payload submitted to the permission handler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolPermissionPayload {
    /// File edit / write submission.
    FileEdit {
        /// Target file path(s) being created or modified.
        paths: Vec<String>,
        /// Specific operation (e.g. "write_to_file", "replace_file_content").
        operation: String,
    },
    /// Command execution submission.
    ///
    /// `kill_spec` used to ride here: four fields describing how to reap the
    /// child (`process_group_killable`, `pkill_target`, …). Nothing consumed it —
    /// cancellation goes through `ToolContext`'s cancellation token, which is the
    /// live mechanism, and the one production construction fabricated its
    /// contents from the command's first word (`[INV-SEC-29]`). A descriptor no
    /// code can act on is worse than none: it tells a reader that a hung command
    /// can be reaped by this path, and the answer is no.
    Command {
        /// The full command line to execute.
        command: String,
        /// Working directory.
        cwd: Option<String>,
    },
    /// Process lifecycle submission.
    Process { target: String, action: String },
    /// Generic / external tool submission (e.g. MCP tools).
    Generic {
        summary: String,
        details: serde_json::Value,
    },
}

/// Complete submission from a tool to the permission handler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPermissionSubmission {
    /// Threat / Hazard classification of the tool invocation.
    pub hazard_level: HazardLevel,
    /// User-friendly label for the operation.
    pub label: String,
    /// Detailed consequence description.
    pub description: String,
    /// Canonical scope string for allowlist matching (e.g. path or command pattern).
    pub scope: String,
    /// Structured tool-specific payload.
    pub payload: ToolPermissionPayload,
}
