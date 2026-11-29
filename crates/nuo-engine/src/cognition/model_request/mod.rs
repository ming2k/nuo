//! Per-thread request assembly: the drift witness and the prompt identity.
//!
//! [`ModelRequestAssembler`] used to hold a single witness for the whole process.
//! The master agent outlives `/threads <id>`, so the first request after a switch
//! was compared against the *previous thread's* prefix, and a fresh process had
//! no witness at all — which meant the first request of every restarted thread
//! reported `PrefixDrift::None` by construction, on exactly the request most
//! likely to have moved (`[INV-CTXEPOCH-03]`, ADR-0273).
//!
//! Two facts answer two questions, and they now have two owners:
//!
//! - the **witness** (here) — what this process last assembled for this thread;
//! - the **baseline** ([`crate::Agent`]) — what this thread was born with.
//!
//! The witness answers "did the prompt move during this process". The baseline
//! answers "does this thread still have the project context it started with".
//! Merging them would make a binary upgrade indistinguishable from an impure
//! source, which is the one warning this design cannot afford to cry wolf with.
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use nuo_protocol::{BaselineDrift, ContextPlan, DriftBasis, Stability, ThreadContextBaseline};

use super::context::{ContextInputs, Policy};

/// Why a request is being assembled.
///
/// The distinction is the difference between *observing* a prompt and *sending*
/// one, and it cannot be inferred at the call site: the estimate path builds the
/// exact bytes the dispatch path will build, so a reader that committed state on
/// assembly would freeze a thread's context baseline from a measurement taken
/// before hooks ran, from a background `spawn_blocking` task, or from
/// `/debug preview` — none of which is the prompt any model ever received
/// (`[INV-CTXEPOCH-04]`, ADR-0273).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssemblyPurpose {
    /// The request about to be sent. Records the measurement and advances the
    /// drift witness, because this *is* the prompt the thread now runs on.
    Dispatch,
    /// A projection for estimation, preview, or a retry re-materialization.
    /// Pure: it reads the witness to classify drift but never moves it, records
    /// no measurement, and captures no baseline.
    Observe,
}

/// Remembers one thread's previous request so drift can be classified.
///
/// The fingerprint is a SHA-256 identity of the cacheable prefix; the per-block
/// digests are SHA-256 of each rendered block, held only to name what moved
/// (`[INV-CTXPLAN-03]`).
#[derive(Default, Clone)]
struct PrefixWitness {
    fingerprint: String,
    route: String,
    blocks: Vec<WitnessedBlock>,
}

#[derive(Clone)]
struct WitnessedBlock {
    id: String,
    stability: Stability,
    digest: String,
}

impl PrefixWitness {
    fn of(plan: &ContextPlan, route: &str) -> Self {
        Self {
            fingerprint: plan.prefix_fingerprint.clone(),
            route: route.to_owned(),
            blocks: plan
                .blocks
                .iter()
                .filter(|row| row.active)
                .map(|row| WitnessedBlock {
                    id: row.id.clone(),
                    stability: row.stability,
                    digest: row.digest.clone(),
                })
                .collect(),
        }
    }

    /// The witness implied by a durable baseline.
    ///
    /// A baseline record carries ids, costs, and digests — never bodies — so it is
    /// exactly the shape a witness needs. Returns `None` when the baseline was
    /// captured before its prompt was measured, because comparing against an
    /// unmeasured epoch would report a whole-prefix `Head` move on the first
    /// request after a restore.
    fn from_baseline(baseline: &ThreadContextBaseline) -> Option<Self> {
        if !baseline.is_measured() {
            return None;
        }
        Some(Self {
            fingerprint: baseline.prefix_fingerprint.clone(),
            route: baseline.route.clone(),
            blocks: baseline
                .blocks
                .iter()
                .filter(|record| !record.inactive)
                .filter_map(|record| {
                    Some(WitnessedBlock {
                        id: record.id.clone(),
                        stability: record.stability,
                        digest: record.digest.clone()?,
                    })
                })
                .collect(),
        })
    }
}

/// Everything one assembly needs, as one value.
///
/// `inputs` must already carry the thread's restored baseline
/// ([`ContextInputs::restore_workspace_snapshot`]) — the assembler never reads the
/// filesystem or a session. `baseline` is the thread's frozen context when one
/// exists: it is the comparison point for the first request after a resume or a
/// process restart, and it is where `plan.epoch` comes from. `route` is the route
/// fingerprint and `ceiling_tokens` the instruction ceiling derived from the active
/// model window.
pub(crate) struct PlanRequest<'a> {
    pub thread: &'a str,
    pub inputs: &'a ContextInputs,
    pub route: &'a str,
    pub ceiling_tokens: usize,
    pub baseline: Option<&'a ThreadContextBaseline>,
    pub baseline_drift: BaselineDrift,
}

/// Pure request projector configured with one compiled context policy and a
/// thread-scoped memory of what it has already assembled.
pub(crate) struct ModelRequestAssembler {
    policy: Policy,
    witnesses: Mutex<HashMap<String, PrefixWitness>>,
}

impl ModelRequestAssembler {
    pub(crate) fn new(policy: Policy) -> Self {
        Self {
            policy,
            witnesses: Mutex::new(HashMap::new()),
        }
    }

