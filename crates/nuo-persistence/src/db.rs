//! Authoritative embedded SQLite storage engine.
//!
//! Provides relational database initialization, schema migration tracking via
//! `PRAGMA user_version`, FTS5 full-text search, Content-Addressed Storage (CAS)
//! threshold isolation, and a single-writer persistence engine.
use crate::blobs::BlobStore;
use rusqlite::{Connection, OptionalExtension, Result, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{info, warn};

mod actor;
pub mod backup;
mod connection;
pub(crate) mod content_projection;
pub mod garbage_collection;
mod handle;
pub mod input_history;
pub mod kv_store;
pub mod migrations;
pub mod permissions;
mod reader;
pub(crate) mod shards;
pub mod thread_session;
pub mod usage_projection;
pub mod workspace_trust;

pub use handle::{StorageMaintenanceReport, get_persistence_handle, init_global_persistence};
pub(crate) use migrations::*;
pub use migrations::{
    CURRENT_DB_VERSION, MigrationObserver, MigrationProgress, ThreadRecord, ThreadTranscriptView,
    open_in_memory_for_tests,
};

#[cfg(test)]
mod tests;

/// One projected message row inside a [`ThreadTranscriptView`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ThreadMessageView {
    pub seq: u64,
    /// Lowercase role string (`user` / `assistant` / `system` / `tool`).
    pub role: String,
    pub content: String,
}

fn role_str(role: nuo_tool::Role) -> &'static str {
    match role {
        nuo_tool::Role::User => "user",
        nuo_tool::Role::Assistant => "assistant",
        nuo_tool::Role::System => "system",
        nuo_tool::Role::Tool => "tool",
    }
}

fn map_session_row(row: &Row) -> Result<ThreadRecord> {
    Ok(ThreadRecord {
        id: row.get(0)?,
        parent_id: row.get(1)?,
        origin: row.get(2)?,
        title: row.get(3)?,
        created_at_s: row.get(4)?,
        updated_at_s: row.get(5)?,
        workspace_root: row.get(6)?,
        persona: row.get(7)?,
        msg_count: row.get(8)?,
        last_user_prompt: row.get(9)?,
        digest: row.get(10)?,
        round_counter: row.get::<_, i64>(11)?.max(0) as u64,
    })
}

/// One picker row as read from `thread_list_view`: identity, lineage, and the
/// two display fields. Grouped in a struct rather than a positional tuple —
/// the column count has grown twice (lineage in ADR-0120) and a tuple makes a
/// mis-ordered `row.get(n)` a silent data swap rather than a compile error.
struct SummaryRow {
    id: String,
    parent_id: Option<String>,
    origin: String,
    title: Option<String>,
    created_at_s: i64,
    updated_at_s: i64,
    msg_count: i64,
    last_user_prompt: Option<String>,
    digest_json: Option<String>,
}

fn map_summary_row(row: &Row) -> Result<SummaryRow> {
    Ok(SummaryRow {
        id: row.get(0)?,
        parent_id: row.get(1)?,
        origin: row.get(2)?,
        title: row.get(3)?,
        created_at_s: row.get(4)?,
        updated_at_s: row.get(5)?,
        msg_count: row.get(6)?,
        last_user_prompt: row.get(7)?,
        digest_json: row.get(8)?,
    })
}

fn push_summary(
    summaries: &mut Vec<crate::thread::ThreadSummary>,
    item: SummaryRow,
    active_id: &str,
) {
    let SummaryRow {
        id,
        parent_id,
        origin: fork_str,
        title,
        created_at_s,
        updated_at_s,
        msg_count,
        last_user_prompt,
        digest_json,
    } = item;
    let origin = match fork_str.as_str() {
        "subagent" => nuo_protocol::ThreadOrigin::Subagent,
        _ => nuo_protocol::ThreadOrigin::Trunk,
    };

    let final_msg_count = msg_count.max(0) as usize;
    if final_msg_count == 0 && id != active_id {
        return;
    }
    let real_title = title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .map(|s| s.to_string());
    let overview = if let Some(ref t) = real_title {
        crate::thread::truncate_preview(t, 64)
    } else if let Some(prompt) = last_user_prompt.as_deref().filter(|p| !p.trim().is_empty()) {
        crate::thread::truncate_preview(prompt, 64)
    } else {
        "(empty session)".to_string()
    };
    let digest = digest_json.and_then(|digest_raw| serde_json::from_str(&digest_raw).ok());
    summaries.push(crate::thread::ThreadSummary {
        id: id.clone(),
        title: real_title,
        parent_id,
        origin,
        message_count: final_msg_count,
        updated_at: updated_at_s.max(0) as u64,
        created_at: created_at_s.max(0) as u64,
        overview,
        active: id == active_id,
        digest,
    });
}

