//! Synchronous permission evaluation.
//!
//! Evaluates a tool call against the fixed, load-bearing security order:
//!
//! 1. **PreToolUse hook** — hard denial from an already-executed hook.
//! 2. **Disabled masks** — user-disabled or round-scoped disabled tools.
//! 3. **Declarative deny rules** — `[permissions].deny` (never askable, wins
//!    over bash confirmation and `unattended`).
//! 4. **Bash command policy** — unconditional deny or one-off confirm for
//!    `execute_command`.
//! 5. **Authority broker** — safe targetless fast-path, session/always grants,
//!    `unattended` auto-approve, or interactive `Ask`.
//!
//! ### Pure and synchronous (`[INV-SEC-12]`)
//!
//! Every I/O input (PreToolUse hooks, tool preview) and side effect (applying
//! hook `scoped_disables`) happens in the caller *before* [`evaluate_permission`]
//! runs. Evaluation itself is a single, pure, uninterrupted synchronous read —
//! no `.await`, no trait-object dispatch, no per-call heap allocation, and no
//! mutation inside the decision.

use std::sync::Arc;

use nuo_protocol::{HookOutcome, RestorePoint};
use nuo_tool::{HazardLevel, ScopeTarget, Tool, ToolOutput, ToolPermissionSubmission};
use serde_json::Value;

use super::enforcement::scoped_tools::ScopedToolDisable;
use crate::enforcement::bash::BashPolicyMatch;
use crate::permission_store::{PermissionRule, PermissionStore};

/// Hook side effects applied to the agent round.
#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct HookSideEffects {
    /// `Inject` contexts, in firing order, to fold into the transcript.
    pub injected: Vec<String>,
    /// `ScopeTools` disables: `(tool_name, restore_point)` pairs, in firing
    /// order.
    pub scoped_disables: Vec<(String, RestorePoint)>,
}

impl HookSideEffects {
    /// Fold a batch of outcomes into side effects.
    pub fn from_outcomes(outcomes: Vec<HookOutcome>) -> Self {
        let mut se = Self::default();
        for o in outcomes {
            match o {
                HookOutcome::Inject { context } => se.injected.push(context),
                HookOutcome::ScopeTools {
                    disable,
                    restore_at,
                } => {
                    for name in disable {
                        se.scoped_disables.push((name, restore_at));
                    }
                }
                _ => {}
            }
        }
        se
    }
}

/// The outcome of evaluating pre-tool-use hooks.
#[derive(Debug, Default, Clone)]
pub struct PreToolUseVerdict {
    /// First deny reason, if any. `None` lets the call proceed.
    pub deny: Option<String>,
    /// Side effects gathered from all matching hooks.
    pub side: HookSideEffects,
}

/// The non-interactive verdict the bash policy returns for one command.
///
/// The three variants are disjoint and self-describing so [`evaluate_permission`]
/// can return [`Verdict::Ask`] directly for the confirm path without any
/// external re-evaluation or double prompt.
pub enum BashVerdict {
    /// The command fell through to the normal permission broker.
    Allow,
    /// The command matches a `Confirm` rule and a human must approve it
    /// one-off. Carries the rule match so the evaluator can build the prompt
    /// payload without re-evaluating.
    Confirm { match_: BashPolicyMatch },
    /// A hard refusal from an unconditional deny rule.
    Deny { output: ToolOutput },
}

/// The one decision type: three disjoint outcomes.
#[derive(Debug)]
pub enum Verdict {
    /// The act is authorized.
    Allow,
    /// Not authorized, but a human may widen it.
    ///
    /// `request.one_off` tells the caller **not to persist** an `Always` reply
    /// (used for bash dangerous-command confirmations); `request.elevation`
    /// tells the TUI the call is out-of-scope (ADR-0028).
    Ask {
        request: Box<nuo_tool::PermissionRequest>,
        rule: PermissionRule,
    },
    /// Outside the policy and not askable.
    Deny {
        output: ToolOutput,
        kind: DenialKind,
    },
}

/// Which gate refused the act, for structured logs and audit trails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DenialKind {
    /// A PreToolUse hook blocked the call.
    Hook,
    /// The tool is disabled for the session or withdrawn for the round.
    Disabled,
    /// An explicit `[permissions].deny` rule matched.
    Rule,
    /// The shell command policy refused the command outright.
    CommandPolicy,
}

impl DenialKind {
    /// Stable name recorded in logs or audit rows.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::Disabled => "disabled",
            Self::Rule => "rule",
            Self::CommandPolicy => "command-policy",
        }
    }
}

