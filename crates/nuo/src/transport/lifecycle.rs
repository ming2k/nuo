//! Discovery, spawn, liveness, stop, and diagnostics.

use super::control::control_with_reply_with_timeout;
use super::*;

const LIVENESS_TIMEOUT: Duration = Duration::from_millis(500);
const SERVER_START_TIMEOUT: Duration = Duration::from_secs(10);
const SERVER_START_POLL: Duration = Duration::from_millis(100);
/// How long [`discover`] waits for another client's in-flight spawn to publish
/// its discovery record, and how often it re-reads it. Ten 20 ms polls: the
/// record follows the listener binds immediately, so this is slack for
/// scheduling, not a timeout anyone should normally reach.
const DISCOVER_SPAWN_POLL: Duration = Duration::from_millis(20);
const DISCOVER_SPAWN_POLLS: usize = 10;
/// Attach first-frame liveness deadline.
///
/// `[INV-ATTACH-03]` (ADR-0133): the server acknowledges with `Welcome` before
/// any store load, harness build, skill scan, hook, or credential work. This is
/// therefore a liveness deadline, not a completion deadline — a timeout means
/// the server never spoke, not that a session is slow.
pub(super) const ATTACH_ACK_TIMEOUT: Duration = Duration::from_secs(5);
/// Control verbs may stop/restart a server, so they keep a wider budget.
pub(super) const CONTROL_REPLY_TIMEOUT: Duration = Duration::from_secs(10);
/// Role-scoped history purge can delete thousands of rows and must wait for
/// each resident driver to unwind. It is a bounded server operation, but not a
/// 10-second one; the dedicated budget keeps a large legitimate purge from
/// looking like a dead peer.
const PURGE_REPLY_TIMEOUT: Duration = Duration::from_secs(600);
/// Stopping a scope waits for driver teardown and SessionEnd hooks.
const STOP_REPLY_TIMEOUT: Duration = Duration::from_secs(120);
/// The monitor stream's first snapshot is produced by a separate task.
pub(super) const MONITOR_FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const FALLBACK_GRACE: Duration = Duration::from_secs(15);

pub const DEFAULT_SERVER_PORT: u16 = 9800;

pub fn env_default_port() -> u16 {
    std::env::var("NUO_PORT")
        .ok()
        .and_then(|raw| raw.trim().parse::<u16>().ok())
        .unwrap_or(DEFAULT_SERVER_PORT)
}

/// Discover a live local server, if one is running.
///
/// Async by construction: every wait is a Tokio timer and every liveness probe
/// is a Tokio socket. The synchronous predecessor parked its calling thread —
/// `std::thread::sleep` while another client spawned, plus blocking `connect`
/// calls to test liveness — so any caller inside a runtime stalled a worker
/// thread (the render loop included) for up to ~700 ms.
///
/// Fast path first: a valid discovery record answers in one `read`. Only when
/// no record is readable *and* the instance lock is held does this wait, and
/// then only as long as a spawn is plausibly in flight.
pub async fn discover(_project_root: &Path) -> Option<ServerInfo> {
    let global_path = discovery::global_discovery_path();
    if let Some(info) = discover_at(&global_path).await {
        return Some(info);
    }

    // The record is published *after* both listeners bind, so a held lock with
    // no record means a spawn is in flight: give it a bounded moment.
    let lock_path = discovery::global_lock_path();
    if nuo_host::lock::ProcessLock::is_locked(&lock_path) {
        for _ in 0..DISCOVER_SPAWN_POLLS {
            tokio::time::sleep(DISCOVER_SPAWN_POLL).await;
            if let Some(info) = discover_at(&global_path).await {
                return Some(info);
            }
        }
    }

    if nuo_host::lock::ProcessLock::is_locked(&lock_path)
        && let Some(pid) = nuo_host::lock::ProcessLock::probe_holder(&lock_path)
        && is_process_alive(pid)
    {
        let local_endpoint = discovery::default_local_endpoint().ok();
        let local_connectable = match local_endpoint.as_ref() {
            Some(endpoint) => nuo_host::ipc::probe_async(endpoint).await.connectable,
            None => false,
        };

        let default_port = env_default_port();
        let tcp_addr = std::net::SocketAddr::from(([127, 0, 0, 1], default_port));
        let tcp_connectable =
            tokio::time::timeout(LIVENESS_TIMEOUT, tokio::net::TcpStream::connect(tcp_addr))
                .await
                .is_ok_and(|result| result.is_ok());

        if local_connectable || tcp_connectable {
            let recovered = ServerInfo {
                pid,
                process_birth_token: nuo_host::process::process_identity(pid)
                    .ok()
                    .map(|identity| identity.birth_token),
                port: default_port,
                token: None,
                project_root: String::new(),
                started_at: 0,
                uds_path: None,
                local_endpoint,
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
                grace_secs: None,
                protocol: Some(PROTOCOL_VERSION),
                image_digest: None,
                image_len: None,
            };
            tracing::info!(
                pid,
                "discover: recovered in-memory discovery record from live lock holder"
            );
            return Some(recovered);
        }
    }

    None
}