/// Sanitize a free-text query into a safe FTS5 MATCH expression.
///
/// Every whitespace-separated word becomes a quoted phrase token (`"retry"`
/// → `"retry"`, `retry loop` → `"retry" AND "loop"`), so user input can never
/// inject FTS5 column filters or boolean operators — the raw MATCH grammar
/// treats a bare word that names a column as a filter and errors out (the
/// live failure that motivated this: `no such column: needle`). Word
/// characters plus a small punctuation allowlist (`-` `_` `.`) survive;
/// everything else (including quotes) is stripped, so FTS5 string-literal
/// grammar is unreachable and the expression is injection-proof by
/// construction. A query with no word characters degenerates to an empty
/// string (no-op search).
///
/// `match_any` joins the tokens with OR instead of AND — the relaxed recall
/// mode (`search_history_relaxed`).
fn sanitize_fts_query_joined(query: &str, match_any: bool) -> String {
    let joiner = if match_any { " OR " } else { " AND " };
    sanitize_fts_words(query).join(joiner)
}

/// The word-level sanitizer: cleaned tokens (punctuation stripped, lowercased
/// implicitly by FTS's own tokenizer) that survive into any MATCH form.
fn sanitize_fts_words(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .filter_map(|word| {
            let cleaned: String = word
                .chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .collect();
            if cleaned.is_empty() {
                None
            } else {
                Some(format!("\"{cleaned}\""))
            }
        })
        .collect()
}

/// Authoritative relational database access object for Nuo persistence.
///
/// Deliberately holds **only** a SQL connection. Everything a save needs that
/// is not SQL — building the fact projection, moving oversized observation
/// bodies into the CAS (a file write plus an fsync), hashing the commit
/// payload — is prepared by the caller and arrives as [`PreparedSave`].
///
/// That is a type-level invariant, not a convention: the writer has no blob
/// store and no file path, so it *cannot* perform filesystem I/O, a
/// `VACUUM INTO` backup, or a checkpoint on the one thread every session's
/// projection queues behind.
pub(crate) struct DatabaseEngine {
    pub(crate) conn: Connection,
}

/// Everything a `SaveSession` needs that is **not** SQL, computed before the
/// command crosses the writer door.
///
/// Preparing this is the expensive half of a projection: it walks the
/// transcript into the canonical fact graph, offloads oversized observation
/// bodies to the CAS (fsync included), derives the materialised catalog
/// summary, encodes the JSON columns, and fingerprints the commit payload for
/// idempotency. None of it needs the write lock, so none of it may hold one.
///
/// The split also means a CAS write that fails leaves the database untouched
/// (there is no half-applied transaction to roll back): the projection is
/// retried, and any blob whose row never landed is an unreferenced file the
/// collector reclaims.
pub(crate) struct PreparedSave {
    /// The payload the SQL transaction reads its parameters from.
    pub(crate) data: Box<crate::thread::ThreadData>,
    /// How much of `data` to write (`MetadataOnly`, `Delta`, `FullRewrite`).
    pub(crate) mode: SaveMode,
    /// Usage-record upserts applied by a delta/metadata save.
    pub(crate) usage_upserts: Vec<nuo_protocol::RequestUsageRecord>,
    /// Idempotency identity and revision precondition (D3).
    pub(crate) guard: CommitGuard,
    /// Highest journal seq this projection materialises (ADR-0242).
    pub(crate) journal_seq: Option<u64>,
    /// Complete fact projection. `None` for [`SaveMode::MetadataOnly`], which
    /// must never rewrite transcript lineage.
    pub(crate) thread: Option<nuo_protocol::Thread>,
    /// Additional CAS blob references (offloaded message text / base64 images)
    /// to register in `thread_blob_refs` on the owning content shard.
    pub(crate) extra_blob_refs: Vec<crate::db::content_projection::ExtraBlobRef>,
    /// SHA-256 of the commit payload, present only when the caller supplied an
    /// idempotency identity (D3).
    pub(crate) payload_hash: Option<String>,
    pub(crate) digest_json: Option<String>,
    pub(crate) additional_roots_json: String,
    pub(crate) disabled_tools_json: String,
    pub(crate) round_interrupts_json: String,
    pub(crate) role_manifest_json: Option<String>,
    pub(crate) provider_pin_json: Option<String>,
    pub(crate) retry_pending_json: Option<String>,
    /// `None` means "keep the stored todos" (`COALESCE` in the upsert).
    pub(crate) todos_json: Option<String>,
    pub(crate) msg_count: i64,
    pub(crate) last_user_prompt: Option<String>,
    pub(crate) fork_str: &'static str,
    pub(crate) active_branch_id: String,
    pub(crate) active_leaf: Option<String>,
}

type ShardRepairFn = Arc<dyn Fn(&str) -> bool + Send + Sync>;
type FullShardRepairFn = Arc<dyn Fn() -> usize + Send + Sync>;

