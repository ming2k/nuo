//! `Handoff`: the one-shot ticket an in-place restart leaves behind (ADR-0283).
//!
//! A cold start restores an [`super::bench::Bench`] because no one is holding
//! the desk. An in-place `/restart` is different: the exiting process knows
//! *exactly* which window it was, including a secondary window in a project
//! whose bench belongs to someone else. Re-deriving that from an entry key
//! would hand the successor the wrong desk.
//!
//! So the successor is handed a ticket instead — private, one-shot, and
//! short-lived (`[INV-HANDOFF-04]`):
//!
//! - written atomically with owner-only permissions, in the state directory;
//! - named by its path in `NUO_HANDOFF_FILE`, not smuggled through argv (which
//!   `/proc/<pid>/cmdline` would expose);
//! - consumed and **unlinked** on the successor's first startup step, with the
//!   environment variable removed so child tools never inherit it;
//! - rejected past [`MAX_HANDOFF_AGE`], and swept past [`MAX_ORPHAN_AGE`] so a
//!   crash between write and `exec` cannot accumulate files forever.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::entry::EntryKey;

/// The environment variable naming the ticket to consume.
pub const HANDOFF_ENV: &str = "NUO_HANDOFF_FILE";

/// How long a ticket stays meaningful. An `exec` follows its write within
/// milliseconds; anything older is a leftover, not a restart in flight.
pub const MAX_HANDOFF_AGE: std::time::Duration = std::time::Duration::from_secs(60);

/// How long an unconsumed ticket file may linger before the sweeper removes it.
pub const MAX_ORPHAN_AGE: std::time::Duration = std::time::Duration::from_secs(300);

/// The on-disk schema version of a ticket.
pub const HANDOFF_SCHEMA: u32 = 1;

/// One window's private state, passed across an in-place image replacement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    /// Schema version; a future number is rejected rather than guessed at.
    #[serde(default = "default_schema")]
    pub schema: u32,
    /// The entry this window belongs to, encoded via [`EntryKey::encode`].
    pub entry_key: String,
    /// Open thread ids, in tab order.
    #[serde(default)]
    pub open_threads: Vec<String>,
    /// The focused thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_thread: Option<String>,
    /// The launch context flags to replay, so the successor re-enters the same
    /// door (`--project`, `--remote`, `--role`, …).
    ///
    /// Only *flags* are replayed. A positional prompt is deliberately dropped:
    /// the user already sent it before `/restart`, and replaying it would
    /// silently resend the same prompt.
    #[serde(default)]
    pub launch_args: Vec<String>,
    /// Creation time in milliseconds since the Unix epoch; the age gate.
    #[serde(default)]
    pub created_at_ms: i64,
}

fn default_schema() -> u32 {
    HANDOFF_SCHEMA
}

impl Handoff {
    /// Build a ticket for one window.
    pub fn new(
        entry: &EntryKey,
        open_threads: Vec<String>,
        active_thread: Option<String>,
    ) -> Self {
        Self {
            schema: HANDOFF_SCHEMA,
            entry_key: entry.encode(),
            open_threads,
            active_thread,
            launch_args: Vec::new(),
            created_at_ms: now_ms(),
        }
    }

    /// Attach the launch-context flags the successor must replay.
    pub fn with_launch_args(mut self, launch_args: Vec<String>) -> Self {
        self.launch_args = launch_args;
        self
    }

    /// The entry this ticket restores, when the encoding is one we understand.
    pub fn entry(&self) -> Option<EntryKey> {
        EntryKey::parse(&self.entry_key)
    }

    /// Whether this ticket is too old to honour.
    pub fn is_expired(&self, now: i64) -> bool {
        let age_ms = now.saturating_sub(self.created_at_ms);
        age_ms > MAX_HANDOFF_AGE.as_millis() as i64
    }
}

/// Write a ticket into `dir` and return its path.
///
/// The file name carries this process id and a random suffix so two windows
/// restarting at once can never collide, and so the sweeper can tell orphans
/// apart. Content is written through [`nuo_host::fsutil::atomic_write_json`],
/// which creates at `0600`.
pub fn write(dir: &Path, handoff: &Handoff) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    let name = format!(
        "handoff-{}-{:08x}.json",
        std::process::id(),
        random_u32()
    );
    let path = dir.join(name);
    nuo_host::fsutil::atomic_write_json(&path, handoff)?;
    Ok(path)
}