/// Read and validate the discovery record at `path`.
///
/// Async because liveness is proven by *connecting*, and the blocking form of
/// that parks the calling thread. This is the hot path — every client start and
/// every control verb comes through here — so a blocking probe cost a worker
/// thread up to [`LIVENESS_TIMEOUT`] per call.
pub(super) async fn discover_at(path: &Path) -> Option<ServerInfo> {
    let bytes = tokio::fs::read(path).await.ok()?;
    let info: ServerInfo = serde_json::from_slice(&bytes).ok()?;
    if !server_process_matches(&info) {
        return None;
    }
    if !is_alive(&info).await {
        return None;
    }
    Some(info)
}

fn server_process_matches(info: &ServerInfo) -> bool {
    nuo_host::process::process_identity(info.pid).is_ok_and(|identity| {
        info.process_birth_token
            .is_none_or(|expected| expected == identity.birth_token)
    })
}

/// Whether the advertised server still answers.
///
/// A completed connect is the signal; the stream is dropped at once rather
/// than spoken to.
async fn is_alive(info: &ServerInfo) -> bool {
    if !server_process_matches(info) {
        return false;
    }
    match info.effective_local_endpoint() {
        Some(endpoint) if nuo_host::ipc::probe_async(&endpoint).await.connectable => true,
        _ => {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], info.port));
            tokio::time::timeout(LIVENESS_TIMEOUT, tokio::net::TcpStream::connect(addr))
                .await
                .is_ok_and(|result| result.is_ok())
        }
    }
}

pub fn is_process_alive(pid: u32) -> bool {
    nuo_host::process::process_identity(pid).is_ok()
}

async fn wait_for_process_exit(
    identity: nuo_host::process::ProcessIdentity,
    timeout: Duration,
) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if !nuo_host::process::process_is_alive(identity) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    !nuo_host::process::process_is_alive(identity)
}

/// The **three-valued** compatibility verdict for a discovered server
/// (ADR-0283). `[INV-HANDOFF-01]`: a matching wire protocol is connectable
/// even when the server's image is stale.
pub fn compatibility(info: &ServerInfo) -> nuo_protocol::ServerCompatibility {
    nuo_protocol::compatibility(info, server_image_is_current(info))
}

/// Whether a discovered server may be attached at all: a wire protocol break is
/// the only fatal verdict (ADR-0283 `[INV-HANDOFF-01]`).
pub fn is_connectable(info: &ServerInfo) -> bool {
    compatibility(info).is_connectable()
}

/// Whether a connectable server is nonetheless running a stale image and
/// should be retired when it is provably idle (`[INV-HANDOFF-02]`).
pub fn needs_retirement(info: &ServerInfo) -> bool {
    compatibility(info).drift().is_some()
}

/// Probe whether a server is *provably idle*: no hosted thread is running,
/// blocked on a human, or recovering (ADR-0021 `[INV-IMG-03]`).
///
/// A failed or timed-out probe is **not** evidence of idleness: any error is
/// reported as `false`, so an unreachable server is never retired on a guess.
pub async fn is_idle(info: &ServerInfo) -> bool {
    let filter = nuo_protocol::ThreadFilter::default();
    match list_threads(info, filter).await {
        Ok(threads) => !threads.iter().any(|thread| thread.status.is_active()),
        Err(_) => false,
    }
}