/// The **only** way to read the unified store.
///
/// `DatabaseEngine` is crate-private, so no other module — in this crate or in
/// any other — can name a SQLite connection, let alone open one on a path of
/// its own choosing. Readers are handed out by the same handle that owns the
/// writer ([`PersistenceHandle::reader`]), which is what makes "every mutation
/// goes through the single-writer actor, every read through the handle" a
/// type-level invariant instead of a convention someone has to remember.
///
/// A reader is a short-lived connection snapshot: WAL readers neither block
/// the writer nor are blocked by it. Open one per read *session* (one per tool
/// call, one per report) rather than one per query inside a loop.
///
/// The method surface is deliberately an allow-list. Widening read reach is a
/// reviewable act in this file, not an incidental side effect of adding a
/// `pub fn` to the engine.
pub struct DbReader {
    /// `Some` for the reader's whole lifetime; `Drop` takes it to hand the
    /// connection back to the pool. No method can observe the `None` state.
    conn: Option<Connection>,
    db_path: PathBuf,
    shards: Arc<shards::ContentShardPool>,
    blob_store: Option<BlobStore>,
    /// Optional single-session shard repair hook invoked when a content shard
    /// is missing or outdated at runtime (ADR-0255).
    shard_repair: Option<ShardRepairFn>,
    /// Optional full-catalog shard repair hook invoked by global search when
    /// the entire `shards/` directory was removed at runtime (ADR-0255).
    full_shard_repair: Option<FullShardRepairFn>,
    pool: Option<Arc<ReaderPool>>,
    generation: u64,
    _permit: Option<tokio::sync::OwnedSemaphorePermit>,
    /// Registers this snapshot's age for the D7 measurement contract; releases
    /// the registration when the reader is dropped.
    _age: Option<ReaderAgeGuard>,
}

impl Drop for DbReader {
    fn drop(&mut self) {
        if let (Some(conn), Some(pool)) = (self.conn.take(), self.pool.as_ref()) {
            pool.release(conn, self.generation);
        }
    }
}

// Asynchronous Persistence Actor (Single-Writer Pattern, supervised)

/// Typed failure of a persistence command (D2).
///
/// The single-writer actor is a long-lived service, so its failures are
/// *lifecycle* facts, not SQL facts. Every `PersistenceHandle` method returns
/// this error type; callers classify instead of string-matching.
#[derive(Debug)]
pub enum PersistenceError {
    /// The single-writer actor is not serving: it died (engine-open failure
    /// or panic) and has not been respawned yet, the supervisor is still in
    /// its backoff window, or the handle was shut down. The command was **not
    /// executed**; nothing was written.
    WriterDown,
    /// The actor served the command and the SQLite engine rejected it.
    Engine(rusqlite::Error),
    /// The command handler panicked. The supervisor's per-command
    /// `catch_unwind` contained it: the actor survives, this command failed.
    Poisoned(String),
    /// A value failed to encode *before* reaching the writer (e.g. JSON
    /// serialization). Nothing was written.
    Encode(String),
    /// The handle was explicitly shut down (every clone dropped / supervisor
    /// stopped). Distinct from [`PersistenceError::WriterDown`] so an orderly
    /// teardown is distinguishable from a crash.
    Closed,
    /// The commit carried an `expected_revision` that no longer matches the
    /// durable session revision (D3). The write was **not** applied;
    /// the caller must re-read and retry against the current revision.
    StaleRevision { expected: u64, actual: u64 },
    /// An idempotency key was reused with a different payload (D3):
    /// the original operation already committed, so reusing its identity for
    /// other content is refused rather than silently applied or dropped.
    OperationConflict { operation_id: String },
}

impl fmt::Display for PersistenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WriterDown => write!(f, "persistence writer is down"),
            Self::Engine(e) => write!(f, "persistence engine rejected the command: {e}"),
            Self::Poisoned(msg) => write!(f, "persistence command handler panicked: {msg}"),
            Self::Encode(msg) => write!(f, "could not encode persistence payload: {msg}"),
            Self::Closed => write!(f, "persistence writer was shut down"),
            Self::StaleRevision { expected, actual } => write!(
                f,
                "stale session revision: expected {expected}, durable revision is {actual}"
            ),
            Self::OperationConflict { operation_id } => write!(
                f,
                "operation {operation_id} was reused with a different payload"
            ),
        }
    }
}

impl std::error::Error for PersistenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Engine(e) => Some(e),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for PersistenceError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Engine(e)
    }
}

/// Liveness of the single-writer actor, observable by any handle clone
/// (D1/D4). Transitions are published on a `watch` channel; the
/// server folds them into the monitor stream, frontends render degradation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriterHealth {
    /// Serving normally.
    Healthy,
    /// The writer died or failed to (re)start and the supervisor is retrying
    /// with backoff. `attempt` counts respawn attempts since the first
    /// failure; `error` is the latest cause.
    Recovering {
        attempt: u32,
        since_ms: u64,
        error: String,
    },
    /// Respawn attempts exceeded the recovering budget (`RECOVERING_ATTEMPTS`)
    /// and every further failure is at the capped backoff. Retries continue
    /// forever; this state says "durability is degraded, tell the user".
    Down {
        attempt: u32,
        since_ms: u64,
        error: String,
    },
}

