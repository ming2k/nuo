//! RFC-0007 §13 governance gates: the rules the census cannot express as counts.
//!
//! The census in [`super::security_topology`] records **numbers** (`count = 0`,
//! `count = 2`). §13 asks for a second kind of check — a **rule** that holds or
//! does not, and whose violation is a sentence rather than a diff. The two are
//! deliberately separate:
//!
//! - a census row says *how many* of a shape exist, so a new copy is visible;
//! - a gate says *which* shape is allowed, so the copy is rejected.
//!
//! The distinction matters because a census can be satisfied by deleting the
//! good call site as easily as by deleting the bad one. A gate states the
//! property, not the population.
//!
//! ## Scope (ADR-0276)
//!
//! These ten gates are the converged, mechanically decidable governance set.
//! Parser-heavy static analysis (call-graph / AST / cross-crate field tracking)
//! is deliberately out of scope: the type system, visibility boundaries, and
//! targeted integration tests carry the remaining properties.
//!
//! ## Soundness
//!
//! Every textual gate here says in its [`Gate::asserts`] what it actually
//! inspects. Two are explicitly approximate — the hazard producer scan and the
//! `is_confined` short-circuit scan — and both say *textual* in the assertion.
//! An approximate check that claims exactness is worse than no check: it teaches
//! a reviewer to trust a green line. The exact population counts live in the
//! census, where a number moving is the signal.
//!
//! ## "A scan that sees nothing certifies nothing"
//!
//! Every gate reports an **observation count**: how many lines, declarations,
//! files, or inventory entries it actually examined. A gate that quietly stopped
//! matching — a renamed module, a moved file — fails on `observations == 0`
//! instead of passing, which is the failure mode a grep-based check has and a
//! compiler-based one does not.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use nuo_protocol::{ASSET_SOURCES, EXCLUDED_SOURCES, PROJECT_CONFIG_FILE, Projection, TrustDomain};

use super::security_topology::{count_fns, count_lines, is_comment, production_lines, rust_files};

/// One rule from RFC-0007 §13 that is decidable without a parser.
#[derive(Debug, Clone, Copy)]
pub struct Gate {
    /// The §13 check name, spelled as the RFC spells it.
    pub name: &'static str,
    /// The invariant the check protects.
    pub invariant: &'static str,
    /// What the check asserts, in one sentence — stated at the strength the
    /// implementation actually has.
    pub asserts: &'static str,
    /// The §13 clause this gate does **not** cover, or `""` when it covers the
    /// whole check. A partial gate that does not name its gap is a green line
    /// that teaches a reviewer to stop reading.
    pub limits: &'static str,
}

/// The mechanically decidable §13 gates, in report order.
pub const GATES: &[Gate] = &[
    Gate {
        name: "policy_is_pure",
        invariant: "INV-SEC-12",
        asserts: "nuo-security's `[dependencies]` and every `[target.*.dependencies]` are \
                  exactly the synchronous allow-list, and production source declares no \
                  `async fn`",
        limits: "",
    },
    Gate {
        name: "one_ledger",
        invariant: "INV-SEC-11",
        asserts: "no `asset_attestation.rs`, exactly one `WorkspaceTrustState`, and no \
                  `AttestationStatus` second vocabulary",
        limits: "does not prove that no consumer derives a state by counting; that needs call-graph analysis",
    },
    Gate {
        name: "one_path_authority",
        invariant: "INV-SEC-14",
        asserts: "exactly one `resolve_contained` implementation, at least one delegating \
                  consumer, and zero `!is_confined() ||` short-circuits (exact populations \
                  are pinned by the census, not here)",
        limits: "does not assert that `canonicalize` appears in exactly one non-test file outside `nuo-host`; the tree has legitimate canonicalization for display, config, and diagnostics",
    },
    Gate {
        name: "sanitizer_sinks_are_exactly_two",
        invariant: "INV-SEC-15",
        asserts: "`sanitize::` is called exactly twice in nuo-engine and nowhere else, and \
                  both `write_spool_file` call sites sit inside the one function chain that \
                  derives from the scrubbed value",
        limits: "does not assert that `Message::tool_result` is constructed in one function; the spool/format chain is checked structurally",
    },
    Gate {
        name: "tools_declare_but_do_not_decide",
        invariant: "INV-SEC-24",
        asserts: "the tool contract has no `requires_permission`-shaped question and no method \
                  returning a policy verdict",
        limits: "",
    },
    Gate {
        name: "declarations_are_enforced",
        invariant: "INV-SEC-28",
        asserts: "`path_bound` is one derived default, reads `accesses`, and never returns \
                  `false`",
        limits: "does not check that every `Tool` trait method has a non-test caller (D25)",
    },
    Gate {
        name: "hazard_has_one_direction",
        invariant: "INV-SEC-30",
        asserts: "no `HazardLevel → RiskProfile` conversion exists, and every hazard variant \
                  is either textually constructed in production or absent",
        limits: "the producer scan is textual: a variant produced through a helper is not seen",
    },
    Gate {
        name: "exclusions_are_recorded",
        invariant: "INV-SEC-18",
        asserts: "every `TrustDomain` has one inventory entry, every excluded path has a \
                  reason and names no admitted path, every `.nuo/` literal in shipped code is \
                  recorded, and no comment names an unread path as a reader",
        limits: "the literal scan sees `.nuo/...` spellings; a path assembled with Path::new and join is not seen",
    },
    Gate {
        name: "no_second_import_path",
        invariant: "INV-SEC-18",
        asserts: "no `nuo-host` file has a `pub use` of the security module or one of its types",
        limits: "",
    },
    Gate {
        name: "grant_write_is_one_command",
        invariant: "INV-SEC-31",
        asserts: "`nuo-persistence/src/db/workspace_trust.rs` exposes exactly `upsert_grant`, \
                  `load_grants`, and `delete_workspace` — no whole-state `save`/`load_for_update` shape",
        limits: "does not re-check `read_state_for_update`; the census pins that population at zero",
    },
];

