//! Native operating-system capabilities used by nuo's business layers.
//!
//! The public API is expressed in semantic operations (local IPC, an owned
//! process tree, server detachment, and an advisory process lock). OS-specific
//! mechanisms stay behind those boundaries so callers never emulate a missing
//! capability with a successful no-op.

// Unit tests assert by panicking: a failed `unwrap`/`expect`/`panic!` *is* the
// test result. `cfg_attr(test, ..)` scopes that exemption to the test build only,
// so the shipped graph stays under the workspace `deny` for these lints.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
// `nuo-host` is the workspace's OS-boundary crate (Win32 APIs, POSIX libc/flock/
// process-group/IPC FFI). Every other shipped crate inherits `unsafe_code = "deny"`.
#![allow(unsafe_code)]

pub mod clipboard;
pub mod diagnostics;
pub mod document;
pub mod environment;
pub mod fs;
pub mod fs_watcher;
pub mod fsutil;
pub mod image;
pub mod ipc;
pub mod lock;
pub mod opener;
pub mod paths;
pub mod process;
pub mod secure_file;
pub mod shell;
pub mod supervised;
pub mod workspace_sandbox;

pub use environment::{detect_device_fingerprint, detect_runtime_environment, generate_session_id};
pub use fs_watcher::{FsEvent, FsEventKind, FsWatcher, WatchSubscription};
pub use nuo_protocol::SecretString;
// The protocol layer owns these zero-I/O contracts.
//
// The security types are **not** re-exported here. `[INV-SEC-18]`/§13.2 require
// one import path: a second `pub use` of another crate's security vocabulary is
// how two consumers end up naming different definitions. Import them from
// `nuo_protocol` directly.
pub use nuo_protocol::{shared_roots, web_config};
pub use shared_roots::SharedAdditionalRoots;
pub use supervised::{
    BackgroundJobInfo, BackgroundJobOutcome, BackgroundJobService, JobId, JobKind, JobSpec,
    JobState, Readiness, RestartPolicy,
};
pub use web_config::*;

#[cfg(windows)]
mod windows_security;

#[cfg(not(any(unix, windows)))]
compile_error!("nuo-platform supports Unix and Windows targets only");
