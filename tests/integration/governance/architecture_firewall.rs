//! Integration test target for presentation firewall and architectural topology.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[test]
fn test_inv_arch_firewall_and_topology() {
    let root = nuo_test_support::dev::find_workspace_root();
    if let Err(e) = nuo_test_support::dev::firewall::check_presentation_firewall(&root) {
        panic!("Presentation firewall violations:\n{e}");
    }
}

#[test]
fn test_inv_arch_cli_lean_link() {
    let root = nuo_test_support::dev::find_workspace_root();
    if let Err(e) = nuo_test_support::dev::firewall::check_lean_cli_link(&root) {
        panic!("Lean CLI link violation:\n{e}");
    }
}

#[test]
fn test_inv_wire_census_matches_protocol_version() {
    let root = nuo_test_support::dev::find_workspace_root();
    if let Err(e) = nuo_test_support::dev::wire_census::check_wire_census(&root) {
        panic!("Wire surface census violation:\n{e}");
    }
}

/// `[INV-EVENT-01]` (ADR-0168): a turn-scoped event carries its own context.
/// The shell must not reintroduce a per-session position or timestamp map; a
/// missing `TurnStarted` would silently make every later row unaddressable.
#[test]
fn test_inv_event_01_turn_context_is_the_only_position_source() {
    let root = nuo_test_support::dev::find_workspace_root();
    let path = root.join("crates/nuo/src/shell/mod.rs");
    let source = std::fs::read_to_string(&path).expect("read the shell translator");

    for forbidden in ["positions_by_session", "turn_sent_at_by_session"] {
        assert!(
            !source.contains(forbidden),
            "ADR-0168 forbids the per-session `{forbidden}` side channel;              turn position and send time must ride `RoundScope::Turn`"
        );
    }
}

#[test]
fn test_inv_compaction_is_transcript_owned() {
    // [INV-CMP-04] A compaction is one durable `ThreadFact::Compaction`; the
    // branch horizon moves in the same commit. The path must not grow a second
    // durable write through the retired `SessionIR` APIs.
    let root = nuo_test_support::dev::find_workspace_root();
    let path = root.join("crates/nuo-engine/src/orchestration/compaction.rs");
    let source = std::fs::read_to_string(&path).expect("read orchestration source");
    let start = source
        .find("pub async fn compact_round_history_with_mode")
        .expect("compaction entry point is present");
    let end = source[start..]
        .find("\n}\n")
        .map(|offset| start + offset)
        .unwrap_or(source.len());
    let body = &source[start..end];
    assert!(
        !body.contains("commit_session_ir") && !body.contains("commit_session_delta"),
        "compaction wrote an IR delta; the checkpoint entry must be the only durable fact"
    );
    assert!(
        body.contains("compact_thread") && body.contains("commit_thread"),
        "compaction no longer commits the thread checkpoint"
    );
}

/// Rewrites `crates/nuo-test-support/src/dev/wire-census.txt` from the tree.
///
/// Ignored by default because it mutates the repository: run it deliberately, in the same
/// commit as a `PROTOCOL_VERSION` bump, after the wire surface has settled.
#[test]
#[ignore = "writes wire-census.txt; run deliberately after a protocol bump"]
fn bless_wire_census() {
    let root = nuo_test_support::dev::find_workspace_root();
    let path = nuo_test_support::dev::wire_census::bless_census(&root).expect("bless wire census");
    eprintln!("blessed {}", path.display());
}

#[test]
fn test_inv_arch_source_residency() {
    let root = nuo_test_support::dev::find_workspace_root();
    if let Err(e) = nuo_test_support::dev::residency::check_source_residency(&root) {
        panic!("Source residency violations:\n{e}");
    }
}

#[test]
fn test_inv_text_overflow_and_column_budget_firewall() {
    let root = nuo_test_support::dev::find_workspace_root();
    if let Err(e) = nuo_test_support::dev::text_overflow::check_text_overflow(&root) {
        panic!("Text overflow / column budget firewall violation:\n{e}");
    }
}

