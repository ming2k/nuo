//! The thread context baseline on a live `Agent` (ADR-0273).
//!
//! Three questions, three answers, and they must not be confused:
//!
//! - *what does the workspace say now* — [`crate::cognition::context::workspace`];
//! - *what did this thread freeze* — [`Agent::context_baseline`];
//! - *did the prompt move during this process* — the assembler's witness.
//!
//! This module owns the middle one: install, read, capture, and disclose. The
//! kernel captures; the host persists (`[INV-CTXEPOCH-04]`), so the only write
//! this module performs is into an in-memory hand-over slot.
use super::*;

impl Agent {
    /// The thread key request assembly and baseline capture attribute to.
    ///
    /// The bound thread id when the runtime has set one, and a stable
    /// process-wide fallback otherwise (a bare `Agent` in a test or an embedder).
    ///
    /// A subagent is **not** the thread's author. It shares the parent's session
    /// id for accounting (`set_thread_id`), but its prompt is its own profile
    /// prompt, so attributing its witness to the parent's key would overwrite the
    /// parent's witness with a child's blocks and make the parent's very next
    /// request report a `Head` defect that never happened. The kind is part of the
    /// key for exactly that reason (`[INV-CTXEPOCH-03]`).
    pub(crate) fn thread_key(&self) -> String {
        let id = self
            .context
            .thread_id
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
            .unwrap_or_else(|| "<unbound>".to_string());
        match self.kind() {
            nuo_protocol::AgentKind::Root => id,
            nuo_protocol::AgentKind::Subagent => format!("{id}#subagent"),
        }
    }