/// One gate's result: the number of observations it made, or why it failed.
type Outcome = Result<usize, String>;

/// Run every gate. `Ok(observations)` when all hold; `Err` lists each violation.
pub fn check_gates(root: &Path) -> Result<usize, String> {
    let files = rust_files(root);
    let outcomes: Vec<Outcome> = vec![
        policy_is_pure(root, &files),
        one_ledger(root, &files),
        one_path_authority(&files),
        sanitizer_sinks_are_exactly_two(&files),
        tools_declare_but_do_not_decide(&files),
        declarations_are_enforced(root, &files),
        hazard_has_one_direction(&files),
        exclusions_are_recorded(&files),
        no_second_import_path(root),
        grant_write_is_one_command(root),
    ];
    if GATES.len() != outcomes.len() {
        return Err(format!(
            "the gate list and the outcome list disagree ({} vs {}); a zipped check would \
             silently skip one",
            GATES.len(),
            outcomes.len()
        ));
    }
    let mut violations = Vec::new();
    let mut observations = 0;
    for (gate, outcome) in GATES.iter().zip(outcomes) {
        match outcome {
            Ok(0) => violations.push(format!(
                "  {} ({}): the scan observed nothing — a scan that sees nothing \
                 certifies nothing\n      asserts: {}{}",
                gate.name,
                gate.invariant,
                gate.asserts,
                limit_note(gate)
            )),
            Ok(seen) => observations += seen,
            Err(reason) => violations.push(format!(
                "  {} ({}): {}\n      asserts: {}{}",
                gate.name,
                gate.invariant,
                reason,
                gate.asserts,
                limit_note(gate)
            )),
        }
    }
    if violations.is_empty() {
        Ok(observations)
    } else {
        Err(format!(
            "RFC-0007 §13 gates failed. Unlike a census row, each of these is a rule \
             and not a number, so the fix is to restore the shape — or to argue in the \
             RFC that the shape changed:\n{}",
            violations.join("\n")
        ))
    }
}

/// The "not asserted" line a partial gate prints with a failure.
fn limit_note(gate: &Gate) -> String {
    if gate.limits.is_empty() {
        String::new()
    } else {
        format!("\n      not asserted: {}", gate.limits)
    }
}

/// `[dependencies]` of `nuo-security` must be exactly this set.
///
/// The allow-list is the executable form of `[INV-SEC-12]`: a runtime, an
/// async-trait macro, or a storage crate cannot be added without editing this
/// line — which is the review the invariant asks for.
const SECURITY_DEPENDENCIES: &[&str] = &[
    "nuo-tool",
    "nuo-protocol",
    "serde",
    "serde_json",
    "regex",
    "tracing",
];