impl WriterHealth {
    /// Whether writes can currently be expected to succeed.
    pub fn is_serving(&self) -> bool {
        matches!(self, Self::Healthy)
    }

    /// The latest failure cause, when degraded.
    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Healthy => None,
            Self::Recovering { error, .. } | Self::Down { error, .. } => Some(error),
        }
    }

    /// The wire representation for the monitor stream (D4). The
    /// conversion lives here, next to the state machine, so no consumer can
    /// mis-translate a transition.
    pub fn to_wire(&self) -> nuo_protocol::monitor::PersistenceHealth {
        match self {
            Self::Healthy => nuo_protocol::monitor::PersistenceHealth::Healthy,
            Self::Recovering {
                attempt,
                since_ms,
                error,
            } => nuo_protocol::monitor::PersistenceHealth::Recovering {
                attempt: *attempt,
                since_ms: *since_ms,
                error: error.clone(),
            },
            Self::Down {
                attempt,
                since_ms,
                error,
            } => nuo_protocol::monitor::PersistenceHealth::Down {
                attempt: *attempt,
                since_ms: *since_ms,
                error: error.clone(),
            },
        }
    }
}

pub(crate) fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Optional idempotency identity and revision precondition for one session
/// commit (D3).
///
/// `operation_id` makes a replay return the original receipt instead of
/// re-applying the operation; `expected_revision` fails the commit closed
/// when the durable session revision has moved past what the caller saw.
/// Both are opt-in: a default guard preserves the pre-ADR behaviour.
#[derive(Debug, Clone, Default)]
pub(crate) struct CommitGuard {
    pub(crate) operation_id: Option<String>,
    pub(crate) expected_revision: Option<u64>,
}

/// Typed outcome of [`DatabaseEngine::save_session_inner`]: either the committed
/// revision, a SQL failure, or one of the D3 refusals.
#[derive(Debug)]
pub(crate) enum SaveError {
    Sql(rusqlite::Error),
    StaleRevision { expected: u64, actual: u64 },
    OperationConflict { operation_id: String },
}

impl From<rusqlite::Error> for SaveError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

impl SaveError {
    pub(crate) fn into_persistence(self) -> PersistenceError {
        match self {
            Self::Sql(error) => PersistenceError::Engine(error),
            Self::StaleRevision { expected, actual } => {
                PersistenceError::StaleRevision { expected, actual }
            }
            Self::OperationConflict { operation_id } => {
                PersistenceError::OperationConflict { operation_id }
            }
        }
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sql(error) => write!(f, "{error}"),
            Self::StaleRevision { expected, actual } => write!(
                f,
                "stale session revision: expected {expected}, durable revision is {actual}"
            ),
            Self::OperationConflict { operation_id } => {
                write!(
                    f,
                    "operation {operation_id} was reused with a different payload"
                )
            }
        }
    }
}

/// SHA-256 fingerprint of the authoritative commit payload (D3): it
/// detects an idempotency key reused for different content.
///
/// The fingerprint is deliberately O(1) in the session's size. It covers the
/// row checksum (working state), the transcript's tail identity, and the usage
/// upserts — enough to distinguish a replay from a different operation without
/// re-serializing the whole transcript, which `ThreadData` setter paths clone
/// in full. Preparation runs **before** the writer transaction.
fn commit_payload_digest(
    data: &crate::thread::ThreadData,
    usage_upserts: &[nuo_protocol::RequestUsageRecord],
) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(data.id.as_bytes());
    hasher.update([0u8]);
    hasher.update(data.generation.as_bytes());
    hasher.update([0u8]);
    hasher.update(data.updated_at.to_le_bytes());
    hasher.update(data.round_counter.to_le_bytes());
    hasher.update(data.checksum.unwrap_or(0).to_le_bytes());
    hasher.update((data.transcript.entries.len() as u64).to_le_bytes());
    if let Some(last) = data.transcript.entries.last() {
        hasher.update(last.id.as_bytes());
        hasher.update(last.seq.to_le_bytes());
    }
    let usage = serde_json::to_vec(usage_upserts)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    hasher.update(&usage);
    Ok(format!("{:x}", hasher.finalize()))
}

/// The durable revision for a session (D3). Absent means revision 0.
fn session_revision(conn: &Connection, session_id: &str) -> Result<u64> {
    conn.prepare_cached("SELECT revision FROM threads WHERE id=?1")?
        .query_row(params![session_id], |row| row.get::<_, i64>(0))
        .optional()
        .map(|revision| revision.unwrap_or(0).max(0) as u64)
}

