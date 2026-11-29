//! Security topology census: a policy that is declared but not wired is a defect.
//!
//! Rule source: [RFC-0007](../../../docs/rfc/0007-admission-and-enforcement-one-security-model.md),
//! ratified by ADR-0274.
//!
//! ## Why this is a census and not a comment
//!
//! Every rule below is already true of *some* file in the tree and false of the
//! whole. `SecretScrubMiddleware` implements the redaction policy and is called
//! by nothing. `AgentEnvelope::enforce` implements zero-trust admission and is
//! called by tests only. `Tool::path_bound` defaults to `false` while its doc
//! comment promises an architecture test that does not exist. A reviewer cannot
//! catch any of these by reading a diff — the code is present, idiomatic, and
//! green — so they are caught by counting.
//!
//! ## The counted facts
//!
//! The committed `security-census.txt` is the record; [`compute_census`] derives
//! the numbers from the tree and [`check_census`] fails when the two differ, in
//! either direction. There is deliberately **one** list: an earlier version kept
//! a hand-written `SECURITY_CENSUS` constant beside the computed rows, and the
//! two drifted (a stale `1` where the tree had `2`) because nothing compared
//! them. That is deliberately stricter than "at least one":
//!
//! - a rule that silently stops being satisfied (a call site deleted) fails;
//! - a rule that silently gains a second implementation (a drifted duplicate)
//!   fails;
//! - and a *remediation* fails until the census is re-blessed in the same
//!   commit, which is exactly the moment a human should look at the number.
//!
//! Re-bless with the ignored test:
//!
//! ```text
//! cargo nextest run -p nuo-tests --profile integration \
//!   -E 'test(governance::architecture_firewall::bless_security_census)' --run-ignored
//! ```
//!
//! ## Two shapes of row
//!
//! - **Enforced** (`expected = Some(today)`): this count is already correct and
//!   a change to it *is* the regression.
//! - **Recorded debt** (`expected = None`): this count is outstanding work.
//!   Pinning today's number would assert that a defect is the intended state,
//!   so the row records without enforcing and its `target` carries the number
//!   RFC-0007 requires. The moment a remediation lands the row's count moves,
//!   which the next bless shows as a one-line diff — and when it reaches its
//!   `target`, the row graduates from `debt(...)` to `enforced_at(...)`.
//!
//! `count` and `target` are both printed, so the distance to done is always on
//! the page. A census that only recorded "where we are" would be a changelog.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

/// One counted fact about the shipped security surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CensusRow {
    /// The documented rule this count enforces (RFC-0007 §4).
    pub invariant: &'static str,
    /// What is being counted, in one phrase.
    pub fact: &'static str,
    /// The count in the tree at the time of the last bless.
    pub count: usize,
    /// The count the rule requires. `None` means "record it, do not enforce".
    ///
    /// An enforced row's `expected` equals its `count`: it pins a number that is
    /// already correct. A recorded row leaves this `None` because pinning the
    /// debt would assert the defect is the intended state.
    pub expected: Option<usize>,
    /// The count RFC-0007 requires, and the phase that gets there. `None` for
    /// a row that is already at its target.
    pub target: Option<usize>,
}

impl CensusRow {
    /// A row already at its target. `expected == count == target`, so any move
    /// in either direction is the regression.
    const fn at_target(invariant: &'static str, fact: &'static str, count: usize) -> Self {
        Self {
            invariant,
            fact,
            count,
            expected: Some(count),
            target: Some(count),
        }
    }

    /// A row measuring outstanding debt. Recorded, never enforced against
    /// today's number; `target` is the number RFC-0007 requires, and the row
    /// graduates to [`Self::at_target`] the moment the tree reaches it.
    ///
    /// **Unused today, and that is the point.** Every row is at target, so the
    /// census records zero debt. The constructor stays because it is the only
    /// honest way to record the *next* defect: the alternative is to pin a
    /// known-wrong number with `at_target`, which would assert the defect is the
    /// intended state. The unit test below exercises it, so it cannot rot into
    /// something that no longer compiles.
    #[cfg_attr(not(test), allow(dead_code))]
    const fn debt(
        invariant: &'static str,
        fact: &'static str,
        count: usize,
        target: usize,
    ) -> Self {
        Self {
            invariant,
            fact,
            count,
            expected: None,
            target: Some(target),
        }
    }