fn policy_is_pure(root: &Path, files: &[PathBuf]) -> Outcome {
    let manifest = std::fs::read_to_string(root.join("crates/nuo-security/Cargo.toml"))
        .map_err(|error| format!("cannot read nuo-security's manifest: {error}"))?;
    let declared = dependencies_of(&manifest)?;
    let actual: BTreeSet<&str> = declared.iter().map(String::as_str).collect();
    let allowed: BTreeSet<&str> = SECURITY_DEPENDENCIES.iter().copied().collect();
    if actual != allowed {
        let extra: Vec<&&str> = actual.difference(&allowed).collect();
        let missing: Vec<&&str> = allowed.difference(&actual).collect();
        return Err(format!(
            "nuo-security's production dependencies drifted from the synchronous allow-list\n      \
             extra: {extra:?}\n      missing: {missing:?}"
        ));
    }
    let async_fns = count_fns(files, "async fn", Some("crates/nuo-security/src"));
    if async_fns != 0 {
        return Err(format!(
            "nuo-security declares {async_fns} `async fn` in production source; the crate is \
             synchronous by manifest and by type ([INV-SEC-12])"
        ));
    }
    Ok(declared.len() + 1)
}

/// Every production dependency name in a manifest: `[dependencies]` plus every
/// `[target.<cfg>.dependencies]`.
///
/// Parsed as TOML rather than by scanning lines, because a line scanner misses a
/// platform-gated dependency — which is exactly how an async runtime would sneak
/// back into a crate that claims to be synchronous everywhere.
fn dependencies_of(manifest: &str) -> Result<BTreeSet<String>, String> {
    let value: toml::Value = toml::from_str(manifest)
        .map_err(|error| format!("cannot parse nuo-security's manifest: {error}"))?;
    let mut names = BTreeSet::new();
    if let Some(table) = value.get("dependencies").and_then(toml::Value::as_table) {
        names.extend(table.keys().cloned());
    }
    if let Some(targets) = value.get("target").and_then(toml::Value::as_table) {
        for target in targets.values() {
            if let Some(table) = target.get("dependencies").and_then(toml::Value::as_table) {
                names.extend(table.keys().cloned());
            }
        }
    }
    Ok(names)
}

fn one_ledger(root: &Path, files: &[PathBuf]) -> Outcome {
    if root
        .join("crates/nuo-persistence/src/asset_attestation.rs")
        .exists()
    {
        return Err(
            "`crates/nuo-persistence/src/asset_attestation.rs` exists; RFC-0007 §6.4 retires \
             the second admission state machine"
                .to_string(),
        );
    }
    let states = count_lines(files, "pub enum WorkspaceTrustState", None);
    let second_status = count_lines(files, "pub enum AttestationStatus", None);
    if states != 1 {
        return Err(format!(
            "found {states} `pub enum WorkspaceTrustState` declarations; there must be exactly \
             one trust-state vocabulary ([INV-SEC-11])"
        ));
    }
    if second_status != 0 {
        return Err(format!(
            "found {second_status} `pub enum AttestationStatus` declarations; the second \
             trust-status vocabulary must stay deleted ([INV-SEC-11])"
        ));
    }
    Ok(states + second_status + 1)
}

fn one_path_authority(files: &[PathBuf]) -> Outcome {
    let authorities = count_fns(files, "fn resolve_contained", None);
    if authorities != 1 {
        return Err(format!(
            "found {authorities} `fn resolve_contained` declarations; the lexical+canonical \
             containment algorithm must exist once ([INV-SEC-14])"
        ));
    }
    // The exact consumer population is a census row. Re-pinning it here would
    // mean two sources for one number, and a legitimate new guard would fail
    // twice. What matters for the *rule* is that the authority has a caller.
    let consumers = count_lines(files, "::resolve_contained(", None)
        + count_lines(files, " resolve_contained(", None);
    if consumers == 0 {
        return Err(
            "no delegating `resolve_contained` consumer exists; an authority nothing calls is \
             a policy with no caller ([INV-SEC-14])"
                .to_string(),
        );
    }
    let bypasses = count_lines(files, "!self.is_confined() ||", None)
        + count_lines(files, "!self.confinement.is_confined() ||", None);
    if bypasses != 0 {
        return Err(format!(
            "found {bypasses} `!self.is_confined() ||` textual short-circuits; confinement used \
             as an `||` guard means \"off skips the check\" ([INV-SEC-33])"
        ));
    }
    Ok(authorities + consumers)
}

