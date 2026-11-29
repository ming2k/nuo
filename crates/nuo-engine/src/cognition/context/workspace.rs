//! The one loader for the workspace half of the prompt (ADR-0273).
//!
//! `AGENTS.md`, `.nuo/instructions/**`, and the Cargo workspace topology are the
//! only three `Workspace`-stable inputs a request reads, and they have exactly
//! one reader. Three properties follow from that being one function rather than
//! three:
//!
//! - the live context a request uses and the frozen context a thread restores are
//!   the *same shape*, so restoring is assignment rather than translation;
//! - the digest a baseline stores and the digest the drift comparison computes
//!   come from one serializer, so "unchanged" cannot mean two different things;
//! - the trust gate is applied once, here, so an untrusted project cannot
//!   contribute to a baseline through a path that forgot the gate.
//!
//! Trust is an argument, not a read: this module never consults the trust store.
//! The caller that owns the trust decision passes it, which is what keeps a
//! baseline an honest record of what the thread was *allowed* to read.
use std::path::{Path, PathBuf};

use nuo_protocol::{
    InstructionSelector, InstructionSource, ScopedInstruction, WorkspaceContextSnapshot,
};

/// Repository-owned scoped instruction directory.
pub const PROJECT_INSTRUCTIONS_DIR: &str = nuo_protocol::PROJECT_INSTRUCTIONS_DIR;

/// Repository-owned rule files, in load order.
pub const PROJECT_RULE_FILES: &[&str] = nuo_protocol::PROJECT_RULE_FILES;

/// Load the workspace context of `root` through its trust decision.
///
/// An untrusted project contributes nothing — exactly as it contributes nothing
/// to a prompt — so a baseline captured before a grant is empty and one captured
/// after it is not. That asymmetry is the record of what the thread could read at
/// the time, not a defect.
pub fn load_workspace_context(
    root: Option<&Path>,
    trusted: bool,
) -> Result<WorkspaceContextSnapshot, String> {
    let Some(root) = root else {
        return Ok(WorkspaceContextSnapshot::default());
    };
    if !trusted {
        return Ok(WorkspaceContextSnapshot::default());
    }
    Ok(WorkspaceContextSnapshot {
        project_rules: load_project_rules(root)?,
        project_instructions: load_project_instructions(root)?,
        workspace_topology: detect_workspace_topology(root),
    })
}

/// Load the trusted project rule files into one explicitly delimited section.
///
/// Every file read here is covered by the Instructions domain digest, so this
/// function is only ever called behind that decision.
pub fn load_project_rules(base: &Path) -> Result<String, String> {
    let mut sections = Vec::new();
    for relative in PROJECT_RULE_FILES {
        let path = base.join(relative);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!(
                    "failed to read project rule file '{}': {error}",
                    path.display()
                ));
            }
        };
        sections.push(format!(
            "[BEGIN PROJECT RULES: {relative}]\n{text}\n[END PROJECT RULES: {relative}]"
        ));
    }
    Ok(sections.join("\n\n"))
}

/// Load the scoped project instructions under `.nuo/instructions`.
///
/// Each Markdown file is one entry; optional YAML frontmatter selects its scope,
/// and an absent block means project-global. Files are returned in
/// repository-relative path order — the deterministic declaration order the
/// composer uses after scope ranking.
///
/// Malformed frontmatter and symlinked content are **errors**, never silent
/// skips: instructions that quietly vanish from a prompt are the failure mode
/// this loader exists to make loud, and trust must not be bypassable by swapping
/// an attested file for a link.
pub fn load_project_instructions(base: &Path) -> Result<Vec<ScopedInstruction>, String> {
    let mut files = Vec::new();
    collect_instruction_files(&base.join(PROJECT_INSTRUCTIONS_DIR), &mut files)?;
    files.sort();

    let mut instructions = Vec::with_capacity(files.len());
    for path in files {
        let relative = path
            .strip_prefix(base)
            .map_err(|error| {
                format!(
                    "project instruction '{}' escaped the workspace root: {error}",
                    path.display()
                )
            })?
            .to_str()
            .ok_or_else(|| {
                format!(
                    "project instruction path '{}' is not valid UTF-8",
                    path.display()
                )
            })?
            .replace('\\', "/");
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("failed to read '{relative}': {error}"))?;
        let (frontmatter, body) = split_frontmatter(&text)
            .map_err(|error| format!("invalid frontmatter in '{relative}': {error}"))?;
        let selector = match frontmatter {
            Some(yaml) => serde_yaml::from_str::<InstructionSelector>(yaml)
                .map_err(|error| format!("invalid frontmatter in '{relative}': {error}"))?,
            None => InstructionSelector::default(),
        };
        selector
            .validate()
            .map_err(|error| format!("invalid selector in '{relative}': {error}"))?;
        let body = body.trim();
        if body.is_empty() {
            return Err(format!("project instruction '{relative}' has no body"));
        }
        instructions.push(ScopedInstruction {
            id: relative,
            source: InstructionSource::Project,
            ordinal: instructions.len(),
            selector,
            text: body.to_string(),
        });
    }
    Ok(instructions)
}