    /// Whether this row's own numbers agree with each other.
    ///
    /// Not the gate — [`check_census`] is — but a cheap structural assertion:
    /// an enforced row must be at its target, and a debt row must not be.
    fn coherent(&self) -> bool {
        match self.expected {
            Some(expected) => expected == self.count && self.target == Some(self.count),
            None => self.target.is_some_and(|target| target != self.count),
        }
    }
}

/// Every `.rs` file under the workspace's `crates/` tier, excluding build
/// output.
///
/// `nuo-test-support` is excluded on purpose: this module lives there, and a
/// census that counted its own needles would certify itself.
pub(crate) fn rust_files(root: &Path) -> Vec<PathBuf> {
    WalkDir::new(root.join("crates"))
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != "target" && name != ".git" && name != "nuo-test-support"
        })
        .flatten()
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .collect()
}

/// Whether `path` is a test module by the repository's conventions.
pub(crate) fn is_test_module(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.contains("/tests/")
        || path.file_name().is_some_and(|name| {
            let name = name.to_string_lossy();
            name == "tests.rs" || name.ends_with("_tests.rs")
        })
}

/// The file's production half: everything before the first `#[cfg(test)]`.
///
/// A production claim must be judged on production source. A count that
/// included a test module would certify the tests, not the build — the exact
/// inversion this census exists to catch.
pub(crate) fn production_lines(path: &Path) -> Vec<String> {
    if is_test_module(path) {
        return Vec::new();
    }
    let Ok(source) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    source
        .split("#[cfg(test)]")
        .next()
        .unwrap_or("")
        .lines()
        .map(str::to_owned)
        .collect()
}

pub(crate) fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with("//")
}

/// Count non-comment production lines matching `needle`.
pub(crate) fn count_lines(files: &[PathBuf], needle: &str, within: Option<&str>) -> usize {
    files
        .iter()
        .filter(|path| within.is_none_or(|w| path.to_string_lossy().contains(w)))
        .flat_map(|path| production_lines(path))
        .filter(|line| !is_comment(line) && line.contains(needle))
        .count()
}

/// Count every production line containing `needle`, doc comments included.
///
/// The one row that needs this is `[INV-SEC-34]`: "an inline comment claims a
/// test that does not exist" is a claim *made in a doc comment*, so the scan
/// that enforces it must read the medium the claim uses. Every other row counts
/// code, where a comment is not a behaviour.
fn count_claims(files: &[PathBuf], needle: &str) -> usize {
    files
        .iter()
        .flat_map(|path| production_lines(path))
        .filter(|line| line.contains(needle))
        .count()
}

/// Count `fn` declarations whose line contains `signature`.
pub(crate) fn count_fns(files: &[PathBuf], signature: &str, within: Option<&str>) -> usize {
    files
        .iter()
        .filter(|path| within.is_none_or(|w| path.to_string_lossy().contains(w)))
        .flat_map(|path| production_lines(path))
        .filter(|line| {
            let trimmed = line.trim_start();
            !is_comment(trimmed) && trimmed.contains("fn ") && trimmed.contains(signature)
        })
        .count()
}