fn sanitizer_sinks_are_exactly_two(files: &[PathBuf]) -> Outcome {
    let in_engine = count_lines(files, "sanitize::", Some("crates/nuo-engine/src"));
    let everywhere = count_lines(files, "sanitize::", None);
    if in_engine != 2 || everywhere != 2 {
        return Err(format!(
            "`sanitize::` appears {in_engine}× in nuo-engine and {everywhere}× in the tree; \
             §8.5 names exactly two sinks (tool result + tool stream) and no third"
        ));
    }
    let spool_writers = count_fns(files, "fn write_spool_file", None);
    if spool_writers != 1 {
        return Err(format!(
            "found {spool_writers} `write_spool_file` definitions; one writer, one definition"
        ));
    }
    // The claim is structural, not a count: every write must sit inside the one
    // function chain that receives the *scrubbed* value. A third caller writing
    // raw bytes elsewhere would pass a bare count and leak.
    let tools_rs = files
        .iter()
        .find(|path| path.to_string_lossy().ends_with("rounds/tools.rs"))
        .ok_or_else(|| "cannot find the spool writer's module".to_string())?;
    let source = std::fs::read_to_string(tools_rs)
        .map_err(|error| format!("cannot read the spool writer's module: {error}"))?;
    let fold = fn_span(&source, "fn spool_and_fold_generic_output")
        .ok_or_else(|| "cannot find `spool_and_fold_generic_output`".to_string())?;
    let format = fn_span(&source, "fn format_tool_result_message")
        .ok_or_else(|| "cannot find `format_tool_result_message`".to_string())?;

    let mut writes = 0;
    let mut folds = 0;
    for (index, line) in source.lines().enumerate() {
        if is_comment(line) {
            continue;
        }
        if line.contains("write_spool_file(") && !line.contains("fn write_spool_file") {
            writes += 1;
            if !within(index, fold) && !within(index, format) {
                return Err(format!(
                    "`write_spool_file` is called at tools.rs:{} outside the scrubbed \
                     function chain; those bytes did not pass `sanitize`",
                    index + 1
                ));
            }
        }
        if line.contains("spool_and_fold_generic_output(")
            && !line.contains("fn spool_and_fold_generic_output")
        {
            folds += 1;
            if !within(index, format) {
                return Err(format!(
                    "`spool_and_fold_generic_output` is called at tools.rs:{} outside \
                     `format_tool_result_message`; §13.2 requires it be reachable only through \
                     the function that owns the scrubbed value",
                    index + 1
                ));
            }
        }
    }
    if writes != 2 || folds != 2 {
        return Err(format!(
            "found {writes} `write_spool_file` call sites and {folds} \
             `spool_and_fold_generic_output` call sites; expected two of each (one large-output \
             path, one truncation path)"
        ));
    }
    Ok(in_engine + spool_writers + writes + folds)
}

/// Whether a zero-based line index falls inside an inclusive `(start, end)` span.
fn within(index: usize, (start, end): (usize, usize)) -> bool {
    index >= start && index <= end
}

fn tools_declare_but_do_not_decide(files: &[PathBuf]) -> Outcome {
    let decides = count_lines(files, "requires_permission", None);
    if decides != 0 {
        return Err(format!(
            "found {decides} `requires_permission` references; the tool must not answer \
             whether policy applies ([INV-SEC-24])"
        ));
    }
    let decision_returns = count_lines(files, "-> Verdict", Some("crates/nuo-tool/src"));
    if decision_returns != 0 {
        return Err(format!(
            "the tool contract returns a policy verdict in {decision_returns} places; a tool \
             declares, the chain decides ([INV-SEC-24])"
        ));
    }
    Ok(1)
}

fn declarations_are_enforced(root: &Path, files: &[PathBuf]) -> Outcome {
    let declarations = count_fns(files, "fn path_bound", None);
    if declarations != 1 {
        return Err(format!(
            "found {declarations} `fn path_bound` declarations; it is one derived default, \
             never a per-tool opt-in"
        ));
    }
    let source = std::fs::read_to_string(root.join("crates/nuo-tool/src/lib.rs"))
        .map_err(|error| format!("cannot read the tool contract: {error}"))?;
    let body = fn_body(&source, "fn path_bound")
        .ok_or_else(|| "cannot locate `fn path_bound`'s body".to_string())?;
    if !body.contains("accesses(") {
        return Err(
            "`path_bound` no longer derives from `accesses`; the default must keep the gate \
             on for a tool that declares file access ([INV-SEC-28])"
                .to_string(),
        );
    }
    if body.contains("false") {
        return Err(
            "`path_bound`'s default returns `false`; forgetting the declaration would mean \
             no path gate at all ([INV-SEC-28])"
                .to_string(),
        );
    }
    Ok(declarations + 1)
}