#[test]
fn test_inv_color_purity_firewall() {
    let root = nuo_test_support::dev::find_workspace_root();
    if let Err(e) = nuo_test_support::dev::color_purity::check_color_purity(&root) {
        panic!("Color purity firewall violation:\n{e}");
    }
}

/// The committed template a linked `dev` worktree copies to
/// `.cargo/config.toml` (`[INV-WS-02]`, ADR-0281). The live config is
/// git-ignored, so the template is the reviewed artifact.
const LOCAL_SIBLINGS_TEMPLATE: &str = ".cargo/local-siblings.toml";

/// The git source `netune` is pinned to (root `Cargo.toml`,
/// `[workspace.dependencies]`).
const NETUNE_GIT_SOURCE: &str = "https://github.com/ming2k/netune.git";

/// True when this checkout carries an active local sibling override.
///
/// A `dev` worktree resolves `netune` from `../netune`, so its lockfile is a
/// local resolution by construction (ADR-0281). CI never has this file, so the
/// canonical lockfile is still verified there.
fn local_sibling_patch_active(root: &std::path::Path) -> bool {
    std::fs::read_to_string(root.join(".cargo/config.toml"))
        .map(|text| {
            text.lines()
                .any(|line| line.trim_start().starts_with("[patch."))
        })
        .unwrap_or(false)
}

/// `[INV-WS-01]` (ADR-0004, release-and-versioning.md §5): every external
/// package in `Cargo.lock` must resolve to an explicit registry or git source,
/// never a source-less local `[patch]` path override that would fail on a clean
/// CI runner without sibling directories.
///
/// A linked `dev` worktree is the one place a local `[patch]` is legitimate
/// (ADR-0281), and it is also the one place a lockfile path entry can appear.
/// The gate therefore names the local mode and returns; the committed lock is
/// still checked by every CI run and by the primary `main` worktree, where no
/// `.cargo/config.toml` exists.
#[test]
fn test_inv_ws_01_lockfile_has_no_unpinned_external_path_overrides() {
    let root = nuo_test_support::dev::find_workspace_root();
    if local_sibling_patch_active(&root) {
        eprintln!(
            "[INV-WS-01] local sibling patch active in .cargo/config.toml: skipping the \
             canonical lockfile check in this worktree; CI and the primary `main` worktree \
             still enforce it (docs/dev/netune-local-development.md)"
        );
        return;
    }
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).expect("read Cargo.lock");
    let parsed: toml::Table = toml::from_str(&lock).expect("parse Cargo.lock");
    let packages = parsed
        .get("package")
        .and_then(|v| v.as_array())
        .expect("Cargo.lock [[package]] array");

    let mut workspace_names: std::collections::HashSet<String> =
        std::iter::once("nuo-tests".to_string()).collect();
    for entry in std::fs::read_dir(root.join("crates")).expect("read crates/") {
        let entry = entry.expect("dir entry");
        let manifest = entry.path().join("Cargo.toml");
        if manifest.is_file() {
            let text = std::fs::read_to_string(&manifest).expect("read crate manifest");
            let tbl: toml::Table = toml::from_str(&text).expect("parse crate manifest");
            if let Some(name) = tbl
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
            {
                workspace_names.insert(name.to_string());
            }
        }
    }

    let mut unpinned = Vec::new();
    for pkg in packages {
        let Some(tbl) = pkg.as_table() else { continue };
        let Some(name) = tbl.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        if workspace_names.contains(name) {
            continue;
        }
        let source = tbl.get("source").and_then(|v| v.as_str());
        if source.is_none() {
            unpinned.push(name.to_string());
        }
    }
    assert!(
        unpinned.is_empty(),
        "external crates in Cargo.lock resolved to local path overrides without a `source` \
         (comment out `[patch]` in `.cargo/config.toml` and pin the upstream tag/version before committing) \
         ([INV-WS-01]): {unpinned:?}"
    );
}

