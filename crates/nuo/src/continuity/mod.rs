//! Client continuity: the desk a user walks back to (ADR-0282, ADR-0283).
//!
//! # Why this exists
//!
//! Nuo already keeps the *work* durable: threads live in the server journal,
//! unsent input lives in the draft ledger, and a crashed round leaves a
//! `RetryPoint`. What was never durable is the **desk**: which thread tabs were
//! open, and which one had focus. Every client exit — closing the terminal, an
//! SSH drop, a reboot, `kill -9`, a binary upgrade — therefore dumped the user
//! onto a blank new thread.
//!
//! The fix is deliberately one mechanism rather than five. *A client process is
//! ephemeral; only the bench is durable.* Normal exit, crash, disconnect, and
//! post-upgrade restart are the same event: a previous process is gone and a
//! new one reconciles its viewport from disk.
//!
//! # Nomenclature (ADR-0282 `[INV-CONT-01]`)
//!
//! - [`entry::EntryKey`] — *which door the user walked through*: the launch
//!   context (remote endpoint, an unbound role, or a project root). Never a
//!   permission boundary.
//! - [`bench::Bench`] — *what was left on that desk*: open thread tabs and the
//!   focused one. View state only; never history and never dialogue.
//! - [`handoff::Handoff`] — *the sticky note left for the successor*: one-shot
//!   private state for an in-place `/restart` of exactly one window.
//!
//! `Workspace` is deliberately absent from all three. In Nuo a workspace is a
//! server-enforced filesystem capability (ADR-0254, ADR-0273) that some roles
//! intentionally lack; conflating it with a client viewport bucket would both
//! strand workspace-free roles and blur a security boundary into a UI
//! preference.
//!
//! # Execution safety (ADR-0282 `[INV-CONT-06]`)
//!
//! Nothing in this module ever dispatches work. Restoring a bench is a
//! read-only subscribe: the server keeps (or stopped) running the rounds it
//! owns, and resuming an interrupted one stays an explicit user action against
//! the `RetryPoint` the recovery path already records.

pub mod bench;
pub mod entry;
pub mod handoff;
pub mod lease;

pub use bench::{Bench, BenchStore, MAX_OPEN_THREADS};
pub use entry::{EntryKey, LaunchContext};
pub use handoff::{Handoff, MAX_HANDOFF_AGE, MAX_ORPHAN_AGE};
pub use lease::{EntryLease, LeaseOutcome};
