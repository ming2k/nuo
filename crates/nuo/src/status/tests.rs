use super::*;
use nuo_protocol::ThreadOrigin;

fn row(id: &str, status: ThreadActivity) -> MonitoredThread {
    MonitoredThread {
        id: id.into(),
        title: Some("refactor the parser".into()),
        overview: "refactor the parser".into(),
        created_at: 1,
        updated_at: 100,
        message_count: 12,
        status,
        hosting: ThreadHosting::Hosted,
        round: 3,
        turn: Some(1),
        output_tokens: 1_240,
        elapsed_ms: 83_000,
        current_tool: Some("execute_command".into()),
        activity: Some("waiting for model".into()),
        context_tokens: Some(48_200),
        note: None,
        project_root: "/tmp/project".into(),
        role: "developer".into(),
        parent_id: None,
        origin: ThreadOrigin::default(),
        digest: None,
    }
}

fn snapshot(rows: Vec<MonitoredThread>) -> MonitorSnapshot {
    MonitorSnapshot {
        server_id: "srv-test-1".into(),
        server_phase: nuo_protocol::ServerPhase::Ready,
        project_root: "/home/u/proj".into(),
        server_started_at: 50,
        threads: rows,
        tasks: Vec::new(),
        persistence_health: None,
        storage: None,
    }
}

#[test]
fn table_renders_server_tasks_section() {
    let mut snap = snapshot(Vec::new());
    snap.tasks = vec![nuo_protocol::MonitoredTask {
        id: "task_abc12345".into(),
        label: "rehost:svc_old".into(),
        spec: "npm run dev".into(),
        state: nuo_protocol::JobState::Ready {
            started_at_ms: 0,
            ready_at_ms: 0,
        },
        owner_session: None,
        created_at_ms: 100,
        completed_at_ms: None,
        latest_output: Some("listening on :3000".into()),
        log_path: None,
    }];
    let text = table(&snap);
    assert!(text.contains("1 server task(s)"), "{text}");
    assert!(text.contains("ready"), "{text}");
    assert!(text.contains("rehost:svc_old"), "{text}");
    assert!(text.contains("listening on :3000"), "{text}");
}

#[test]
fn empty_snapshot_reports_all_quiet() {
    let text = table(&snapshot(Vec::new()));
    assert!(text.contains("all quiet"), "{text}");
    assert!(text.contains("/home/u/proj"), "{text}");
}

#[test]
fn table_renders_status_round_and_detail() {
    let text = table(&snapshot(vec![row(
        "abcdef123456",
        ThreadActivity::Running,
    )]));
    assert!(text.contains("abcdef12"), "{text}");
    assert!(text.contains("running"), "{text}");
    assert!(text.contains("3 › 1"), "{text}");
    assert!(text.contains("tool execute_command"), "{text}");
    assert!(text.contains("1m23s"), "{text}");
    assert!(text.contains("ctx 48.2k"), "{text}");
}

#[test]
fn blocked_row_shows_its_note() {
    let mut blocked = row("zz", ThreadActivity::NeedsApproval);
    blocked.current_tool = None;
    blocked.note = Some("permission: write_file".into());
    let text = table(&snapshot(vec![blocked]));
    assert!(text.contains("needs-approval"), "{text}");
    assert!(text.contains("permission: write_file"), "{text}");
    // The note wins over the raw activity string for blocked rows.
    assert!(!text.contains("waiting for model"), "{text}");
}

#[test]
fn upsert_replaces_in_place_and_sorts_by_recency() {
    let mut rows = vec![row("a", ThreadActivity::Running)];
    let mut newer = row("b", ThreadActivity::Idle);
    newer.updated_at = 200;
    upsert_session_row(&mut rows, newer);
    assert_eq!(rows[0].id, "b");
    let mut updated = row("b", ThreadActivity::Failed);
    updated.updated_at = 300;
    upsert_session_row(&mut rows, updated);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].status, ThreadActivity::Failed);
}

#[test]
fn elapsed_formats_progressively() {
    assert_eq!(fmt_elapsed(0), "–");
    assert_eq!(fmt_elapsed(9_000), "9s");
    assert_eq!(fmt_elapsed(83_000), "1m23s");
    assert_eq!(fmt_elapsed(3_900_000), "1h05m");
}

