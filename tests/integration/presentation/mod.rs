//! Presentation-surface verification ([INV-TUI-PREVIEW-03/04], ADR-0285).
//!
//! The scene-gallery suite lives here rather than beside the crate because
//! per-crate `tests/` directories are retired ([INV-TEST-04], ADR-0178): the
//! gallery is a Cargo example, and its gate is one module of the root
//! integration entry.

mod scene_gallery_snapshot;
