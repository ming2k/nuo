//! Workspace trust vocabulary for project-supplied assets and configurations.
//!
//! Controls whether project-authored contributions (skills, MCP servers, hooks,
//! project instructions, and workspace config) are loaded into the runtime.
//!
//! Distinct and decoupled from AI runtime tool permissions, which are governed
//! purely by the Tool Hazard model (`HazardLevel` and `PermissionStore`).
use serde::{Deserialize, Serialize};

/// Trust state for one project-authored asset domain.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceTrustState {
    /// The workspace declares no project-level contributions (skills, MCP, hooks, instructions).
    #[default]
    Absent,
    /// Contributions exist in the workspace, but have not been explicitly trusted by the user.
    Quarantined,
    /// The exact current content digest of contributions was explicitly trusted by the user.
    Trusted,
    /// Contributions were explicitly rejected/denied by human review.
    Denied,
    /// Contributions were previously trusted or denied, but their content/digest has changed.
    Changed,
    /// Asset 30-day lease has expired and requires routine human re-attestation.
    Expired,
}

impl WorkspaceTrustState {
    pub fn is_trusted(self) -> bool {
        matches!(self, Self::Trusted)
    }

    pub fn is_denied(self) -> bool {
        matches!(self, Self::Denied)
    }

    pub fn is_expired(self) -> bool {
        matches!(self, Self::Expired)
    }

    /// Whether this state is waiting on a human decision before the domain's
    /// content may be loaded.
    ///
    /// This is the **single** definition of "needs review", and it is total on
    /// purpose: the server (which decides what to push on attach), the
    /// presentation gate (which decides whether to mount the interstitial), and
    /// the slash-command layer (which decides what a grant has to cover) all
    /// read it instead of re-deriving their own list. Two lists is how
    /// `Changed` came to be excluded from the gate while still being escalated
    /// as a warning — the highest-risk state with the weakest affordance.
    ///
    /// - `Quarantined` — contributions exist, never decided.
    /// - `Changed` — a decision was made for *different content*; the decision
    ///   does not transfer, so the new bytes are exactly as unauthorized as
    ///   never-trusted ones.
    /// - `Expired` — the lease lapsed; re-attestation is the remedy.
    ///
    /// `Absent` (nothing to decide), `Trusted` (decided, content matches) and
    /// `Denied` (decided, refused) are all settled — re-prompting on `Denied`
    /// would be the nagging loop the explicit refusal exists to prevent.
    pub fn needs_review(self) -> bool {
        matches!(self, Self::Quarantined | Self::Changed | Self::Expired)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Quarantined => "quarantined",
            Self::Trusted => "trusted",
            Self::Denied => "denied",
            Self::Changed => "changed",
            Self::Expired => "expired",
        }
    }
}

/// Concrete domains for project asset trust.
///
/// `all` is deliberately not a domain. It is a command-layer selection that
/// expands to [`TrustDomain::ALL`]. Persisting an aggregate grant would create
/// a second source of truth and make a concrete domain impossible to revoke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustDomain {
    /// Trust project-level Model Context Protocol (MCP) server definitions.
    Mcp,
    /// Trust project-level custom skills.
    Skills,
    /// Trust project-level lifecycle hook definitions and hook assets.
    Hooks,
    /// Trust project-authored instructions and rules (`AGENTS.md`, rules, `.nuo/instructions/`).
    Instructions,
    /// Trust project-level external workspace roots (`[workspace].additional_roots`).
    #[serde(rename = "ex_workspace", alias = "ex-workspace")]
    ExWorkspace,
    /// Trust user-level MCP and global executable assets.
    #[serde(rename = "user_assets", alias = "user-assets")]
    UserAssets,
}

