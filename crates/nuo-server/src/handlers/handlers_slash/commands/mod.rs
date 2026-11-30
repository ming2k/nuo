//! Per-command handlers for `AgentRequest::SlashCommand`.
//!
//! Each built-in lives in its own async fn so the dispatcher stays a thin
//! router. One giant async fn accumulated a ~1.6 MiB debug-build stack frame
//! (rustc does not reuse stack slots across a 1700-line state machine), which
//! overflowed the server's 2 MiB Tokio worker stack on every slash command.
//!
//! Handlers are grouped into domain submodules; this module re-exports every
//! dispatched entry point so the router keeps addressing `commands::<name>`.

mod automation;
mod misc;
mod provider;
mod security;
mod thread;
mod workspace;

#[cfg(test)]
pub(crate) use automation::apply_auto_approve;
pub(crate) use automation::{auto_approve, confinement, jobs};
pub(crate) use misc::{context, help, language, stats, trace, user_command};
pub(crate) use provider::{compact, quota, retry, usage};
pub(crate) use security::{permissions, skills};
pub(crate) use thread::{fork, role, search, threads, tree};

/// The `/threads <id>` matcher, re-exported for its own unit test: the ambiguity rule is the
/// whole point of the function and cannot be observed through a temp-dir store, which never
/// materialises the thread index a `build_sessions_overview` call reads.
#[cfg(test)]
pub(crate) use thread::resolve_target_from_ids;
pub(crate) use workspace::{diff, export, init, trust, undo};