fn base_diag() -> ServerDiagnostics {
    ServerDiagnostics {
        sandbox: "production".to_string(),
        instance_dir: std::path::PathBuf::from("/run/user/1000/nuo"),
        default_port: 9800,
        discovery_path: std::path::PathBuf::from("/run/user/1000/nuo/server.json"),
        discovery_record: None,
        discovery_valid: true,
        lock_path: std::path::PathBuf::from("/run/user/1000/nuo/server.lock"),
        lock_held: false,
        lock_holder_pid: None,
        lock_holder_alive: false,
        local_endpoint: Some(nuo_host::ipc::LocalEndpoint::UnixSocket(
            std::path::PathBuf::from("/run/user/1000/nuo/server.sock"),
        )),
        local_endpoint_exists: false,
        local_endpoint_connectable: false,
        tcp_port: 9800,
        tcp_listening: false,
        live_probe_attempted: false,
        live_phase: None,
        live_persistence_health: None,
        startup_log_path: std::path::PathBuf::from("/tmp/startup.log"),
        last_startup_log: None,
        installed_image: None,
        installed_image_digest: None,
        server_image_digest: None,
        server_image_current: true,
        recent_events: Vec::new(),
    }
}

#[test]
fn diagnostics_flag_rebuilt_binary_drift() {
    // ADR-0021: a live record whose published hash differs from the
    // installed image must be surfaced as rebuilt-binary drift, taking
    // precedence over the generic "healthy" line.
    let diag = ServerDiagnostics {
        discovery_record: Some(client::ServerInfo {
            pid: 12345,
            version: Some("0.25.1".to_string()),
            protocol: Some(1),
            image_digest: Some("aa".repeat(32)),
            ..Default::default()
        }),
        discovery_valid: true,
        tcp_listening: true,
        lock_held: true,
        lock_holder_pid: Some(12345),
        lock_holder_alive: true,
        installed_image: Some(std::path::PathBuf::from("/usr/bin/nuo")),
        installed_image_digest: Some("bb".repeat(32)),
        server_image_digest: Some("aa".repeat(32)),
        server_image_current: false,
        ..base_diag()
    };
    let text = format_diagnostics(&diag);
    assert!(text.contains("Rebuilt-binary drift"), "{text}");
    assert!(text.contains("Core Image:"), "{text}");
    assert!(text.contains("REBUILT/STALE"), "{text}");
    assert!(!text.contains("running and healthy"), "{text}");
}

#[test]
fn diagnostics_formatter_renders_healthy_state() {
    let diag = ServerDiagnostics {
        discovery_record: Some(client::ServerInfo {
            pid: 12345,
            process_birth_token: None,
            port: 9800,
            token: None,
            project_root: String::new(),
            started_at: 1000,
            uds_path: Some(std::path::PathBuf::from("/run/user/1000/nuo/server.sock")),
            local_endpoint: None,
            version: Some("0.25.1".to_string()),
            grace_secs: Some(10),
            protocol: None,
            ..Default::default()
        }),
        discovery_valid: true,
        lock_held: true,
        lock_holder_pid: Some(12345),
        lock_holder_alive: true,
        local_endpoint_exists: true,
        local_endpoint_connectable: true,
        tcp_listening: true,
        ..base_diag()
    };
    let text = format_diagnostics(&diag);
    assert!(text.contains("PID 12345"), "{text}");
    assert!(text.contains("HELD by PID 12345"), "{text}");
    assert!(text.contains("Server is running and healthy"), "{text}");
    // The instance scope line leads the report.
    assert!(text.contains("Instance:"), "{text}");
    assert!(text.contains("default port 9800"), "{text}");
}

#[test]
fn diagnostics_formatter_renders_client_bound_zero_tcp_healthy_state() {
    // ADR-0033 & ADR-0045: an interactive client-bound server binds only local UDS (port 0,
    // zero TCP listeners) and must be recognized as healthy rather than unresponsive.
    let diag = ServerDiagnostics {
        discovery_record: Some(client::ServerInfo {
            pid: 12345,
            port: 0,
            started_at: 1000,
            uds_path: Some(std::path::PathBuf::from("/run/user/1000/nuo/server.sock")),
            version: Some("0.25.1".to_string()),
            ..Default::default()
        }),
        discovery_valid: true,
        lock_held: true,
        lock_holder_pid: Some(12345),
        lock_holder_alive: true,
        local_endpoint_exists: true,
        local_endpoint_connectable: true,
        tcp_port: 0,
        tcp_listening: false,
        ..base_diag()
    };
    let text = format_diagnostics(&diag);
    assert!(text.contains("PID 12345"), "{text}");
    assert!(
        text.contains("TCP: disabled (zero-attack-surface client-bound posture)"),
        "{text}"
    );
    assert!(
        text.contains("Server is running and healthy (client-bound local IPC)"),
        "{text}"
    );
}