/// The latest retained commit receipt for a session, if any. Receipts are
/// retained one-per-session: a later commit subsumes an earlier one, and a
/// replay only ever needs the most recent operation identity.
fn latest_commit_receipt(
    conn: &Connection,
    session_id: &str,
) -> Result<Option<(String, String, u64)>> {
    conn.prepare_cached(
        "SELECT operation_id, payload_hash, revision FROM commit_receipts
         WHERE thread_id=?1 ORDER BY revision DESC LIMIT 1",
    )?
    .query_row(params![session_id], |row| {
        let revision: i64 = row.get(2)?;
        Ok((row.get(0)?, row.get(1)?, revision.max(0) as u64))
    })
    .optional()
}

fn record_commit_receipt(
    conn: &Connection,
    session_id: &str,
    operation_id: &str,
    revision: u64,
    payload_hash: &str,
) -> Result<()> {
    conn.prepare_cached("DELETE FROM commit_receipts WHERE thread_id=?1 AND operation_id<>?2")?
        .execute(params![session_id, operation_id])?;
    conn.prepare_cached(
        "INSERT INTO commit_receipts(operation_id, thread_id, revision, payload_hash)
         VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(operation_id) DO UPDATE SET
             thread_id=excluded.thread_id, revision=excluded.revision, payload_hash=excluded.payload_hash",
    )?
    .execute(params![operation_id, session_id, revision as i64, payload_hash])?;
    Ok(())
}

// The read/merge/write must share an IMMEDIATE transaction: separate reader
// and writer calls lose updates even when each individual write is serialized.
fn persist_usage_records(
    conn: &Connection,
    entries: Vec<nuo_protocol::usage_stats::UsageStatRecord>,
) -> Result<()> {
    let tx = rusqlite::Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    for entry in entries {
        upsert_attempt(&tx, &entry)?;
    }
    tx.commit()
}

fn decode_json<T: serde::de::DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_str(value).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

/// Record one attempt under a thread, resolving its workspace bucket for the
/// usage ledger. Runtime path: a save forwards its usage upserts through here.
pub(crate) fn insert_usage_record_tx(
    conn: &Connection,
    session_id: &str,
    record: &nuo_protocol::RequestUsageRecord,
) -> Result<()> {
    if record.key.session_id != session_id {
        return Err(rusqlite::Error::InvalidParameterName(
            "usage belongs to another session".into(),
        ));
    }
    let root: Option<String> = conn
        .prepare_cached("SELECT workspace_root FROM thread_policies WHERE thread_id=?1")?
        .query_row([session_id], |r| r.get(0))
        .optional()?
        .flatten();
    let project = root
        .map(|p| nuo_host::paths::project_bucket_name(Path::new(&p)))
        .unwrap_or_default();
    let at = if record.started_at_ms > 0 {
        record.started_at_ms
    } else {
        unix_ms()
    };
    upsert_attempt(
        conn,
        &nuo_protocol::usage_stats::UsageStatRecord {
            day: nuo_protocol::usage_stats::day_key_from_epoch_ms(at),
            recorded_at_ms: at,
            project,
            record: record.clone(),
        },
    )?;
    Ok(())
}

/// Insert or update one usage attempt. The live settlement path refuses a
/// conflicting terminal record for the same attempt identity.
pub(crate) fn upsert_attempt(
    conn: &Connection,
    entry: &nuo_protocol::usage_stats::UsageStatRecord,
) -> Result<bool> {
    use nuo_protocol::{RequestUsageRecord, RequestUsageSource};
    let key = &entry.record.key;
    let previous: Option<String> = conn
        .prepare_cached("SELECT payload FROM usage_records WHERE session_id=?1 AND actor_id=?2 AND round=?3 AND turn=?4 AND attempt=?5")?
        .query_row(params![key.session_id,key.actor_id,key.round,key.turn,key.attempt], |r| r.get(0))
        .optional()?;
    if let Some(previous) = previous {
        let old: RequestUsageRecord = decode_json(&previous)?;
        if old == entry.record {
            return Ok(false);
        }
        if old.status.is_terminal() {
            if !entry.record.status.is_terminal() {
                return Ok(false);
            }
            if old.source == RequestUsageSource::Reported
                && entry.record.source != RequestUsageSource::Reported
            {
                return Ok(false);
            }
            if old.source == RequestUsageSource::Reported
                && entry.record.source == RequestUsageSource::Reported
            {
                // Allow repaired metadata, but never conflicting authoritative counts.
                if old.prompt_tokens != entry.record.prompt_tokens
                    || old.completion_tokens != entry.record.completion_tokens
                    || old.total_tokens != entry.record.total_tokens
                {
                    return Err(rusqlite::Error::InvalidParameterName(format!(
                        "conflicting reported usage for {:?}",
                        key
                    )));
                }
            }
        }
    }
    let payload = serde_json::to_string(&entry.record)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    conn.prepare_cached("UPDATE usage_clock SET revision=revision+1 WHERE id=1")?
        .execute([])?;
    let revision: i64 = conn
        .prepare_cached("SELECT revision FROM usage_clock WHERE id=1")?
        .query_row([], |r| r.get(0))?;
    conn.prepare_cached("INSERT INTO usage_records(session_id,actor_id,round,turn,attempt,payload,day,recorded_at_ms,project,revision)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
        ON CONFLICT(session_id,actor_id,round,turn,attempt) DO UPDATE SET payload=excluded.payload, revision=excluded.revision,
        project=CASE WHEN usage_records.project='' THEN excluded.project ELSE usage_records.project END")?
        .execute(params![key.session_id,key.actor_id,key.round,key.turn,key.attempt,payload,entry.day,entry.recorded_at_ms,entry.project,revision])?;
    conn.prepare_cached("INSERT INTO usage_dirty VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(session_id,actor_id,round,turn,attempt) DO UPDATE SET revision=excluded.revision")?
        .execute(params![key.session_id,key.actor_id,key.round,key.turn,key.attempt,revision])?;
    Ok(true)
}

/// Granularity of a `SaveSession` commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveMode {
    /// Update only session metadata (`threads` working columns, `thread_policies`,
    /// optional usage upserts, and revision/receipt), without touching facts,
    /// branches, blob refs, FTS, `active_leaf`, or `transcript_generation` on update.
    MetadataOnly,
    /// Append delta facts above the durable watermark, escalating to `FullRewrite`
    /// on generation mismatch.
    Delta,
    /// Rewrite every branch, fact, blob reference, usage record, and FTS entry.
    FullRewrite,
}

