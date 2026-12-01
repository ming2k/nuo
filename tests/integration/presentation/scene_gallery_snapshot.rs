//! Visual-regression gate for the production-path scene gallery (ADR-0285).
//!
//! Every scene the gallery registers is rendered through its production
//! renderer over the shared fixtures, in a dark (`zen`) and a light (`paper`)
//! palette, and the painted frame is asserted with `insta`. The artifact is the
//! same one `--dump --ink` prints: the trimmed text grid, a legend of every
//! distinct cell style, and a per-row run-length style map — so a diff reads as
//! "this band lost its background" rather than "some byte changed".
//!
//! Two palettes rather than seven: `zen` and `paper` straddle the polarity
//! boundary where surface/specimen defects live, the seven-palette matrix is a
//! `--dump --theme all` review for a human, and palette *values* are already
//! governed by the color-purity firewall (`[INV-COLOR-01]`).
//!
//! The wall-clock labels the fixtures carry are rendered through the local time
//! zone (`nuo_ui_primitives::time`), so `.config/nextest.toml` pins `TZ=UTC` for
//! this binary. Running it under `cargo test` instead of nextest would make the
//! snapshots host-dependent; the repository runs nextest only (ADR-0178).

#[path = "../../../crates/nuo/examples/scene_gallery/gallery/mod.rs"]
#[allow(dead_code)]
mod gallery;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gallery::{SNAPSHOT_HEIGHT, SNAPSHOT_WIDTH, SceneCtx};

/// The palettes this gate asserts: the default dark scheme and the light one.
const THEMES: [&str; 2] = ["zen", "paper"];

/// Production renderers deliberately absent from the gallery, with the reason.
///
/// The table is the honest half of the coverage claim: it is not "everything is
/// covered", it is "everything is covered or named". The audit below fails when
/// a production `draw_*` entry point appears in neither the gallery source nor
/// this list, so a new surface cannot be added without deciding which it is.
///
/// Every entry here shares one cause: the renderer's input is a *projection*
/// assembled by the harness, the durable store, or the readiness probe
/// (`ThreadTree`, `UsageStatsReport`, `ProviderQuotaSnapshot`, the provider
/// connection system, `LandingGuidance`), or crate-private state captured from
/// a live `App` (`PaletteContext`). Synthesizing one in the gallery would mean a
/// second, drifting source of truth for that projection — exactly the failure
/// mode ADR-0185 retired the old storybook for. They are covered by the unit
/// snapshots beside their own renderers instead.
const NOT_GALLERIED: &[(&str, &str)] = &[
    (
        "draw_help_modal",
        "input is `PaletteContext`, captured from a live `App` and crate-private; \
         covered by the painted-row assertions in `overlays/help/tests.rs`",
    ),
    (
        "draw_help_scene",
        "input is the Help reference's captured `PaletteContext` snapshot plus the \
         live TabBar projection; covered by the painted-row assertions in \
         `overlays/help_scene.rs`",
    ),
    (
        "draw_command_log_scene",
        "input is a `CommandLog` decoded from a specific tool-step payload",
    ),
    (
        "draw_history_panel",
        "input is the live fuzzy matcher's ranked `(index, FuzzyMatch)` pairs",
    ),
    (
        "draw_notices_modal",
        "input is the retained notice `SurfaceLog` plus the `NoticesDialog` entity's \
         selection state",
    ),
    (
        "draw_session_preview",
        "input is the dashboard's live preview projection of a monitored thread",
    ),
    (
        "draw_tree_modal",
        "input is the durable `ThreadTree` from the session store",
    ),
    (
        "draw_usage_stats_modal",
        "input is the durable `UsageStatsReport` aggregated by the store",
    ),
    (
        "draw_quotas_modal",
        "input is a `ProviderQuotaSnapshot` produced by a live provider probe",
    ),
    (
        "draw_connections_modal",
        "input is the provider connection system's live inventory",
    ),
    (
        "draw_models_modal",
        "input is the provider catalog projection for one connection",
    ),
    (
        "draw_model_editor",
        "input is the provider editor's draft draft-state, not a view value",
    ),
    (
        "draw_web_value_editor",
        "input is the provider editor's draft draft-state, not a view value",
    ),
    (
        "draw_preset_chooser",
        "input is the provider editor's draft draft-state, not a view value",
    ),
    (
        "draw_custom_provider_editor",
        "input is the provider editor's draft draft-state, not a view value",
    ),
    (
        "draw_oauth_pending",
        "input is a live OAuth device-flow attempt",
    ),
    (
        "draw_provider_delete_confirm",
        "input is the provider connection system's live inventory",
    ),
    (
        "draw_project_landing",
        "input is the readiness/setup `LandingGuidance` projection and the resolved \
         carousel keymap",
    ),
];