impl TrustDomain {
    pub const ALL: [Self; 6] = [
        Self::Mcp,
        Self::Skills,
        Self::Hooks,
        Self::Instructions,
        Self::ExWorkspace,
        Self::UserAssets,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Skills => "skills",
            Self::Hooks => "hooks",
            Self::Instructions => "instructions",
            Self::ExWorkspace => "ex-workspace",
            Self::UserAssets => "user-assets",
        }
    }

    /// The path(s) a user recognizes this domain by, for a human-facing prompt
    /// or escalation.
    ///
    /// Domain knowledge, so it lives with the domain rather than in a frontend:
    /// the server composes the same wording an autonomous attach reads, and it
    /// cannot depend on the presentation crate to do it (server purity). One
    /// label per domain keeps the gate, the attach banner, and `/trust status`
    /// from naming the same asset three different ways.
    pub fn label(self) -> &'static str {
        match self {
            Self::UserAssets => "~/.config/nuo/config.toml",
            Self::ExWorkspace => ".nuo/config.toml",
            Self::Mcp => ".nuo/mcp.json",
            Self::Skills => ".nuo/skills/",
            Self::Hooks => ".nuo/hooks/",
            Self::Instructions => "Project instructions",
        }
    }
}

/// Every file whose contents are injected into the model's system prompt as
/// "project rules", in load order.
///
/// The **single** definition, shared by the loader
/// (`nuo_server::project::load_project_rules`) and the attestation digest
/// (`nuo_persistence::workspace_security`). These used to be two independent
/// lists, and they had drifted: the loader read three files while the digest
/// covered only `AGENTS.md`, so a trusted workspace could have `.cursorrules` and
/// `.windsurfrules` injected into the prompt without either ever being
/// attested — the exact prompt-injection-by-clone hazard the trust gate exists
/// to prevent. Sharing the constant makes the two impossible to separate.
pub const PROJECT_RULE_FILES: &[&str] = &["AGENTS.md", ".cursorrules", ".windsurfrules"];

/// Repository-owned scoped instruction directory.
pub const PROJECT_INSTRUCTIONS_DIR: &str = ".nuo/instructions";

/// One admitted source: a [`TrustDomain`] and the project-relative paths it reads.
///
/// The inventory is data rather than a `match` arm so the governance check can
/// walk it and compare it against what the build actually reads
/// (`[INV-SEC-18]`). Editing one table entry is the only change that can change
/// what a domain covers. Every [`TrustDomain`] has exactly one entry (1:1).
#[derive(Debug, Clone, Copy)]
pub struct AssetSource {
    /// Which trust domain this entry belongs to.
    pub domain: TrustDomain,
    /// Paths relative to the workspace root. A directory is walked.
    pub paths: &'static [&'static str],
    /// The `.nuo/config.toml` table this domain also digests.
    ///
    /// A domain that lives partially in a shared config file needs the *table*
    /// projected into its digest, not the whole file — otherwise editing `[mcp]`
    /// would invalidate the hooks grant. Keeping the key here means the digest
    /// pipeline reads one inventory instead of a `match` that can drift.
    pub projection: Projection,
}

/// A domain's contribution from the shared project configuration file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Projection {
    /// The domain is file-tree only.
    None,
    /// The domain digests one top-level table of `.nuo/config.toml`.
    ConfigTable(&'static str),
    /// The domain lives under the user's XDG directory, not the workspace, so it
    /// has no project-relative path to declare.
    UserPlane,
}

/// The shared project configuration file whose tables [`ASSET_SOURCES`] projects.
///
/// It is read, but it is not an asset: each *table* is admitted by its domain's
/// digest, so the file appears in the inventory as a [`Projection`], not as a
/// path. Naming it once lets the governance scan recognize the literal instead
/// of treating it as an unrecorded project path.
pub const PROJECT_CONFIG_FILE: &str = ".nuo/config.toml";