#[test]
fn diagnostics_formatter_surfaces_initializing_failed_and_degraded_honestly() {
    let base_live = || ServerDiagnostics {
        discovery_record: Some(client::ServerInfo {
            pid: 12345,
            port: 0,
            started_at: 1000,
            uds_path: Some(std::path::PathBuf::from("/run/user/1000/nuo/server.sock")),
            version: Some("0.25.1".to_string()),
            ..Default::default()
        }),
        discovery_valid: true,
        lock_held: true,
        lock_holder_pid: Some(12345),
        lock_holder_alive: true,
        local_endpoint_exists: true,
        local_endpoint_connectable: true,
        tcp_port: 0,
        tcp_listening: false,
        ..base_diag()
    };

    let init_diag = ServerDiagnostics {
        live_phase: Some(nuo_protocol::ServerPhase::initializing_with(
            nuo_protocol::ServerInitStage::Storage,
            Some(nuo_protocol::StorageInitDetail::BackingUp { target_version: 9 }),
            None,
        )),
        ..base_live()
    };
    let init_text = format_diagnostics(&init_diag);
    assert!(
        init_text.contains("Server is initializing (backing up database before v9)"),
        "{init_text}"
    );
    assert!(!init_text.contains("running and healthy"), "{init_text}");

    let failed_diag = ServerDiagnostics {
        live_phase: Some(nuo_protocol::ServerPhase::Failed {
            code: Some("storage_init_failed".into()),
            message: "checksum mismatch".into(),
        }),
        ..base_live()
    };
    let failed_text = format_diagnostics(&failed_diag);
    assert!(
        failed_text.contains("Server startup failed: checksum mismatch"),
        "{failed_text}"
    );
    assert!(
        !failed_text.contains("running and healthy"),
        "{failed_text}"
    );

    let degraded_diag = ServerDiagnostics {
        live_phase: Some(nuo_protocol::ServerPhase::Ready),
        live_persistence_health: Some(nuo_protocol::PersistenceHealth::Down {
            attempt: 5,
            since_ms: 1_700_000_000_000,
            error: "disk full".into(),
        }),
        ..base_live()
    };
    let degraded_text = format_diagnostics(&degraded_diag);
    assert!(
        degraded_text.contains("Server is running with degraded persistence: disk full"),
        "{degraded_text}"
    );
    assert!(
        !degraded_text.contains("running and healthy"),
        "{degraded_text}"
    );

    let wedged_diag = ServerDiagnostics {
        live_probe_attempted: true,
        live_phase: None,
        ..base_live()
    };
    let wedged_text = format_diagnostics(&wedged_diag);
    assert!(
        wedged_text.contains("did not answer Wire::Hello"),
        "{wedged_text}"
    );
    assert!(
        !wedged_text.contains("running and healthy"),
        "{wedged_text}"
    );
}

#[test]
fn db_status_never_claims_wal_healthy_while_initializing_or_failed() {
    let mut init_snap = snapshot(Vec::new());
    init_snap.server_phase =
        nuo_protocol::ServerPhase::initializing(nuo_protocol::ServerInitStage::Storage);
    assert_eq!(format_db_status(&init_snap), "initializing…");

    let mut failed_snap = snapshot(Vec::new());
    failed_snap.server_phase = nuo_protocol::ServerPhase::Failed {
        code: Some("storage_init_failed".into()),
        message: "checksum mismatch".into(),
    };
    assert_eq!(format_db_status(&failed_snap), "unavailable");
}

#[test]
fn diagnostics_formatter_detects_ghost_server() {
    let diag = ServerDiagnostics {
        discovery_valid: false,
        lock_held: true,
        lock_holder_pid: Some(9999),
        lock_holder_alive: true,
        local_endpoint_exists: true,
        local_endpoint_connectable: false,
        tcp_listening: false,
        last_startup_log: Some("panic: something went wrong".to_string()),
        ..base_diag()
    };
    let text = format_diagnostics(&diag);
    assert!(text.contains("Ghost server detected"), "{text}");
    assert!(text.contains("HELD by PID 9999"), "{text}");
    assert!(text.contains("panic: something went wrong"), "{text}");
}