/// Retire an idle drifted server, returning whether a replacement is needed.
///
/// `[INV-HANDOFF-02]` fixes the policy in one place:
///
/// - `Current` → reuse.
/// - `SoftDrift` → reuse **when busy** (the user's work is live and the frames
///   are compatible); retire and respawn only when provably idle.
/// - `ProtocolIncompatible` → always retire: the frames cannot be exchanged,
///   so leaving the old server alive would strand every client.
async fn resolve_existing(info: &ServerInfo, project_root: &Path) -> ExistingServer {
    match compatibility(info) {
        nuo_protocol::ServerCompatibility::Current => ExistingServer::Reuse(Box::new(info.clone())),
        nuo_protocol::ServerCompatibility::SoftDrift { reason } => {
            if is_idle(info).await {
                tracing::info!(
                    pid = info.pid,
                    ?reason,
                    "ensure_server: retiring idle drifted server"
                );
                terminate_existing_server(info).await;
                ExistingServer::Retired
            } else {
                tracing::info!(
                    pid = info.pid,
                    ?reason,
                    "ensure_server: server drift while busy; attaching without interruption"
                );
                ExistingServer::Reuse(Box::new(info.clone()))
            }
        }
        nuo_protocol::ServerCompatibility::ProtocolIncompatible { server_protocol } => {
            tracing::warn!(
                pid = info.pid,
                ?server_protocol,
                "ensure_server: retiring protocol-incompatible server"
            );
            let _ = project_root; // reserved for future scoped draining
            terminate_existing_server(info).await;
            ExistingServer::Retired
        }
    }
}

/// The outcome of reconciling a discovered server against this client.
#[derive(Debug)]
enum ExistingServer {
    /// The discovered server is usable as-is.
    Reuse(Box<ServerInfo>),
    /// The discovered server was retired and must be replaced.
    Retired,
}

pub async fn reload(info: &ServerInfo) -> Result<(), String> {
    if !versions_compatible(info) {
        return Err(
            "server/client version mismatch; `server reload` needs a compatible server".into(),
        );
    }
    control(info, ControlRequest::Reload).await
}

pub async fn open_tcp_listener(
    info: &ServerInfo,
    port: Option<u16>,
) -> Result<ServerEndpointsReport, String> {
    let reply = control_with_reply(info, ControlRequest::OpenTcpListener { port }).await?;
    serde_json::from_str(&reply).map_err(|e| format!("invalid server endpoints reply: {e}"))
}

pub async fn close_tcp_listener(info: &ServerInfo) -> Result<ServerEndpointsReport, String> {
    let reply = control_with_reply(info, ControlRequest::CloseTcpListener).await?;
    serde_json::from_str(&reply).map_err(|e| format!("invalid server endpoints reply: {e}"))
}

pub async fn get_server_endpoints(info: &ServerInfo) -> Result<ServerEndpointsReport, String> {
    let reply = control_with_reply(info, ControlRequest::GetServerEndpoints).await?;
    serde_json::from_str(&reply).map_err(|e| format!("invalid server endpoints reply: {e}"))
}

/// ADR-0129 [INV-USAGE-01]: Read the cross-session model usage report over the
/// session-free control plane, independent of any active thread.
pub async fn get_usage_stats(
    info: &ServerInfo,
    event_cap: usize,
) -> Result<nuo_protocol::usage_stats::UsageStatsReport, String> {
    let reply = control_with_reply(info, ControlRequest::GetUsageStats { event_cap }).await?;
    serde_json::from_str(&reply).map_err(|e| format!("invalid usage stats reply: {e}"))
}

/// The role-scoped history listing: durable rows plus live status.
pub async fn list_threads(
    info: &ServerInfo,
    filter: nuo_protocol::ThreadFilter,
) -> Result<Vec<nuo_protocol::MonitoredThread>, String> {
    let reply = control_with_reply(info, ControlRequest::ListThreads { filter }).await?;
    serde_json::from_str(&reply).map_err(|e| format!("invalid thread listing reply: {e}"))
}