/// Every project surface the shipped build reads, 1:1 with [`TrustDomain::ALL`].
///
/// `nuo-persistence`'s digest projection derives its path sets from this table
/// instead of keeping four constants of its own; the two used to drift, and a
/// drift meant trusted content that was never attested.
pub const ASSET_SOURCES: &[AssetSource] = &[
    AssetSource {
        domain: TrustDomain::Instructions,
        paths: &[
            "AGENTS.md",
            ".cursorrules",
            ".windsurfrules",
            PROJECT_INSTRUCTIONS_DIR,
        ],
        projection: Projection::None,
    },
    AssetSource {
        domain: TrustDomain::Skills,
        paths: &[".nuo/skills", "skills"],
        projection: Projection::None,
    },
    AssetSource {
        domain: TrustDomain::Hooks,
        paths: &[".nuo/hooks"],
        projection: Projection::ConfigTable("hooks"),
    },
    AssetSource {
        domain: TrustDomain::Mcp,
        paths: &[".nuo/mcp.json"],
        projection: Projection::ConfigTable("mcp"),
    },
    // The root list is a `[workspace]` table, not a file tree.
    AssetSource {
        domain: TrustDomain::ExWorkspace,
        paths: &[],
        projection: Projection::ConfigTable("workspace"),
    },
    // User-plane assets live under the XDG config dir, not the workspace.
    AssetSource {
        domain: TrustDomain::UserAssets,
        paths: &[],
        projection: Projection::UserPlane,
    },
];

/// A project path or namespace the build deliberately does **not** read, with
/// the reason.
///
/// Without this table, a doc comment describing a loader that does not exist is
/// indistinguishable from documentation. With it, the claim is checkable: a
/// comment that names a reader the census cannot find is a defect (D10).
#[derive(Debug, Clone, Copy)]
pub struct ExcludedSource {
    /// The project-relative path that is not read.
    pub path: &'static str,
    /// Why it is not read, and what would end the exclusion.
    pub reason: &'static str,
}

/// Project surfaces that are deliberately not admitted.
pub const EXCLUDED_SOURCES: &[ExcludedSource] = &[
    ExcludedSource {
        path: ".nuo/commands",
        reason: "no loader ships; the markdown-template claims in slash_handler.rs, \
                 thread_driver/driver/mod.rs, project.rs, bootstrap.rs and paths.rs were false \
                 (D10). A domain and its loader land in the same change that justifies both",
    },
    ExcludedSource {
        path: ".nuo/roles",
        reason: "roles come from `~/.config/nuo/roles.toml`, not the project (ADR-0254)",
    },
    ExcludedSource {
        path: ".nuo/themes",
        reason: "themes come from `$XDG_CONFIG_HOME/nuo/themes`, not the project \
                 (user presentation preference, parallel to ADR-0254 for roles)",
    },
    ExcludedSource {
        path: ".nuo/agents",
        reason: "no reader in this build; subagents are declared per call, not per project",
    },
    ExcludedSource {
        path: ".nuo/virtual",
        reason: "in-memory spool namespace, not on-disk project content",
    },
    ExcludedSource {
        path: ".nuo/sessions",
        reason: "session transcripts are durable state this build writes, not admitted content",
    },
    ExcludedSource {
        path: ".nuo/session.json",
        reason: "legacy single-session file: written by older builds, never read as an asset",
    },
];

/// The paths one [`TrustDomain`] covers, from the asset inventory.
///
/// This is the projection `nuo-persistence` digests. A domain with no paths and
/// no config projection has nothing to attest, which is why the function returns
/// an empty set for `UserAssets` and `ExWorkspace` rather than inventing one.
#[must_use]
pub fn domain_paths(domain: TrustDomain) -> Vec<&'static str> {
    ASSET_SOURCES
        .iter()
        .filter(|source| source.domain == domain)
        .flat_map(|source| source.paths.iter().copied())
        .collect()
}

/// The `.nuo/config.toml` table one [`TrustDomain`] digests, if any.
///
/// `None` means "this domain is not represented in the shared config file", not
/// "not yet implemented": a domain that gains a table adds it to its
/// [`AssetSource`] entry, which is the only change that can make the digest see
/// it.
#[must_use]
pub fn config_projection_key(domain: TrustDomain) -> Option<&'static str> {
    ASSET_SOURCES
        .iter()
        .filter(|source| source.domain == domain)
        .find_map(|source| match source.projection {
            Projection::ConfigTable(key) => Some(key),
            Projection::None | Projection::UserPlane => None,
        })
}