    /// The project context this thread's prompt is frozen against.
    ///
    /// Read by every request assembly: the `Workspace` band comes from here once a
    /// baseline exists, never from whatever is on disk now.
    pub fn context_baseline(&self) -> Option<nuo_protocol::ThreadContextBaseline> {
        self.context
            .context_baseline
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// A handle to this agent's frozen context baseline, for a spawned subagent.
    ///
    /// The baseline is **thread** state, so a child that reports into the same
    /// thread must assemble the same project context. Handing the child a clone of
    /// the value would freeze a snapshot of the parent at spawn time and drift
    /// after a `/context rebase`; sharing the cell keeps one epoch for the thread
    /// (`[INV-CTXEPOCH-08]`).
    pub fn context_baseline_handle(
        &self,
    ) -> Arc<std::sync::Mutex<Option<nuo_protocol::ThreadContextBaseline>>> {
        Arc::clone(&self.context.context_baseline)
    }

    /// Inherit a parent thread's baseline cell.
    pub fn bind_context_baseline_handle(
        &mut self,
        handle: Arc<std::sync::Mutex<Option<nuo_protocol::ThreadContextBaseline>>>,
    ) {
        self.context.context_baseline = handle;
    }

    /// Install the thread's frozen context baseline (M5 restore).
    ///
    /// Called by the runtime on open with the durable record, and by nobody else:
    /// a baseline is a **fact about the thread**, so only the layer that owns
    /// durable thread state may state it. Also drops this thread's live witness,
    /// because that witness describes a prompt the restored thread no longer has
    /// (`[INV-CTXEPOCH-03]`).
    pub fn set_context_baseline(&self, baseline: Option<nuo_protocol::ThreadContextBaseline>) {
        // The witness is keyed by [`Self::thread_key`], not the raw id: forgetting
        // the raw id would leave a subagent's witness behind, and a root key would
        // be the one that survived a restore it no longer matches.
        self.context
            .model_request_assembler
            .forget(&self.thread_key());
        // Nothing has been announced *for this epoch yet*: installing a baseline
        // (or adopting a new one) re-arms the disclosure, because the drift the
        // next request computes is a fact nobody has been told about. Marking the
        // epoch announced here would silence exactly the reopen this design exists
        // to disclose.
        self.context
            .announced_baseline_epoch
            .store(u64::MAX, std::sync::atomic::Ordering::SeqCst);
        *self
            .context
            .context_baseline
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = baseline;
    }

    /// Take the baseline the kernel captured and completed, if one is waiting.
    ///
    /// The kernel cannot persist; it captures and hands over. The runtime drains
    /// this at the turn boundary and stores it, so a thread's first prompt freezes
    /// the context it was assembled from without putting a write in the request
    /// path (`[INV-CTXEPOCH-04]`).
    pub fn take_pending_baseline(&self) -> Option<nuo_protocol::ThreadContextBaseline> {
        self.context
            .pending_baseline
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
    }

    /// Take the context-baseline disclosure the kernel raised, if any.
    ///
    /// Same split as [`Self::take_pending_baseline`]: the kernel decides *that* the
    /// project context moved, and the runtime is the only layer that can publish
    /// it, because a notice is a river the host owns.
    pub fn take_pending_baseline_notice(&self) -> Option<nuo_tool::AgentNotice> {
        self.context
            .pending_baseline_notice
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
    }

    /// How the live workspace differs from this thread's baseline.
    ///
    /// `None`-baseline and unrecorded-digest baselines both report
    /// [`nuo_protocol::BaselineDrift::None`]: neither is a finding, and a reader
    /// that wants to distinguish them reads [`Self::context_baseline`].
    ///
    /// A revoked Instructions grant also reports `None`. A baseline records what
    /// the project *said*; a revocation is a security act that decides the project
    /// may not be read at all. Reporting the resulting emptiness as "rules moved"
    /// would file a deliberate decision under the notice class reserved for files
    /// changing on their own, and offer `/context rebase` as its remedy — a command
    /// that would then have nothing to read (`[INV-CTXEPOCH-07]`).
    pub fn context_baseline_drift(&self) -> nuo_protocol::BaselineDrift {
        self.context
            .baseline_drift_override
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
            .unwrap_or_else(|| {
                let Some(baseline) = self.context_baseline() else {
                    return nuo_protocol::BaselineDrift::None;
                };
                if !self.instructions_trusted() {
                    return nuo_protocol::BaselineDrift::None;
                }
                self.live_workspace_snapshot().drift_from(&baseline)
            })
    }

    /// Whether this workspace's Instructions domain is currently trusted.
    ///
    /// One reader for the one gate: prompt composition, the restore, and the drift
    /// comparison must agree about whether the project may be read at all
    /// (`[INV-CTXEPOCH-07]`).
    pub fn instructions_trusted(&self) -> bool {
        self.context
            .workspace_security
            .lock()
            .map(|snapshot| snapshot.instructions.is_trusted())
            .unwrap_or(false)
    }

    /// Force the drift a request reports, without touching the filesystem.
    ///
    /// Test-only: the comparison is otherwise computed from the live workspace, and
    /// a test that isolates one input would have to edit real files to say so.
    #[cfg(test)]
    pub fn set_context_baseline_drift_for_test(&self, drift: nuo_protocol::BaselineDrift) {
        *self
            .context
            .baseline_drift_override
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(drift);
    }

    /// Capture or complete this thread's context baseline.
    ///
    /// Two cases, one function, because they are the same invariant read in two
    /// directions — *a baseline is only ever improved, never replaced*:
    ///
    /// - **no baseline** → capture the birth baseline, with the prompt identity the
    ///   first request actually produced;
    /// - **an epoch with no measured prompt** (a `/context rebase` wrote it before
    ///   any request ran under it) → complete it with the identity this request
    ///   produced, so the next process can compare against it instead of having
    ///   nothing.
    ///
    /// A completed epoch is never touched again: the runtime's write is idempotent
    /// on the same epoch number, so a crash between capture and persist re-captures
    /// the same facts on the next run.
    pub(super) fn refresh_pending_baseline(&self, plan: &nuo_protocol::ContextPlan) {
        // Only a root thread captures. A subagent shares its parent's baseline cell
        // and its prompt is a profile prompt, not a thread's birth context: letting
        // a child capture would freeze the thread on a delegation
        // (`[INV-CTXEPOCH-08]`).
        if !self.kind().is_root() {
            return;
        }
        let mut slot = self
            .context
            .pending_baseline
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if slot.is_some() {
            return;
        }
        let measured = |mut baseline: nuo_protocol::ThreadContextBaseline| {
            baseline = baseline.with_measured_prompt(
                plan.prefix_fingerprint.clone(),
                plan.route.clone(),
                self.provider.model_capabilities().context_window,
                self.instruction_ceiling(),
                &plan.blocks,
            );
            baseline
        };
        let baseline = match self.context_baseline() {
            None => {
                let live = self.live_workspace_snapshot();
                let mut baseline = nuo_protocol::ThreadContextBaseline::birth(
                    live.clone(),
                    crate::runtime::time::unix_epoch_ms(),
                );
                baseline.inputs = live.digests();
                measured(baseline)
            }
            Some(baseline) if !baseline.is_measured() => measured(baseline),
            Some(_) => return,
        };
        tracing::debug!(
            thread = %self.thread_key(),
            epoch = baseline.epoch,
            origin = baseline.origin.label(),
            inputs = baseline.inputs.len(),
            "handing a context baseline to the runtime"
        );
        *slot = Some(baseline);
    }

    /// Raise the one disclosure a moved project context owes the operator.
    ///
    /// Once per epoch: a moved `AGENTS.md` is a single fact about this thread, not
    /// a warning every turn. The latch is the announced epoch, so a `/context
    /// rebase` (a different number) earns its own disclosure if the files move
    /// again afterwards (`[INV-CTXEPOCH-06]`).
    ///
    /// Only *rule-bearing* movement is announced. A moved workspace topology
    /// summary is reference data the model can re-read with a tool; announcing it
    /// would teach the operator to dismiss the notice class that matters.
    pub(super) fn announce_baseline_drift(&self, plan: &nuo_protocol::ContextPlan) {
        let Some(epoch) = plan.epoch else { return };
        self.raise_baseline_drift_notice(&plan.baseline_drift, epoch);
    }

    /// The one latch both announcement entry points share.
    ///
    /// Two entry points, not two policies: the request path announces when a plan
    /// is measured, and the restore path announces on open. A thread reopened after
    /// months may never make a request — opening it is already the moment the
    /// operator needs to hear that the repository's rules moved on — and a second
    /// latch would let the same epoch be told twice.
    fn raise_baseline_drift_notice(&self, drift: &nuo_protocol::BaselineDrift, epoch: u64) {
        use std::sync::atomic::Ordering;
        if !drift.moved_instructions() {
            return;
        }
        if self.context.announced_baseline_epoch.load(Ordering::SeqCst) == epoch {
            return;
        }
        let mut slot = self
            .context
            .pending_baseline_notice
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if slot.is_some() {
            return;
        }
        self.context
            .announced_baseline_epoch
            .store(epoch, Ordering::SeqCst);
        let moved = drift.moved_inputs().join(", ");
        tracing::info!(
            thread = %self.thread_key(),
            epoch,
            inputs = %moved,
            "project context moved since this thread's baseline"
        );
        *slot = Some(
            nuo_tool::AgentNotice::context_baseline(format!(
                "Project context changed since epoch {epoch}"
            ))
            .with_body(format!(
                "These inputs differ from the copy this thread's prompt was frozen against: \
                 {moved}. The thread keeps assembling the frozen copy, so its transcript and \
                 its prompt stay consistent. Run `/context rebase` to adopt the current files \
                 as the next epoch, or `/context` to inspect the difference."
            )),
        );
    }

    /// Announce a moved project context as part of opening the thread.
    ///
    /// Returns the notice to publish, `None` when nothing moved or it was already
    /// announced. This is the restore-path entry point: it exists because the
    /// consistency guarantee is *invisible* without it — a thread silently
    /// assembling a frozen `AGENTS.md` would look like a thread whose rules stopped
    /// tracking the repository, which is a bug report waiting to happen.
    pub fn announce_baseline_drift_at_restore(&self) -> Option<nuo_tool::AgentNotice> {
        let baseline = self.context_baseline()?;
        let drift = self.context_baseline_drift();
        self.raise_baseline_drift_notice(&drift, baseline.epoch);
        self.take_pending_baseline_notice()
    }
}