/// Derive the census from the tree.
///
/// This is the only list. The committed file is compared against it row by row
/// by [`check_census`], so a row added here without a re-bless is a row-count
/// mismatch rather than a silent skip.
#[must_use]
pub fn compute_census(root: &Path) -> Vec<CensusRow> {
    let files = rust_files(root);
    let middleware_impls = count_lines(&files, "impl ToolMiddleware for", None);
    let async_in_guardrails = count_fns(&files, "async fn", Some("crates/nuo-security/src"));
    // `[INV-SEC-14]`: the one authority that *admits* a caller-supplied string
    // into a filesystem path. `admit_model_path` is the engine gate ADR-0196
    // describes; `resolve_path`/`confined` are the guards the gate replaced and
    // that RFC-0007 §6.4 retires, so they are counted separately as debt below.
    // The authority is the algorithm, not any one caller: `resolve_contained`
    // owns both passes, and every guard that used to re-derive containment now
    // delegates to it. `resolve_contained(` consumers is the number that must
    // stay at one-per-guard and never grow into a second *implementation*.
    let admitting_authorities = count_fns(&files, "fn resolve_contained", None);
    let authority_consumers = count_lines(&files, "::resolve_contained(", None)
        + count_lines(&files, " resolve_contained(", None);
    // `[INV-SEC-35]`: a guard that re-derives the containment *policy* instead of
    // calling the authority. The policy is `admits_temp_path`/`admits_skills_path`
    // — the implicit-root decision — and it must live in exactly one file.
    let policy_rederivations = count_lines(&files, "admits_temp_path(", None).saturating_sub(
        count_lines(&files, "admits_temp_path(", Some("nuo-protocol/src")),
    ) + count_lines(&files, "admits_skills_path(", None).saturating_sub(
        count_lines(&files, "admits_skills_path(", Some("nuo-protocol/src")),
    );
    // `[INV-SEC-10]`: the enforcement path names the config file only in prose
    // now. A path literal is the write; a doc sentence is not, and the scan reads
    // code lines.
    let config_writes = count_lines(&files, "nuo/config.toml\"", Some("crates/nuo-engine/src"))
        + count_lines(
            &files,
            "persist_cross_workspace_root",
            Some("crates/nuo-engine/src"),
        );
    let read_modify_write = count_lines(
        &files,
        "read_state_for_update",
        Some("crates/nuo-persistence/src/workspace_security.rs"),
    );
    // `[INV-SEC-11]`: the second trust-status vocabulary. `WorkspaceTrustState`
    // stays — it is the presentation projection the review surface paints — and
    // `AttestationStatus`, which nothing produces, is the row that must reach 0.
    let status_enums = count_lines(&files, "pub enum AttestationStatus", None);
    // `[INV-SEC-31]`'s positive half: the verbs that replaced the whole-state
    // write. Two of them (`upsert`, `delete`) are mutations; reads are a third
    // and are counted separately so "one statement per mutation" stays visible.
    let single_statement_verbs = count_fns(
        &files,
        "fn upsert_grant",
        Some("crates/nuo-persistence/src/db/workspace_trust.rs"),
    ) + count_fns(
        &files,
        "fn delete_workspace",
        Some("crates/nuo-persistence/src/db/workspace_trust.rs"),
    );
    // `[INV-SEC-33]`: the defect's *shape* — confinement used as a `||`
    // short-circuit inside a containment expression, which is "off means skip
    // the check". After the fix the flag is only ever a parameter that widens
    // the root set inside `resolve_contained`, so this exact shape is gone.
    // Counting the shape rather than the fix's call site is what makes the row
    // able to catch a regression: reintroduce the short-circuit anywhere and the
    // number moves off zero.
    let unconfined_bypasses = count_lines(&files, "!self.is_confined() ||", None)
        + count_lines(&files, "!self.confinement.is_confined() ||", None);
    // `[INV-SEC-34]`: an inline comment that claims an architecture test exists
    // for a rule the census cannot find. The census is the executable list of
    // those tests, so a claim with no row is the defect ADR-0274 names.
    let unbacked_claims = count_claims(&files, "the architecture tests assert");
    vec![
        CensusRow::at_target(
            "INV-SEC-29",
            "`Tool::scopes()` call sites (zero readers, zero writes)",
            count_lines(&files, ".scopes()", None),
        ),
        CensusRow::at_target(
            "INV-SEC-33",
            "`!self.is_confined() ||` bypasses before any canonical pass (Phase 3)",
            unconfined_bypasses,
        ),
        CensusRow::at_target(
            "INV-SEC-34",
            "`the architecture tests assert` doc claims with no test behind them",
            unbacked_claims,
        ),
        CensusRow::at_target(
            "INV-SEC-15",
            "`ToolMiddleware` impls or declarations (the trait is deleted)",
            middleware_impls,
        ),
        CensusRow::at_target(
            "INV-SEC-15",
            "`sanitize::` call sites in nuo-engine (two sinks, both wired)",
            count_lines(&files, "sanitize::", Some("crates/nuo-engine/src")),
        ),
        CensusRow::at_target(
            "INV-SEC-19",
            "`.enforce(` call sites outside tests (the router's one crossing site)",
            count_lines(&files, ".enforce(", None),
        ),
        CensusRow::at_target(
            "INV-SEC-30",
            "`.hazard` readers in the presentation crates",
            count_lines(&files, ".hazard", Some("crates/nuo/src"))
                + count_lines(&files, ".hazard", Some("crates/nuo-view/src")),
        ),
        CensusRow::at_target(
            "INV-SEC-28",
            "`fn path_bound` declarations (derived from `accesses`)",
            count_fns(&files, "fn path_bound", None),
        ),
        CensusRow::at_target(
            "INV-SEC-28",
            "`declares_path ||` engine gate that unions declared access with the override",
            count_lines(&files, "declares_path ||", Some("crates/nuo-engine/src")),
        ),
        CensusRow::at_target(
            "INV-SEC-14",
            "`fn resolve_contained` — the one path authority",
            admitting_authorities,
        ),
        CensusRow::at_target(
            "INV-SEC-14",
            "`resolve_contained(` consumers outside the authority (all guards delegate)",
            authority_consumers,
        ),
        CensusRow::at_target(
            "INV-SEC-35",
            "`admits_temp_path(` + `admits_skills_path(` containment policy outside the authority",
            policy_rederivations,
        ),
        CensusRow::at_target(
            "INV-SEC-24",
            "`requires_permission` call sites (the tool no longer decides)",
            count_lines(&files, "requires_permission", None),
        ),
        CensusRow::at_target(
            "INV-SEC-24",
            "`declared_safe` gate in `evaluate_permission`",
            count_lines(&files, "declared_safe", None),
        ),
        CensusRow::at_target(
            "INV-SEC-29",
            "`ProcessKillSpec` declarations or consumers",
            count_lines(&files, "ProcessKillSpec", None),
        ),
        CensusRow::at_target(
            "INV-SEC-10",
            "`.nuo/config.toml` write sites under nuo-engine (the handler writes none)",
            config_writes,
        ),
        CensusRow::at_target(
            "INV-SEC-10",
            "`add_project_additional_root` — the config writer the handler drove",
            count_lines(&files, "add_project_additional_root", None),
        ),
        CensusRow::at_target(
            "INV-SEC-31",
            "`read_state_for_update` read-modify-write sites",
            read_modify_write,
        ),
        CensusRow::at_target(
            "INV-SEC-11",
            "`workspace_trust_grants` single-statement write verbs",
            single_statement_verbs,
        ),
        CensusRow::at_target(
            "INV-SEC-11",
            "`enum AttestationStatus` — the second trust-status enum",
            status_enums,
        ),
        CensusRow::at_target(
            "INV-SEC-11",
            "`enum WorkspaceTrustState` — the one trust-state vocabulary",
            count_lines(&files, "pub enum WorkspaceTrustState", None),
        ),
        CensusRow::at_target(
            "INV-SEC-12",
            "`async fn` declarations in nuo-security (the crate is synchronous)",
            async_in_guardrails,
        ),
    ]
}