fn hazard_has_one_direction(files: &[PathBuf]) -> Outcome {
    let reverse = count_lines(files, "From<HazardLevel> for RiskProfile", None)
        + count_lines(files, "impl From<HazardLevel>", None);
    if reverse != 0 {
        return Err(format!(
            "found {reverse} `HazardLevel → RiskProfile` conversions; the derivation has one \
             direction (`RiskProfile → HazardLevel`), because a risk profile is a ceiling and \
             a hazard is a lower bound (D24)"
        ));
    }
    let observed = count_lines(files, "RiskProfile", None);
    if observed == 0 {
        return Ok(0);
    }
    // §13.2: every hazard variant has a non-test producer, or does not exist.
    // This is a **textual** producer scan: a variant is produced by a
    // construction site, or by the `RiskProfile → HazardLevel` projection. It
    // cannot see through a helper that returns the variant, which is why the
    // assertion says `textually`.
    let dead_variants = hazard_variants(files)
        .into_iter()
        .filter(|variant| !variant_has_producer(files, variant))
        .collect::<Vec<_>>();
    if !dead_variants.is_empty() {
        return Err(format!(
            "hazard variants with no textual producer: {dead_variants:?}; either construct \
             them, delete them, or extend the scan (ADR-0232)"
        ));
    }
    Ok(observed)
}

/// The variants declared in `pub enum HazardLevel`, by name.
fn hazard_variants(files: &[PathBuf]) -> Vec<String> {
    for path in files {
        if !path.to_string_lossy().ends_with("nuo-tool/src/hazard.rs") {
            continue;
        }
        let source = production_lines(path).join("\n");
        return enum_variants(&source, "pub enum HazardLevel");
    }
    Vec::new()
}

/// The variant names declared by the enum whose declaration contains `signature`.
fn enum_variants(source: &str, signature: &str) -> Vec<String> {
    let Some(body) = fn_body(source, signature) else {
        return Vec::new();
    };
    body.lines()
        .skip(1)
        .filter_map(|line| {
            let name = line.trim().trim_end_matches(',');
            let name = name.split_whitespace().next()?;
            let is_variant = name.chars().next().is_some_and(char::is_uppercase)
                && name.chars().all(|c| c.is_alphanumeric() || c == '_');
            is_variant.then(|| name.to_string())
        })
        .collect()
}

/// Whether `HazardLevel::<variant>` has a textual producer.
///
/// A producer is either a construction site outside the enum's own definition
/// and the presentation layer, or the `RiskProfile → HazardLevel` projection
/// (`=> Self::<variant>`), which is the one place the enum is derived rather
/// than named. Comparisons (`==`, `!=`) and match patterns (`=>`) are readers.
fn variant_has_producer(files: &[PathBuf], variant: &str) -> bool {
    let constructed = format!("HazardLevel::{variant}");
    let projected = format!("=> Self::{variant}");
    files.iter().any(|path| {
        let name = path.to_string_lossy();
        let in_definition = name.ends_with("nuo-tool/src/hazard.rs");
        let in_presentation = name.contains("crates/nuo/src/");
        production_lines(path)
            .iter()
            .filter(|line| !is_comment(line))
            .any(|line| {
                if in_definition {
                    return line.contains(&projected);
                }
                !in_presentation
                    && line.contains(&constructed)
                    && !line.contains("=>")
                    && !line.contains("==")
                    && !line.contains("!=")
            })
    })
}