/// First-class security state attached to every harness snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSecuritySnapshot {
    /// Canonical exact workspace root used for persisted decisions.
    pub root: String,
    /// Trust status for MCP domain.
    #[serde(default)]
    pub mcp: WorkspaceTrustState,
    /// Trust status for Skills domain.
    #[serde(default)]
    pub skills: WorkspaceTrustState,
    /// Trust status for lifecycle hooks.
    #[serde(default)]
    pub hooks: WorkspaceTrustState,
    /// Trust status for project instructions (rules and `.nuo/instructions/`).
    #[serde(default)]
    pub instructions: WorkspaceTrustState,
    /// Trust status for project-declared external workspace roots.
    #[serde(default)]
    pub ex_workspace: WorkspaceTrustState,
    /// Trust status for user-level MCP and global executable assets.
    #[serde(default)]
    pub user_assets: WorkspaceTrustState,
}

impl WorkspaceSecuritySnapshot {
    pub fn new(root: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            mcp: WorkspaceTrustState::Absent,
            skills: WorkspaceTrustState::Absent,
            hooks: WorkspaceTrustState::Absent,
            instructions: WorkspaceTrustState::Absent,
            ex_workspace: WorkspaceTrustState::Absent,
            user_assets: WorkspaceTrustState::Absent,
        }
    }

    pub fn state(&self, domain: TrustDomain) -> WorkspaceTrustState {
        match domain {
            TrustDomain::Mcp => self.mcp,
            TrustDomain::Skills => self.skills,
            TrustDomain::Hooks => self.hooks,
            TrustDomain::Instructions => self.instructions,
            TrustDomain::ExWorkspace => self.ex_workspace,
            TrustDomain::UserAssets => self.user_assets,
        }
    }

    pub fn is_trusted(&self, domain: TrustDomain) -> bool {
        self.state(domain).is_trusted()
    }

    /// Every present domain awaiting a human decision, in display order.
    ///
    /// The one enumeration both the gate and the server's escalation fallback
    /// consume, so "what needs review" cannot be answered two different ways.
    /// `Absent` is skipped because there is nothing to decide about a domain the
    /// workspace does not use.
    pub fn domains_needing_review(&self) -> Vec<TrustDomain> {
        TrustDomain::ALL
            .into_iter()
            .filter(|domain| self.state(*domain).needs_review())
            .collect()
    }

    /// Whether any present domain is waiting on a human decision.
    pub fn needs_review(&self) -> bool {
        TrustDomain::ALL
            .into_iter()
            .any(|domain| self.state(domain).needs_review())
    }

    /// Aggregate state for display only. It never participates in admission.
    ///
    /// Reads as one sentence: *if anything needs review, say which; otherwise if
    /// anything was refused, say so; otherwise everything present was trusted.*
    /// The first version of this function was four branches with a nested
    /// `all()` inside an `all()` arm — correct, and impossible to check by
    /// reading. This is the same total function in the order of escalation.
    pub fn aggregate(&self) -> WorkspaceTrustState {
        let present: Vec<WorkspaceTrustState> = [
            self.mcp,
            self.skills,
            self.hooks,
            self.instructions,
            self.ex_workspace,
            self.user_assets,
        ]
        .into_iter()
        .filter(|state| *state != WorkspaceTrustState::Absent)
        .collect();

        if present.is_empty() {
            return WorkspaceTrustState::Absent;
        }
        if present.contains(&WorkspaceTrustState::Changed) {
            return WorkspaceTrustState::Changed;
        }
        if present.contains(&WorkspaceTrustState::Expired) {
            return WorkspaceTrustState::Expired;
        }
        if present.contains(&WorkspaceTrustState::Quarantined) {
            return WorkspaceTrustState::Quarantined;
        }
        if present.contains(&WorkspaceTrustState::Denied) {
            return WorkspaceTrustState::Denied;
        }
        WorkspaceTrustState::Trusted
    }
}

/// Specification of an external capability unit subject to attestation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssetSpec {
    /// Physical OS child process (e.g. Stdio MCP server, lifecycle hooks).
    Process {
        command: Vec<String>,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        env: std::collections::BTreeMap<String, String>,
    },
    /// Remote network service endpoint (e.g. Streamable HTTP/SSE MCP server).
    RemoteEndpoint {
        url: String,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        headers: std::collections::BTreeMap<String, String>,
    },
}