/// Render a census as the committed text form.
///
/// One row per line, `invariant | fact | count | expected`. Text rather than
/// JSON so a bless is a reviewable diff of numbers, which is the entire point.
#[must_use]
pub fn render(rows: &[CensusRow]) -> String {
    let mut out = String::new();
    out.push_str("# Security topology census (RFC-0007, ADR-0274).\n");
    out.push_str("# Regenerate with the ignored bless test; a change here is a review.\n");
    out.push_str("# invariant | key | fact | count | expected | target\n");
    out.push_str("# key:      the stable symbol this row counts; never prose\n");
    out.push_str("# expected: a number = enforced at that value; - = recorded debt\n");
    out.push_str("# target:   the count RFC-0007 requires; - = already there\n");
    for row in rows {
        let expected = row
            .expected
            .map_or_else(|| "-".to_owned(), |value| value.to_string());
        let target = row
            .target
            .map_or_else(|| "-".to_owned(), |value| value.to_string());
        let key = symbol_of(row.fact).unwrap_or("MISSING-KEY");
        let _ = writeln!(
            out,
            "{} | {} | {} | {} | {} | {}",
            row.invariant, key, row.fact, row.count, expected, target
        );
    }
    out
}

/// Parse the committed text form back into rows.
#[must_use]
pub fn parse(text: &str) -> Vec<CensusRow> {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| {
            let parts: Vec<&str> = line.split(" | ").collect();
            if parts.len() != 6 {
                return None;
            }
            Some(CensusRow {
                invariant: intern(parts[0]),
                fact: intern(parts[2]),
                count: parts[3].parse().ok()?,
                expected: match parts[4] {
                    "-" => None,
                    value => Some(value.parse().ok()?),
                },
                target: match parts[5] {
                    "-" => None,
                    value => Some(value.parse().ok()?),
                },
            })
        })
        .collect()
}