/// Command variants dispatched to the single-writer persistence actor.
pub(crate) enum PersistenceCommand {
    /// Commit one already-prepared projection.
    ///
    /// The payload is a [`PreparedSave`], not a `ThreadData`: everything that
    /// is not SQL — the fact-graph projection, CAS offload (fsync), catalog
    /// summary, JSON encoding, payload fingerprint — happened on the caller's
    /// thread before this command was sent. The actor therefore only ever
    /// executes `BEGIN`/`INSERT`/`UPDATE`/`COMMIT`.
    SaveSession {
        prepared: Box<PreparedSave>,
        /// The committed session revision (D3); a replay returns the
        /// original receipt rather than a second revision.
        ack: oneshot::Sender<Result<u64, PersistenceError>>,
    },
    UpsertSession {
        record: ThreadRecord,
        ack: oneshot::Sender<Result<(), PersistenceError>>,
    },
    DeleteSession {
        session_id: String,
        ack: oneshot::Sender<Result<bool, PersistenceError>>,
    },
    RenameSession {
        session_id: String,
        title: Option<String>,
        manual: bool,
        ack: oneshot::Sender<Result<bool, PersistenceError>>,
    },
    ProjectUsage {
        ack: oneshot::Sender<Result<usize, PersistenceError>>,
    },
    RecordUsageStats {
        entries: Vec<nuo_protocol::usage_stats::UsageStatRecord>,
        ack: Option<oneshot::Sender<Result<(), PersistenceError>>>,
    },
    SetKV {
        key: String,
        value: String,
        ack: oneshot::Sender<Result<(), PersistenceError>>,
    },
    /// One workspace-trust decision, one statement (`[INV-SEC-31]`).
    UpsertWorkspaceTrustGrant {
        workspace_key: String,
        domain: String,
        effect: crate::db::workspace_trust::TrustEffect,
        digest: String,
        expires_at_s: u64,
        decided_at_s: u64,
        ack: oneshot::Sender<Result<(), PersistenceError>>,
    },
    DeleteWorkspaceTrustGrants {
        workspace_key: String,
        ack: oneshot::Sender<Result<bool, PersistenceError>>,
    },
    DeleteKV {
        key: String,
        ack: oneshot::Sender<Result<bool, PersistenceError>>,
    },
    RecordInputHistory {
        entry: nuo_protocol::HistoryEntry,
        dedup: bool,
        ack: Option<oneshot::Sender<Result<(), PersistenceError>>>,
    },
    SaveInputHistory {
        entries: Vec<nuo_protocol::HistoryEntry>,
        dedup: bool,
        ack: oneshot::Sender<Result<(), PersistenceError>>,
    },
    ClearInputHistory {
        ack: oneshot::Sender<Result<(), PersistenceError>>,
    },
    DeleteInputHistoryEntry {
        text: String,
        created_at_ms: u64,
        ack: Option<oneshot::Sender<Result<usize, PersistenceError>>>,
    },
    /// Rebuild the writer generation from scratch: stop the live
    /// writer — a clean engine close checkpoints any live WAL back into the
    /// main database — then open a fresh generation, which recreates the
    /// on-disk `-wal`/`-shm` pair.
    ///
    /// The one cure for a wedged on-disk WAL state (e.g. the `-wal`/`-shm`
    /// files being removed under a live writer): fresh read-only reader
    /// opens fail until the engine is rebuilt, while the old writer keeps
    /// serving into the unlinked inode. Supervisor-only: this command is
    /// intercepted before any writer forwarding, so it must never be
    /// observed by [`PersistenceCommand::execute`].
    RebuildEngine {
        ack: oneshot::Sender<Result<(), PersistenceError>>,
    },
    /// Retire the current writer generation with a deterministic handshake:
    /// the ack resolves only **after** the engine is closed (its clean close
    /// checkpoints the WAL into the main database). This is what lets the
    /// supervisor's [`PersistenceCommand::RebuildEngine`] open the fresh
    /// generation without racing the wedged engine — a concurrent open
    /// against a live wedged WAL fails with a SQLite disk I/O error.
    /// Internal: sent by the supervisor through the writer channel only,
    /// never through the front door.
    RetireEngine { ack: oneshot::Sender<()> },
    /// Upsert a role+workspace permission rule (`allow` or `revoked`).
    UpsertPermissionRule {
        target: permissions::PermissionScopeTarget,
        tool: String,
        scope: String,
        effect: permissions::PermissionRuleEffect,
        now_ms: i64,
        ack: oneshot::Sender<Result<(), PersistenceError>>,
    },
    /// Clear all `allow` rules in a role+workspace scope and mark active rules `revoked`.
    ClearPermissionRules {
        target: permissions::PermissionScopeTarget,
        active_rules: Vec<(String, String)>,
        now_ms: i64,
        ack: oneshot::Sender<Result<(), PersistenceError>>,
    },
    /// Fire-and-forget update of `last_used_ms` when a persisted permission rule hits.
    TouchPermissionRuleLastUsed {
        target: permissions::PermissionScopeTarget,
        tool: String,
        scope: String,
        now_ms: i64,
    },

