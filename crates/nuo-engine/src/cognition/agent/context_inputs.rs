//! The live state every declared context source reads (ADR-0215, ADR-0273).
//!
//! Three readers, one snapshot:
//!
//! - **prompt assembly** calls [`Agent::context_inputs`], which restores the
//!   thread's frozen `Workspace` band (`[INV-CTXEPOCH-02]`);
//! - **the drift comparison** calls [`Agent::live_workspace_snapshot`], which reads
//!   the same cells *without* the restore, because "what does the disk say now" is
//!   the question;
//! - **the birth capture** reuses that same live snapshot, so the bytes a baseline
//!   freezes and the bytes it compares against are produced by one function.
//!
//! Everything here is a read. The only writer of the frozen band is
//! `set_project_rules` / `set_project_instructions`, and the only writer of the
//! trust decision is `set_workspace_security` (`[INV-CTXEPOCH-07]`).

use super::*;

impl Agent {
    /// The workspace topology shown to the model, cached by root-manifest
    /// mtime.
    ///
    /// ADR-0052's detector reads the root `Cargo.toml` and every explicitly
    /// listed member manifest. That is cheap for a `crates/*` workspace but
    /// linear in the member count for a repo that lists dozens of paths, and
    /// it used to run on every model request. The topology only changes when
    /// the root manifest changes, so one `stat` is the right invalidation
    /// signal.
    fn workspace_topology(&self) -> Option<String> {
        let root = self.workspace_root()?;
        let manifest = root.join("Cargo.toml");
        let mtime = std::fs::metadata(&manifest)
            .and_then(|metadata| metadata.modified())
            .ok();
        let mut cache = self
            .context
            .workspace_topology_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some((cached_root, cached_mtime, topology)) = cache.as_ref()
            && cached_root == &root
            && *cached_mtime == mtime
        {
            return topology.clone();
        }
        let topology = crate::cognition::context::detect_workspace_topology(&root);
        *cache = Some((root, mtime, topology.clone()));
        topology
    }

    /// The live workspace half of the prompt, without building a whole
    /// [`ContextInputs`].
    ///
    /// The drift comparison needs three values. Building a full `ContextInputs`
    /// for it — matching every scoped instruction against the route, cloning the
    /// skill catalog, reading the identity — is work whose result is then
    /// discarded, on every request, twice. This reads exactly the frozen band, and
    /// it reads it from the *live* cells (never the baseline) because that is the
    /// question being asked.
    pub(super) fn live_workspace_snapshot(&self) -> nuo_protocol::WorkspaceContextSnapshot {
        let instructions_trusted = self.instructions_trusted();
        nuo_protocol::WorkspaceContextSnapshot {
            project_rules: if instructions_trusted {
                self.context
                    .project_rules
                    .read()
                    .map(|rules| rules.clone())
                    .unwrap_or_default()
            } else {
                String::new()
            },
            project_instructions: if instructions_trusted {
                let route = self.instruction_route();
                self.context
                    .project_instructions
                    .read()
                    .map(|instructions| match_instructions(&instructions, &route))
                    .unwrap_or_default()
            } else {
                Vec::new()
            },
            workspace_topology: instructions_trusted
                .then(|| self.workspace_topology())
                .flatten(),
        }
    }

    /// The selector route the active provider/model/role resolves against,
    /// owned.
    ///
    /// Owned, not borrowed: the route's parts come from four different locks and
    /// provider calls, so a borrowing constructor cannot outlive them.
    fn instruction_route(&self) -> OwnedInstructionRoute {
        let connection = self.provider.provider_id();
        let model = self.provider.model();
        OwnedInstructionRoute {
            role: self.active_role(),
            provider: self.instruction_provider_kind(),
            connection: (!connection.is_empty()).then_some(connection),
            model: (!model.is_empty()).then_some(model),
        }
    }