/// `[INV-WS-02]` (ADR-0281): the committed template lists exactly the crates the
/// workspace resolves from the netune Git source, and the live config stays
/// untracked.
///
/// A `dev` worktree resolves `netune` from a path. If Nuo ever depends on another
/// netune crate directly and the template is not extended, the worktree would
/// build a mixed graph (path `netune` beside a tagged `netune-http2`) that no
/// lockfile diff makes obvious.
#[test]
fn test_inv_ws_02_local_sibling_template_matches_git_dependencies() {
    let root = nuo_test_support::dev::find_workspace_root();

    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("read Cargo.toml");
    let manifest: toml::Table = toml::from_str(&manifest).expect("parse Cargo.toml");
    let mut from_git = std::collections::BTreeSet::new();
    if let Some(dependencies) = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(|dependencies| dependencies.as_table())
    {
        for (name, spec) in dependencies {
            let Some(spec) = spec.as_table() else {
                continue;
            };
            if spec.get("git").and_then(|git| git.as_str()) == Some(NETUNE_GIT_SOURCE) {
                from_git.insert(name.clone());
            }
        }
    }
    assert!(
        from_git.contains("netune") && from_git.contains("netune-trace"),
        "`netune` and `netune-trace` must stay on the pinned Git source (ADR-0085): {from_git:?}"
    );

    let template = std::fs::read_to_string(root.join(LOCAL_SIBLINGS_TEMPLATE))
        .expect("read the committed local-siblings template");
    let template: toml::Table =
        toml::from_str(&template).expect("parse the local-siblings template");
    let patched: std::collections::BTreeSet<String> = template
        .get("patch")
        .and_then(|patch| patch.get(NETUNE_GIT_SOURCE))
        .and_then(|table| table.as_table())
        .map(|table| table.keys().cloned().collect())
        .unwrap_or_default();
    assert_eq!(
        patched, from_git,
        "the local-siblings template must patch exactly the crates resolved from \
         {NETUNE_GIT_SOURCE} ([INV-WS-02], ADR-0281)"
    );

    let ignore = std::fs::read_to_string(root.join(".gitignore")).expect("read .gitignore");
    for rule in ["/.cargo/*", "!/.cargo/local-siblings.toml"] {
        assert!(
            ignore.lines().any(|line| line.trim() == rule),
            ".gitignore must keep `{rule}` so the template is reviewable and the live config \
             stays untracked ([INV-WS-02], ADR-0281)"
        );
    }
}

/// `[INV-SEC-15]`, `[INV-SEC-29]`, `[INV-SEC-30]` and friends (RFC-0007, ADR-0274):
/// a policy that is declared but not wired is a defect, and the only way to see
/// it is to count.
///
/// This gate is deliberately stricter than "at least one": a count that moves in
/// either direction fails. A deleted call site is a regression, and a new
/// duplicate implementation is a drift — both are invisible in a diff, because
/// the code that remains is present, idiomatic, and green.
#[test]
fn test_inv_security_topology_census() {
    let root = nuo_test_support::dev::find_workspace_root();
    if let Err(e) = nuo_test_support::dev::security_topology::check_census(&root) {
        panic!("Security topology census violation:\n{e}");
    }
}

/// RFC-0007 §13.2: the rules the census cannot express as numbers.
///
/// The census above counts shapes; these gates state which shape is allowed.
/// Both are needed: a count that reaches two can be satisfied by deleting the
/// good call site, while a rule names the property that must survive.
#[test]
fn test_rfc0007_section13_gates() {
    let root = nuo_test_support::dev::find_workspace_root();
    if let Err(e) = nuo_test_support::dev::security_gates::check_gates(&root) {
        panic!("RFC-0007 §13 gate violation:\n{e}");
    }
}

/// Rewrites `crates/nuo-test-support/src/dev/security-census.txt` from the tree.
///
/// Ignored by default because it mutates the repository: run it deliberately, in
/// the same commit as the change that moves a number, so the diff of the census
/// file is a review of the security surface.
#[test]
#[ignore = "writes security-census.txt; run deliberately when a count legitimately moves"]
fn bless_security_census() {
    let root = nuo_test_support::dev::find_workspace_root();
    let path = nuo_test_support::dev::security_topology::bless_census(&root).expect("bless census");
    eprintln!("blessed {}", path.display());
}