/// One snapshot per scene per asserted palette.
#[test]
fn scene_gallery_snapshots() {
    for theme_id in THEMES {
        let (_, theme) = gallery::theme_for(theme_id);
        let ctx = SceneCtx::new(&theme, theme_id);
        for scene in gallery::scenes() {
            let artifact = gallery::render_ink(scene, &ctx, SNAPSHOT_WIDTH, SNAPSHOT_HEIGHT);
            insta::assert_snapshot!(format!("{}_{theme_id}", scene.id), artifact);
        }
    }
}

/// Ids are the CLI contract (`--scene <id>`) and the snapshot suffix, so they
/// must be unique and stable-shaped.
#[test]
fn catalog_ids_are_unique_and_slug_shaped() {
    let mut seen = BTreeSet::new();
    for scene in gallery::scenes() {
        assert!(
            seen.insert(scene.id),
            "duplicate scene id `{}` (the snapshot suffix and `--scene` id must be unique)",
            scene.id
        );
        assert!(
            !scene.id.is_empty()
                && scene
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "scene id `{}` must be kebab-case ascii",
            scene.id
        );
        assert!(
            !scene.title.trim().is_empty(),
            "scene `{}` has no title",
            scene.id
        );
    }
}

/// `--scene` accepts an id or a 1-based index, and the numbering `--list`
/// prints is the same numbering the flag resolves.
#[test]
fn scene_lookup_accepts_id_and_index() {
    for (index, scene) in gallery::scenes().iter().enumerate() {
        let by_id = gallery::scene(scene.id).unwrap_or_else(|| panic!("id `{}`", scene.id));
        assert_eq!(by_id.id, scene.id);
        let by_index = gallery::scene(&(index + 1).to_string())
            .unwrap_or_else(|| panic!("index {}", index + 1));
        assert_eq!(by_index.id, scene.id);
    }
    assert!(gallery::scene("9999").is_none());
    assert!(gallery::scene("no-such-scene").is_none());
}

/// A scene that paints an empty frame is a scene that verifies nothing. This
/// catches a fixture that stopped feeding its renderer (or a renderer that
/// started bailing out) even when its snapshot is "stable".
#[test]
fn every_scene_paints_a_visible_frame() {
    let (_, theme) = gallery::theme_for("zen");
    let ctx = SceneCtx::new(&theme, "zen");
    for scene in gallery::scenes() {
        let artifact = gallery::render_ink(scene, &ctx, SNAPSHOT_WIDTH, SNAPSHOT_HEIGHT);
        let (text, styles) = artifact
            .split_once("\n\nstyles (cells):\n")
            .unwrap_or_else(|| panic!("scene `{}` painted no styled cells", scene.id));
        let painted_rows = text.lines().filter(|row| !row.trim().is_empty()).count();
        assert!(
            painted_rows >= 5,
            "scene `{}` painted only {painted_rows} non-empty rows",
            scene.id
        );
        assert!(
            !styles.trim().is_empty(),
            "scene `{}` painted no style legend",
            scene.id
        );
    }
}

