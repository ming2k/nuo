//! Scene modules, grouped by the surface family they exercise.
//!
//! Every `draw` function here calls one production renderer. A module boundary
//! exists only to keep a reader from scrolling through four unrelated domains;
//! it is not a component abstraction and owns no state.

pub mod fleet;
pub mod overlays;
pub mod settings;
pub mod telemetry;
pub mod transcript;