#[test]
fn diagnostics_formatter_names_the_sandbox_instance() {
    // A sandboxed client must be identifiable at a glance:
    // the report's first data line names the instance dir and the
    // client-resolved default port, so "two servers, one discovered"
    // becomes a one-command diagnosis.
    let mut diag = base_diag();
    diag.sandbox = "dev (workspace target)".to_string();
    diag.instance_dir = std::path::PathBuf::from("/tmp/nuo-dev/nuo/instance");
    diag.default_port = 9801;
    let text = format_diagnostics(&diag);
    assert!(
        text.contains("Sandbox:           dev (workspace target)"),
        "{text}"
    );
    assert!(
        text.contains("/tmp/nuo-dev/nuo/instance (default port 9801)"),
        "{text}"
    );
}

#[test]
fn diagnostics_formatter_renders_runtime_events() {
    let diag = ServerDiagnostics {
        recent_events: vec![
            nuo_host::diagnostics::DiagnosticEvent {
                timestamp_ms: 1730419200000,
                pid: 913105,
                process_kind: "server".to_string(),
                event_kind: "takeover".to_string(),
                summary: "terminating existing PID 138253".to_string(),
                details: None,
            },
            nuo_host::diagnostics::DiagnosticEvent {
                timestamp_ms: 1730419201000,
                pid: 913200,
                process_kind: "client".to_string(),
                event_kind: "link_lost".to_string(),
                summary: "outbox channel broken pipe".to_string(),
                details: None,
            },
        ],
        ..base_diag()
    };
    let text = format_diagnostics(&diag);
    assert!(text.contains("Recent Runtime Diagnostics:"), "{text}");
    assert!(
        text.contains("[server:913105] takeover: terminating existing PID 138253"),
        "{text}"
    );
    assert!(
        text.contains("[client:913200] link_lost: outbox channel broken pipe"),
        "{text}"
    );
}

#[test]
fn table_warns_when_the_wal_is_pinned_even_though_the_writer_is_healthy() {
    let mut snap = snapshot(Vec::new());
    snap.storage = Some(nuo_protocol::monitor::StoragePressure {
        main_bytes: 8 * 1024 * 1024,
        wal_bytes: 64 * 1024 * 1024,
        active_readers: 31,
        reader_capacity: 32,
        oldest_reader_ms: Some(90_000),
    });
    let rendered = table(&snap);
    assert!(
        rendered.contains("WAL is 65536 KiB"),
        "an unreclaimable WAL must be visible in `nuo status`: {rendered:?}"
    );
    assert!(
        rendered.contains("31/32 readers"),
        "the occupancy that explains the pin must be visible: {rendered:?}"
    );
    assert!(
        rendered.contains("oldest snapshot 90000 ms old"),
        "the reader age is the cause and must be named: {rendered:?}"
    );

    // A small WAL with a live writer stays silent.
    snap.storage = Some(nuo_protocol::monitor::StoragePressure {
        main_bytes: 8 * 1024 * 1024,
        wal_bytes: 1024,
        active_readers: 1,
        reader_capacity: 32,
        oldest_reader_ms: Some(10),
    });
    let rendered = table(&snap);
    assert!(
        !rendered.contains("WAL is"),
        "ordinary pressure must not warn: {rendered:?}"
    );
}

#[test]
fn storage_pressure_elevation_tracks_the_checkpoint_trigger() {
    use nuo_protocol::monitor::StoragePressure;
    let base = StoragePressure {
        main_bytes: 0,
        wal_bytes: 0,
        active_readers: 0,
        reader_capacity: 32,
        oldest_reader_ms: None,
    };
    assert!(!base.is_elevated());
    assert!(
        StoragePressure {
            wal_bytes: 32 * 1024 * 1024,
            ..base
        }
        .is_elevated(),
        "the operator threshold must equal the checkpoint's own pressure trigger"
    );
    assert!(
        StoragePressure {
            oldest_reader_ms: Some(5_001),
            ..base
        }
        .is_elevated(),
        "an old read snapshot is pressure even with a small WAL"
    );
}
