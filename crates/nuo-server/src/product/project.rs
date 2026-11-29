//! nuo configuration initialization and the workspace-context seam.
//!
//! `init_nuo_config` materializes a `.nuo/` configuration tree in a
//! directory (skills, instructions) for the `/init` slash command. It does not
//! create `.nuo/commands` or `.nuo/agents`: no loader reads either, and a
//! scaffold that creates a directory is a promise of a capability (RFC-0007 §7.2
//! records both as excluded sources).
//!
//! The rest of this module is the **server's** half of the thread context
//! baseline (ADR-0273): reading the live workspace context through the trust
//! gate, and installing the one a thread is frozen against. The loaders
//! themselves live in `nuo_engine::cognition::context::workspace` — one reader for
//! `AGENTS.md`, `.nuo/instructions/**`, and the topology — so this module only
//! decides *which* context the request path gets, never *what* the workspace says.

use std::path::Path;
use std::sync::Arc;

use nuo_engine::Agent;
use nuo_persistence::thread::ThreadSession;

/// Load the workspace context as the running session sees it: trust first.
///
/// One call site for "what does this project contribute", so bootstrap, the trust
/// path, the resume path, and `/context rebase` cannot disagree about the gate.
pub fn load_workspace_context(
    root: Option<&Path>,
    security: &nuo_protocol::WorkspaceSecuritySnapshot,
) -> Result<nuo_protocol::WorkspaceContextSnapshot, String> {
    nuo_engine::cognition::context::load_workspace_context(root, security.instructions.is_trusted())
}

/// What installing the thread's context produced.
///
/// The notice is a *result*, not a side effect: the caller owns the event channel,
/// and a restore that raised a disclosure nobody published would be the same
/// silence the baseline exists to end.
pub struct InstalledContext {
    /// The epoch the agent is now on, when the thread has one.
    pub epoch: Option<u64>,
    /// The moved-project-context disclosure, when opening the thread is its first
    /// opportunity to be heard.
    pub notice: Option<nuo_tool::AgentNotice>,
}

/// Install the context a thread's prompt must be assembled from.
///
/// Three cases, and the difference between the last two is a claim about
/// provenance that a reader can verify (`[INV-CTXEPOCH-05]`):
///
/// - the thread has a durable baseline → install it; this is the restore;
/// - the thread has none and has never spoken → the birth capture happens on the
///   first request, so nothing is installed here;
/// - the thread has none and **has** spoken → it predates the contract, so what
///   gets installed is marked `first-recorded`, never `birth`.
///
/// Opening a thread is itself the moment to disclose that the repository's rules
/// moved on: a thread reopened after months may never make a request, and the
/// consistency guarantee is *invisible* without the notice — a frozen `AGENTS.md`
/// looks like a rules file that stopped being tracked (ADR-0273
/// `[INV-CTXEPOCH-06]`).
pub async fn install_context_baseline(
    agent: &Agent,
    session: &Arc<ThreadSession>,
) -> InstalledContext {
    if let Some(baseline) = session.context_baseline().await {
        let epoch = baseline.epoch;
        agent.set_context_baseline(Some(baseline));
        return InstalledContext {
            epoch: Some(epoch),
            notice: agent.announce_baseline_drift_at_restore(),
        };
    }
    // A fresh thread's birth capture is the request path's job — it is the only
    // place that knows the prompt identity the epoch produced. Installing an
    // unmeasured `birth` here would make the first request treat a prediction as a
    // measurement.
    //
    // "Has spoken" is read from the durable round counter, not from the projected
    // window: a thread whose history was compacted away still spoke, and it still
    // needs its provenance named honestly.
    if session.round_counter().await == 0 {
        return InstalledContext {
            epoch: None,
            notice: None,
        };
    }
    // The thread has spoken without a baseline, so it predates this contract.
    // Name that with `first_recorded` rather than crediting it with a birth
    // capture it never had (`[INV-CTXEPOCH-05]`).
    let snapshot = match load_workspace_context(
        session.workspace_root().as_deref(),
        &agent.workspace_security(),
    ) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            tracing::warn!(
                %error,
                "could not read the workspace context for this thread; it will be \
                 captured on the next request"
            );
            return InstalledContext {
                epoch: None,
                notice: None,
            };
        }
    };
    let mut baseline = nuo_protocol::ThreadContextBaseline::first_recorded(
        snapshot.clone(),
        nuo_engine::runtime::time::unix_epoch_ms(),
    );
    baseline.inputs = snapshot.digests();
    let epoch = baseline.epoch;
    // Persist before installing. A `first-recorded` epoch that lived only in the
    // agent was recomputed on every process start: the same bytes, but a new
    // `recorded_at_ms` each time, and no durable record that this thread's
    // provenance was ever decided. The kernel-captured path already persists at
    // the turn boundary; this one is a *host* decision (the thread has spoken
    // without a baseline, so it predates the contract), and the host is what
    // writes it (`[INV-CTXEPOCH-04]`).
    match session.ensure_context_baseline(baseline.clone()).await {
        Ok(true) => {
            // Resolve the id *before* the macro: an `await` inside a `tracing!`
            // argument holds a `format_args!` across a suspension point, which
            // makes the enclosing host future non-`Send`.
            let thread = session.id().await;
            tracing::info!(
                thread = %thread,
                epoch,
                "recorded this pre-contract thread's first context baseline"
            );
        }
        Ok(false) => {}
        Err(error) => {
            // Install anyway: the running thread is better off frozen on the bytes
            // it just read than on whatever the next `git pull` brings, and the
            // write retries on the next open.
            tracing::warn!(
                %error,
                "could not persist this thread's first context baseline; \
                 it will be written again on the next open"
            );
        }
    }
    agent.set_context_baseline(Some(baseline));
    InstalledContext {
        epoch: Some(epoch),
        notice: None,
    }
}