/// Stop hosted threads without deleting their history.
pub async fn stop_threads(
    info: &ServerInfo,
    filter: Option<nuo_protocol::ThreadFilter>,
    ids: Vec<String>,
) -> Result<nuo_protocol::ThreadRemovalReport, String> {
    let reply = control_with_reply_with_timeout(
        info,
        ControlRequest::StopThreads { filter, ids },
        STOP_REPLY_TIMEOUT,
    )
    .await?;
    serde_json::from_str(&reply).map_err(|e| format!("invalid stop report: {e}"))
}

/// Permanently delete durable thread history in the selected scope.
pub async fn purge_threads(
    info: &ServerInfo,
    filter: Option<nuo_protocol::ThreadFilter>,
    ids: Vec<String>,
) -> Result<nuo_protocol::ThreadRemovalReport, String> {
    let reply = control_with_reply_with_timeout(
        info,
        ControlRequest::PurgeThreads { filter, ids },
        PURGE_REPLY_TIMEOUT,
    )
    .await?;
    serde_json::from_str(&reply).map_err(|e| format!("invalid purge report: {e}"))
}

pub async fn stop(info: &ServerInfo) -> Result<(), String> {
    let grace = info
        .grace_secs
        .map(Duration::from_secs)
        .unwrap_or(FALLBACK_GRACE);
    let target_identity = nuo_host::process::process_identity(info.pid).ok();
    if let (Some(expected), Some(actual)) = (
        info.process_birth_token,
        target_identity.map(|identity| identity.birth_token),
    ) && expected != actual
    {
        return Err(format!(
            "refusing to stop pid {}: discovery process identity is stale",
            info.pid
        ));
    }
    let mut stopped = target_identity.is_none();

    if let Some(identity) = target_identity
        && versions_compatible(info)
        && let Ok(Ok(())) = tokio::time::timeout(
            Duration::from_millis(1500),
            control(info, ControlRequest::Shutdown),
        )
        .await
    {
        stopped = wait_for_process_exit(identity, grace).await;
    }

    if !stopped {
        if let Some(identity) = target_identity {
            if nuo_host::process::request_termination(identity).is_ok() {
                stopped = wait_for_process_exit(identity, grace).await;
            }
            if !stopped && nuo_host::process::process_is_alive(identity) {
                let _ = nuo_host::process::force_terminate(identity);
                stopped = wait_for_process_exit(identity, Duration::from_millis(1000)).await;
            }
        } else {
            stopped = true;
        }
    }

    let gone = stopped
        || target_identity.is_none_or(|identity| !nuo_host::process::process_is_alive(identity));

    if gone
        && let Ok(_cleanup_lock) =
            nuo_host::lock::ProcessLock::acquire(&discovery::global_lock_path())
    {
        discovery::remove_if_matching_process(
            &discovery::global_discovery_path(),
            info.pid,
            info.process_birth_token,
        );
    }
    if gone {
        Ok(())
    } else {
        Err(format!("could not stop server (pid {})", info.pid))
    }
}

pub async fn stop_server(info: &ServerInfo) -> Result<(), String> {
    stop(info).await
}

pub fn startup_log_path() -> PathBuf {
    let dirs = nuo_host::paths::get();
    dirs.state_dir.join("log").join("server-startup.log")
}

/// Terminate an already-discovered server (graceful stop with takeover
/// escalation) and clean up its stale discovery record once gone.
async fn terminate_existing_server(info: &ServerInfo) {
    if info.pid == std::process::id() {
        return;
    }
    let stop_result = stop(info).await;
    let still_alive = match nuo_host::process::process_identity(info.pid) {
        Ok(identity) => info
            .process_birth_token
            .is_none_or(|expected| expected == identity.birth_token),
        Err(_) => false,
    };
    if (stop_result.is_err() || still_alive) && still_alive {
        tracing::warn!(
            pid = info.pid,
            error = ?stop_result.err(),
            "ensure_server: graceful stop did not terminate old server; escalating to takeover"
        );
        let _ = nuo_host::process::takeover_pid(
            info.pid,
            nuo_host::process::TakeoverOptions::default(),
        )
        .await;
    }
    let gone = match nuo_host::process::process_identity(info.pid) {
        Ok(identity) => info
            .process_birth_token
            .is_some_and(|expected| expected != identity.birth_token),
        Err(_) => true,
    };
    if gone {
        discovery::remove_if_matching_process(
            &discovery::global_discovery_path(),
            info.pid,
            info.process_birth_token,
        );
    }
}