    /// Measure the context for one request and classify prefix drift.
    ///
    /// Everything that describes the request itself arrives as one [`PlanRequest`];
    /// the enums that change *meaning* rather than *content* — the thread, what the
    /// plan is for, and the frozen baseline it is measured against — stay named
    /// arguments, because a positional bundle of four booleans is how a call site
    /// ends up observing when it meant to dispatch.
    pub(crate) fn plan(&self, request: PlanRequest<'_>, purpose: AssemblyPurpose) -> ContextPlan {
        let PlanRequest {
            thread,
            inputs,
            route,
            ceiling_tokens,
            baseline,
            baseline_drift,
        } = request;
        let mut plan = self.policy.plan_with_ceiling(inputs, ceiling_tokens);
        plan.route = route.to_owned();
        plan.prefix_fingerprint =
            nuo_protocol::content_digest(nuo_protocol::render_blocks(&plan.fixed).as_bytes());

        let mut witnesses = self
            .witnesses
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let witness = witnesses.get(thread);
        let measured = PrefixWitness::of(&plan, route);

        let (drift, basis, epoch) = match (witness, baseline) {
            // A live witness wins: it is the prompt this thread is actually
            // running against right now, which is finer-grained than a snapshot.
            (Some(witness), _) => (
                classify(witness, &measured),
                DriftBasis::PreviousRequest,
                baseline.map(|baseline| baseline.epoch),
            ),
            (None, Some(baseline)) => match PrefixWitness::from_baseline(baseline) {
                Some(from_baseline) => (
                    classify(&from_baseline, &measured),
                    DriftBasis::ThreadBaseline {
                        epoch: baseline.epoch,
                    },
                    Some(baseline.epoch),
                ),
                // The baseline exists but was never measured: there is nothing
                // to compare byte-wise, and saying "none" would assert a match
                // nobody proved.
                None => (
                    nuo_protocol::PrefixDrift::None,
                    DriftBasis::None,
                    Some(baseline.epoch),
                ),
            },
            (None, None) => (nuo_protocol::PrefixDrift::None, DriftBasis::None, None),
        };

        plan.drift = drift;
        plan.drift_basis = basis;
        plan.baseline_drift = baseline_drift;
        plan.epoch = epoch;
        if purpose == AssemblyPurpose::Dispatch {
            witnesses.insert(thread.to_owned(), measured);
        }
        plan
    }

    /// Drop one thread's witness.
    ///
    /// Called when a baseline is adopted (the witness describes a prompt the
    /// thread no longer has) and when the store switches away from a thread (so a
    /// long-lived server does not accumulate a witness per thread it ever saw).
    pub(crate) fn forget(&self, thread: &str) {
        self.witnesses
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(thread);
    }

    /// Render one request from a plan produced by [`Self::plan`].
    pub(crate) fn build(
        &self,
        plan: ContextPlan,
        messages: Vec<crate::Message>,
        tools: &[Arc<dyn crate::Tool>],
    ) -> nuo_protocol::ModelRequest {
        nuo_protocol::RequestBuilder {
            tools: tool_specs(tools),
            instructions: plan.fixed,
            messages,
        }
        .build()
    }

    /// Render one request from a durable thread projection.
    ///
    /// This is the replay/branch-switch entry point: the fact window is projected
    /// to a `RequestView`, then the one `RequestBuilder` renders the final
    /// request from the same plan shape the live path uses.
    pub(crate) fn build_from_thread(
        &self,
        plan: ContextPlan,
        thread: &nuo_protocol::Thread,
        branch: &nuo_protocol::BranchId,
        tools: &[Arc<dyn crate::Tool>],
    ) -> Result<nuo_protocol::ModelRequest, nuo_protocol::ThreadError> {
        let window = nuo_protocol::ThreadWindow::from_thread(thread, branch, usize::MAX)?;
        let view = nuo_protocol::RequestView::from_window(&window);
        let request_context = nuo_protocol::RequestContext::new(plan.fixed, tool_specs(tools));
        Ok(nuo_protocol::RequestBuilder::from_view(&view, &request_context).build())
    }
}

/// Classify the movement between two measured witnesses.
///
/// A block that only exists on one side moved by definition: appearing and
/// disappearing are both changes to the prefix.
fn classify(previous: &PrefixWitness, current: &PrefixWitness) -> nuo_protocol::PrefixDrift {
    use nuo_protocol::PrefixDrift;
    if previous.route != current.route {
        return PrefixDrift::Route;
    }
    if previous.fingerprint == current.fingerprint {
        return PrefixDrift::None;
    }
    let mut moved: Vec<String> = Vec::new();
    let mut head = false;
    for block in &current.blocks {
        match previous.blocks.iter().find(|prior| prior.id == block.id) {
            Some(prior) if prior.digest == block.digest => continue,
            _ => {
                moved.push(block.id.clone());
                head |= matches!(block.stability, Stability::Frozen | Stability::Route);
            }
        }
    }
    for prior in &previous.blocks {
        if current.blocks.iter().any(|block| block.id == prior.id) {
            continue;
        }
        moved.push(prior.id.clone());
        head |= matches!(prior.stability, Stability::Frozen | Stability::Route);
    }
    if head {
        PrefixDrift::Head { blocks: moved }
    } else {
        PrefixDrift::Suffix { blocks: moved }
    }
}

fn tool_specs(tools: &[Arc<dyn crate::Tool>]) -> Vec<nuo_protocol::capability::ToolSpec> {
    tools
        .iter()
        .map(|tool| {
            nuo_protocol::capability::ToolSpec::new(
                tool.name(),
                tool.description(),
                tool.parameters_schema(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