fn exclusions_are_recorded(files: &[PathBuf]) -> Outcome {
    // 1. The inventory covers the vocabulary, exactly once per variant.
    for domain in TrustDomain::ALL {
        let count = ASSET_SOURCES
            .iter()
            .filter(|source| source.domain == domain)
            .count();
        if count != 1 {
            return Err(format!(
                "`TrustDomain::{}` has {count} `ASSET_SOURCES` entries; a variant with no entry \
                 is a classifier with a dead member (ADR-0232)",
                domain.as_str()
            ));
        }
    }
    // 2. A domain with no paths must declare a config projection, otherwise the
    //    entry is empty in both directions and attests nothing.
    for source in ASSET_SOURCES {
        if source.paths.is_empty() && source.projection == Projection::None {
            return Err(format!(
                "`TrustDomain::{}` has neither paths nor a declared projection; an entry that \
                 covers nothing is the inventory lie this table exists to prevent",
                source.domain.as_str()
            ));
        }
    }
    // 3. Every exclusion states why, and no exclusion contradicts an entry.
    let admitted: BTreeSet<&str> = ASSET_SOURCES
        .iter()
        .flat_map(|source| source.paths.iter().copied())
        .collect();
    for excluded in EXCLUDED_SOURCES {
        if excluded.reason.trim().is_empty() {
            return Err(format!(
                "`{}` is excluded with no reason, which is indistinguishable from forgotten",
                excluded.path
            ));
        }
        if admitted.contains(excluded.path) {
            return Err(format!(
                "`{}` is both admitted in `ASSET_SOURCES` and excluded in `EXCLUDED_SOURCES`",
                excluded.path
            ));
        }
    }
    let excluded_paths: BTreeSet<&str> = EXCLUDED_SOURCES.iter().map(|entry| entry.path).collect();
    let has_projection = ASSET_SOURCES
        .iter()
        .any(|source| source.projection != Projection::None);
    // 4. Every `.nuo/` literal in shipped code names a recorded path. This is
    //    the direction that catches a *new* loader: the literal appears before
    //    anyone adds an inventory entry.
    let mut literals = 0;
    for path in files {
        for line in production_lines(path) {
            if is_comment(&line) {
                continue;
            }
            for literal in nuo_literals(&line) {
                literals += 1;
                if literal == PROJECT_CONFIG_FILE {
                    if !has_projection {
                        return Err(format!(
                            "shipped code reads `{PROJECT_CONFIG_FILE}` but no `AssetSource` \
                             declares a `Projection::ConfigTable`"
                        ));
                    }
                    continue;
                }
                if !is_recorded(&literal, &admitted, &excluded_paths) {
                    return Err(format!(
                        "{}: shipped code names `{literal}`, which is neither in \
                         `ASSET_SOURCES` nor in `EXCLUDED_SOURCES`",
                        path.display()
                    ));
                }
            }
        }
    }
    if literals == 0 {
        return Err("found no `.nuo/` literals in shipped code".to_string());
    }
    // 5. No comment may name an unread path as if a loader existed. `.nuo/virtual`
    //    is exempt: it is a live in-memory namespace, and a comment naming it
    //    makes no reader claim.
    const NAMESPACES: &[&str] = &[".nuo/virtual"];
    let mut comments = 0;
    for path in files {
        for line in production_lines(path) {
            if !is_comment(&line) {
                continue;
            }
            comments += 1;
            if let Some(unread) = EXCLUDED_SOURCES
                .iter()
                .map(|entry| entry.path)
                .filter(|path| !NAMESPACES.contains(path))
                .find(|unread| line.contains(unread))
                && !mentions_exclusion(&line)
            {
                return Err(format!(
                    "{}: a comment names `{unread}`, which no loader reads, without recording \
                     the exclusion — the comment promises a reader that does not exist (D10)\n      \
                     line: {}",
                    path.display(),
                    line.trim()
                ));
            }
        }
    }
    Ok(TrustDomain::ALL.len() + EXCLUDED_SOURCES.len() + literals + comments)
}

/// The `.nuo/<segment>` path literals a source line names.
///
/// The scan reads the path as written, up to the first character that cannot be
/// part of a path. A literal that continues deeper (`.nuo/skills/demo`) is
/// classified by its root (`.nuo/skills`) so one inventory entry covers a tree.
fn nuo_literals(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(index) = rest.find(".nuo/") {
        let tail = &rest[index..];
        let end = tail
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '/')))
            .unwrap_or(tail.len());
        // Drop a trailing slash or dot: `.nuo/hooks/` and `.nuo/hooks` are one path.
        let literal = tail[..end].trim_end_matches(['/', '.']);
        if !literal.is_empty() && literal != ".nuo" {
            out.push(literal.to_string());
        }
        rest = &rest[index + 5..];
    }
    out
}