/// Terminate any live process still holding the server instance lock or
/// database owner lock, and clear any matching stale discovery record.
async fn terminate_lock_holders() {
    let current_pid = std::process::id();
    let lock_path = discovery::global_lock_path();
    let db_lock_path = nuo_host::paths::get()
        .db_file()
        .with_extension("db.owner.lock");
    let mut candidate_pids = std::collections::HashSet::new();
    if nuo_host::lock::ProcessLock::is_locked(&lock_path)
        && let Some(holder_pid) = nuo_host::lock::ProcessLock::probe_holder(&lock_path)
        && holder_pid != current_pid
        && is_process_alive(holder_pid)
    {
        candidate_pids.insert(holder_pid);
    }
    if nuo_host::lock::ProcessLock::is_locked(&db_lock_path)
        && let Some(holder_pid) = nuo_host::lock::ProcessLock::probe_holder(&db_lock_path)
        && holder_pid != current_pid
        && is_process_alive(holder_pid)
    {
        candidate_pids.insert(holder_pid);
    }
    for holder_pid in candidate_pids {
        tracing::info!(
            holder_pid,
            "ensure_server: replacing conflicting server holding instance or database lock"
        );
        let _ = nuo_host::process::takeover_pid(
            holder_pid,
            nuo_host::process::TakeoverOptions::default(),
        )
        .await;
        if !is_process_alive(holder_pid) {
            discovery::remove_if_matching_process(
                &discovery::global_discovery_path(),
                holder_pid,
                None,
            );
        }
    }
}

/// Wait for a freshly spawned server child to publish a compatible discovery
/// record. If a lingering stale/old server record is observed while `child` is
/// still booting, terminate that stale PID and keep waiting instead of aborting
/// startup prematurely.
async fn wait_for_spawned_server(
    project_root: &Path,
    child: &mut tokio::process::Child,
) -> Result<ServerInfo, String> {
    wait_for_spawned_server_with(
        child,
        SERVER_START_TIMEOUT,
        SERVER_START_POLL,
        || discover(project_root),
        |stale| async move {
            terminate_existing_server(&stale).await;
        },
    )
    .await
}

pub(super) async fn wait_for_spawned_server_with<DFn, DFut, TFn, TFut>(
    child: &mut tokio::process::Child,
    timeout: Duration,
    poll_interval: Duration,
    mut probe_server: DFn,
    mut terminate_stale: TFn,
) -> Result<ServerInfo, String>
where
    DFn: FnMut() -> DFut,
    DFut: std::future::Future<Output = Option<ServerInfo>>,
    TFn: FnMut(ServerInfo) -> TFut,
    TFut: std::future::Future<Output = ()>,
{
    let spawned_pid = child.id();
    let deadline = std::time::Instant::now() + timeout;
    loop {
        tokio::time::sleep(poll_interval).await;
        if let Some(info) = probe_server().await {
            if compatibility(&info) == nuo_protocol::ServerCompatibility::Current {
                return Ok(info);
            }
            if spawned_pid.is_some_and(|pid| info.pid == pid) {
                return Err(incompatibility_error(&info));
            }
            // A lingering old server answered before the newly spawned server
            // finished taking over; terminate the old one and keep waiting.
            tracing::warn!(
                stale_pid = info.pid,
                spawned_pid = ?spawned_pid,
                "wait_for_spawned_server: observed lingering incompatible server; terminating and waiting for new server"
            );
            terminate_stale(info).await;
            continue;
        }
        if let Ok(Some(status)) = child.try_wait() {
            if let Some(info) = probe_server().await
                && compatibility(&info) == nuo_protocol::ServerCompatibility::Current
            {
                return Ok(info);
            }
            let log_text = std::fs::read_to_string(startup_log_path()).unwrap_or_default();
            let log_trimmed = log_text.trim();
            if !log_trimmed.is_empty() {
                return Err(format!(
                    "nuo server exited prematurely ({status}): {log_trimmed}"
                ));
            } else {
                return Err(format!("nuo server exited prematurely with {status}"));
            }
        }
        if std::time::Instant::now() > deadline {
            let log_text = std::fs::read_to_string(startup_log_path()).unwrap_or_default();
            let log_trimmed = log_text.trim();
            if !log_trimmed.is_empty() {
                return Err(format!(
                    "timed out waiting for nuo server to start: {log_trimmed}"
                ));
            }
            return Err("timed out waiting for nuo server to start".to_string());
        }
    }
}