/// Intern a `&'static str` read from the committed file.
///
/// The census is a fixed, tiny set of strings read once per test run, so the
/// leak is bounded and intentional: it lets the parsed rows share the
/// `CensusRow` type instead of growing a second near-identical struct purely to
/// hold borrowed text.
fn intern(value: &str) -> &'static str {
    Box::leak(value.to_owned().into_boxed_str())
}

/// The stable symbol a row is reduced to before crossing a process boundary.
///
/// The `fact` column is prose and prose gets edited; the key must not. A row's
/// fact opens with a backticked token (`ToolMiddleware`, `AgentEnvelope::enforce`,
/// `!self.is_confined() ||`, …) and that token is the key. A row without one is
/// a shape error, reported by [`key`] returning `None`.
fn symbol_of(fact: &str) -> Option<&str> {
    let rest = fact.strip_prefix('`')?;
    let end = rest.find('`')?;
    Some(&rest[..end])
}

/// The committed census file.
#[must_use]
pub fn census_path(root: &Path) -> PathBuf {
    root.join("crates/nuo-test-support/src/dev/security-census.txt")
}

/// Read the committed census, if it exists.
#[must_use]
pub fn recorded_census(root: &Path) -> Option<Vec<CensusRow>> {
    std::fs::read_to_string(census_path(root))
        .ok()
        .map(|text| parse(&text))
}

/// Rewrite the committed census from the tree.
pub fn bless_census(root: &Path) -> Result<PathBuf, String> {
    let path = census_path(root);
    let rendered = render(&compute_census(root));
    std::fs::write(&path, rendered)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(path)
}