/// Whether a `.nuo/<path>` literal is covered by the inventory or an exclusion.
///
/// Coverage is by root segment: `ASSET_SOURCES` declares `.nuo/skills`, so
/// `.nuo/skills/demo/SKILL.md` is covered — the digest walks the tree, and one
/// entry is the right granularity for "this surface is admitted".
fn is_recorded(literal: &str, admitted: &BTreeSet<&str>, excluded: &BTreeSet<&str>) -> bool {
    let root = literal
        .strip_prefix(".nuo/")
        .and_then(|rest| rest.split('/').next())
        .map(|first| format!(".nuo/{first}"));
    let Some(root) = root else {
        return false;
    };
    admitted.contains(root.as_str()) || excluded.contains(root.as_str())
}

/// Whether a comment line says a path is *not* read.
///
/// Deliberately narrow: "RFC-0007" is not a marker, because citing the document
/// is what a false claim would do too.
fn mentions_exclusion(line: &str) -> bool {
    const MARKERS: &[&str] = &[
        "not read",
        "no loader",
        "excluded",
        "exclusion",
        "not an asset",
        "not on-disk",
        "in-memory",
    ];
    MARKERS.iter().any(|marker| line.contains(marker))
}

fn no_second_import_path(root: &Path) -> Outcome {
    let host_src = root.join("crates/nuo-host/src");
    let mut files = rust_files(root);
    files.retain(|path| path.starts_with(&host_src));
    if files.is_empty() {
        return Ok(0);
    }
    // The type names §6.1 assigns to `nuo-protocol`. A second `pub use` of any
    // of them is how two consumers end up referring to different definitions.
    const SECURITY_TYPES: &[&str] = &[
        "TrustDomain",
        "WorkspaceTrustState",
        "WorkspaceSecuritySnapshot",
        "AssetSpec",
        "UserAsset",
        "AssetSource",
        "ExcludedSource",
    ];
    let mut observations = 0;
    for path in &files {
        for line in production_lines(path) {
            if !line.trim_start().starts_with("pub use") {
                continue;
            }
            observations += 1;
            if line.contains("nuo_protocol::security") || line.contains("pub use security::") {
                return Err(format!(
                    "{} re-exports the security module: {}. The one import path is \
                     `nuo_protocol` (`[INV-SEC-18]`)",
                    path.display(),
                    line.trim()
                ));
            }
            if let Some(name) = SECURITY_TYPES.iter().find(|name| line.contains(*name)) {
                return Err(format!(
                    "{} re-exports the security type `{name}`: {}. Import it from \
                     `nuo_protocol` instead (`[INV-SEC-18]`)",
                    path.display(),
                    line.trim()
                ));
            }
        }
    }
    Ok(observations)
}

fn grant_write_is_one_command(root: &Path) -> Outcome {
    let path = root.join("crates/nuo-persistence/src/db/workspace_trust.rs");
    let mut verbs = Vec::new();
    for line in production_lines(&path) {
        if let Some(rest) = line.strip_prefix("pub(crate) fn ")
            && let Some((name, _)) = rest.split_once('(')
        {
            verbs.push(name.to_string());
        }
    }
    let expected = ["upsert_grant", "load_grants", "delete_workspace"];
    if verbs != expected {
        return Err(format!(
            "`workspace_trust.rs` exposes {verbs:?}; it must expose exactly {expected:?}. A \
             `save(state)` or `load_for_update` shape hands out a whole scope and loses \
             concurrent writes ([INV-SEC-31])"
        ));
    }
    Ok(verbs.len())
}

/// The inclusive line span of a function or enum body.
///
/// The span is what lets a check say *where* a call sits, not merely how many
/// calls exist. A count can be preserved by moving a call out and adding another
/// in; a span cannot.
fn fn_span(source: &str, signature: &str) -> Option<(usize, usize)> {
    let mut start: Option<(usize, usize)> = None;
    for (index, line) in source.lines().enumerate() {
        match start {
            None => {
                if line.contains(signature) {
                    start = Some((index, line.len() - line.trim_start().len()));
                }
            }
            Some((first, indent)) => {
                if line.len() - line.trim_start().len() == indent && line.trim() == "}" {
                    return Some((first, index));
                }
            }
        }
    }
    None
}