fn collect_instruction_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot inspect '{}': {error}", dir.display())),
    };
    if meta.file_type().is_symlink() {
        return Err(format!(
            "project instruction path '{}' is a symlink; symlinked content cannot be trusted",
            dir.display()
        ));
    }
    if meta.is_file() {
        if dir.extension().and_then(|extension| extension.to_str()) == Some("md") {
            out.push(dir.to_path_buf());
        }
        return Ok(());
    }
    if !meta.is_dir() {
        return Ok(());
    }
    let mut entries = std::fs::read_dir(dir)
        .map_err(|error| format!("cannot read '{}': {error}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("cannot read '{}': {error}", dir.display()))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        collect_instruction_files(&entry.path(), out)?;
    }
    Ok(())
}

/// Split an optional YAML frontmatter block from the Markdown body.
///
/// A document without an opening `---` line has no frontmatter. An opened block
/// must close with a line that is exactly `---`; otherwise the author made a
/// structural mistake and the file is rejected rather than silently treated as
/// body text.
fn split_frontmatter(text: &str) -> Result<(Option<&str>, &str), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if !text.starts_with("---") {
        return Ok((None, text));
    }
    let after_open = text[3..]
        .strip_prefix("\r\n")
        .or_else(|| text[3..].strip_prefix('\n'));
    let Some(rest) = after_open else {
        return Ok((None, text));
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            return Ok((Some(&rest[..offset]), &rest[offset + line.len()..]));
        }
        offset += line.len();
    }
    Err("frontmatter block is never closed with `---`".to_string())
}