impl AssetSpec {
    /// Compute the canonical SHA-256 cryptographic fingerprint of this specification.
    pub fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        match self {
            Self::Process { command, env } => {
                hasher.update(b"process\0");
                for arg in command {
                    hasher.update(arg.as_bytes());
                    hasher.update(b"\0");
                }
                for (k, v) in env {
                    hasher.update(k.as_bytes());
                    hasher.update(b"=");
                    hasher.update(v.as_bytes());
                    hasher.update(b"\0");
                }
            }
            Self::RemoteEndpoint { url, headers } => {
                hasher.update(b"endpoint\0");
                hasher.update(url.as_bytes());
                hasher.update(b"\0");
                for (k, v) in headers {
                    hasher.update(k.as_bytes());
                    hasher.update(b":");
                    hasher.update(v.as_bytes());
                    hasher.update(b"\0");
                }
            }
        }
        format!("{:x}", hasher.finalize())
    }

    /// User-friendly one-line summary of this asset.
    pub fn summary(&self) -> String {
        match self {
            Self::Process { command, .. } => command.join(" "),
            Self::RemoteEndpoint { url, .. } => url.clone(),
        }
    }
}

/// Which kind of user-authored external asset a decision is about.
///
/// One axis per asset family, and the axis is **data** rather than a variant of
/// a locator enum, so the durable key stays `<axis>:<name>` and the table does
/// not need a column per kind. `UserMcp`/`UserSkill`/`UserHook` used to be three
/// `AssetLocator` variants for exactly this distinction; the distinction is real
/// and the three-variant encoding was not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserAssetAxis {
    /// A user-level Model Context Protocol server declared in the global config.
    Mcp,
    /// A user-level custom skill.
    Skill,
    /// A user-level lifecycle hook.
    Hook,
}

impl UserAssetAxis {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Skill => "skill",
            Self::Hook => "hook",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mcp => "User MCP server",
            Self::Skill => "User skill",
            Self::Hook => "User hook",
        }
    }
}

/// One user-authored external asset awaiting (or holding) a decision.
///
/// The pair is the durable identity; the `AssetSpec` fingerprint is the content
/// the decision was made against, so a changed command line or endpoint turns a
/// grant into `Changed` exactly as a changed file turns a project grant into
/// `Changed`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UserAsset {
    pub axis: UserAssetAxis,
    pub name: String,
}

impl UserAsset {
    pub fn new(axis: UserAssetAxis, name: impl Into<String>) -> Self {
        Self {
            axis,
            name: name.into(),
        }
    }

    /// The `domain` column this asset occupies in the one ledger.
    pub fn domain(&self) -> String {
        format!("{}:{}", self.axis.as_str(), self.name)
    }