async fn acquire_spawn_lock_async(
    spawn_lock_path: &Path,
    timeout: Duration,
) -> Option<nuo_host::lock::ProcessLock> {
    if let Ok(guard) = nuo_host::lock::ProcessLock::acquire(spawn_lock_path) {
        return Some(guard);
    }
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(SERVER_START_POLL).await;
        if let Ok(guard) = nuo_host::lock::ProcessLock::acquire(spawn_lock_path) {
            return Some(guard);
        }
    }
    None
}

pub async fn ensure_server(project_root: &Path) -> Result<ServerInfo, String> {
    ensure_server_explicit(project_root, None).await
}

pub async fn ensure_server_explicit(
    project_root: &Path,
    explicit_port: Option<u16>,
) -> Result<ServerInfo, String> {
    if let Some(info) = discover(project_root).await {
        match resolve_existing(&info, project_root).await {
            ExistingServer::Reuse(info) => return Ok(*info),
            ExistingServer::Retired => {}
        }
    }

    let spawn_lock_path = discovery::global_spawn_lock_path();
    let _spawn_guard = match nuo_host::lock::ProcessLock::acquire(&spawn_lock_path) {
        Ok(guard) => Some(guard),
        Err(_) => {
            // Another client is spawning. Poll for its discovery record, but
            // keep retrying the lock: abandon the wait the moment the holder
            // releases it, instead of burning the full 6 s budget even after
            // the spawning client has finished or died.
            let wait_deadline = tokio::time::Instant::now() + Duration::from_secs(6);
            let mut acquired = None;
            while tokio::time::Instant::now() < wait_deadline {
                tokio::time::sleep(SERVER_START_POLL).await;
                if let Some(info) = discover(project_root).await
                    && is_connectable(&info)
                {
                    return Ok(info);
                }
                if let Ok(guard) = nuo_host::lock::ProcessLock::acquire(&spawn_lock_path) {
                    acquired = Some(guard);
                    break;
                }
            }
            acquired
        }
    };

    if let Some(info) = discover(project_root).await {
        match resolve_existing(&info, project_root).await {
            ExistingServer::Reuse(info) => return Ok(*info),
            ExistingServer::Retired => {}
        }
    }

    terminate_lock_holders().await;

    let mut child = spawn_server(explicit_port)?;
    wait_for_spawned_server(project_root, &mut child).await
}

/// Unconditionally terminate any existing local server (old or current), spawn
/// a fresh detached server using `program` and `args`, and wait until the new
/// server is confirmed live and compatible.
pub async fn replace_and_spawn_server(
    project_root: &Path,
    program: &Path,
    args: &[String],
) -> Result<ServerInfo, String> {
    let spawn_lock_path = discovery::global_spawn_lock_path();
    let _spawn_guard = acquire_spawn_lock_async(&spawn_lock_path, Duration::from_secs(6)).await;

    if let Some(info) = discover(project_root).await {
        tracing::info!(
            pid = info.pid,
            "replace_and_spawn_server: terminating existing server before starting replacement"
        );
        terminate_existing_server(&info).await;
    }

    terminate_lock_holders().await;

    let mut child = spawn_server_with_args(program, args)?;
    wait_for_spawned_server(project_root, &mut child).await
}

fn spawn_server(explicit_port: Option<u16>) -> Result<tokio::process::Child, String> {
    let program = server_program();
    let mut args = vec![
        "server".to_string(),
        "start".to_string(),
        "--fg".to_string(),
    ];
    if let Some(port) = explicit_port {
        args.push("--port".to_string());
        args.push(port.to_string());
    }
    spawn_server_with_args(&program, &args)
}

fn spawn_server_with_args(
    program: &Path,
    args: &[String],
) -> Result<tokio::process::Child, String> {
    let mut command = tokio::process::Command::new(program);
    command.args(args);

    nuo_host::process::configure_server(&mut command);

    let log_path = startup_log_path();
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let stderr_sink = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
        .map_err(|e| format!("cannot open startup log {}: {e}", log_path.display()))?;

    command.stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::null());
    command.stderr(stderr_sink);

    command.spawn().map_err(|e| {
        format!(
            "failed to spawn {} {}: {e}",
            program.display(),
            args.join(" ")
        )
    })
}