/// A deterministic architecture summary of a Cargo workspace.
///
/// Parses the root manifest if it declares a workspace, emitting member crate
/// names and descriptions. Reference data only: "how to explore" is a directive
/// and lives in the prompt policy.
pub fn detect_workspace_topology(root: &Path) -> Option<String> {
    let content = std::fs::read_to_string(root.join("Cargo.toml")).ok()?;
    let parsed: toml::Value = toml::from_str(&content).ok()?;
    let members = parsed.get("workspace")?.get("members")?.as_array()?;
    let mut lines = Vec::new();
    for member in members {
        let Some(name) = member.as_str() else {
            continue;
        };
        if name.contains('*') {
            lines.push(format!("- {name}"));
            continue;
        }
        let description = std::fs::read_to_string(root.join(name).join("Cargo.toml"))
            .ok()
            .and_then(|cargo| {
                let parsed: toml::Value = toml::from_str(&cargo).ok()?;
                parsed
                    .get("package")?
                    .get("description")?
                    .as_str()
                    .map(str::to_string)
            });
        match description {
            Some(description) => lines.push(format!("- {name}: {description}")),
            None => lines.push(format!("- {name}")),
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuo_protocol::{BaselineDrift, ThreadContextBaseline};

    fn write(path: &Path, body: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }

    /// The one comparison: a snapshot against a recorded baseline.
    fn live_drift(
        baseline: &ThreadContextBaseline,
        live: &WorkspaceContextSnapshot,
    ) -> BaselineDrift {
        live.drift_from(baseline)
    }

    fn baseline_of(snapshot: &WorkspaceContextSnapshot) -> ThreadContextBaseline {
        let mut baseline = ThreadContextBaseline::birth(snapshot.clone(), 1);
        baseline.inputs = snapshot.digests();
        baseline
    }

    #[test]
    fn an_untrusted_project_contributes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("AGENTS.md"), "Run nextest.");
        let snapshot = load_workspace_context(Some(dir.path()), false).unwrap();
        assert_eq!(snapshot, WorkspaceContextSnapshot::default());
    }

    #[test]
    fn a_workspace_free_thread_has_an_empty_context_not_an_error() {
        assert_eq!(
            load_workspace_context(None, true).unwrap(),
            WorkspaceContextSnapshot::default()
        );
    }

    #[test]
    fn a_trusted_project_loads_rules_instructions_and_topology() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("AGENTS.md"), "Run nextest.");
        write(
            &dir.path().join(".nuo/instructions/scoped.md"),
            "---\nrole: developer\n---\nBe precise.\n",
        );
        write(
            &dir.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/a\"]\n",
        );
        write(
            &dir.path().join("crates/a/Cargo.toml"),
            "[package]\nname = \"a\"\ndescription = \"the a crate\"\n",
        );

        let snapshot = load_workspace_context(Some(dir.path()), true).unwrap();
        assert!(
            snapshot
                .project_rules
                .contains("[BEGIN PROJECT RULES: AGENTS.md]")
        );
        assert_eq!(snapshot.project_instructions.len(), 1);
        assert_eq!(
            snapshot.project_instructions[0].selector.role.as_deref(),
            Some("developer")
        );
        assert_eq!(snapshot.project_instructions[0].text, "Be precise.");
        assert!(
            snapshot
                .workspace_topology
                .as_deref()
                .is_some_and(|topology| topology.contains("crates/a: the a crate"))
        );
    }

    #[test]
    fn an_unclosed_frontmatter_block_is_an_error_not_a_silent_skip() {
        let dir = tempfile::tempdir().unwrap();
        write(
            &dir.path().join(".nuo/instructions/broken.md"),
            "---\nrole: developer\n",
        );
        let error = load_project_instructions(dir.path()).unwrap_err();
        assert!(error.contains("never closed"), "{error}");
    }

    #[test]
    fn a_symlinked_instruction_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside.md");
        write(&outside, "smuggled rules");
        std::fs::create_dir_all(dir.path().join(".nuo/instructions")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, dir.path().join(".nuo/instructions/link.md")).unwrap();
        #[cfg(not(unix))]
        return;
        let error = load_project_instructions(dir.path()).unwrap_err();
        assert!(error.contains("symlink"), "{error}");
    }

    #[test]
    fn drift_is_computed_from_the_same_canonical_bytes_the_digests_use() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("AGENTS.md"), "rules v1");
        let frozen = load_workspace_context(Some(dir.path()), true).unwrap();
        let baseline = baseline_of(&frozen);
        assert_eq!(live_drift(&baseline, &frozen), BaselineDrift::None);

        write(&dir.path().join("AGENTS.md"), "rules v2");
        let live = load_workspace_context(Some(dir.path()), true).unwrap();
        let drift = live_drift(&baseline, &live);
        assert_eq!(drift.moved_inputs(), ["project_rules".to_string()]);
        assert!(drift.moved_instructions());
    }

    #[test]
    fn an_unrecorded_baseline_reports_nothing() {
        let snapshot = WorkspaceContextSnapshot {
            project_rules: "rules".to_string(),
            ..Default::default()
        };
        let baseline = ThreadContextBaseline::birth(snapshot.clone(), 1);
        assert_eq!(
            live_drift(&baseline, &snapshot),
            BaselineDrift::None,
            "'not recorded' is not 'not moved' ([INV-CTXEPOCH-05])"
        );
    }

    #[test]
    fn the_topology_is_reference_data_not_a_rule_change() {
        let dir = tempfile::tempdir().unwrap();
        write(
            &dir.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/a\"]\n",
        );
        let frozen = load_workspace_context(Some(dir.path()), true).unwrap();
        let baseline = baseline_of(&frozen);

        write(
            &dir.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n",
        );
        let live = load_workspace_context(Some(dir.path()), true).unwrap();
        let drift = live_drift(&baseline, &live);
        assert_eq!(drift.moved_inputs(), ["workspace_topology".to_string()]);
        assert!(!drift.moved_instructions());
    }

    #[test]
    fn a_rule_file_appearing_after_the_baseline_is_reported_as_moved() {
        let dir = tempfile::tempdir().unwrap();
        let frozen = load_workspace_context(Some(dir.path()), true).unwrap();
        let baseline = baseline_of(&frozen);
        assert_eq!(
            live_drift(&baseline, &frozen),
            BaselineDrift::None,
            "an empty project context is a state, and it matches itself"
        );

        write(&dir.path().join("AGENTS.md"), "rules appear");
        let live = load_workspace_context(Some(dir.path()), true).unwrap();
        let drift = live_drift(&baseline, &live);
        assert_eq!(drift.moved_inputs(), ["project_rules".to_string()]);
        assert!(drift.moved_instructions());
    }
}
