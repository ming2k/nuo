//! The middle dot is an anti-pattern (ADR-0271, `docs/reference/tui/visual-language.md` §3).
//!
//! `·` (U+00B7) asserts a relationship without naming it: two fields joined by
//! it force the reader to guess whether they are same-rank peers, a cause, a
//! hierarchy, or a secondary measure. Every one of those relationships already
//! has an exact join form — `JOIN_ENUMERATE_COLS` whitespace, `JOIN_CAUSE`,
//! `JOIN_BREADCRUMB`, or parentheses — so a `·` in shipped typography is always
//! a declaration the author did not make.
//!
//! The gate is a source scan rather than a rendering test because the failure
//! mode is *text that reaches a terminal by some path no snapshot covers*: a
//! modal title built inline, a status string assembled in a projection, a
//! provider-supplied metric label, a doc example a future change copies from.
//!
//! Scope, and why it stops where it does:
//!
//! - `crates/**/*.rs` — including tests, snapshots fixtures, and examples: a
//!   fixture carrying the glyph teaches the next author that it is fine.
//! - `docs/reference/**/*.md` — the contracts and references a change is written
//!   against.
//! - `README.md` / `README-zh.md` — the first thing a newcomer reads.
//!
//! Deliberately *outside* scope: `docs/adr/**` and `CHANGELOG.md`. Those are a
//! historical record and negative knowledge — an ADR may quote the rejected form
//! to explain why it is rejected, and a changelog entry may quote what an older
//! build printed. Rewriting them would destroy the evidence the rule rests on.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

const BANNED: char = '\u{00B7}';

fn workspace_root() -> PathBuf {
    nuo_test_support::dev::find_workspace_root()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn files_under(dir: &Path, ext: &str) -> Vec<PathBuf> {
    WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .collect()
}

/// Every `path:line: snippet` in `files` that contains the banned glyph.
fn offenders(files: impl IntoIterator<Item = PathBuf>) -> Vec<String> {
    let mut out = Vec::new();
    for file in files {
        for (index, line) in read(&file).lines().enumerate() {
            if line.contains(BANNED) {
                out.push(format!("{}:{}: {}", file.display(), index + 1, line.trim()));
            }
        }
    }
    out
}

#[test]
fn no_shipped_rust_typography_carries_a_middle_dot() {
    let root = workspace_root();
    let found = offenders(files_under(&root.join("crates"), "rs"));
    assert!(
        found.is_empty(),
        "a middle dot is a separator that names no relationship \
         (docs/reference/tui/visual-language.md §3). Use JOIN_ENUMERATE_COLS \
         whitespace for peers, JOIN_CAUSE for a cause, parentheses for a \
         secondary measure:\n{}",
        found.join("\n")
    );
}

#[test]
fn no_reference_doc_or_readme_carries_a_middle_dot() {
    let root = workspace_root();
    let mut files = files_under(&root.join("docs/reference"), "md");
    for name in ["README.md", "README-zh.md"] {
        let path = root.join(name);
        if path.is_file() {
            files.push(path);
        }
    }
    let found = offenders(files);
    assert!(
        found.is_empty(),
        "reference docs and READMEs are copied into chrome and into the \
         negative-knowledge set; a middle dot there propagates \
         (docs/reference/tui/visual-language.md §3):\n{}",
        found.join("\n")
    );
}

/// The rule must be stated where an author will look for it, and it must name
/// its own replacements — a ban with no alternative is how punctuation moves
/// from `·` to `|`.
#[test]
fn the_visual_language_reference_states_the_ban_and_its_replacements() {
    let path = workspace_root().join("docs/reference/tui/visual-language.md");
    let doc = read(&path);
    assert!(doc.contains("middle dot"), "{}", path.display());
    for form in ["JOIN_ENUMERATE_COLS", "JOIN_CAUSE", "parentheses"] {
        assert!(
            doc.contains(form),
            "the ban must name `{form}` as a replacement form"
        );
    }
}