pub(super) fn server_program() -> PathBuf {
    if let Some(program) = std::env::var_os("NUO_BIN").filter(|value| !value.is_empty()) {
        return PathBuf::from(program);
    }
    if let Ok(current) = std::env::current_exe() {
        let sibling_nuo = current.with_file_name(format!("nuo{}", std::env::consts::EXE_SUFFIX));
        if sibling_nuo.is_file() {
            return sibling_nuo;
        }
        let in_cargo_deps = current
            .parent()
            .and_then(|parent| parent.file_name())
            .is_some_and(|name| name == "deps");
        if !in_cargo_deps && current.is_file() {
            return current;
        }
    }
    PathBuf::from(format!("nuo{}", std::env::consts::EXE_SUFFIX))
}

/// Whether the running server's executable is still the resolved `nuo` core
/// image.
///
/// ADR-0021: when the record publishes a content digest, content is the only
/// authority; otherwise fall back to the Linux inode probe. A missing or
/// unreadable installed image is "no evidence", never drift.
pub fn server_image_is_current(info: &ServerInfo) -> bool {
    let expected = server_program();
    if !expected.is_file() {
        return true;
    }
    if let Some(published) = info.image_digest.as_deref() {
        let Some((len, digest)) = nuo_host::process::image_digest_len(&expected) else {
            return true;
        };
        let len_matches = info
            .image_len
            .is_none_or(|expected_len| expected_len == len);
        return len_matches && digest.eq_ignore_ascii_case(published);
    }
    nuo_host::process::process_image_matches_path(info.pid, &expected)
}

/// Check whether the discovered server is compatible with this client.
///
/// The image verdict is computed here (the side that owns process/filesystem
/// access) and handed to `nuo-protocol`, which only combines it with the
/// protocol and product-version signals.
pub fn versions_compatible(info: &ServerInfo) -> bool {
    nuo_protocol::version::versions_compatible(info, server_image_is_current(info))
}

/// The actionable error for a discovered-but-incompatible server.
pub fn incompatibility_error(info: &ServerInfo) -> String {
    nuo_protocol::version::incompatibility_error(info, server_image_is_current(info))
}