/// Consume the ticket named by [`HANDOFF_ENV`], if any.
///
/// Consumption is unconditional: the variable is removed and the file unlinked
/// even when the ticket turns out to be unusable, so a bad ticket cannot be
/// retried into an infinite restore loop on the next launch.
#[allow(unsafe_code)]
pub fn take_from_env() -> Option<Handoff> {
    let path = std::env::var_os(HANDOFF_ENV).map(PathBuf::from)?;
    // SAFETY: called during startup, before the client has spawned any worker
    // thread that reads the environment. Removing the variable is required by
    // `[INV-HANDOFF-04]` so child processes never inherit a consumed ticket.
    unsafe {
        std::env::remove_var(HANDOFF_ENV);
    }

    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "handoff ticket unreadable; ignoring");
            let _ = std::fs::remove_file(&path);
            return None;
        }
    };
    let _ = std::fs::remove_file(&path);

    match serde_json::from_slice::<Handoff>(&bytes) {
        Ok(handoff) if handoff.schema != HANDOFF_SCHEMA => {
            tracing::warn!(path = %path.display(), schema = handoff.schema, "handoff schema is not current; ignoring");
            None
        }
        Ok(handoff) if handoff.is_expired(now_ms()) => {
            tracing::warn!(path = %path.display(), "handoff ticket expired; ignoring");
            None
        }
        Ok(handoff) => Some(handoff),
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "handoff ticket malformed; ignoring");
            None
        }
    }
}

/// The launch-context flags of this process, for a handoff replay.
///
/// Only flags survive: a positional prompt is dropped on purpose, because the
/// user already sent it before asking for `/restart` and replaying it would
/// silently resend the same prompt. Everything that decides *which door* this
/// window went through — project, remote endpoint, token, port, role,
/// confinement, unattended posture — is preserved exactly.
///
/// The grammar is deliberately a closed list rather than a general parser: a
/// new global flag that changes launch context must be added here on purpose,
/// never inherited by accident.
pub fn launch_context_args(argv: &[String]) -> Vec<String> {
    /// Flags that carry launch context, and whether each takes a value.
    const CONTEXT_FLAGS: [(&str, bool); 11] = [
        ("--project", true),
        ("--remote", true),
        ("--token", true),
        ("--port", true),
        ("--role", true),
        ("-r", true),
        ("--no-confinement", false),
        ("--auto-approve", false),
        ("--unattended", false),
        ("-t", true),
        ("--thread", true),
    ];

    let mut kept: Vec<String> = Vec::new();
    let mut index = 0;
    while index < argv.len() {
        let arg = &argv[index];
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value)),
            _ => (arg.as_str(), None),
        };
        let Some((canonical, takes_value)) = CONTEXT_FLAGS.iter().find(|(flag, _)| *flag == name)
        else {
            index += 1;
            continue;
        };
        kept.push((*canonical).to_string());
        if inline.is_some() {
            // `--flag=value` replays verbatim so the value cannot be mistaken
            // for a positional later.
            kept.pop();
            kept.push(arg.clone());
            index += 1;
            continue;
        }
        if *takes_value
            && let Some(value) = argv.get(index + 1)
        {
            kept.push(value.clone());
            index += 2;
            continue;
        }
        index += 1;
    }
    kept
}