    pub fn label(&self) -> String {
        format!("{}: {}", self.axis.label(), self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(states: [WorkspaceTrustState; 6]) -> WorkspaceSecuritySnapshot {
        WorkspaceSecuritySnapshot {
            root: "/tmp/proj".to_string(),
            mcp: states[0],
            skills: states[1],
            hooks: states[2],
            instructions: states[3],
            ex_workspace: states[4],
            user_assets: states[5],
        }
    }

    #[test]
    fn needs_review_is_the_single_total_definition() {
        // Exhaustive on purpose: a new state cannot compile until its review
        // obligation is chosen deliberately.
        for (state, expected) in [
            (WorkspaceTrustState::Absent, false),
            (WorkspaceTrustState::Quarantined, true),
            (WorkspaceTrustState::Trusted, false),
            (WorkspaceTrustState::Denied, false),
            (WorkspaceTrustState::Changed, true),
            (WorkspaceTrustState::Expired, true),
        ] {
            assert_eq!(
                state.needs_review(),
                expected,
                "{} must{} need review",
                state.as_str(),
                if expected { "" } else { " not" }
            );
        }
    }

    #[test]
    fn changed_content_needs_review_exactly_like_never_trusted_content() {
        // The regression this pins: `Changed` used to be excluded from the gate
        // (it escalated to a transient banner instead), so the one state that
        // means "the bytes you approved are not the bytes on disk" got the
        // weakest affordance. A decision for different content does not
        // transfer.
        assert_eq!(
            WorkspaceTrustState::Changed.needs_review(),
            WorkspaceTrustState::Quarantined.needs_review()
        );
    }

    #[test]
    fn denied_is_settled_so_the_gate_cannot_nag() {
        // `Denied` records a human refusal; re-prompting would be the loop the
        // refusal exists to stop.
        assert!(!WorkspaceTrustState::Denied.needs_review());
    }

    #[test]
    fn domains_needing_review_skips_absent_and_lists_in_display_order() {
        let snap = snapshot([
            WorkspaceTrustState::Absent,
            WorkspaceTrustState::Quarantined,
            WorkspaceTrustState::Trusted,
            WorkspaceTrustState::Changed,
            WorkspaceTrustState::Absent,
            WorkspaceTrustState::Expired,
        ]);
        assert_eq!(
            snap.domains_needing_review(),
            vec![
                TrustDomain::Skills,
                TrustDomain::Instructions,
                TrustDomain::UserAssets,
            ]
        );
        assert!(snap.needs_review());
    }

    #[test]
    fn a_fully_settled_workspace_needs_no_review() {
        for settled in [
            WorkspaceTrustState::Absent,
            WorkspaceTrustState::Trusted,
            WorkspaceTrustState::Denied,
        ] {
            let snap = snapshot([settled; 6]);
            assert!(
                !snap.needs_review(),
                "a workspace of all-{} must not gate",
                settled.as_str()
            );
            assert!(snap.domains_needing_review().is_empty());
        }
    }

    #[test]
    fn every_trust_domain_has_exactly_one_inventory_entry() {
        assert_eq!(ASSET_SOURCES.len(), TrustDomain::ALL.len());
        for domain in TrustDomain::ALL {
            let count = ASSET_SOURCES
                .iter()
                .filter(|source| source.domain == domain)
                .count();
            assert_eq!(
                count,
                1,
                "TrustDomain::{} must have exactly one ASSET_SOURCES entry; a variant with no \
                 entry is a classifier with a dead member (ADR-0232)",
                domain.as_str()
            );
        }
    }

    #[test]
    fn every_excluded_source_states_a_reason() {
        for excluded in EXCLUDED_SOURCES {
            assert!(
                !excluded.reason.trim().is_empty(),
                "{} is excluded with no reason, which is indistinguishable from forgotten",
                excluded.path
            );
        }
    }

    #[test]
    fn the_instructions_domain_covers_the_loaded_rule_surface() {
        // The loader reads the flat rule files and walks the instruction dir;
        // the digest must cover exactly that set, or a trusted workspace could
        // inject un-attested prompt content.
        let paths = domain_paths(TrustDomain::Instructions);
        let mut expected: Vec<&str> = PROJECT_RULE_FILES.to_vec();
        expected.push(PROJECT_INSTRUCTIONS_DIR);
        assert_eq!(
            paths, expected,
            "the attested instruction surface must be exactly what the loader reads"
        );
    }

    #[test]
    fn config_projections_come_from_the_inventory_not_a_second_match() {
        assert_eq!(config_projection_key(TrustDomain::Mcp), Some("mcp"));
        assert_eq!(config_projection_key(TrustDomain::Hooks), Some("hooks"));
        assert_eq!(
            config_projection_key(TrustDomain::ExWorkspace),
            Some("workspace")
        );
        assert_eq!(config_projection_key(TrustDomain::Skills), None);
        assert_eq!(config_projection_key(TrustDomain::Instructions), None);
        for source in ASSET_SOURCES {
            if let Projection::ConfigTable(key) = source.projection {
                assert!(
                    !key.is_empty(),
                    "TrustDomain::{} names an empty config table",
                    source.domain.as_str()
                );
            }
        }
    }

    #[test]
    fn domains_without_paths_are_config_projections_not_forgotten_entries() {
        // A domain entry with no paths is honest only when its content is a
        // config table rather than a file tree.
        for domain in [TrustDomain::ExWorkspace, TrustDomain::UserAssets] {
            assert!(domain_paths(domain).is_empty());
        }
    }
}