pub fn configure_server_detachment(command: &mut std::process::Command) {
    nuo_host::process::configure_server_std(command);
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ServerDiagnostics {
    /// Active sandbox posture (`production`, `dev (...)`, or `isolated (NUO_HOME)`)
    /// (ADR-0295 `[INV-DEV-04]`).
    #[serde(default)]
    pub sandbox: String,
    pub instance_dir: PathBuf,
    pub default_port: u16,
    pub discovery_path: PathBuf,
    pub discovery_record: Option<ServerInfo>,
    pub discovery_valid: bool,
    pub lock_path: PathBuf,
    pub lock_held: bool,
    pub lock_holder_pid: Option<u32>,
    pub lock_holder_alive: bool,
    pub local_endpoint: Option<nuo_host::ipc::LocalEndpoint>,
    pub local_endpoint_exists: bool,
    pub local_endpoint_connectable: bool,
    pub tcp_port: u16,
    pub tcp_listening: bool,
    /// `true` when diagnostics attempted a bounded `Wire::Hello` probe against
    /// a compatible live endpoint. If `live_probe_attempted && live_phase.is_none()`,
    /// the socket accepted a connection but failed to answer `Hello`.
    #[serde(default)]
    pub live_probe_attempted: bool,
    /// Live server lifecycle phase reported by a bounded `Wire::Hello` probe
    /// (ADR-0266 `[INV-SRVPHASE-08]`). `None` if no live server answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_phase: Option<ServerPhase>,
    /// Live durability-health state reported by the `Wire::Hello` probe.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_persistence_health: Option<nuo_protocol::PersistenceHealth>,
    pub startup_log_path: PathBuf,
    pub last_startup_log: Option<String>,
    pub installed_image: Option<PathBuf>,
    pub installed_image_digest: Option<String>,
    pub server_image_digest: Option<String>,
    pub server_image_current: bool,
    pub recent_events: Vec<nuo_host::diagnostics::DiagnosticEvent>,
}

/// Bounded `Wire::Hello` probe used by [`diagnose_server`] so diagnostics
/// report the server's actual [`ServerPhase`] and [`nuo_protocol::PersistenceHealth`]
/// instead of inferring health from socket reachability alone
/// (ADR-0266 `[INV-SRVPHASE-08]`).
async fn probe_live_hello(
    info: &ServerInfo,
) -> Option<(ServerPhase, Option<nuo_protocol::PersistenceHealth>)> {
    const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
    let fut = async {
        let (mut sink, mut source) = super::attach::dial_local_wire(info).await.ok()?;
        let hello = super::attach::exchange_hello(&mut sink, &mut source, None)
            .await
            .ok()?;
        Some((hello.phase, hello.persistence_health))
    };
    tokio::time::timeout(PROBE_TIMEOUT, fut)
        .await
        .ok()
        .flatten()
}

pub async fn diagnose_server() -> ServerDiagnostics {
    let discovery_path = discovery::global_discovery_path();
    let validated_record = discover_at(&discovery_path).await;
    let discovery_valid = validated_record.is_some();
    let raw_record: Option<ServerInfo> = tokio::fs::read(&discovery_path)
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let lock_path = discovery::global_lock_path();
    let lock_held = nuo_host::lock::ProcessLock::is_locked(&lock_path);
    let lock_holder_pid = nuo_host::lock::ProcessLock::probe_holder(&lock_path);
    let lock_holder_alive = lock_holder_pid.map(is_process_alive).unwrap_or(false);

    let local_endpoint = raw_record
        .as_ref()
        .and_then(discovery::Discovery::effective_local_endpoint)
        .or_else(|| discovery::default_local_endpoint().ok());
    let local_probe = match local_endpoint.as_ref() {
        Some(endpoint) => nuo_host::ipc::probe_async(endpoint).await,
        None => Default::default(),
    };

    let default_port = env_default_port();
    let port = validated_record
        .as_ref()
        .map(|d| d.port)
        .or_else(|| raw_record.as_ref().map(|d| d.port))
        .unwrap_or(default_port);

    let tcp_listening = if port > 0 {
        let tcp_addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        tokio::time::timeout(
            Duration::from_millis(200),
            tokio::net::TcpStream::connect(tcp_addr),
        )
        .await
        .is_ok_and(|res| res.is_ok())
    } else {
        false
    };

    let (live_probe_attempted, live_phase, live_persistence_health) =
        match validated_record.as_ref() {
            Some(info) if versions_compatible(info) => match probe_live_hello(info).await {
                Some((phase, health)) => (true, Some(phase), health),
                None => (true, None, None),
            },
            _ => (false, None, None),
        };

    let startup_log = startup_log_path();
    let last_startup_log = tokio::fs::read_to_string(&startup_log)
        .await
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let installed_image = server_program();
    let installed_image = installed_image.is_file().then_some(installed_image);
    let installed_image_digest = installed_image
        .as_ref()
        .and_then(|p| nuo_host::process::image_digest_len(p).map(|(_, d)| d));
    let discovery_record = validated_record.or(raw_record);
    let server_image_digest = discovery_record
        .as_ref()
        .and_then(|r| r.image_digest.clone());
    let server_image_current = discovery_record
        .as_ref()
        .is_none_or(server_image_is_current);

    ServerDiagnostics {
        sandbox: crate::dev_env::current().diagnostic_label(),
        instance_dir: discovery::instance_dir(),
        default_port,
        discovery_path,
        discovery_record,
        discovery_valid,
        lock_path,
        lock_held,
        lock_holder_pid,
        lock_holder_alive,
        local_endpoint,
        local_endpoint_exists: local_probe.exists,
        local_endpoint_connectable: local_probe.connectable,
        tcp_port: port,
        tcp_listening,
        live_probe_attempted,
        live_phase,
        live_persistence_health,
        startup_log_path: startup_log,
        last_startup_log,
        installed_image,
        installed_image_digest,
        server_image_digest,
        server_image_current,
        recent_events: nuo_host::diagnostics::recent_events(8),
    }
}