/// The coverage ledger: every production `draw_*` entry point is either called
/// from the gallery source or named in [`NOT_GALLERIED`] with a reason.
///
/// The gallery side of the check is mechanical — it scans the gallery's own
/// source for the call — so deleting a scene (or replacing a production call
/// with a hand-written painter) fails here rather than silently shrinking
/// coverage.
#[test]
fn every_production_draw_entry_point_is_galleried_or_named() {
    // This suite is a module of the root `nuo-tests` entry, so the manifest
    // directory is the workspace root.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let nuo = root.join("crates/nuo");
    let gallery_dir = nuo.join("examples/scene_gallery");

    let mut entry_points = BTreeSet::new();
    let mut all_renderers = BTreeSet::new();
    for path in rust_files(&nuo.join("src/shell/overlays")) {
        collect_draw_fns(&path, &mut entry_points, &mut all_renderers);
    }
    collect_draw_fns(
        &nuo.join("src/shell/render/mod.rs"),
        &mut entry_points,
        &mut all_renderers,
    );
    for path in rust_files(&root.join("crates/nuo-view/src/views/settings")) {
        collect_draw_fns(&path, &mut entry_points, &mut all_renderers);
    }
    assert!(
        entry_points.contains("draw_transcript"),
        "the scan found no production entry points; the roots are wrong"
    );
    assert!(
        all_renderers.contains("draw_help_modal"),
        "the scan found no crate-private renderers; the roots are wrong"
    );

    let gallery_source = rust_files(&gallery_dir)
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .collect::<Vec<_>>()
        .join("\n");

    let named = NOT_GALLERIED
        .iter()
        .map(|(name, _)| *name)
        .collect::<BTreeSet<_>>();

    let mut unaccounted = Vec::new();
    for name in &entry_points {
        if gallery_source.contains(&format!("{name}(")) {
            continue;
        }
        if named.contains(name.as_str()) {
            continue;
        }
        unaccounted.push(name.clone());
    }
    assert!(
        unaccounted.is_empty(),
        "these production renderers are neither galleried nor named in NOT_GALLERIED: \
         {unaccounted:?}\n\
         Add a scene that calls one, or add an entry explaining why it cannot be \
         synthesized from domain fixtures (ADR-0285)"
    );

    // And the ledger must not rot in the other direction: an exclusion that is
    // actually galleried is a stale excuse.
    let mut stale = Vec::new();
    for (name, reason) in NOT_GALLERIED {
        assert!(
            !reason.trim().is_empty(),
            "`{name}` has no exclusion reason"
        );
        assert!(
            all_renderers.contains(*name),
            "`{name}` is listed as not-galleried but is not a production renderer (stale entry)"
        );
        if gallery_source.contains(&format!("{name}(")) {
            stale.push(*name);
        }
    }
    assert!(
        stale.is_empty(),
        "these renderers are both galleried and listed as excluded: {stale:?}"
    );
}

/// Every `.rs` file under `root`, recursively.
fn rust_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Collect the `draw_*` names declared in `path`.
///
/// `entry_points` receives the crate-external ones (`pub fn draw_*`): those are
/// the surfaces a scene can invoke, so they are the coverage set.
/// `all_renderers` also receives the crate-private ones (`pub(crate) fn
/// draw_*`), which are either composition pieces of an entry point or, like the
/// help card, unreachable from an external crate root — the ledger names those
/// explicitly instead of pretending they are covered.
fn collect_draw_fns(
    path: &Path,
    entry_points: &mut BTreeSet<String>,
    all_renderers: &mut BTreeSet<String>,
) {
    let Ok(source) = std::fs::read_to_string(path) else {
        return;
    };
    for line in source.lines() {
        let line = line.trim_start();
        let (rest, external) = if let Some(rest) = line.strip_prefix("pub fn draw_") {
            (rest, true)
        } else if let Some(rest) = line.strip_prefix("pub(crate) fn draw_") {
            (rest, false)
        } else {
            continue;
        };
        let name = rest
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .next()
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let name = format!("draw_{name}");
        if external {
            entry_points.insert(name.clone());
        }
        all_renderers.insert(name);
    }
}
