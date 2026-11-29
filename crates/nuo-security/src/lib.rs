//! The policy crate: synchronous enforcement and one decision algebra.
//!
//! **Enforcement** asks whether an act may happen — pure gates under
//! [`enforcement`], composed into one synchronous evaluation function in
//! [`permission_policy`]. **Admission** (whether project content may enter a
//! session) is table-driven in `nuo-protocol::security` and persisted directly
//! through single-statement SQL in `nuo-persistence::db::workspace_trust`.
//!
//! Two properties are structural rather than conventional:
//!
//! - **This crate is synchronous.** It carries no runtime feature and no
//!   `async-trait`, so a gate that wants to `.await` cannot compile here
//!   (`[INV-SEC-12]`). The I/O a gate needs is resolved by the caller and handed
//!   in through [`PolicyContext`].
//! - **This crate links no storage.** Persistence stays in `nuo-persistence`
//!   ([ADR-0188]); runtime permission allowlists plug in via
//!   [`PermissionBackend`].
//!
//! [ADR-0188]: ../../../docs/adr/0188-guardrails-depend-on-contracts-not-persistence.md

// Unit tests assert by panicking: a failed `unwrap`/`expect`/`panic!` *is* the
// test result. `cfg_attr(test, ..)` scopes that exemption to the test build only,
// so the shipped graph stays under the workspace `deny` for these lints.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod enforcement;
pub mod permission_policy;
pub mod permission_store;

pub use enforcement::{
    BashPolicy, BashPolicyAction, BashPolicyMatch, GuardAction, InteractionConfig,
    InteractionController, RoundGuardState, ScopedToolDisable, TrajectoryLoopGuard, sanitize,
};
pub use permission_policy::{
    BashVerdict, DenialKind, HookSideEffects, PermissionContext, PolicyContext, PreToolUseVerdict,
    Verdict, evaluate_permission,
};
pub use permission_store::{
    LoadedPermissionRules, PermissionBackend, PermissionRule, PermissionScopeKey, PermissionStore,
};

/// Acquire a `Mutex` guard, recovering from poisoning via `into_inner()`.
#[inline]
pub(crate) fn poison_lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