    /// Snapshot the state a request assembles from.
    ///
    /// The `Workspace` band comes from the thread's baseline when one exists and
    /// from the live cells only before one is captured (`[INV-CTXEPOCH-02]`). There
    /// is deliberately **one** function with no `restore` flag: the drift
    /// comparison does not call it at all, because it asks the opposite question
    /// ("what does the disk say now") and needs three values, not thirty
    /// ([`Self::live_workspace_snapshot`]). A flag would have made the two readers
    /// one function with two personalities, which is how they drifted apart before.
    pub(super) fn context_inputs(&self, tools: &[Arc<dyn Tool>]) -> crate::ContextInputs {
        let provider_guidance = self.provider.prompt_hints().system_guidance;
        let route = self.instruction_route();
        let matched = |instructions: &std::sync::RwLock<Vec<nuo_protocol::ScopedInstruction>>| {
            instructions
                .read()
                .map(|instructions| match_instructions(&instructions, &route))
                .unwrap_or_default()
        };
        let user_instructions = matched(&self.context.user_instructions);
        let project_instructions = matched(&self.context.project_instructions);
        let skill_catalog = {
            let registry = self.context.skills_registry.lock();
            let mut skills = registry
                .list()
                .into_iter()
                .filter(|skill| skill.enabled && !skill.quarantined)
                .map(|skill| {
                    let description = skill
                        .short_description
                        .clone()
                        .unwrap_or_else(|| skill.description.clone());
                    (skill.name, description)
                })
                .collect::<Vec<_>>();
            skills.sort_by(|left, right| left.0.cmp(&right.0));
            // No truncation here: the catalog source bounds itself and discloses
            // what it left out ([`INV-CTXSRC-02`], ADR-0199).
            skills
        };
        let tool_surface = crate::ToolSurface::new(
            tools.iter().map(|tool| tool.as_ref()),
            self.provider.supports_parallel_tool_calls(),
        );

        // `[INV-CTXEPOCH-07]`: the `Workspace` band is gated on the Instructions
        // decision — but *once*, at the boundary that owns each value.
        //
        // `project_rules` and `project_instructions` are set by the loader, which
        // is already behind this gate (`load_workspace_context` returns nothing for
        // an untrusted project, and `/untrust` re-runs it), so re-testing them here
        // would be a second gate for one decision — the exact "two answers to one
        // question" shape that let the two lists drift before. The topology is the
        // exception and the reason this gate still exists on the live path: the
        // agent derives it from `Cargo.toml` itself, so no loader ever gated it.
        let instructions_trusted = self.instructions_trusted();

        let mut inputs = crate::ContextInputs {
            identity_preamble: self
                .identity
                .read()
                .map(|guard| guard.preamble())
                .unwrap_or_default(),
            tool_surface,
            user_instructions,
            provider_guidance,
            project_rules: self
                .context
                .project_rules
                .read()
                .map(|rules| rules.clone())
                .unwrap_or_default(),
            additional_workspace_roots: self
                .context
                .additional_workspace_roots
                .snapshot()
                .iter()
                .map(|p| p.display().to_string())
                .collect(),
            workspace_topology: instructions_trusted
                .then(|| self.workspace_topology())
                .flatten(),
            workspace_root: self.workspace_root().map(|p| p.display().to_string()),
            project_instructions,
            skill_catalog,
            response_language: self
                .context
                .response_language
                .read()
                .unwrap_or_else(|error| error.into_inner())
                .clone(),
        };

        // `[INV-CTXEPOCH-02]`: once a thread has a baseline, the frozen half of
        // its prompt is the baseline — not the files on disk. This is the whole
        // point: a reopened thread must assemble the context it was born with, or
        // its own transcript describes a prompt it is no longer sending.
        //
        // The **trust gate stays live** (`[INV-CTXEPOCH-07]`). A frozen snapshot is
        // a record of what the project said, never a grant of permission to keep
        // saying it: `/untrust` and an expired attestation are security acts, and a
        // baseline that outranked them would turn "stop injecting this project's
        // rules" into a request the harness silently ignores. A revoked workspace
        // therefore contributes nothing from the baseline either — the same answer
        // the loader gives a live read, from the same decision.
        if instructions_trusted && let Some(baseline) = self.context_baseline() {
            inputs.restore_workspace_snapshot(&baseline.snapshot);
        }
        inputs
    }
}

/// An owned [`nuo_protocol::InstructionRoute`].
///
/// The protocol's route borrows its parts so a selector match allocates nothing;
/// the agent cannot honour that, because its parts come from four different locks
/// and provider calls that cannot outlive a borrow. This is the owned staging
/// value, and [`Self::as_route`] is the one conversion.
struct OwnedInstructionRoute {
    role: Option<String>,
    provider: Option<String>,
    connection: Option<String>,
    model: Option<String>,
}

impl OwnedInstructionRoute {
    fn as_route(&self) -> nuo_protocol::InstructionRoute<'_> {
        nuo_protocol::InstructionRoute {
            role: self.role.as_deref(),
            provider: self.provider.as_deref(),
            connection: self.connection.as_deref(),
            model: self.model.as_deref(),
        }
    }
}

/// Project one scoped-instruction set against the active route, in declaration
/// order.
///
/// The single comparator for "which instructions apply to this request": prompt
/// assembly and the drift comparison both call it, so a selector rule cannot
/// resolve one way in the prompt and another way in the comparison.
fn match_instructions(
    instructions: &[nuo_protocol::ScopedInstruction],
    route: &OwnedInstructionRoute,
) -> Vec<nuo_protocol::ScopedInstruction> {
    let route = route.as_route();
    let mut matched = instructions
        .iter()
        .filter(|instruction| instruction.selector.matches(&route))
        .cloned()
        .collect::<Vec<_>>();
    matched.sort_by(|left, right| {
        left.selector
            .order_key()
            .cmp(&right.selector.order_key())
            .then_with(|| left.ordinal.cmp(&right.ordinal))
            .then_with(|| left.id.cmp(&right.id))
    });
    matched
}