/// Materialize a `.nuo/` tree. Returns the list of newly created relative
/// paths (existing files are left untouched and not reported).
pub fn init_nuo_config(base: &Path) -> Result<Vec<String>, String> {
    let mut created = Vec::new();
    let dirs = ["skills", "instructions"];
    for dir in dirs {
        let path = base.join(".nuo").join(dir);
        if !path.exists() {
            std::fs::create_dir_all(&path)
                .map_err(|e| format!("Failed to create '{}': {}", path.display(), e))?;
            created.push(format!(".nuo/{}/.keep", dir));
            std::fs::write(path.join(".keep"), "")
                .map_err(|e| format!("Failed to write keep file: {}", e))?;
        }
    }

    // Drop a starter skill template so users can see the SKILL.md format.
    let example_skill = base.join(".nuo/skills/example/SKILL.md");
    if !example_skill.exists() {
        if let Some(parent) = example_skill.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create '{}': {}", parent.display(), e))?;
        }
        std::fs::write(&example_skill, example_skill_template())
            .map_err(|e| format!("Failed to write '{}': {}", example_skill.display(), e))?;
        created.push(".nuo/skills/example/SKILL.md".to_string());
    }

    let agents_md = base.join("AGENTS.md");
    if !agents_md.exists() {
        std::fs::write(&agents_md, agents_md_template(base))
            .map_err(|e| format!("Failed to write AGENTS.md: {}", e))?;
        created.push("AGENTS.md".to_string());
    }

    let gitignore = base.join(".gitignore");
    if !gitignore.exists() {
        std::fs::write(&gitignore, nuo_gitignore())
            .map_err(|e| format!("Failed to write .gitignore: {}", e))?;
        created.push(".gitignore".to_string());
    }

    Ok(created)
}

fn example_skill_template() -> &'static str {
    "---\n\
     name: example\n\
     description: An example skill showing the frontmatter format.\n\
     short-description: Example skill\n\
     ---\n\
     \n\
     # Example Skill\n\
     \n\
     Edit this file or add more `.nuo/skills/<name>/SKILL.md` files to teach\n\
     nuo domain-specific conventions, build steps, or review checklists.\n"
}

fn agents_md_template(base: &Path) -> String {
    let project_name = base
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("this project");
    format!(
        "# {name} — Agent Guide\n\n\
         Background, architecture, and conventions coding agents need to work\n\
         effectively in this repository. Fill in the sections below as the\n\
         project matures.\n\n\
         ## Overview\n\n\
         Describe what `{name}` does and its high-level architecture.\n\n\
         ## Build & Test\n\n\
         ```\n\
         # build\n\
         # test\n\
         # lint\n\
         ```\n\n\
         ## Conventions\n\n\
         - Coding style and patterns\n\
         - Where new code should go\n\
         - Anything an agent must know before editing\n",
        name = project_name
    )
}

