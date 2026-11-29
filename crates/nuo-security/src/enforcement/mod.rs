//! Enforcement: may this act happen?
//!
//! Every module here is a **gate** — a total function from a posture and a
//! subject to a verdict — or a pure predicate a gate reads. None of them records
//! a decision, and none of them asks a human: asking is `permission_policy`'s
//! job, recording is the ledger's.
//!
//! | Module | What it decides |
//! | :--- | :--- |
//! | [`bash`] | whether a shell command matches an allow / deny / confirm rule |
//! | [`command`] | how a shell line decomposes into segments, and which are safe |
//! | [`flow`] | whether a value leaving the process still carries a credential |
//! | [`guard`] | whether the round is looping, and what to do about it |
//! | [`interaction`] | whether a human can be reached right now |
//! | [`scoped_tools`] | which tools a hook has withdrawn for this round |
//! | [`shell`] | whether a shell input is a destructive pattern |
//! | [`trajectory`] | the trajectory fingerprint used by [`guard`] |
//!
//! This module tree is RFC-0007 §6.2's `enforcement/`. The two modules that stay
//! at the crate root are the authority seam, not gates: `permission_store` (the
//! broker's durable rules) and `permission_policy` (the chain that composes the
//! gates with it).

pub mod bash;
pub mod command;
pub mod flow;
pub mod guard;
pub mod interaction;
pub mod scoped_tools;
pub mod shell;
pub mod trajectory;

pub use bash::{BashPolicy, BashPolicyAction, BashPolicyMatch};
pub use flow::sanitize;
pub use guard::{GuardAction, RoundGuardState};
pub use interaction::{InteractionConfig, InteractionController};
pub use scoped_tools::ScopedToolDisable;
pub use trajectory::TrajectoryLoopGuard;