    /// Test-only: the writer acks and then exits its loop, simulating actor
    /// death so the supervisor's respawn path is exercisable (D6).
    #[cfg(test)]
    #[allow(dead_code)]
    Die { ack: oneshot::Sender<()> },
    /// Test-only: apply a session commit and then exit the loop **without
    /// acknowledging** — simulating death after the commit but before its ack
    /// (D3 verification gate: an unknown outcome is resolved by
    /// operation identity, never assumed uncommitted).
    #[cfg(test)]
    #[allow(dead_code)]
    SaveSessionThenDie { prepared: Box<PreparedSave> },
}

/// Run one engine call, catching handler panics (D1).
fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T, PersistenceError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(res) => res.map_err(PersistenceError::Engine),
        Err(panic) => Err(PersistenceError::Poisoned(panic_message(&panic))),
    }
}

/// Flatten a typed [`PersistenceError`] back to the engine error that
/// [`guarded`] expects.
///
/// The workspace-journal helpers return the public error type so direct
/// (non-actor) callers get a precise failure. The actor's handler runs them
/// Run one session commit, catching handler panics and preserving the typed
/// D3 refusals (`StaleRevision` / `OperationConflict`) instead of
/// flattening them into `Engine`.
fn guarded_save<T>(
    f: impl FnOnce() -> std::result::Result<T, SaveError>,
) -> Result<T, PersistenceError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(res) => res.map_err(SaveError::into_persistence),
        Err(panic) => Err(PersistenceError::Poisoned(panic_message(&panic))),
    }
}