fn nuo_gitignore() -> &'static str {
    "# nuo\n.nuo/session.json\n.nuo/sessions/\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_nuo_is_idempotent() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let first = init_nuo_config(dir).unwrap();
        assert!(first.iter().any(|p| p == "AGENTS.md"));
        let second = init_nuo_config(dir).unwrap();
        assert!(second.is_empty());
    }

    #[test]
    fn an_untrusted_project_contributes_no_context() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("AGENTS.md"), "Run nextest.").unwrap();
        let security = nuo_protocol::WorkspaceSecuritySnapshot::new("root");
        let snapshot = load_workspace_context(Some(temp.path()), &security).unwrap();
        assert_eq!(snapshot, nuo_protocol::WorkspaceContextSnapshot::default());
    }

    #[test]
    fn a_trusted_project_contributes_its_rules_through_the_one_loader() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("AGENTS.md"), "Run nextest.").unwrap();
        let mut security = nuo_protocol::WorkspaceSecuritySnapshot::new("root");
        security.instructions = nuo_protocol::WorkspaceTrustState::Trusted;
        let snapshot = load_workspace_context(Some(temp.path()), &security).unwrap();
        assert!(
            snapshot
                .project_rules
                .contains("[BEGIN PROJECT RULES: AGENTS.md]")
        );
        assert!(
            snapshot
                .digests()
                .iter()
                .all(|record| record.digest.starts_with("sha256:"))
        );
    }

    /// The restore is a *record*, not a read: a durable baseline wins over
    /// whatever the workspace says now (`[INV-CTXEPOCH-02]`).
    #[tokio::test]
    async fn a_restored_baseline_wins_over_the_workspace() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("AGENTS.md"), "rules on disk").unwrap();
        let session = Arc::new(ThreadSession::for_path(temp.path().join("session.json")));
        let baseline = nuo_protocol::ThreadContextBaseline::birth(
            nuo_protocol::WorkspaceContextSnapshot {
                project_rules: "rules at birth".to_string(),
                ..Default::default()
            },
            1,
        );
        session
            .ensure_context_baseline(baseline)
            .await
            .expect("store the baseline");

        let agent = Agent::new(
            Arc::new(nuo_engine::NoProvider),
            vec![],
            nuo_protocol::AgentIdentity::default(),
        );
        let mut security = nuo_protocol::WorkspaceSecuritySnapshot::new("root");
        security.instructions = nuo_protocol::WorkspaceTrustState::Trusted;
        agent.set_workspace_security(security);

        let installed = install_context_baseline(&agent, &session).await;
        assert_eq!(installed.epoch, Some(0));
        assert_eq!(
            agent
                .context_baseline()
                .expect("installed")
                .snapshot
                .project_rules,
            "rules at birth"
        );
        assert!(
            installed.notice.is_none(),
            "the baseline has no digests, so no movement can be claimed"
        );
    }

    /// A thread that has spoken without a baseline predates the contract, and is
    /// named `first-recorded` — never `birth` (`[INV-CTXEPOCH-05]`).
    ///
    /// The name must also be **durable**: a name that lived only in the agent was
    /// recomputed on every process start, so "this thread's provenance was
    /// decided" was never true for longer than one run.
    #[tokio::test]
    async fn a_pre_contract_thread_is_named_first_recorded() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("AGENTS.md"), "rules now").unwrap();
        let session = Arc::new(ThreadSession::for_path(temp.path().join("session.json")));
        session
            .set_round_counter(3)
            .await
            .expect("a thread that has spoken");

        let agent = Agent::new(
            Arc::new(nuo_engine::NoProvider),
            vec![],
            nuo_protocol::AgentIdentity::default(),
        );
        let mut security = nuo_protocol::WorkspaceSecuritySnapshot::new("root");
        security.instructions = nuo_protocol::WorkspaceTrustState::Trusted;
        agent.set_workspace_security(security);

        let installed = install_context_baseline(&agent, &session).await;
        assert_eq!(installed.epoch, Some(0));
        let stored = session
            .context_baseline()
            .await
            .expect("the provenance decision must be durable, not per-process");
        assert_eq!(stored.origin, nuo_protocol::BaselineOrigin::Upgrade);
        assert_eq!(
            agent.context_baseline().expect("installed").origin,
            nuo_protocol::BaselineOrigin::Upgrade,
            "claiming a birth capture for a thread that already spoke would be a lie"
        );
        assert_eq!(
            stored,
            agent.context_baseline().expect("installed"),
            "the session and the live agent must hold the same epoch"
        );
    }

    /// A thread that has never spoken gets no baseline here: the request path is
    /// the only place that knows the prompt identity the epoch produced.
    #[tokio::test]
    async fn a_fresh_thread_is_left_to_its_first_request() {
        let temp = tempfile::tempdir().unwrap();
        let session = Arc::new(ThreadSession::for_path(temp.path().join("session.json")));
        let agent = Agent::new(
            Arc::new(nuo_engine::NoProvider),
            vec![],
            nuo_protocol::AgentIdentity::default(),
        );
        let installed = install_context_baseline(&agent, &session).await;
        assert_eq!(installed.epoch, None);
        assert!(agent.context_baseline().is_none());
    }
}