/// Fail when the tree and the committed census disagree.
///
/// Reports every difference in both directions, with the invariant that owns
/// it — a bare number is not actionable, and "3 != 2" does not say why a human
/// should care.
pub fn check_census(root: &Path) -> Result<(), String> {
    let Some(recorded) = recorded_census(root) else {
        return Err(format!(
            "missing {}; the security surface has no committed census (RFC-0007, ADR-0274)",
            census_path(root).display()
        ));
    };
    if recorded.len() < 8 {
        return Err(format!(
            "the census parsed only {} rows; a scan that sees nothing certifies nothing",
            recorded.len()
        ));
    }
    // A row that is not internally coherent is a census bug, not a tree drift:
    // an at-target row whose numbers disagree, or a debt row that has silently
    // arrived at its target and must graduate. Catching it here means the
    // census cannot describe a state it cannot also explain.
    let computed = compute_census(root);
    let mut violations = Vec::new();
    for row in computed.iter().filter(|row| !row.coherent()) {
        violations.push(format!(
            "  {} — {}: incoherent row (count {}, expected {}, target {})\n      \
             an at-target row must be at its target; a debt row must not be",
            row.invariant,
            row.fact,
            row.count,
            row.expected
                .map_or_else(|| "-".to_owned(), |v| v.to_string()),
            row.target.map_or_else(|| "-".to_owned(), |v| v.to_string()),
        ));
    }
    for (was, now) in recorded.iter().zip(computed.iter()) {
        if was.invariant != now.invariant || was.fact != now.fact {
            violations.push(format!(
                "  row identity changed at the same position:\n      committed: {} — {}\n      tree:      {} — {}\n      (a re-ordered census is a re-blessed one; never land this by hand)",
                was.invariant, was.fact, now.invariant, now.fact
            ));
            continue;
        }
        if was.count != now.count || was.expected != now.expected || was.target != now.target {
            let show =
                |value: Option<usize>| value.map_or_else(|| "-".to_owned(), |v| v.to_string());
            violations.push(format!(
                "  {} — {}\n      committed: count {}, expected {}, target {}\n      tree:      count {}, expected {}, target {}",
                was.invariant,
                was.fact,
                was.count,
                show(was.expected),
                show(was.target),
                now.count,
                show(now.expected),
                show(now.target),
            ));
        }
    }
    if recorded.len() != computed.len() {
        violations.push(format!(
            "  row count changed: committed {} rows, tree {} rows",
            recorded.len(),
            computed.len()
        ));
    }
    if violations.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the security surface drifted from its committed census. Each row below is a claim \
         from RFC-0007 §1.2 whose count moved. If the move is the fix, re-bless with the \
         ignored `bless_security_census` test in the same commit; if it is not, one of these \
         rules just stopped being true:\n{}",
        violations.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_renders_and_parses_back_identically() {
        let rows = compute_census(&crate::dev::find_workspace_root());
        assert!(
            rows.len() >= 8,
            "a census that sees nothing certifies nothing"
        );
        let verbatim = render(&rows);
        let parsed = parse(&verbatim);
        assert_eq!(parsed.len(), rows.len());
        for (was, now) in rows.iter().zip(parsed.iter()) {
            assert_eq!(was.invariant, now.invariant);
            assert_eq!(was.fact, now.fact);
            assert_eq!(was.count, now.count);
            assert_eq!(was.expected, now.expected);
        }
    }

    #[test]
    fn every_computed_row_is_structurally_coherent() {
        for row in compute_census(&crate::dev::find_workspace_root()) {
            assert!(
                row.coherent(),
                "{} — {}: an at-target row must have count == expected == target; \
                 a debt row must carry a target it has not reached",
                row.invariant,
                row.fact
            );
        }
    }

    #[test]
    fn an_at_target_row_fails_on_any_difference_in_either_direction() {
        let row = CensusRow::at_target("INV-X", "a fact", 2);
        assert!(row.coherent());
        let more = CensusRow { count: 3, ..row };
        let fewer = CensusRow { count: 1, ..row };
        assert!(!more.coherent(), "a new implementation must be visible");
        assert!(!fewer.coherent(), "a deleted call site must be visible");
    }

    #[test]
    fn a_debt_row_reports_its_distance_and_is_never_zero_distance() {
        let row = CensusRow::debt("INV-X", "a fact", 5, 1);
        assert!(row.coherent());
        assert_eq!(row.target, Some(1), "the distance to done is on the page");
        let arrived = CensusRow::debt("INV-X", "a fact", 1, 1);
        assert!(
            !arrived.coherent(),
            "a debt row that reached its target must graduate to `at_target`"
        );
    }

    #[test]
    fn parse_ignores_comments_and_blank_lines() {
        let parsed = parse("# a header\n\nINV-X | sym | a fact | 1 | - | 0\n");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].count, 1);
        assert_eq!(parsed[0].expected, None);
        assert_eq!(parsed[0].target, Some(0));
    }

    #[test]
    fn every_row_carries_a_stable_symbol_key() {
        for row in &compute_census(&crate::dev::find_workspace_root()) {
            assert!(
                symbol_of(row.fact).is_some(),
                "{} — {}: a row's fact must open with a backticked symbol; \
                 the key is what survives a reworded fact",
                row.invariant,
                row.fact
            );
        }
    }

    #[test]
    fn the_key_is_the_leading_backticked_token_not_the_prose() {
        assert_eq!(
            symbol_of("`ToolMiddleware` impls a caller invokes"),
            Some("ToolMiddleware")
        );
        assert_eq!(
            symbol_of("`!self.is_confined() ||` short-circuit"),
            Some("!self.is_confined() ||")
        );
        assert_eq!(symbol_of("no key here"), None);
    }

    /// The gate, runnable from this crate alone.
    ///
    /// The integration-tier test of the same name is the one a contributor
    /// sees; this one exists so `cargo nextest run -p nuo-test-support` catches
    /// the same drift in the inner loop, without compiling `nuo-server` — a
    /// crate that is legitimately mid-edit most of the time.
    #[test]
    fn the_committed_census_matches_the_tree() {
        let root = crate::dev::find_workspace_root();
        if let Err(drift) = check_census(&root) {
            panic!("{drift}");
        }
    }

    #[test]
    fn production_lines_never_include_a_test_module() {
        let path = PathBuf::from("crates/x/src/foo.rs");
        assert!(is_test_module(&PathBuf::from("crates/x/src/foo/tests.rs")));
        assert!(is_test_module(&PathBuf::from("crates/x/src/tests/foo.rs")));
        assert!(!is_test_module(&path));
    }
}