/// Read-only agent capabilities needed during synchronous evaluation.
///
/// Decouples `nuo-security` from the concrete `Agent` type and remains pure:
/// no async methods and no state mutation (`[INV-SEC-12]`).
pub trait PermissionContext: Send + Sync {
    /// Evaluate the bash command policy for `command`.
    fn bash_verdict(&self, command: &str, arguments: &str) -> BashVerdict;

    /// Read-only access to the permission store for deny/allow checks.
    fn permissions(&self) -> &PermissionStore;
}

/// Everything [`evaluate_permission`] needs to decide one tool call.
///
/// Owns its disable-mask snapshots so no `MutexGuard` is held across
/// evaluation.
pub struct PolicyContext<'a> {
    pub tool: &'a Arc<dyn Tool>,
    pub call_name: &'a str,
    pub arguments: &'a Value,
    pub scope_target: ScopeTarget,
    pub disabled: std::collections::HashSet<String>,
    pub scoped_disabled: ScopedToolDisable,
    /// When true (`auto-approve` mode), `Ask` verdicts become `Allow` without
    /// persisting rules. Hard denials (`Hook`, `Disabled`, `Rule`,
    /// `CommandPolicy`) are never bypassed.
    pub unattended: bool,
    /// Pre-resolved PreToolUse hook verdict.
    pub pre_tool_use: PreToolUseVerdict,
    /// Pre-resolved pure preview of what authorizing the call would do
    /// (ADR-0125).
    pub preview: Option<nuo_tool::PreviewResult>,
    /// Read-only agent policy state (bash policy, permission store).
    pub ctx: &'a dyn PermissionContext,
}

impl<'a> PolicyContext<'a> {
    pub fn is_name_disabled(&self) -> bool {
        self.disabled.contains(self.call_name) || self.scoped_disabled.contains(self.call_name)
    }

    pub fn is_user_disabled(&self) -> bool {
        self.disabled.contains(self.call_name)
    }
}

/// Evaluate one tool call in the fixed, load-bearing security order:
///
/// `hook` → `disabled` → `deny` → `bash-policy` → `broker`.
///
/// Total, pure, and synchronous (`[INV-SEC-12]`).
pub fn evaluate_permission(ctx: &PolicyContext<'_>) -> Verdict {
    if let Some(verdict) = check_hook(ctx) {
        return verdict;
    }
    if let Some(verdict) = check_disabled(ctx) {
        return verdict;
    }

    let submission = ctx.tool.permission_submission(ctx.arguments);
    let target_rule = scope_target_to_rule(ctx.call_name, &ctx.scope_target);
    let effective_rule = match &submission {
        Some(sub) => PermissionRule {
            tool: ctx.call_name.to_string(),
            scope: sub.scope.clone(),
        },
        None => target_rule.clone(),
    };

    if let Some(verdict) = check_deny(ctx, &target_rule, &effective_rule) {
        return verdict;
    }
    if let Some(verdict) = check_bash(ctx) {
        return verdict;
    }
    evaluate_broker(ctx, submission, effective_rule)
}

fn check_hook(ctx: &PolicyContext<'_>) -> Option<Verdict> {
    let reason = ctx.pre_tool_use.deny.as_ref()?;
    Some(Verdict::Deny {
        output: ToolOutput::Error {
            message: format!("Blocked by hook: {reason}"),
            detail: None,
        },
        kind: DenialKind::Hook,
    })
}

fn check_disabled(ctx: &PolicyContext<'_>) -> Option<Verdict> {
    if !ctx.is_name_disabled() {
        return None;
    }
    let message = if ctx.is_user_disabled() {
        format!(
            "Tool '{}' is disabled for this session. Re-enable it in the Tools modal (/tools).",
            ctx.call_name
        )
    } else {
        format!(
            "Tool '{}' is temporarily out of scope for this task. Use a different tool.",
            ctx.call_name
        )
    };
    Some(Verdict::Deny {
        output: ToolOutput::Text(message),
        kind: DenialKind::Disabled,
    })
}

fn check_deny(
    ctx: &PolicyContext<'_>,
    target_rule: &PermissionRule,
    effective_rule: &PermissionRule,
) -> Option<Verdict> {
    let perms = ctx.ctx.permissions();
    let denied_rule = if perms.is_denied(target_rule) {
        Some(target_rule)
    } else if effective_rule != target_rule && perms.is_denied(effective_rule) {
        Some(effective_rule)
    } else {
        None
    }?;

    Some(Verdict::Deny {
        kind: DenialKind::Rule,
        output: ToolOutput::Error {
            message: format!(
                "Tool `{}` is denied by policy for scope `{}`.",
                ctx.call_name, denied_rule.scope
            ),
            detail: Some(
                "A `[permissions].deny` rule is a hard denial; it cannot be overridden by an interactive approval. Remove or narrow the rule in config.toml to allow this call."
                    .to_string(),
            ),
        },
    })
}