fn panic_message(panic: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = panic.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = panic.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Asynchronous handle for interacting with the supervised single-writer
/// persistence actor without blocking the Tokio runtime.
///
/// The front door and the health channel survive writer death: a respawned
/// writer is reachable through the same handle, so no call site changes on
/// recovery. Clone freely; dropping the last clone shuts the supervisor down.
#[derive(Clone)]
pub struct PersistenceHandle {
    supervisor: mpsc::Sender<PersistenceCommand>,
    health: watch::Receiver<WriterHealth>,
    db_path: PathBuf,
    shards: Arc<shards::ContentShardPool>,
    blob_store: Option<BlobStore>,
    startup_error: Option<Arc<str>>,
    readers: Arc<tokio::sync::Semaphore>,
    reader_pool: Arc<ReaderPool>,
    reader_ages: Arc<ReaderAges>,
    /// Consecutive fresh-reader open failures (reader wedge
    /// detection). Reset on every successful open; crossing
    /// [`READER_REBUILD_FAILURE_THRESHOLD`] requests exactly one
    /// `RebuildEngine` until the next success clears the latch.
    reader_open_failures: Arc<std::sync::atomic::AtomicUsize>,
    rebuild_requested: Arc<std::sync::atomic::AtomicBool>,
}

/// Reader-pool capacity (one lease per read session).
///
/// 32 concurrent snapshots is sized for "every hosted session is doing a read
/// at once" with headroom for control-plane queries. Each lease is a real
/// read-only connection, so this is also the ceiling on open file handles the
/// pool can add to the process.
const READER_POOL_CAPACITY: usize = 32;

/// How long a reader checkout waits for a free lease before reporting
/// exhaustion.
///
/// A read that waits briefly and succeeds is strictly better than one that
/// fails instantly: every caller treats a reader error as "no rows", so an
/// instant refusal silently turns contention into missing data. The budget is
/// short enough that a genuinely wedged pool still reports failure promptly.
const READER_LEASE_WAIT: std::time::Duration = std::time::Duration::from_millis(750);

/// Maximum number of idle read-only SQLite connections kept warm with their
/// `prepare_cached` statement caches intact.
const READER_IDLE_POOL_CAPACITY: usize = 8;

/// Pool of idle read-only connections, keyed by engine rebuild generation so a
/// `RebuildEngine` cleanly invalidates pre-rebuild handles.
#[derive(Default)]
pub(crate) struct ReaderPool {
    idle: std::sync::Mutex<Vec<PooledReader>>,
    generation: std::sync::atomic::AtomicU64,
}

struct PooledReader {
    conn: Connection,
    generation: u64,
}

impl ReaderPool {
    fn current_generation(&self) -> u64 {
        self.generation.load(std::sync::atomic::Ordering::Acquire)
    }

    fn invalidate(&self) {
        self.generation
            .fetch_add(1, std::sync::atomic::Ordering::Release);
        self.idle.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn try_pop(&self, generation: u64) -> Option<Connection> {
        let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
        while let Some(entry) = idle.pop() {
            if entry.generation == generation {
                return Some(entry.conn);
            }
        }
        None
    }

    fn release(&self, conn: Connection, generation: u64) {
        if self.current_generation() != generation {
            return;
        }
        // Ending the DEFERRED read transaction immediately frees the WAL read
        // mark so idle pooled connections never pin the WAL or block TRUNCATE.
        if conn.execute_batch("ROLLBACK").is_err() {
            return;
        }
        let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
        if self.current_generation() == generation && idle.len() < READER_IDLE_POOL_CAPACITY {
            idle.push(PooledReader { conn, generation });
        }
    }
}

/// Consecutive fresh-reader open failures tolerated before the handle asks
/// the supervisor to rebuild the engine (reader-wedge self-heal).
/// Three: low enough to heal within one user-visible interaction burst (the
/// trust gate polls several reads per snapshot), high enough that a single
/// transient open failure never tears down a healthy writer generation.
const READER_REBUILD_FAILURE_THRESHOLD: usize = 3;

/// Live reader registrations for the D7 measurement contract: a
/// long-lived reader snapshot is what pins the WAL, so its age is the useful
/// pressure signal. Keyed by a monotonic id so each `DbReader`'s drop guard
/// removes exactly its own entry.
#[derive(Debug, Default)]
struct ReaderAges {
    ages: std::sync::Mutex<std::collections::BTreeMap<u64, Instant>>,
    next_id: std::sync::atomic::AtomicU64,
}

impl ReaderAges {
    fn register(&self) -> u64 {
        let id = self
            .next_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.ages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Instant::now());
        id
    }

    fn release(&self, id: u64) {
        self.ages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }

    fn active(&self) -> usize {
        self.ages.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    fn oldest_age(&self) -> Option<Duration> {
        self.ages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .min()
            .map(Instant::elapsed)
    }
}

/// Releases a reader's registration when its snapshot is dropped.
struct ReaderAgeGuard {
    reader_ages: Arc<ReaderAges>,
    id: u64,
}

impl Drop for ReaderAgeGuard {
    fn drop(&mut self) {
        self.reader_ages.release(self.id);
    }
}

/// A storage-observability snapshot (D7 measurement contract):
/// WAL growth and reader age are what decide whether checkpointing can make
/// progress. Recorded without prompt contents or credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageMetrics {
    pub main_bytes: u64,
    pub wal_bytes: u64,
    pub active_readers: usize,
    pub reader_capacity: usize,
    /// Age of the oldest active reader snapshot. A large age means the WAL
    /// cannot be reclaimed.
    pub oldest_reader_ms: Option<u64>,
}

static GLOBAL_HANDLE: std::sync::Mutex<Option<PersistenceHandle>> = std::sync::Mutex::new(None);

struct RegisteredOwner {
    supervisor: mpsc::WeakSender<PersistenceCommand>,
    health: watch::Receiver<WriterHealth>,
    shards: Arc<shards::ContentShardPool>,
    blob_store: Option<BlobStore>,
    readers: Arc<tokio::sync::Semaphore>,
    reader_pool: Arc<ReaderPool>,
    reader_ages: Arc<ReaderAges>,
    reader_open_failures: Arc<std::sync::atomic::AtomicUsize>,
    rebuild_requested: Arc<std::sync::atomic::AtomicBool>,
    lease: std::sync::Weak<nuo_host::lock::ProcessLock>,
}

static OWNERS: OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, RegisteredOwner>>> =
    OnceLock::new();

fn database_identity(path: &Path) -> std::result::Result<PathBuf, String> {
    if path.exists() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if std::fs::metadata(path).map_err(|e| e.to_string())?.nlink() != 1 {
                return Err("hard-linked databases are not supported".into());
            }
        }
        return path.canonicalize().map_err(|e| e.to_string());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    Ok(parent
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join(path.file_name().ok_or("database path has no filename")?))
}