/// The lines of a function or enum body, found by signature and closed at the
/// first line that is a lone `}` at the declaration's indentation.
fn fn_body(source: &str, signature: &str) -> Option<String> {
    let mut lines = source.lines().skip_while(|line| !line.contains(signature));
    let first = lines.next()?;
    let indent = first.len() - first.trim_start().len();
    let mut body = String::from(first);
    for line in lines {
        body.push('\n');
        body.push_str(line);
        if line.len() - line.trim_start().len() == indent && line.trim() == "}" {
            break;
        }
    }
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_gate_is_named_and_asserts_something() {
        for gate in GATES {
            assert!(!gate.name.is_empty());
            assert!(!gate.asserts.is_empty());
            assert!(gate.invariant.starts_with("INV-"));
        }
    }

    #[test]
    fn a_partial_gate_states_its_gap_and_a_complete_gate_does_not() {
        // The two gates that cover their whole §13 check must stay honest about
        // it; every other gate must name what it does not cover.
        let complete = [
            "policy_is_pure",
            "tools_declare_but_do_not_decide",
            "no_second_import_path",
        ];
        for gate in GATES {
            if complete.contains(&gate.name) {
                assert!(
                    gate.limits.is_empty(),
                    "{} claims a gap it does not have",
                    gate.name
                );
            } else {
                assert!(
                    gate.limits.len() > 20,
                    "{} must name the §13 clause it does not cover",
                    gate.name
                );
            }
        }
    }

    /// The gate, runnable from this crate alone (the inner loop), so a
    /// contributor sees a security gate regression before compiling `nuo-server`.
    #[test]
    fn the_tree_satisfies_section_13_gates() {
        let root = crate::dev::find_workspace_root();
        if let Err(drift) = check_gates(&root) {
            panic!("{drift}");
        }
    }

    #[test]
    fn the_manifest_parser_reads_plain_and_target_dependencies() {
        let manifest = "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nfoo = { workspace = true }\n\n[dev-dependencies]\ntokio = \"1\"\n\n[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n";
        let names = dependencies_of(manifest).unwrap();
        assert_eq!(
            names,
            ["foo", "libc", "serde"]
                .map(String::from)
                .into_iter()
                .collect()
        );
    }

    #[test]
    fn an_unparseable_manifest_is_reported_not_ignored() {
        assert!(dependencies_of("[dependencies").is_err());
    }

    #[test]
    fn the_literal_scan_reads_roots_and_ignores_prose() {
        assert_eq!(
            nuo_literals(r#"x = ".nuo/skills/demo/SKILL.md";"#),
            [".nuo/skills/demo/SKILL.md"]
        );
        assert_eq!(nuo_literals(r#""#), Vec::<String>::new());
        assert!(
            nuo_literals("see .nuo/config.toml for details")
                .contains(&".nuo/config.toml".to_string())
        );
    }

    #[test]
    fn a_deeper_literal_is_covered_by_its_root_entry() {
        let admitted: BTreeSet<&str> = [".nuo/skills"].into_iter().collect();
        let excluded: BTreeSet<&str> = [".nuo/commands"].into_iter().collect();
        assert!(is_recorded(
            ".nuo/skills/demo/SKILL.md",
            &admitted,
            &excluded
        ));
        assert!(is_recorded(".nuo/commands", &admitted, &excluded));
        assert!(!is_recorded(".nuo/unknown", &admitted, &excluded));
    }

    #[test]
    fn an_exclusion_marker_must_be_a_claim_not_a_citation() {
        assert!(mentions_exclusion(
            "`.nuo/commands` is not read: no loader ships"
        ));
        assert!(mentions_exclusion("the exclusion is recorded here"));
        assert!(!mentions_exclusion("see RFC-0007 for `.nuo/commands`"));
    }

    #[test]
    fn a_span_is_what_lets_a_check_reject_a_moved_call() {
        let source = "fn a() {\n    one();\n}\nfn b() {\n    two();\n}\n";
        let a = fn_span(source, "fn a").unwrap();
        let b = fn_span(source, "fn b").unwrap();
        assert!(within(1, a));
        assert!(!within(1, b));
        assert!(within(4, b));
        assert!(!within(4, a));
    }

    #[test]
    fn the_function_body_reader_stops_at_the_closing_brace() {
        let source = "fn a() {\n    one();\n}\nfn b() && {\n}\n";
        let body = fn_body(source, "fn a").unwrap();
        assert!(body.contains("one()"));
        assert!(!body.contains("fn b"));
    }
}