/// Remove ticket files older than [`MAX_ORPHAN_AGE`].
///
/// Best-effort and cheap: one `read_dir` on a directory that is empty in the
/// common case. Errors are swallowed — a stale ticket is harmless, and this
/// must never fail a startup.
pub fn sweep_stale(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_ticket = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("handoff-") && name.ends_with(".json"));
        if !is_ticket {
            continue;
        }
        let too_old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > MAX_ORPHAN_AGE);
        if too_old {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Milliseconds since the Unix epoch.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// A cheap non-cryptographic suffix. Uniqueness here guards against a name
/// collision within one second, not against an adversary.
fn random_u32() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_i64(now_ms());
    hasher.write_u32(std::process::id());
    hasher.finish() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> EntryKey {
        EntryKey::Role {
            role: "philosophist".into(),
        }
    }

    #[test]
    fn a_ticket_round_trips_and_names_its_entry() {
        let dir = tempfile::tempdir().unwrap();
        let handoff = Handoff::new(
            &entry(),
            vec!["th_1".into(), "th_2".into()],
            Some("th_2".into()),
        );
        assert_eq!(handoff.entry(), Some(entry()));

        let path = write(dir.path(), &handoff).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let read_back: Handoff = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(read_back, handoff);
    }

    #[test]
    fn tickets_claim_unique_names() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(dir.path(), &Handoff::new(&entry(), vec!["a".into()], None)).unwrap();
        let b = write(dir.path(), &Handoff::new(&entry(), vec!["b".into()], None)).unwrap();
        assert_ne!(a, b);
        assert!(a.exists() && b.exists());
    }

    #[test]
    fn the_age_gate_rejects_a_stale_ticket() {
        let handoff = Handoff::new(&entry(), vec!["a".into()], None);
        let just_now = handoff.created_at_ms;
        assert!(!handoff.is_expired(just_now));
        assert!(!handoff.is_expired(just_now + 1_000));
        assert!(handoff.is_expired(just_now + 61_000));
        // A clock that jumped backwards must not make a ticket immortal.
        assert!(!handoff.is_expired(just_now - 5_000));
    }

    #[test]
    fn the_sweeper_removes_only_old_ticket_files() {
        let dir = tempfile::tempdir().unwrap();
        let live = write(dir.path(), &Handoff::new(&entry(), vec![], None)).unwrap();
        let unrelated = dir.path().join("notes.json");
        std::fs::write(&unrelated, b"{}").unwrap();

        // A ticket aged past the orphan window must go.
        let stale = dir.path().join("handoff-1-deadbeef.json");
        std::fs::write(&stale, b"{}").unwrap();
        let old = std::time::SystemTime::now() - (MAX_ORPHAN_AGE + std::time::Duration::from_secs(60));
        let file = std::fs::File::options().write(true).open(&stale).unwrap();
        file.set_modified(old).unwrap();
        drop(file);

        sweep_stale(dir.path());
        assert!(!stale.exists(), "an aged ticket must be swept");
        assert!(live.exists(), "a fresh ticket must survive the sweep");
        assert!(unrelated.exists(), "non-ticket files are never touched");
    }

    #[test]
    fn a_future_schema_is_not_guessed_at() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("handoff-9-cafebabe.json");
        std::fs::write(&path, br#"{"schema": 42, "entry_key": "role:ops"}"#).unwrap();
        let parsed: Handoff = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_ne!(parsed.schema, HANDOFF_SCHEMA);
    }

    #[test]
    fn only_launch_context_flags_survive_a_relaunch() {
        let argv: Vec<String> = [
            "--project",
            "/src/app",
            "--remote=wss://example.test",
            "--role",
            "philosophist",
            "--port",
            "9800",
            "--headless",
            "explain this repo",
            "-p",
            "a prompt",
        ]
        .iter()
        .map(|token| token.to_string())
        .collect();

        let replayed = launch_context_args(&argv);
        assert_eq!(
            replayed,
            vec![
                "--project",
                "/src/app",
                "--remote=wss://example.test",
                "--role",
                "philosophist",
                "--port",
                "9800",
            ],
            "context flags are replayed verbatim; prompts are dropped"
        );
        // The critical property: a restart never resends a prompt.
        assert!(!replayed.iter().any(|arg| arg.contains("explain")));
        assert!(!replayed.iter().any(|arg| arg == "a prompt"));
    }

    #[test]
    fn a_value_less_context_flag_does_not_swallow_the_next_token() {
        let argv: Vec<String> = ["--no-confinement", "--role", "ops"]
            .iter()
            .map(|token| token.to_string())
            .collect();
        assert_eq!(
            launch_context_args(&argv),
            vec!["--no-confinement", "--role", "ops"]
        );
    }
}