fn check_bash(ctx: &PolicyContext<'_>) -> Option<Verdict> {
    if ctx.call_name != "execute_command" {
        return None;
    }
    let command = match &ctx.scope_target {
        ScopeTarget::Command(c) => c.clone(),
        _ => return None,
    };
    let arguments = serde_json::to_string(ctx.arguments).unwrap_or_default();
    match ctx.ctx.bash_verdict(&command, &arguments) {
        BashVerdict::Allow => None,
        BashVerdict::Deny { output } => Some(Verdict::Deny {
            output,
            kind: DenialKind::CommandPolicy,
        }),
        BashVerdict::Confirm { match_ } => {
            if ctx.unattended {
                // In auto-approve mode, confirmable commands proceed without
                // prompting (and without persisting a permanent rule). Hard
                // deny rules (`BashVerdict::Deny` and `check_deny`) remain
                // enforced above.
                None
            } else {
                Some(Verdict::Ask {
                    request: Box::new(nuo_tool::PermissionRequest {
                        id: String::new(),
                        tool: "execute_command".to_string(),
                        label: "Dangerous command".to_string(),
                        description: format!(
                            "Command policy requires one-off confirmation before running this \
                             command.\n\nRule: {}{}\nReason: {}\n\nA broad command allowlist entry \
                             does not bypass this safety check.",
                            match_.name,
                            if match_.builtin { " (built-in)" } else { "" },
                            match_.reason,
                        ),
                        arguments,
                        scope: command.clone(),
                        suggested_scope: None,
                        elevation: false,
                        one_off: true,
                        origin: None,
                        hazard: Some(nuo_tool::hazard::HazardLevel::CommandExecution),
                        submission: None,
                        preview: None,
                    }),
                    rule: PermissionRule {
                        tool: "execute_command".to_string(),
                        scope: command,
                    },
                })
            }
        }
    }
}

fn evaluate_broker(
    ctx: &PolicyContext<'_>,
    submission: Option<ToolPermissionSubmission>,
    rule: PermissionRule,
) -> Verdict {
    // A safe declaration with no locatable target is not an authority a human
    // should ever be asked to grant (explicit denies already ran above).
    //
    // The tool always submits its declaration; the policy layer decides the
    // fast-path (`[INV-SEC-24]`).
    let declared_safe = submission
        .as_ref()
        .is_none_or(|bind| bind.hazard_level == HazardLevel::Safe);
    if declared_safe && matches!(ctx.scope_target, ScopeTarget::Unspecified) {
        return Verdict::Allow;
    }

    let admitted = if ctx.call_name == "execute_command" {
        ctx.ctx.permissions().is_command_admitted(&rule.scope)
    } else {
        ctx.ctx.permissions().is_allowed(&rule)
    };
    if admitted {
        return Verdict::Allow;
    }

    if ctx.unattended {
        return Verdict::Allow;
    }

    let label = submission
        .as_ref()
        .map(|s| s.label.clone())
        .unwrap_or_else(|| ctx.tool.permission_label());
    let description = submission
        .as_ref()
        .map(|s| s.description.clone())
        .unwrap_or_else(|| ctx.tool.permission_description());
    let hazard = submission.as_ref().map(|s| s.hazard_level);
    let suggested_scope = if ctx.call_name == "execute_command" {
        crate::enforcement::command::suggest_permission_scope(&rule.scope)
    } else {
        None
    };

    Verdict::Ask {
        request: Box::new(nuo_tool::PermissionRequest {
            id: String::new(),
            tool: ctx.call_name.to_string(),
            label,
            description,
            arguments: serde_json::to_string(ctx.arguments).unwrap_or_default(),
            scope: rule.scope.clone(),
            suggested_scope,
            elevation: false,
            one_off: false,
            origin: None,
            hazard,
            submission,
            preview: ctx.preview.clone(),
        }),
        rule,
    }
}

fn scope_target_to_rule(tool: &str, target: &ScopeTarget) -> PermissionRule {
    let scope = match target {
        ScopeTarget::Unspecified => "*".to_string(),
        ScopeTarget::Path(p) => nuo_tool::normalize_access_path(p.to_string_lossy().into_owned()),
        ScopeTarget::Command(c) => c.clone(),
    };
    PermissionRule {
        tool: tool.to_string(),
        scope,
    }
}

#[cfg(test)]
mod tests;
